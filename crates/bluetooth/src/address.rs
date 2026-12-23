//! The address of a device.

use core::fmt;

use crate::bond::from_hex;

/// The address of a Bluetooth device: 48 bits, of which the upper half says who
/// made it. A device can claim to have any address, so an address says who
/// somebody wants to be; who it is only its key shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Address([u8; 6]);

impl Address {
    /// From the order in which it is sent: the last byte of the written address
    /// comes first.
    pub const fn from_bytes(bytes: [u8; 6]) -> Self {
        Self(bytes)
    }

    pub const fn to_bytes(self) -> [u8; 6] {
        self.0
    }

    /// Reads an address as it is written.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split(':').map(|part| from_hex(part)?.try_into().ok());
        let mut next = || parts.next()?.map(|[byte]: [u8; 1]| byte);
        let mut bytes = [next()?, next()?, next()?, next()?, next()?, next()?];
        bytes.reverse();
        parts.next().is_none().then_some(Self(bytes))
    }

    /// No device has this one. An adapter that says it does was never given an
    /// address.
    pub(crate) fn is_nobody(self) -> bool {
        self.0 == [0; 6]
    }
}

/// Written as `34:88:5D:00:00:01`.
impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [f0, e, d, c, b, a] = self.0;
        write!(f, "{a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f0:02X}")
    }
}
