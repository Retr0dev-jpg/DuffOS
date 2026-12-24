//! A question to a printer, and the answer: a message of IPP each, over HTTP.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_fetch::{Wire, WireError};
use duffos_lang::{Said, said};
use duffos_net::http::{self, Body, Head, HttpError, Scheme, Url};

use super::{MOST_ANSWER, Unsent, open};
use crate::ipp::{CONTENT_TYPE, Message};

/// How long an answer may take that has begun.
const WHOLE_MS: u64 = 20_000;
/// How often whoever waits hears that there is nothing yet.
const QUIET_MS: u64 = 5000;
/// The most of what a printer says in words that is shown.
const MOST_WORDS: usize = 60;

/// Asks a printer something, on a connection of its own.
pub fn question(wire: &mut dyn Wire, url: &Url, agent: &str, message: &Message, ms: u64) -> Result<Message, Unsent> {
    let mut body = Vec::new();
    message.write(&mut body);
    let mut request = http::post(url, agent, CONTENT_TYPE, Some(body.len() as u64), wire.ends()).into_bytes();
    request.append(&mut body);

    open(wire, url.scheme == Scheme::Https, &url.host, url.port)?;
    let outcome = wire.send(&request).map_err(Unsent::broken).and_then(|()| answer(wire, ms, &mut || {}));
    if outcome.is_ok() { wire.close() } else { wire.give_up() }
    outcome
}

/// Waits for an answer, which has to begin within so many milliseconds: if it does not, that is
/// [`Unsent::Silent`]. Every few seconds without a byte `quiet` is called.
pub fn answer(wire: &mut dyn Wire, ms: u64, quiet: &mut dyn FnMut()) -> Result<Message, Unsent> {
    let begun_ms = wire.now_ms();
    let mut end_ms = begun_ms.saturating_add(ms);
    let (mut come, mut buffer) = (Vec::new(), vec![0; 4096]);
    // The next bytes. `None` when the printer has closed the connection.
    let mut receive = |wire: &mut dyn Wire, has_begun: bool| loop {
        let left_ms = end_ms.saturating_sub(wire.now_ms());
        match wire.receive(&mut buffer, left_ms.min(QUIET_MS)) {
            Ok(0) => return Ok(None),
            Ok(count) => {
                if !has_begun {
                    // What comes in drops for ever is no answer.
                    end_ms = wire.now_ms().saturating_add(WHOLE_MS);
                } else if wire.now_ms() >= end_ms {
                    return Err(Unsent::Silent);
                }
                return Ok(Some(buffer[..count].to_vec()));
            }
            Err(WireError::Quiet) if wire.now_ms() >= end_ms => return Err(Unsent::Silent),
            Err(WireError::Quiet) => quiet(),
            Err(error) => return Err(Unsent::broken(error)),
        }
    };

    let head = loop {
        match Head::parse(&come).map_err(no_printer)? {
            // Before the answer there may be others that only say that it will come.
            Some((head, length)) if head.status / 100 == 1 => {
                come.drain(..length);
            }
            Some((head, length)) => {
                come.drain(..length);
                break head;
            }
            None => match receive(wire, !come.is_empty())? {
                Some(bytes) => come.extend(bytes),
                None if come.is_empty() => return Err(Unsent::Broken(WireError::Failed(said!("it hung up without an answer")))),
                None => return Err(no_printer(HttpError::CutShort)),
            },
        }
    };
    if !head.is_ok() {
        // The words are those of the printer: there may be anything in them.
        let words: String = head.status_words().chars().filter(|sign| !sign.is_control()).take(MOST_WORDS).collect();
        return Err(Unsent::Status { status: head.status, words });
    }

    let (mut body, mut message) = (Body::new(head.framing), Vec::new());
    loop {
        body.feed(&come, &mut |bytes| message.extend_from_slice(bytes)).map_err(no_printer)?;
        if message.len() > MOST_ANSWER {
            return Err(Unsent::NoPrinter(said!("the answer is too long")));
        }
        if body.is_done() {
            break;
        }
        match receive(wire, true)? {
            Some(bytes) => come = bytes,
            None => {
                body.end().map_err(no_printer)?;
                break;
            }
        }
    }
    let (message, _) = Message::read(&message).map_err(|error| Unsent::NoPrinter(Said::of(&error)))?;
    Ok(message)
}

fn no_printer(error: HttpError) -> Unsent {
    Unsent::NoPrinter(Said::of(&error))
}
