//! The far end of a connection: what a keyboard or a mouse says and does on its
//! channels.

use alloc::vec;
use alloc::vec::Vec;

/// Numbers of services.
const DISCOVERY: u16 = 0x0001;
const CONTROL: u16 = 0x0011;
const INTERRUPT: u16 = 0x0013;

/// How the device does what it has to do.
#[derive(Debug, Clone, Default)]
pub struct Habits {
    /// The records it hands out, and how many bytes of them at once.
    pub records: Vec<u8>,
    pub piece: usize,
    /// What it says about how long frames may be, and other options, as they are
    /// sent.
    pub options: Vec<u8>,
    /// It lets the computer wait for a channel before it gives it.
    pub dawdles: bool,
    /// It refuses the first way in which a channel is to be used.
    pub is_picky: bool,
    /// It does not know the plain reports.
    pub refuses_boot: bool,
    /// So many times it is busy when it is told to send them.
    pub is_busy: u8,
    /// It has room for the channels of its reports only when nobody asks it any more what
    /// it is.
    pub is_narrow: bool,
    /// It opens its channels itself when it has called.
    pub opens_itself: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Channel {
    service: u16,
    /// Its number at the device, and at the computer.
    mine: u16,
    yours: u16,
    /// The computer has agreed to what the device said, and the other way round.
    is_agreed: bool,
    has_agreed: bool,
    is_ending: bool,
}

impl Channel {
    fn is_open(&self) -> bool {
        self.is_agreed && self.has_agreed && !self.is_ending
    }
}

/// The end of the device on one connection.
#[derive(Debug, Clone, Default)]
pub struct Far {
    pub habits: Habits,
    channels: Vec<Channel>,
    next: u16,
    question: u8,
    /// Frames for the computer: channel and content.
    pub out: Vec<(u16, Vec<u8>)>,
    has_refused: bool,
    /// The device sends plain reports.
    pub is_plain: bool,
    /// The last report it was sent.
    pub was_sent: Option<Vec<u8>>,
    /// The computer has told it that it does not belong to it any more.
    pub is_unplugged: bool,
    /// Which services the computer has asked for, and which it did not get.
    pub was_asked_for: Vec<u16>,
    pub was_refused: Vec<u16>,
    /// It has talked nonsense, so it does not wonder about what it hears.
    pub is_confused: bool,
}

fn words(all: &[u16]) -> Vec<u8> {
    all.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn word(bytes: &[u8], at: usize) -> Option<u16> {
    bytes.get(at..at + 2).map(|word| u16::from_le_bytes([word[0], word[1]]))
}

/// Goes on only if this is so.
fn ensure(is_so: bool) -> Option<()> {
    is_so.then_some(())
}

impl Far {
    pub fn new(habits: Habits) -> Self {
        Self {
            habits,
            next: 0x70,
            question: 0x40,
            ..Self::default()
        }
    }

    fn say(&mut self, code: u8, question: u8, content: &[u8]) {
        let mut signal = vec![code, question];
        signal.extend((content.len() as u16).to_le_bytes());
        signal.extend(content);
        self.out.push((1, signal));
    }

    fn ask(&mut self, code: u8, content: &[u8]) {
        self.question += 1;
        self.say(code, self.question, content);
    }

    /// Asks the computer for a channel, as a device that has called does.
    pub fn open(&mut self, service: u16) {
        self.next += 1;
        self.channels.push(Channel {
            service,
            mine: self.next,
            yours: 0,
            is_agreed: false,
            has_agreed: false,
            is_ending: false,
        });
        self.ask(0x02, &words(&[service, self.next]));
    }

    pub fn open_both(&mut self) {
        self.open(CONTROL);
        self.open(INTERRUPT);
    }

    fn channel(&self, service: u16) -> Option<&Channel> {
        self.channels.iter().find(|channel| channel.service == service && channel.is_open())
    }

    /// Sends something on a channel. Says whether there is one.
    pub fn send(&mut self, service: u16, content: &[u8]) -> bool {
        let Some(yours) = self.channel(service).map(|channel| channel.yours) else { return false };
        self.out.push((yours, content.to_vec()));
        true
    }

    pub fn report(&mut self, report: &[u8]) -> bool {
        self.send(INTERRUPT, &[&[0xA1], report].concat())
    }

    /// Closes the channel for reports, as a device does that goes to sleep.
    pub fn close(&mut self) {
        self.close_first_of(&[INTERRUPT]);
    }

    /// Closes the first of these channels that there is.
    fn close_first_of(&mut self, services: &[u16]) {
        let mut indices = services.iter().filter_map(|&service| self.channels.iter().position(|channel| channel.service == service));
        if let Some(index) = indices.next()
            && !self.channels[index].is_ending
        {
            self.channels[index].is_ending = true;
            let (yours, mine) = (self.channels[index].yours, self.channels[index].mine);
            self.ask(0x06, &words(&[yours, mine]));
        }
    }

    /// Whether no channel for reports is left.
    pub fn is_done(&self) -> bool {
        !self.channels.iter().any(|channel| [CONTROL, INTERRUPT].contains(&channel.service))
    }

    /// Hears a frame of the computer, which has to make sense.
    pub fn hear(&mut self, number: u16, content: &[u8]) {
        let is_sense = if number == 1 { self.on_signals(content) } else { self.on_content(number, content) };
        assert!(is_sense.is_some() || self.is_confused, "nonsense on channel {number:#x}: {content:02x?}");
    }

    fn on_signals(&mut self, content: &[u8]) -> Option<()> {
        // A device need not take longer ones.
        ensure(content.len() <= 48)?;
        let mut rest = content;
        while let [code, question, low, high, more @ ..] = rest {
            let (content, more) = more.split_at_checked(usize::from(u16::from_le_bytes([*low, *high])))?;
            self.on_signal(*code, *question, content)?;
            rest = more;
        }
        ensure(rest.is_empty())
    }

    fn on_content(&mut self, number: u16, content: &[u8]) -> Option<()> {
        let channel = *self.channels.iter().find(|channel| channel.mine == number)?;
        ensure(channel.is_open())?;
        match (channel.service, content) {
            (DISCOVERY, content) => return self.on_question(channel.yours, content),
            (CONTROL, [0x70]) => {
                // The computer says so before it asks for the channel for reports.
                ensure(!self.was_asked_for.contains(&INTERRUPT))?;
                let answer = if self.habits.refuses_boot {
                    0x03
                } else if let Some(fewer) = self.habits.is_busy.checked_sub(1) {
                    self.habits.is_busy = fewer;
                    0x01
                } else {
                    self.is_plain = true;
                    0x00
                };
                self.out.push((channel.yours, vec![answer]));
            }
            // Whoever is told that it is over closes the channels: the one for reports first.
            (CONTROL, [0x15]) => {
                self.is_unplugged = true;
                self.close_first_of(&[INTERRUPT, CONTROL]);
            }
            (INTERRUPT, [0xA2, report @ ..]) => self.was_sent = Some(report.to_vec()),
            _ => return None,
        }
        Some(())
    }

    fn configure(&mut self, yours: u16) {
        let options = self.habits.options.clone();
        self.ask(0x04, &[words(&[yours, 0]), options].concat());
    }

    fn on_signal(&mut self, code: u8, question: u8, content: &[u8]) -> Option<()> {
        match code {
            // It asks for a channel.
            0x02 => {
                let (service, yours) = (word(content, 0)?, word(content, 2)?);
                ensure([DISCOVERY, CONTROL, INTERRUPT].contains(&service) && yours >= 0x40)?;
                self.was_asked_for.push(service);
                let is_there = self.channels.iter().any(|channel| channel.service == service && !channel.is_ending);
                // The one for speaking comes first.
                ensure(service != INTERRUPT || self.channel(CONTROL).is_some())?;
                let is_asked_what = self.channels.iter().any(|channel| channel.service == DISCOVERY);
                if is_there || self.habits.is_narrow && is_asked_what {
                    self.was_refused.push(service);
                    self.say(0x03, question, &words(&[0, yours, 4, 0]));
                    return Some(());
                }
                self.next += 1;
                let mine = self.next;
                if self.habits.dawdles {
                    self.say(0x03, question, &words(&[mine, yours, 1, 0]));
                }
                self.say(0x03, question, &words(&[mine, yours, 0, 0]));
                self.channels.push(Channel {
                    service,
                    mine,
                    yours,
                    is_agreed: false,
                    has_agreed: false,
                    is_ending: false,
                });
                // Many ask first what the other end can do.
                self.ask(0x0A, &words(&[2]));
                self.configure(yours);
            }
            // An answer to that.
            0x03 => {
                let (yours, mine, result) = (word(content, 0)?, word(content, 2)?, word(content, 4)?);
                let index = self.channels.iter().position(|channel| channel.mine == mine)?;
                match result {
                    0 => {
                        self.channels[index].yours = yours;
                        self.configure(yours);
                    }
                    1 => {}
                    _ => {
                        self.channels.remove(index);
                    }
                }
            }
            // How it wants to use a channel: as it is.
            0x04 => {
                let (mine, flags) = (word(content, 0)?, word(content, 2)?);
                ensure((flags, content.len()) == (0, 4))?;
                let channel = self.channels.iter_mut().find(|channel| channel.mine == mine)?;
                let yours = channel.yours;
                if self.habits.is_picky && !self.has_refused {
                    self.has_refused = true;
                    self.say(0x05, question, &words(&[yours, 0, 1]));
                    return Some(());
                }
                channel.has_agreed = true;
                self.say(0x05, question, &words(&[yours, 0, 0]));
            }
            0x05 => {
                let (mine, flags, result) = (word(content, 0)?, word(content, 2)?, word(content, 4)?);
                ensure((flags, result) == (0, 0))?;
                self.channels.iter_mut().find(|channel| channel.mine == mine)?.is_agreed = true;
            }
            // The end of a channel.
            0x06 => {
                let (mine, yours) = (word(content, 0)?, word(content, 2)?);
                let index = self.channels.iter().position(|channel| (channel.mine, channel.yours) == (mine, yours))?;
                let service = self.channels.remove(index).service;
                // They are closed the other way round.
                ensure(service != CONTROL || !self.channels.iter().any(|channel| channel.service == INTERRUPT))?;
                self.say(0x07, question, content);
            }
            0x07 => {
                let mine = word(content, 2)?;
                self.channels.retain(|channel| channel.mine != mine);
                if self.is_unplugged {
                    self.close_first_of(&[INTERRUPT, CONTROL]);
                }
            }
            // It can do nothing special.
            0x0B => ensure(content == [2, 0, 0, 0, 0, 0, 0, 0])?,
            _ => return None,
        }
        Some(())
    }

    /// Answers a question for its records, piece by piece.
    fn on_question(&mut self, yours: u16, content: &[u8]) -> Option<()> {
        let (head, question) = content.split_at_checked(5)?;
        ensure(head[0] == 0x06 && usize::from(u16::from_be_bytes([head[3], head[4]])) == question.len())?;
        let (question, from) = question.split_at_checked(14)?;
        ensure(question[..5] == [0x35, 0x03, 0x19, 0x11, 0x24] && question[7..] == [0x35, 0x05, 0x0A, 0x00, 0x00, 0xFF, 0xFF])?;
        let from = match *from {
            [0] => 0,
            [2, high, low] => usize::from(u16::from_be_bytes([high, low])),
            _ => return None,
        };
        let to = self.habits.records.len().min(from + self.habits.piece);
        let piece = self.habits.records.get(from..to)?;
        let mut answer = (piece.len() as u16).to_be_bytes().to_vec();
        answer.extend(piece);
        if to < self.habits.records.len() {
            answer.push(2);
            answer.extend((to as u16).to_be_bytes());
        } else {
            answer.push(0);
        }
        let mut content = vec![0x07, head[1], head[2]];
        content.extend((answer.len() as u16).to_be_bytes());
        content.extend(answer);
        self.out.push((yours, content));
        Some(())
    }
}

/// Writes records: values with their kind and length in front.
pub mod record {
    use alloc::vec::Vec;

    fn sized(kind: u8, content: &[u8]) -> Vec<u8> {
        let length = content.len();
        let head = match length {
            0..=0xFF => [kind << 3 | 5, length as u8].to_vec(),
            _ => [&[kind << 3 | 6][..], &(length as u16).to_be_bytes()].concat(),
        };
        [&head[..], content].concat()
    }

    pub fn number(value: u16) -> Vec<u8> {
        [&[0x09][..], &value.to_be_bytes()].concat()
    }

    pub fn byte(value: u8) -> Vec<u8> {
        [0x08, value].to_vec()
    }

    pub fn flag(value: bool) -> Vec<u8> {
        [0x28, u8::from(value)].to_vec()
    }

    pub fn text(value: &[u8]) -> Vec<u8> {
        sized(4, value)
    }

    pub fn list(values: &[Vec<u8>]) -> Vec<u8> {
        sized(6, &values.concat())
    }

    /// The records of a keyboard or a mouse, in the order in which one has them:
    /// what service it is, how it is reached, its name, and what the profile for
    /// such devices asks for.
    pub fn of(descriptor: &[u8], has_boot_protocol: bool, calls_back: bool, has_virtual_cable: bool) -> Vec<u8> {
        let service = |short: u16| [&[0x19][..], &short.to_be_bytes()].concat();
        let reached = |channel: u16| list(&[list(&[service(0x0100), number(channel)]), list(&[service(0x0011)])]);
        let attributes = [
            (0x0000, [0x0A, 0, 1, 0, 1].to_vec()),
            (0x0001, list(&[service(0x1124)])),
            (0x0004, reached(0x11)),
            (0x0005, list(&[service(0x1002)])),
            (0x0006, list(&[number(0x656E), number(0x006A), number(0x0100)])),
            (0x0009, list(&[list(&[service(0x1124), number(0x0100)])])),
            (0x000D, list(&[reached(0x13)])),
            (0x0100, text(b"Keyboard K480")),
            (0x0201, number(0x0111)),
            (0x0202, byte(0x40)),
            (0x0203, byte(0x21)),
            (0x0204, flag(has_virtual_cable)),
            (0x0205, flag(calls_back)),
            (0x0206, list(&[list(&[byte(0x22), text(descriptor)])])),
            (0x0207, list(&[list(&[number(0x0409), number(0x0100)])])),
            (0x020B, number(0x0100)),
            (0x020C, number(0x0C80)),
            (0x020D, flag(!calls_back)),
            (0x020E, flag(has_boot_protocol)),
        ];
        let record: Vec<Vec<u8>> = attributes.into_iter().flat_map(|(id, value)| [number(id), value]).collect();
        list(&[list(&record)])
    }
}
