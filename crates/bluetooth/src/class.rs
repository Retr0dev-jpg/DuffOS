//! What a device says it is.

/// The class of a device: 24 bits that it sends along when somebody looks for
/// devices. They say of what kind it is before anything else is known of it, and
/// nobody has checked whether that is true.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Class(pub u32);

/// What a class says, as far as it makes a difference here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Keyboard,
    /// A mouse, or something else that moves the pointer.
    Mouse,
    KeyboardAndMouse,
    /// Something else that belongs to a computer: a pad for games, a remote
    /// control, a tablet to draw on.
    OtherInput,
    /// A telephone, headphones, another computer.
    Other,
}

impl Class {
    /// What this system calls itself: a desktop computer.
    pub(crate) const COMPUTER: Self = Self(0x00_0104);
    /// The major class of what belongs to a computer, in bits 8 to 12.
    const PERIPHERAL: u32 = 5;

    pub(crate) fn from_bytes([low, middle, high]: [u8; 3]) -> Self {
        Self(u32::from_le_bytes([low, middle, high, 0]))
    }

    pub(crate) fn to_bytes(self) -> [u8; 3] {
        let [low, middle, high, _] = self.0.to_le_bytes();
        [low, middle, high]
    }

    pub fn kind(self) -> Kind {
        if self.0 >> 8 & 0x1F != Self::PERIPHERAL {
            return Kind::Other;
        }
        match self.0 >> 6 & 3 {
            0 => Kind::OtherInput,
            1 => Kind::Keyboard,
            2 => Kind::Mouse,
            _ => Kind::KeyboardAndMouse,
        }
    }
}

impl Class {
    /// The class that says of a device that it is of this kind.
    pub(crate) fn of(kind: Kind) -> Self {
        let which = match kind {
            Kind::Other => return Self(0),
            Kind::OtherInput => 0,
            Kind::Keyboard => 1,
            Kind::Mouse => 2,
            Kind::KeyboardAndMouse => 3,
        };
        Self(Self::PERIPHERAL << 8 | which << 6)
    }
}

impl Kind {
    /// From what a device that speaks Bluetooth Low Energy says that it looks like.
    /// `None` if it is nothing for the hands.
    pub(crate) fn from_appearance(number: u16) -> Option<Self> {
        /// The upper ten bits are the kind, the others say more exactly what it is.
        const INPUT_DEVICE: u16 = 0x03C0;
        match number.checked_sub(INPUT_DEVICE)? {
            1 => Some(Self::Keyboard),
            2 => Some(Self::Mouse),
            0..=0x3F => Some(Self::OtherInput),
            _ => None,
        }
    }

    /// Whether a number can be typed on it.
    pub fn has_keys(self) -> bool {
        matches!(self, Self::Keyboard | Self::KeyboardAndMouse)
    }

    /// Whether it moves the pointer.
    pub fn moves_the_pointer(self) -> bool {
        matches!(self, Self::Mouse | Self::KeyboardAndMouse)
    }
}
