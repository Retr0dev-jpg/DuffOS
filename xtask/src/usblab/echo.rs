//! A device for the calls that programs drive one themselves with. It keeps what is sent to its
//! first interface, and gives it back in the order in which it came. No driver of the system wants
//! that interface: its class is the one that makers have for what is like nothing else.
//!
//! The interface has two settings, with packets of 64 and of 32 bytes. In the first it
//! has a bell as well, an interrupt endpoint that says how often it was rung (`ring`). Over the
//! control endpoint it tells how much it keeps, forgets it, and keeps a few bytes of their own.
//!
//! The second interface is of the kind that Bluetooth adapters have, which the system does not
//! give to programs. How the device is plugged in says how it behaves:
//!
//! - with nothing behind `plug`: as it should;
//! - `silent`: whatever its interface is asked for, there is no answer;
//! - `stalls`: it refuses everything instead;
//! - `full`: it takes [`ROOM`] bytes, and not one more;
//! - `many`: it has ten interfaces like the first;
//! - `with-keyboard`: the second interface is a keyboard (`key a`), and there is no bell.

use std::time::Instant;

use crate::Result;

use super::descriptors::{
    Answer, BULK, CLASS_HID, Descriptors, INTERRUPT, REPORTS, Setup, configuration, device, endpoint, hid, interface_of,
};
use super::keyboard::{self, Keyboard};
use super::{Device, Timetable};

pub const NAME: &str = "echo";
const PRODUCT: u16 = 4;
/// The class of what is like nothing else, and that of Bluetooth.
const CLASS_OF_ITS_OWN: u8 = 0xFF;
const CLASS_WIRELESS: u8 = 0xE0;
/// The endpoints of the first interface.
const TO_IT: u8 = 0x02;
const FROM_IT: u8 = 0x82;
/// The number of interfaces of the one with `many`.
const MANY: u8 = 10;
/// What fits into one that is `full` soon.
const ROOM: usize = 64 * 1024;

/// How the device behaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Manner {
    Good,
    Silent,
    Stalls,
    Full,
}

pub struct Echo {
    descriptors: Descriptors,
    manner: Manner,
    /// What it has got and not given back yet.
    kept: Vec<u8>,
    /// What it was told to keep over the control endpoint.
    note: Vec<u8>,
    rung: u8,
    bell: Timetable<Vec<u8>>,
    /// Its second interface, if that is one.
    keyboard: Option<Keyboard>,
}

impl Echo {
    pub fn new() -> Self {
        Self {
            descriptors: described(&with_bell()),
            manner: Manner::Good,
            kept: Vec::new(),
            note: Vec::new(),
            rung: 0,
            bell: Timetable::new(),
            keyboard: None,
        }
    }
}

/// The two endpoints that give back what they get.
fn pair(packet: u16) -> Vec<u8> {
    [endpoint(TO_IT, BULK, packet, 0), endpoint(FROM_IT, BULK, packet, 0)].concat()
}

/// The first interface in its two settings.
fn first(bell: Option<Vec<u8>>) -> Vec<u8> {
    let count = 2 + u8::from(bell.is_some());
    [
        interface_of(CLASS_OF_ITS_OWN, 0, 0, count),
        pair(64),
        bell.unwrap_or_default(),
        interface_of(CLASS_OF_ITS_OWN, 0, 1, 2),
        pair(32),
    ]
    .concat()
}

fn with_bell() -> Vec<u8> {
    let bell = endpoint(REPORTS, INTERRUPT, 8, 4);
    configuration(1, 2, &[first(Some(bell)), interface_of(CLASS_WIRELESS, 1, 0, 0)].concat())
}

fn with_keyboard() -> Vec<u8> {
    let its_keyboard = [
        interface_of(CLASS_HID, 1, 0, 1),
        hid(keyboard::REPORTS.len() as u16),
        endpoint(REPORTS, INTERRUPT, 64, 4),
    ];
    configuration(1, 2, &[first(None), its_keyboard.concat()].concat())
}

fn with_many() -> Vec<u8> {
    let interfaces: Vec<Vec<u8>> = (0..MANY).map(|number| interface_of(CLASS_OF_ITS_OWN, number, 0, 0)).collect();
    configuration(1, MANY, &interfaces.concat())
}

fn described(configuration: &[u8]) -> Descriptors {
    Descriptors {
        device: device(PRODUCT, 1),
        configurations: vec![configuration.to_vec()],
        product: "Lab Echo",
        texts: Vec::new(),
        report: Some(keyboard::REPORTS.to_vec()),
    }
}

impl Device for Echo {
    fn descriptors(&self) -> &Descriptors {
        &self.descriptors
    }

    fn plug(&mut self, words: &[String]) -> Result<()> {
        *self = Self::new();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        match words[..] {
            [] => {}
            ["silent"] => self.manner = Manner::Silent,
            ["stalls"] => self.manner = Manner::Stalls,
            ["full"] => self.manner = Manner::Full,
            ["many"] => self.descriptors = described(&with_many()),
            ["with-keyboard"] => {
                self.descriptors = described(&with_keyboard());
                self.keyboard = Some(Keyboard::new());
            }
            _ => return Err(format!("{NAME} cannot be plugged in as: {}", words.join(" ")).into()),
        }
        Ok(())
    }

