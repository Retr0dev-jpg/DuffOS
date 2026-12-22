//! What the drivers of network adapters have in common, whoever made the
//! adapter: the table of the models a driver knows, the bits of registers it
//! changes, and the descriptors with which the two hand each other frames.
//!
//! An adapter and its driver share two rings of descriptors, one for frames
//! that come in and one for frames that go out. A descriptor names a buffer
//! in memory and says whose turn it is. How it says so is the adapter's own
//! ([`Descriptors`]); what is done with the rings is the same for all.

/// One kind of adapter a driver knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model<F: 'static> {
    pub device_id: u16,
    /// What the adapter is called.
    pub name: &'static str,
    /// Which other models are driven as this one is.
    pub family: F,
    /// Somebody has run the driver with one, be it one that a virtual
    /// machine makes up. The log says so of a model it is not true of.
    pub tried: bool,
}

impl<F: Copy> Model<F> {
    /// A model that was run.
    pub const fn tried(device_id: u16, name: &'static str, family: F) -> Self {
        Self {
            device_id,
            name,
            family,
            tried: true,
        }
    }

    /// A model that is written from documents. Whoever has run one makes it
    /// a `tried` in the table of its driver.
    pub const fn untried(device_id: u16, name: &'static str, family: F) -> Self {
        Self {
            device_id,
            name,
            family,
            tried: false,
        }
    }

    /// The model with this number, if it is one of `models`.
    pub fn find(models: &'static [Self], device_id: u16) -> Option<&'static Self> {
        models.iter().find(|model| model.device_id == device_id)
    }
}

/// Bits of a register that have to be other than the reset leaves them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub register: usize,
    clear: u32,
    set: u32,
}

impl Change {
    /// These bits are set.
    pub const fn set(register: usize, bits: u32) -> Self {
        Self::field(register, 0, bits)
    }

    /// The bits of `field` hold `value`.
    pub const fn field(register: usize, field: u32, value: u32) -> Self {
        Self {
            register,
            clear: field,
            set: value,
        }
    }

    /// What the register has to hold, by what it holds.
    pub const fn of(self, value: u32) -> u32 {
        value & !self.clear | self.set
    }
}

/// The size of a descriptor of either ring, in bytes. It is the same in
/// every adapter there is a driver for.
pub const DESCRIPTOR_BYTES: usize = 16;

/// A descriptor, as it lies in a ring.
pub type Descriptor = [u8; DESCRIPTOR_BYTES];

/// The least an Ethernet frame can be without its checksum; a shorter one
/// is filled up with zeros.
pub const MIN_FRAME: usize = 60;
/// The most an Ethernet frame can be without its checksum.
pub const MAX_FRAME: usize = 1514;

/// What the adapter wrote into a receive descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Received {
    /// How many bytes it put into the buffer.
    pub length: usize,
    /// The whole frame is in this one buffer.
    pub whole: bool,
    /// The adapter found the frame damaged.
    pub damaged: bool,
}

/// One form of descriptors.
pub trait Descriptors {
    /// Where in a receive descriptor the byte is that says whether the
    /// adapter has put a frame into its buffer.
    const MARK_OFFSET: usize;
    /// The bits of that byte which say it.
    const MARK: u8;
    /// What those bits are once it has: set, unless the form says that the
    /// descriptor is the adapter's for as long as they are.
    const DONE: u8 = Self::MARK;

    /// A receive descriptor that names its buffer and holds nothing yet.
    fn empty(buffer: u64) -> Descriptor;
    /// Reads a receive descriptor; `None` while the adapter has not filled it.
    fn received(descriptor: &Descriptor) -> Option<Received>;
    /// A transmit descriptor for one whole frame of `length` bytes in `buffer`.
    fn frame(buffer: u64, length: usize) -> Descriptor;
    /// A transmit descriptor that was never used: it counts as sent.
    fn idle() -> Descriptor;
    /// Whether the frame of a transmit descriptor is out, so that the
    /// descriptor and its buffer can be used again.
    fn is_sent(descriptor: &Descriptor) -> bool;
    /// The same descriptor as the last one of its ring. An adapter that is
    /// told how long its rings are needs no sign there.
    fn last(descriptor: Descriptor) -> Descriptor {
        descriptor
    }
}

/// A descriptor as it is written into place `index` of a ring of `count`.
pub fn placed<D: Descriptors>(descriptor: Descriptor, index: usize, count: usize) -> Descriptor {
    if index + 1 == count { D::last(descriptor) } else { descriptor }
}

