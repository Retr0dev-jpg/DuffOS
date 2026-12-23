//! Where a device is connected, seen from its controller.
//!
//! A device is plugged into a port of the controller or into one of a hub,
//! and that hub is a device itself. So the way to a device is a list of ports:
//! the one of the controller first, then one for each hub on the way.

use core::fmt;

/// Most hubs that may be plugged into each other (USB 2.0, section 4.1.1).
pub const MAX_HUBS: usize = 5;
/// A port of the controller and one of each hub.
const MAX_PORTS: usize = MAX_HUBS + 1;

/// The way from a controller to one of its devices. It names the place, not
/// the device: whatever is plugged in there next has the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Path {
    /// The ports on the way, and zeros behind them. Ports are counted from one.
    ports: [u8; MAX_PORTS],
    count: u8,
}

impl Path {
    /// The way to a port of the controller itself.
    pub const fn root(port: u8) -> Self {
        let mut ports = [0; MAX_PORTS];
        ports[0] = port;
        Self { ports, count: 1 }
    }

    /// The way to a port of the hub that is at this place. `None` behind the
    /// last hub that USB allows in a row.
    pub fn child(&self, port: u8) -> Option<Self> {
        let mut path = *self;
        *path.ports.get_mut(self.count as usize)? = port;
        path.count += 1;
        Some(path)
    }

    /// The ports on the way, that of the controller first.
    pub fn ports(&self) -> &[u8] {
        &self.ports[..self.count as usize]
    }

    /// The port of the controller that everything on the way hangs on.
    pub fn root_port(&self) -> u8 {
        self.ports[0]
    }

    /// How many hubs there are on the way.
    pub fn hubs(&self) -> usize {
        self.count as usize - 1
    }

    /// Whether the way to `other` is this one, or goes on where this one ends.
    pub fn leads_to(&self, other: &Self) -> bool {
        other.ports().starts_with(self.ports())
    }

    /// The ports of the hubs in one number, four bits for each and the hub next
    /// to the controller in the lowest ones, by which USB 3 hubs and the
    /// controller find a device. A USB 2 hub may have more ports than four
    /// bits can say; the number is 15 for those then (xHCI 1.2, section 6.2.2).
    pub fn route_string(&self) -> u32 {
        let hubs = &self.ports()[1..];
        hubs.iter().rev().fold(0, |route, &port| route << 4 | port.min(15) as u32)
    }
}

impl fmt::Display for Path {
    /// The ports with hyphens between them: `5-2-1`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.root_port())?;
        self.ports()[1..].iter().try_for_each(|port| write!(f, "-{port}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The way through these ports.
    fn path(ports: &[u8]) -> Path {
        ports[1..].iter().fold(Path::root(ports[0]), |path, &port| path.child(port).unwrap())
    }

    #[test]
    fn a_port_of_the_controller() {
        let root = Path::root(7);
        assert_eq!((root.root_port(), root.ports()), (7, &[7][..]));
        assert_eq!(root.to_string(), "7");
        // The port of the controller is no part of it.
        assert_eq!(root.route_string(), 0);
        assert_ne!(root, Path::root(6));
    }

    #[test]
    fn ports_of_hubs() {
        let deep = path(&[5, 2, 1]);
        assert_eq!(deep.ports(), [5, 2, 1]);
        assert_eq!(deep.root_port(), 5);
        assert_eq!(deep.to_string(), "5-2-1");
        assert_eq!(deep, Path::root(5).child(2).unwrap().child(1).unwrap());
        assert_ne!(deep, path(&[5, 2]));
        assert_ne!(deep, path(&[5, 1, 2]));
        assert_eq!((Path::root(5).hubs(), deep.hubs()), (0, 2));
    }

    #[test]
    fn what_is_behind_a_hub() {
        let hub = path(&[5, 2]);
        for behind in [&[5, 2][..], &[5, 2, 1], &[5, 2, 1, 1]] {
            assert!(hub.leads_to(&path(behind)), "{behind:?}");
        }
        for elsewhere in [&[5][..], &[5, 1], &[2, 5], &[5, 20]] {
            assert!(!hub.leads_to(&path(elsewhere)), "{elsewhere:?}");
        }
    }

    #[test]
    fn no_more_hubs_than_usb_allows() {
        let last = path(&[1, 2, 3, 4, 5, 6]);
        assert_eq!(last.ports().len(), 1 + MAX_HUBS);
        assert_eq!(last.child(1), None);
    }

    #[test]
    fn the_first_hub_is_in_the_lowest_bits_of_the_route() {
        assert_eq!(path(&[5, 2]).route_string(), 0x2);
        assert_eq!(path(&[5, 2, 1]).route_string(), 0x12);
        assert_eq!(path(&[1, 2, 3, 4, 5, 6]).route_string(), 0x65432);
        // More than four bits can say.
        assert_eq!(path(&[3, 15, 16, 255]).route_string(), 0xFFF);
    }
}
