//! From whom a program has had datagrams: it may answer them.

use alloc::vec::Vec;

use crate::IpAddress;

/// So many are remembered for one port. Of more than that whoever was silent for the longest time is forgotten.
pub const MOST_HEARD: usize = 64;

/// Somebody who has sent something, and to which address of this computer. An answer comes from that one, or he takes it for
/// something of somebody else.
#[derive(Clone, Copy, Debug)]
struct Sender {
    from: (IpAddress, u16),
    to: IpAddress,
}

/// Those who have sent something to a port, by address and port, whoever did so last at the end.
#[derive(Debug, Default)]
pub struct Heard(Vec<Sender>);

impl Heard {
    /// Somebody has sent something to this address of the computer. Without memory for him he is not remembered.
    pub fn hears(&mut self, from: (IpAddress, u16), to: IpAddress) {
        if let Some(at) = self.0.iter().position(|known| known.from == from) {
            self.0.remove(at);
        } else if self.0.len() == MOST_HEARD {
            self.0.remove(0);
        }
        if self.0.try_reserve(1).is_ok() {
            self.0.push(Sender { from, to });
        }
    }

    /// Whether he has sent something, and to which address of this computer he did so last.
    pub fn has_heard(&self, from: (IpAddress, u16)) -> Option<IpAddress> {
        self.0.iter().find(|known| known.from == from).map(|known| known.to)
    }

    /// The port is another one.
    pub fn forget(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ipv4;

    const OWN: IpAddress = IpAddress::V4(Ipv4::new(192, 168, 1, 77));

    fn of(last: u8) -> (IpAddress, u16) {
        (Ipv4::new(192, 168, 1, last).into(), 40000)
    }

    #[test]
    fn everybody_who_was_heard_can_be_answered() {
        let mut heard = Heard::default();
        assert_eq!(heard.has_heard(of(1)), None);
        heard.hears(of(1), OWN);
        heard.hears(of(2), OWN);
        assert_eq!((heard.has_heard(of(1)), heard.has_heard(of(2))), (Some(OWN), Some(OWN)));
        // Another port is somebody else.
        assert_eq!(heard.has_heard((of(1).0, 40001)), None);
        heard.forget();
        assert_eq!(heard.has_heard(of(1)), None);
    }

    #[test]
    fn the_answer_comes_from_the_address_that_he_has_written_to() {
        let at = |text| IpAddress::parse(text).unwrap();
        let mut heard = Heard::default();
        let guest = (at("2001:db8:99::7"), 40000);
        heard.hears(guest, at("2001:db8:77::5"));
        assert_eq!(heard.has_heard(guest), Some(at("2001:db8:77::5")));
        heard.hears(guest, at("2001:db8:78::5"));
        assert_eq!(heard.has_heard(guest), Some(at("2001:db8:78::5")));
    }

    #[test]
    fn the_list_has_an_end() {
        let mut heard = Heard::default();
        for last in 0..MOST_HEARD as u8 {
            heard.hears(of(last), OWN);
        }
        // The first one goes on to speak, so the second one is the one who was silent the longest.
        heard.hears(of(0), OWN);
        heard.hears(of(200), OWN);
        assert_eq!(heard.0.len(), MOST_HEARD);
        assert_eq!([0, 1, 2, 200].map(|last| heard.has_heard(of(last)).is_some()), [true, false, true, true]);
    }
}