/// What the adapter has put into a receive buffer; `None` while there is
/// nothing. `read` copies the descriptor of that buffer out of the ring.
///
/// The adapter may be writing the descriptor while it is being copied: the
/// copy can then say that a frame is there, and give the length from before.
/// What counts is therefore read once more, after the mark has said that the
/// frame is there.
pub fn take<D: Descriptors>(mut read: impl FnMut() -> Descriptor) -> Option<Received> {
    D::received(&read())?;
    D::received(&read())
}

/// Whether a transmit ring of `count` descriptors has room for one more frame,
/// which would go into descriptor `next`. `read` copies the descriptor with a
/// number out of the ring.
///
/// One descriptor is always left free. An adapter knows where it is in the
/// ring and up to where it may send, and takes it that nothing waits when the
/// two are the same. If every descriptor held a frame they would be the same
/// as well: the adapter would send none of them, and no descriptor would ever
/// be free again.
pub fn has_room<D: Descriptors>(count: usize, next: usize, mut read: impl FnMut(usize) -> Descriptor) -> bool {
    D::is_sent(&read(next)) && D::is_sent(&read((next + 1) % count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{e1000::Legacy, igb::Advanced, realtek::Cplus};

    /// A form of descriptors that no adapter has: the mark in byte 0, the
    /// length in byte 1.
    struct Simple;

    impl Descriptors for Simple {
        const MARK_OFFSET: usize = 0;
        const MARK: u8 = 1;

        fn empty(_buffer: u64) -> Descriptor {
            [0; DESCRIPTOR_BYTES]
        }

        fn received(descriptor: &Descriptor) -> Option<Received> {
            (descriptor[0] == Self::MARK).then_some(Received {
                length: descriptor[1] as usize,
                whole: true,
                damaged: false,
            })
        }

        fn frame(buffer: u64, _length: usize) -> Descriptor {
            Self::empty(buffer)
        }

        fn idle() -> Descriptor {
            Self::empty(0)
        }

        fn is_sent(_descriptor: &Descriptor) -> bool {
            true
        }
    }

    #[test]
    fn a_descriptor_that_is_written_while_it_is_copied_is_read_whole() {
        let empty = Simple::empty(0x1000);
        assert_eq!(take::<Simple>(|| empty), None);

        let mut written = empty;
        written[..2].copy_from_slice(&[Simple::MARK, 234]);
        // The first copy began before the adapter wrote and ended after it.
        let mut torn = empty;
        torn[0] = Simple::MARK;
        let mut copies = [torn, written].into_iter();
        let received = take::<Simple>(|| copies.next().unwrap());
        assert_eq!(received.map(|received| received.length), Some(234));
    }

    /// A driver that is faster than the cable: it hands over all the frames
    /// there is room for each time before one of them goes out.
    fn a_full_ring_goes_on<D: Descriptors>() {
        const COUNT: usize = 8;
        let mut ring = [D::idle(); COUNT];
        // Where the adapter is, and up to where it may send: what `TDH` and
        // `TDT` hold.
        let (mut head, mut tail) = (0, 0);
        let mut waiting = 0;
        for _ in 0..3 * COUNT {
            while has_room::<D>(COUNT, tail, |index| ring[index]) {
                ring[tail] = D::frame(0x1000, 60);
                tail = (tail + 1) % COUNT;
                waiting += 1;
            }
            assert_eq!(waiting, COUNT - 1);
            assert_ne!(head, tail, "the adapter takes the ring for an empty one");
            // One frame is out; the adapter says so in its descriptor.
            ring[head] = D::idle();
            head = (head + 1) % COUNT;
            waiting -= 1;
        }
    }

    #[test]
    fn a_full_ring_is_never_taken_for_an_empty_one() {
        a_full_ring_goes_on::<Legacy>();
        a_full_ring_goes_on::<Advanced>();
        a_full_ring_goes_on::<Cplus>();
    }

    #[test]
    fn a_model_is_found_by_its_number() {
        const MODELS: &[Model<u8>] = &[Model::tried(0x1234, "First", 1), Model::untried(0x5678, "Second", 2)];
        let model = Model::find(MODELS, 0x5678).unwrap();
        assert_eq!((model.name, model.family, model.tried), ("Second", 2, false));
        assert!(Model::find(MODELS, 0x1234).unwrap().tried);
        assert_eq!(Model::find(MODELS, 0x9ABC), None);
    }
}
