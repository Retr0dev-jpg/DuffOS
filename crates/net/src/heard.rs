//! From whom a program has had datagrams: it may answer them.

use alloc::vec::Vec;

use crate::Ipv4;

/// So many are remembered for one port. Of more than that whoever was silent for the longest time is forgotten.
pub const MOST_HEARD: usize = 64;

/// Those who have sent something to a port, by address and port, whoever did so last at the end.
#[derive(Debug, Default)]
pub struct Heard {
    from: Vec<(Ipv4, u16)>,
}

impl Heard {
    /// Somebody has sent something. Without memory for him he is not remembered.
    pub fn hears(&mut self, from: (Ipv4, u16)) {
        if let Some(at) = self.from.iter().position(|known| *known == from) {
            self.from.remove(at);
        } else if self.from.len() == MOST_HEARD {
            self.from.remove(0);
        }
        if self.from.try_reserve(1).is_ok() {
            self.from.push(from);
        }
    }

    /// Whether he has sent something.
    pub fn has_heard(&self, from: (Ipv4, u16)) -> bool {
        self.from.contains(&from)
    }

    /// The port is another one.
    pub fn forget(&mut self) {
        self.from.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_who_was_heard_can_be_answered() {
        let of = |last| (Ipv4::new(192, 168, 1, last), 40000);
        let mut heard = Heard::default();
        assert!(!heard.has_heard(of(1)));
        heard.hears(of(1));
        heard.hears(of(2));
        assert!(heard.has_heard(of(1)) && heard.has_heard(of(2)));
        // Another port is somebody else.
        assert!(!heard.has_heard((of(1).0, 40001)));
        heard.forget();
        assert!(!heard.has_heard(of(1)));
    }

    #[test]
    fn the_list_has_an_end() {
        let of = |last| (Ipv4::new(192, 168, 1, last), 40000);
        let mut heard = Heard::default();
        for last in 0..MOST_HEARD as u8 {
            heard.hears(of(last));
        }
        // The first one goes on to speak, so the second one is the one who was silent the longest.
        heard.hears(of(0));
        heard.hears(of(200));
        assert_eq!(heard.from.len(), MOST_HEARD);
        assert!(heard.has_heard(of(0)) && !heard.has_heard(of(1)) && heard.has_heard(of(2)) && heard.has_heard(of(200)));
    }
}