    fn reset(&mut self) {
        self.kept.clear();
        self.note.clear();
    }

    fn control(&mut self, setup: Setup, data: &[u8], said: &mut Vec<String>) -> Answer {
        if let Some(keyboard) = self.keyboard.as_mut().filter(|_| setup.index == 1) {
            return keyboard.control(setup, data, said);
        }
        match self.manner {
            Manner::Silent => return Answer::Nothing,
            Manner::Stalls => return Answer::Stall,
            Manner::Good | Manner::Full => {}
        }
        let mut answer = match setup.what() {
            (0xC1, 1) => (self.kept.len() as u32).to_le_bytes().to_vec(),
            (0x41, 2) => {
                self.kept.clear();
                Vec::new()
            }
            (0xC1, 3) => self.note.clone(),
            (0x41, 3) => {
                self.note = data.to_vec();
                Vec::new()
            }
            _ => return Answer::Stall,
        };
        answer.truncate(setup.length.into());
        Answer::Data(answer)
    }

    fn take(&mut self, _endpoint: u8, data: &[u8]) -> Answer {
        match self.manner {
            Manner::Silent => return Answer::Nothing,
            Manner::Stalls => return Answer::Stall,
            Manner::Full if self.kept.len() + data.len() > ROOM => return Answer::Nothing,
            Manner::Good | Manner::Full => {}
        }
        self.kept.extend(data);
        Answer::DONE
    }

    fn give(&mut self, _endpoint: u8, most: usize) -> Answer {
        match self.manner {
            Manner::Stalls => Answer::Stall,
            _ if self.kept.is_empty() => Answer::Nothing,
            _ => Answer::Data(self.kept.drain(..most.min(self.kept.len())).collect()),
        }
    }

    fn order(&mut self, words: &[String]) -> Result<()> {
        if let Some(keyboard) = &mut self.keyboard {
            return keyboard.order(words);
        }
        match words {
            [word] if word == "ring" => {
                self.rung += 1;
                self.bell.push(0, vec![self.rung]);
                Ok(())
            }
            _ => Err(format!("{NAME} does not know what to do with: {}", words.join(" ")).into()),
        }
    }

    fn report(&mut self, now: Instant) -> Option<Vec<u8>> {
        match &mut self.keyboard {
            Some(keyboard) => keyboard.report(now),
            None => self.bell.next(now),
        }
    }

    fn is_at_rest(&self) -> bool {
        self.keyboard.as_ref().map_or(self.bell.is_empty(), Keyboard::is_at_rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugged(words: &str) -> Echo {
        let mut echo = Echo::new();
        let words: Vec<String> = words.split_whitespace().map(String::from).collect();
        echo.plug(&words).unwrap();
        echo
    }

    #[test]
    fn it_gives_back_what_it_gets() {
        let mut echo = plugged("");
        assert_eq!(echo.give(FROM_IT, 64), Answer::Nothing);
        assert_eq!(echo.take(TO_IT, &[1, 2, 3]), Answer::DONE);
        assert_eq!(echo.take(TO_IT, &[4, 5]), Answer::DONE);
        let ask = |request_type, request, length| Setup { request_type, request, value: 0, index: 0, length };
        assert_eq!(echo.control(ask(0xC1, 1, 4), &[], &mut Vec::new()), Answer::Data(vec![5, 0, 0, 0]));
        assert_eq!(echo.give(FROM_IT, 4), Answer::Data(vec![1, 2, 3, 4]));
        assert_eq!(echo.give(FROM_IT, 4), Answer::Data(vec![5]));
        assert_eq!(echo.give(FROM_IT, 4), Answer::Nothing);
        assert_eq!(echo.control(ask(0x41, 3, 2), &[8, 9], &mut Vec::new()), Answer::DONE);
        assert_eq!(echo.control(ask(0xC1, 3, 1), &[], &mut Vec::new()), Answer::Data(vec![8]));
        assert_eq!(echo.control(ask(0xC1, 77, 1), &[], &mut Vec::new()), Answer::Stall);
    }

    #[test]
    fn it_can_behave_badly() {
        let mut silent = plugged("silent");
        assert_eq!((silent.take(TO_IT, &[1]), silent.give(FROM_IT, 64)), (Answer::Nothing, Answer::Nothing));
        let mut stalls = plugged("stalls");
        assert_eq!((stalls.take(TO_IT, &[1]), stalls.give(FROM_IT, 64)), (Answer::Stall, Answer::Stall));
        let mut full = plugged("full");
        assert_eq!(full.take(TO_IT, &[0; ROOM]), Answer::DONE);
        assert_eq!(full.take(TO_IT, &[1]), Answer::Nothing);
        assert!(Echo::new().plug(&["loud".into()]).is_err());
    }

    #[test]
    fn its_second_interface_can_be_a_keyboard() {
        let mut echo = plugged("with-keyboard");
        echo.order(&["key".into(), "a".into()]).unwrap();
        assert!(echo.report(Instant::now()).is_some());
        let idle = Setup { request_type: 0x21, request: 0x0A, value: 0, index: 1, length: 0 };
        assert_eq!(echo.control(idle, &[], &mut Vec::new()), Answer::DONE);
        // Without one there is a bell.
        assert!(echo.order(&["ring".into()]).is_err() && plugged("").order(&["ring".into()]).is_ok());
    }
}
