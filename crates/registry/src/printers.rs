//! The printers, as the registry holds them.
//!
//! Each has a number from 1 on, and its values under `system/printers/<number>`: a name for
//! people, its address, the language it reads, and what it can do. Settings writes them when a
//! printer is added, `sdk::print` reads them for the panel that asks where to print, and the
//! program that prints reads them for the printer it was told. Nobody else keeps a list.
//!
//! One behind a USB cable is there only while it is plugged in. Its values stay: with the serial
//! number or the port in its address it is known again.
//!
//! A printer without a name or without an address is none, and is passed over: it may just be
//! on its way into the registry or out of it.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::{Value, key};

/// The folder all of them are in.
pub const FOLDER: &str = "system/printers";
/// The number of the printer that is chosen unless somebody chooses another.
pub const DEFAULT: &str = "system/printers/default";
/// The paper that is in the printers: `A4`, `A5`, `Letter` or `Legal`.
pub const PAPER: &str = "system/printers/paper";
/// There are no more printers than this: the numbers go from 1 to it.
pub const MOST: u32 = 50;

/// What is kept of a printer, the name of each value.
mod field {
    pub const NAME: &str = "name";
    pub const ADDRESS: &str = "address";
    pub const LANGUAGE: &str = "language";
    pub const COLOUR: &str = "colour";
    pub const BOTH_SIDES: &str = "both sides";
    pub const PDF: &str = "pdf";
    pub const USB_PORT: &str = "usb port";
    pub const ALL: [&str; 7] = [NAME, ADDRESS, LANGUAGE, COLOUR, BOTH_SIDES, PDF, USB_PORT];
}

/// A printer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Printer {
    pub number: u32,
    /// What people call it.
    pub name: String,
    /// Where it is: `ipp://192.168.1.20/ipp/print`, `socket://192.168.1.20:9100`,
    /// `usb:03f0:1234:VNB3K00001`.
    pub address: String,
    /// What it reads: `pwg`, `urf`, `pcl`, `postscript` or `pdf`. One that can be asked is asked
    /// again whenever something is printed.
    pub language: String,
    pub colour: bool,
    /// It can print on both sides of a sheet.
    pub both_sides: bool,
    /// It reads documents that are PDF already.
    pub pdf: bool,
    /// The port at which it was seen last, for one behind a USB cable: `5-2`.
    pub usb_port: Option<String>,
}

/// All printers, and what goes for every one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Printers {
    /// In the order of their numbers.
    pub printers: Vec<Printer>,
    /// The number of the one that is chosen unless somebody chooses another, if there is one.
    pub default: Option<u32>,
    pub paper: Option<String>,
}

