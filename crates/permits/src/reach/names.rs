//! The names that a program has asked for, and where they have led.
//!
//! A program asks for a name and connects to an address. So that this is judged by the name, the system
//! remembers which addresses the program was given for it.

use alloc::collections::TryReserveError;
use alloc::vec::Vec;

use super::{IpAddress, Name};

/// So many names a program has. The one that it has not asked for for the longest time goes.
const MOST_NAMES: usize = 64;
/// So many addresses each of them has, the last ones that it has led to.
const MOST_ADDRESSES: usize = 32;

/// The names of a program, the last one it has asked for at the end.
#[derive(Default)]
pub struct Names(Vec<Led>);

/// A name, and where it has led. The addresses that it was given for last stand in front.
struct Led {
    name: Name,
    addresses: Vec<IpAddress>,
}

impl Names {
    /// The program is told that the name leads to these addresses. Those that it was told before it still has: a large
    /// server answers with others each time, and one part of a program connects to what it has heard while
    /// another part asks again. If there is no memory everything is as before.
    pub fn learn(&mut self, name: &Name, addresses: &[IpAddress]) -> Result<(), TryReserveError> {
        let known = self.0.iter().position(|led| led.name == *name);
        let before = known.map_or(&[][..], |at| &self.0[at].addresses);
        let mut all: Vec<IpAddress> = Vec::new();
        all.try_reserve_exact((addresses.len() + before.len()).min(MOST_ADDRESSES))?;
        for address in addresses.iter().map(|address| address.plain()).chain(before.iter().copied()) {
            if all.len() < MOST_ADDRESSES && !all.contains(&address) {
                all.push(address);
            }
        }
        self.0.try_reserve(1)?;
        if let Some(at) = known {
            self.0.remove(at);
        } else if self.0.len() >= MOST_NAMES {
            self.0.remove(0);
        }
        self.0.push(Led { name: name.clone(), addresses: all });
        Ok(())
    }

    /// The names that it was given this address for, the newest first.
    pub fn of(&self, address: IpAddress) -> impl Iterator<Item = &Name> {
        let address = address.plain();
        self.0.iter().rev().filter(move |led| led.addresses.contains(&address)).map(|led| &led.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    use alloc::string::ToString;

    fn name(text: &str) -> Name {
        Name::read(text).unwrap()
    }

    fn address(text: &str) -> IpAddress {
        IpAddress::parse(text).unwrap()
    }

    fn names(of: &Names, at: &str) -> Vec<alloc::string::String> {
        of.of(address(at)).map(ToString::to_string).collect()
    }

    #[test]
    fn an_address_has_the_names_it_was_given_for() {
        let mut known = Names::default();
        assert!(names(&known, "203.0.113.7").is_empty());
        known.learn(&name("a.example"), &[address("203.0.113.7"), address("2001:db8::7")]).unwrap();
        known.learn(&name("b.example"), &[address("203.0.113.7")]).unwrap();
        assert_eq!(names(&known, "203.0.113.7"), ["b.example", "a.example"]);
        assert_eq!(names(&known, "2001:db8::7"), ["a.example"]);
        // The same address, written as one of the other kind.
        assert_eq!(names(&known, "::ffff:203.0.113.7"), ["b.example", "a.example"]);
        known.learn(&name("c.example"), &[address("::ffff:203.0.113.8")]).unwrap();
        assert_eq!(names(&known, "203.0.113.8"), ["c.example"]);
        // Whoever is asked for again is the newest.
        known.learn(&name("a.example"), &[address("203.0.113.7")]).unwrap();
        assert_eq!(names(&known, "203.0.113.7"), ["a.example", "b.example"]);
        // One that leads nowhere is none for any address.
        known.learn(&name("d.example"), &[]).unwrap();
        assert!(!names(&known, "203.0.113.7").contains(&"d.example".to_string()));
    }

    #[test]
    fn an_earlier_address_goes_on_to_have_its_name() {
        let mut known = Names::default();
        known.learn(&name("a.example"), &[address("203.0.113.7")]).unwrap();
        known.learn(&name("a.example"), &[address("203.0.113.8")]).unwrap();
        assert_eq!(names(&known, "203.0.113.7"), ["a.example"]);
        assert_eq!(names(&known, "203.0.113.8"), ["a.example"]);
        // Not without an end: the ones that it was given last stay.
        for last in 0..200 {
            known.learn(&name("a.example"), &[address(&format!("198.51.100.{last}"))]).unwrap();
        }
        assert!(names(&known, "203.0.113.7").is_empty());
        assert!(names(&known, "198.51.100.167").is_empty());
        assert_eq!(names(&known, "198.51.100.168"), ["a.example"]);
        assert_eq!(names(&known, "198.51.100.199"), ["a.example"]);
        let many: Vec<IpAddress> = (0..200).map(|last| address(&format!("192.0.2.{last}"))).collect();
        known.learn(&name("a.example"), &many).unwrap();
        assert_eq!(known.0[0].addresses.len(), MOST_ADDRESSES);
        assert_eq!(names(&known, "192.0.2.0"), ["a.example"]);
    }

    #[test]
    fn the_oldest_name_goes_when_there_are_too_many() {
        let mut known = Names::default();
        let of = |number: usize| name(&format!("n{number}.example"));
        for number in 0..MOST_NAMES {
            known.learn(&of(number), &[address("203.0.113.7")]).unwrap();
        }
        // Asked for again, it is not the oldest one any more.
        known.learn(&of(0), &[address("203.0.113.7")]).unwrap();
        known.learn(&of(MOST_NAMES), &[address("203.0.113.7")]).unwrap();
        let found = names(&known, "203.0.113.7");
        assert_eq!(found.len(), MOST_NAMES);
        assert_eq!(found[0], format!("n{MOST_NAMES}.example"));
        assert!(found.contains(&"n0.example".to_string()) && !found.contains(&"n1.example".to_string()));
    }
}
