//! `ping`: asks a computer whether it answers.

use alloc::format;
use alloc::string::String;

use duffos_lang::{Word, t, tf};
use duffos_net::{IpAddress, PING_BYTES, State, words};

use super::Command;
use crate::net::{NetError, STEP_MS, address_of, connected, interrupted};
use crate::output::{FAILED, Output};
use crate::{Outcome, Shell};

/// How long one echo request waits for its answer, and how long `ping`
/// waits before the next one.
const PING_MS: u64 = 2_000;
const PING_GAP_MS: u64 = 1_000;
/// How many echo requests `ping` sends unless told otherwise.
const PING_COUNT: u32 = 4;

pub(super) const PING: Command = Command {
    name: "ping",
    arguments: t!("[-n <count>] [-t] <name or address>"),
    summary: t!("ask a computer whether it answers (-t: until Ctrl+C)"),
    more: &[],
    run: ping,
};

/// Waits, in steps, and gives up when Ctrl+C is pressed. `false` then.
fn pause(milliseconds: u64, output: &mut Output<'_>) -> bool {
    let mut left = milliseconds;
    while left > 0 {
        if output.stopped() {
            return false;
        }
        let step = left.min(STEP_MS);
        output.env().wait_ms(step);
        left -= step;
    }
    !output.stopped()
}

/// Whether the network is there, and the computer has an address of the other kind only.
fn leads_nowhere(address: IpAddress, output: &mut Output<'_>) -> bool {
    let status = output.env().net_status();
    status.state == State::Connected
        && match address {
            IpAddress::V4(_) => status.address.is_none(),
            IpAddress::V6(_) => !output.env().net_status6().leads_out(),
        }
}

fn ping(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let mut target = None;
    let mut count = Some(PING_COUNT);
    let mut rest = arguments.iter();
    while let Some(word) = rest.next() {
        match word.as_str() {
            "-t" | "/t" => count = None,
            "-n" | "/n" => match rest.next().and_then(|number| number.parse::<u32>().ok()) {
                Some(number) if (1..=10_000).contains(&number) => count = Some(number),
                _ => {
                    output.usage_error(&Word(t!("-n takes a number from 1 to 10000")));
                    return Outcome::Continue;
                }
            },
            word if target.is_none() && !word.starts_with('-') => target = Some(word),
            word => {
                output.unexpected(word);
                return Outcome::Continue;
            }
        }
    }
    let Some(target) = target else {
        output.usage_error(&Word(t!("missing name or address")));
        return Outcome::Continue;
    };
    let status = output.env().net_status();
    if !connected(&status, output) {
        return Outcome::Continue;
    }
    let Some(address) = address_of(target, output) else {
        return Outcome::Continue;
    };
    if IpAddress::parse(target).is_some() {
        output.line(&tf!("Pinging {address} with {count} bytes:", address = address, count = PING_BYTES));
    } else {
        output.line(&tf!(
            "Pinging {name} [{address}] with {count} bytes:",
            name = target,
            address = address,
            count = PING_BYTES
        ));
    }

    let (mut sent, mut answered) = (0u32, 0u32);
    let (mut fastest, mut slowest, mut sum) = (u32::MAX, 0u32, 0u64);
    while count.is_none_or(|count| sent < count) {
        if sent > 0 && !pause(PING_GAP_MS, output) {
            break;
        }
        if output.stopped() {
            break;
        }
        match output.env().net_ping(address, sent as u16, PING_MS) {
            Ok(pong) => {
                sent += 1;
                answered += 1;
                fastest = fastest.min(pong.micros);
                slowest = slowest.max(pong.micros);
                sum += pong.micros as u64;
                output.line(&tf!(
                    "Reply from {address}: bytes={count} time={time} TTL={left}",
                    address = pong.from,
                    count = pong.bytes,
                    time = pong.time(),
                    left = pong.ttl
                ));
            }
            Err(NetError::TimedOut) => {
                sent += 1;
                output.line(&tf!("No answer in {time}", time = words::span_shown((PING_MS / 1000) as u32)));
            }
            Err(NetError::Interrupted) => {
                interrupted(output);
                break;
            }
            Err(NetError::NoNetwork) if leads_nowhere(address, output) => {
                output.failure(&Word(t!("this network has no way to an address of that kind")));
                break;
            }
            Err(error) => {
                output.failure(&error);
                break;
            }
        }
    }
    if sent > 0 {
        let lost = sent - answered;
        output.line("");
        output.line(&tf!(
            "Sent {sent}, answered {answered}, lost {lost} ({percent}%).",
            sent = sent,
            answered = answered,
            lost = lost,
            percent = lost as u64 * 100 / sent as u64
        ));
    }
    if answered == 0 {
        // For a script that asks whether the computer is there.
        output.set_status(FAILED);
    } else {
        let time = |micros: u32| match micros / 1000 {
            0 => String::from("<1 ms"),
            millis => format!("{millis} ms"),
        };
        output.line(&tf!(
            "Fastest {fastest}, slowest {slowest}, average {average}.",
            fastest = time(fastest),
            slowest = time(slowest),
            average = time((sum / answered as u64) as u32)
        ));
    }
    Outcome::Continue
}