/// Text that was stored without quotes and looks like a number is a name all the same: a
/// printer may be called `400`.
fn text_of(value: &Value) -> Option<String> {
    let text = match value {
        Value::Text(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

/// The printers that the values under [`FOLDER`] stand for, as the registry lists them: whole
/// keys and what is stored there.
pub fn read(entries: &[(String, Value)]) -> Printers {
    let at = |wanted: &str| entries.iter().find(|(key, _)| key::same(key, wanted)).map(|(_, value)| value);
    let mut numbers: Vec<u32> = entries
        .iter()
        .filter_map(|(key, _)| {
            let (front, behind) = key.split_at_checked(FOLDER.len())?;
            let number = behind.strip_prefix('/').filter(|_| key::same(front, FOLDER))?.split('/').next()?;
            number.parse().ok().filter(|number| (1..=MOST).contains(number))
        })
        .collect();
    numbers.sort_unstable();
    numbers.dedup();
    let printers: Vec<Printer> = numbers
        .into_iter()
        .filter_map(|number| {
            let of_it = |field: &str| at(&format!("{FOLDER}/{number}/{field}"));
            let is = |field: &str| of_it(field).and_then(Value::as_yes_no).unwrap_or(false);
            Some(Printer {
                number,
                name: text_of(of_it(field::NAME)?)?,
                address: text_of(of_it(field::ADDRESS)?)?,
                language: of_it(field::LANGUAGE).and_then(text_of).unwrap_or_default(),
                colour: is(field::COLOUR),
                both_sides: is(field::BOTH_SIDES),
                pdf: is(field::PDF),
                usb_port: of_it(field::USB_PORT).and_then(text_of),
            })
        })
        .collect();
    let default = at(DEFAULT).and_then(Value::as_number).and_then(|number| u32::try_from(number).ok());
    Printers {
        default: default.filter(|number| printers.iter().any(|printer| printer.number == *number)),
        paper: at(PAPER).and_then(text_of),
        printers,
    }
}

impl Printers {
    /// The number for another printer: the first that is free. `None` if there are as many as
    /// there can be.
    pub fn free_number(&self) -> Option<u32> {
        (1..=MOST).find(|number| self.printers.iter().all(|printer| printer.number != *number))
    }

    pub fn get(&self, number: u32) -> Option<&Printer> {
        self.printers.iter().find(|printer| printer.number == number)
    }
}

impl Printer {
    /// Whether it is behind a USB cable: then it comes by itself when it is plugged in.
    pub fn is_usb(&self) -> bool {
        self.address.starts_with(USB)
    }

    /// The values to write for a printer. The address comes last: before that it is none.
    pub fn values(&self) -> Vec<(String, Value)> {
        let text = |text: &str| Value::Text(String::from(text));
        let of_it = |field: &str, value: Value| (format!("{FOLDER}/{}/{field}", self.number), value);
        let mut values = vec![
            of_it(field::NAME, text(&self.name)),
            of_it(field::LANGUAGE, text(&self.language)),
            of_it(field::COLOUR, Value::YesNo(self.colour)),
            of_it(field::BOTH_SIDES, Value::YesNo(self.both_sides)),
            of_it(field::PDF, Value::YesNo(self.pdf)),
        ];
        values.extend(self.usb_port.as_deref().map(|port| of_it(field::USB_PORT, text(port))));
        values.push(of_it(field::ADDRESS, text(&self.address)));
        values
    }
}

/// Before what stands for a printer behind a USB cable in the place of an address.
const USB: &str = "usb:";

/// The key of the port at which a printer was seen last. It goes when another one is seen there.
pub fn usb_port_of(number: u32) -> String {
    format!("{FOLDER}/{number}/{}", field::USB_PORT)
}

/// The keys that go when a printer goes, the address first.
pub fn keys_of(number: u32) -> Vec<String> {
    let mut fields = field::ALL;
    fields.sort_by_key(|field| *field != field::ADDRESS);
    fields.iter().map(|field| format!("{FOLDER}/{number}/{field}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn printer(number: u32, name: &str) -> Printer {
        Printer {
            number,
            name: name.into(),
            address: format!("ipp://10.77.0.{number}/ipp/print"),
            language: "pwg".into(),
            colour: true,
            both_sides: number > 5,
            pdf: false,
            usb_port: None,
        }
    }

    /// One behind a cable.
    fn plugged(number: u32, port: &str) -> Printer {
        Printer { address: format!("usb:03f0:1234:VNB{number}"), usb_port: Some(port.into()), ..printer(number, "Laser") }
    }

    #[test]
    fn what_is_written_is_read_again() {
        // A port reads like a number.
        let printers = [printer(1, "Office"), printer(2, "400"), plugged(4, "5"), printer(10, "In the attic")];
        let mut entries: Vec<(String, Value)> = printers.iter().flat_map(Printer::values).collect();
        entries.push((DEFAULT.into(), Value::Number(10)));
        entries.push((PAPER.into(), "Letter".into()));
        for (key, value) in &entries {
            assert_eq!(key::normalize(key).as_deref(), Ok(key.as_str()));
            assert_eq!(Value::parse(&value.to_string()).as_ref(), Ok(value));
        }
        // The registry has them in another order.
        entries.sort_by(|one, other| one.0.cmp(&other.0));
        let read = read(&entries);
        assert_eq!(read.printers, printers);
        assert!(read.printers.iter().map(Printer::is_usb).eq([false, false, true, false]));
        assert_eq!((read.default, read.paper.as_deref()), (Some(10), Some("Letter")));
        assert_eq!((read.free_number(), read.get(2).map(|printer| printer.name.as_str())), (Some(3), Some("400")));
    }

    #[test]
    fn half_a_printer_is_none() {
        let mut entries = printer(3, "Office").values();
        entries.pop();
        entries.extend([
            (DEFAULT.into(), Value::Number(3)),
            ("system/printers/0/name".into(), "Nobody".into()),
            ("system/printers/51/name".into(), "One too many".into()),
            ("system/printers/4/address".into(), "ipp://10.77.0.4/".into()),
            ("system/printers/x/name".into(), "What".into()),
        ]);
        let read = read(&entries);
        assert_eq!(read, Printers::default());
        assert_eq!(super::read(&[]), Printers::default());
    }

    #[test]
    fn what_nobody_wrote_is_not_there() {
        // Somebody has typed it in the Registry Editor, and nothing more than he had to.
        let entries = [("System/Printers/1/Name".into(), "Office".into()), ("system/printers/1/address".into(), "socket://10.77.0.9:9100".into())];
        let read = read(&entries);
        assert_eq!(read.printers.len(), 1);
        assert_eq!((read.printers[0].colour, read.printers[0].language.as_str()), (false, ""));
    }

    #[test]
    fn a_printer_goes_with_all_that_is_kept_of_it() {
        let mut written: Vec<String> = plugged(7, "5-2").values().into_iter().map(|(key, _)| key).collect();
        assert!(written.contains(&usb_port_of(7)));
        let mut gone = keys_of(7);
        assert_eq!(gone[0], "system/printers/7/address");
        written.sort();
        gone.sort();
        assert_eq!(gone, written);
        let printers = (1..=MOST).map(|number| printer(number, "a")).collect();
        assert_eq!(Printers { printers, ..Printers::default() }.free_number(), None);
    }
}
