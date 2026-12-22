//! Which registers for floating-point numbers and vectors a processor has, how
//! they are put away in memory, and how much room that takes.
//!
//! There are three ways to do it. `fxsave` is on every 64-bit processor and
//! knows the x87 unit and SSE, 512 bytes together. `xsave` knows every part the
//! processor has, each at the place in memory that the processor says, and the
//! register XCR0 says which of them are in use at all. `xsaveopt` is the same,
//! and leaves out what has not changed since it was loaded.

use core::fmt;

/// The parts by their bits in XCR0.
pub mod part {
    /// The x87 unit: eight registers of 80 bits, which MMX uses as well.
    pub const X87: u64 = 1 << 0;
    /// SSE: sixteen registers of 128 bits.
    pub const SSE: u64 = 1 << 1;
    /// AVX: the upper halves that make those 256 bits long.
    pub const AVX: u64 = 1 << 2;
    /// AVX-512: masks, upper halves again, and sixteen registers more. The
    /// three belong together; the processor refuses one without the others.
    pub const AVX_512: u64 = 0b111 << 5;
}

/// The room there is for the registers of one thread: a page of memory. The
/// largest set that is used here, the one with AVX-512, needs 2688 bytes.
pub const ROOM: usize = 4096;
/// What `fxsave` writes, and what `xsave` puts at the same place.
const LEGACY_BYTES: usize = 512;
/// The same with the header of `xsave` behind it, which says which parts there
/// are.
const WITH_HEADER_BYTES: usize = LEGACY_BYTES + 64;

/// The registers for x87 calculations have their usual state: every exception
/// is masked, and results are as exact as they can be.
const USUAL_CONTROL: u16 = 0x037F;
/// The same for SSE.
const USUAL_MXCSR: u32 = 0x1F80;

/// What the processor answers to `cpuid`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub eax: u32,
    pub ebx: u32,
    pub ecx: u32,
    pub edx: u32,
}

/// What a processor has, and how its registers are put away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Support {
    /// The parts that are in use, for XCR0; zero if the processor does not have
    /// `xsave`. Then there are x87 and SSE.
    pub parts: u64,
    /// It has `xsaveopt`.
    pub xsaveopt: bool,
    /// Bytes the registers of one thread take in memory, [`ROOM`] at most.
    pub bytes: usize,
    /// Loading the registers leaves the address of the last x87 instruction as
    /// it was, unless an x87 exception is pending. So a program would see where
    /// another one has calculated. Processors of AMD did this for long.
    pub leaves_x87_address: bool,
}

impl Support {
    /// Asks a processor through `cpuid`, which is given the two numbers of a
    /// question.
    pub fn of(cpuid: impl Fn(u32, u32) -> Answer) -> Self {
        let highest = cpuid(0, 0);
        let legacy = Self {
            parts: 0,
            xsaveopt: false,
            bytes: LEGACY_BYTES,
            leaves_x87_address: leaves_x87_address(&cpuid),
        };
        let features = cpuid(1, 0).ecx;
        if features & 1 << 26 == 0 || highest.eax < 0xD || refuses_xsave(&cpuid) {
            return legacy;
        }
        let answer = cpuid(0xD, 0);
        let known = u64::from(answer.edx) << 32 | u64::from(answer.eax);
        let mut parts = part::X87 | part::SSE;
        if known & parts != parts {
            return legacy;
        }
        let mut bytes = WITH_HEADER_BYTES;
        // Each needs the one before it. The features are looked at as well as
        // the parts: a virtual machine may leave out one and not the other.
        for (wanted, has_instructions) in [
            (part::AVX, features & 1 << 28 != 0),
            (part::AVX_512, cpuid(7, 0).ebx & 1 << 16 != 0),
        ] {
            let end = (0..64)
                .filter(|number| wanted & 1 << number != 0)
                .map(|number| cpuid(0xD, number))
                .map(|place| place.ebx as usize + place.eax as usize)
                .fold(bytes, usize::max);
            if !has_instructions || known & wanted != wanted || end > ROOM {
                break;
            }
            parts |= wanted;
            bytes = end;
        }
        Self {
            parts,
            xsaveopt: cpuid(0xD, 1).eax & 1 != 0,
            bytes,
            ..legacy
        }
    }

    /// Whether the processor has `xsave`.
    pub fn has_xsave(self) -> bool {
        self.parts != 0
    }

    /// The name of the instruction that puts the registers away.
    pub fn instruction(self) -> &'static str {
        match (self.has_xsave(), self.xsaveopt) {
            (false, _) => "fxsave",
            (true, false) => "xsave",
            (true, true) => "xsaveopt",
        }
    }
}

/// The names of the parts, for the log.
impl fmt::Display for Support {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("x87, SSE")?;
        for (part, name) in [(part::AVX, "AVX"), (part::AVX_512, "AVX-512")] {
            if self.parts & part != 0 {
                write!(f, ", {name}")?;
            }
        }
        Ok(())
    }
}

/// Whether this is a processor that says it has `xsave` and never comes to the
/// end of the instruction that switches it on. QEMU makes one, when it does all
/// the work itself, out of every model that has none of the later instructions
/// of the kind, like `xsaveopt`. Real processors without them are all right.
fn refuses_xsave(cpuid: &impl Fn(u32, u32) -> Answer) -> bool {
    const MACHINE: u32 = 0x4000_0000;
    let maker = cpuid(MACHINE, 0);
    let name = [maker.ebx, maker.ecx, maker.edx].map(u32::to_le_bytes);
    name == [*b"TCGT", *b"CGTC", *b"GTCG"] && cpuid(0xD, 1).eax == 0
}

/// Whether the processor is one of those of [`Support::leaves_x87_address`].
/// Later ones say that they are not.
fn leaves_x87_address(cpuid: &impl Fn(u32, u32) -> Answer) -> bool {
    const EXTENDED: u32 = 0x8000_0000;
    let maker = cpuid(0, 0);
    let name = [maker.ebx, maker.edx, maker.ecx].map(u32::to_le_bytes);
    if name != [*b"Auth", *b"enti", *b"cAMD"] && name != [*b"Hygo", *b"nGen", *b"uine"] {
        return false;
    }
    cpuid(EXTENDED, 0).eax < EXTENDED + 8 || cpuid(EXTENDED + 8, 0).ebx & 1 << 2 == 0
}

/// The registers of a thread that has not calculated anything yet, as they are
/// in memory: every number is zero. Good for all three ways; `xsave` takes the
/// parts that the header does not name for unused ones.
#[repr(C, align(64))]
pub struct Clean([u8; WITH_HEADER_BYTES]);

impl Clean {
    pub const fn new() -> Self {
        let mut bytes = [0; WITH_HEADER_BYTES];
        let (control, mxcsr) = (USUAL_CONTROL.to_le_bytes(), USUAL_MXCSR.to_le_bytes());
        bytes[0] = control[0];
        bytes[1] = control[1];
        let mut index = 0;
        while index < mxcsr.len() {
            bytes[24 + index] = mxcsr[index];
            index += 1;
        }
        Self(bytes)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl Default for Clean {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A processor as a table of its answers. Questions that are not in it are
    /// answered with zeros.
    #[derive(Clone)]
    struct Processor(Vec<((u32, u32), Answer)>);

    impl Processor {
        fn new(maker: &[u8; 12], highest: u32) -> Self {
            let word = |at: usize| u32::from_le_bytes(maker[at..at + 4].try_into().unwrap());
            Self(vec![(
                (0, 0),
                Answer {
                    eax: highest,
                    ebx: word(0),
                    edx: word(4),
                    ecx: word(8),
                },
            )])
        }

        fn with(mut self, question: (u32, u32), eax: u32, ebx: u32, ecx: u32) -> Self {
            self.0.retain(|(known, _)| *known != question);
            self.0.push((question, Answer { eax, ebx, ecx, edx: 0 }));
            self
        }

        fn support(&self) -> Support {
            Support::of(|leaf, part| {
                let found = self.0.iter().find(|(question, _)| *question == (leaf, part));
                found.map_or(Answer::default(), |(_, answer)| *answer)
            })
        }
    }

    const XSAVE: u32 = 1 << 26;
    const AVX: u32 = 1 << 28;

    /// A processor of Intel with AVX-512, and with protection keys and AMX,
    /// which are not used here. The places are the ones they really have.
    fn large() -> Processor {
        Processor::new(b"GenuineIntel", 0x1F)
            .with((1, 0), 0, 0, XSAVE | AVX)
            .with((7, 0), 0, 1 << 16, 0)
            .with((0xD, 0), 0x602E7, 11008, 11008)
            .with((0xD, 1), 0b1111, 0, 0)
            .with((0xD, 2), 256, 576, 0)
            .with((0xD, 5), 64, 1088, 0)
            .with((0xD, 6), 512, 1152, 0)
            .with((0xD, 7), 1024, 1664, 0)
            .with((0xD, 9), 8, 2688, 0)
            .with((0xD, 17), 64, 2752, 0)
            .with((0xD, 18), 8192, 2816, 0)
    }

    #[test]
    fn everything_there_is_up_to_avx_512() {
        let support = large().support();
        assert_eq!(support.parts, 0xE7);
        assert_eq!(support.bytes, 2688);
        assert!(support.has_xsave() && support.xsaveopt && !support.leaves_x87_address);
        assert_eq!(support.to_string(), "x87, SSE, AVX, AVX-512");
        assert_eq!(support.instruction(), "xsaveopt");
    }

    #[test]
    fn avx_512_is_used_as_a_whole_or_not_at_all() {
        let with_avx = |support: Support| {
            assert_eq!((support.parts, support.bytes), (7, 832));
            assert_eq!(support.to_string(), "x87, SSE, AVX");
        };
        // One of the three parts is missing.
        with_avx(large().with((0xD, 0), 0x67, 0, 0).support());
        // The parts are there, the instructions are not.
        with_avx(large().with((7, 0), 0, 0, 0).support());
        // It would not fit into a page.
        with_avx(large().with((0xD, 7), 1024, 3073, 0).support());
        // It fits to the last byte.
        assert_eq!(large().with((0xD, 7), 1024, 3072, 0).support().bytes, 4096);
    }

    #[test]
    fn nothing_is_used_without_what_it_builds_on() {
        // AVX-512 without AVX: the processor would refuse the pair.
        let support = large().with((1, 0), 0, 0, XSAVE).support();
        assert_eq!((support.parts, support.bytes), (3, 576));
        assert_eq!(support.to_string(), "x87, SSE");
        assert_eq!(support.instruction(), "xsaveopt");
        let support = large().with((0xD, 0), 0xE3, 0, 0).support();
        assert_eq!((support.parts, support.bytes), (3, 576));
    }

    #[test]
    fn without_xsave_there_is_fxsave() {
        let old = |support: Support| {
            assert_eq!((support.parts, support.bytes), (0, 512));
            assert!(!support.has_xsave());
            assert_eq!(support.to_string(), "x87, SSE");
            assert_eq!(support.instruction(), "fxsave");
        };
        old(Processor::new(b"GenuineIntel", 0xB).support());
        // It says that it has `xsave`, and nothing about it.
        old(Processor::new(b"GenuineIntel", 0xB).with((1, 0), 0, 0, XSAVE | AVX).support());
        old(large().with((0xD, 0), 0x1, 0, 0).support());
        // The instructions of `xsaveopt` do not matter then.
        old(large().with((1, 0), 0, 0, AVX).support());
    }

    #[test]
    fn xsave_without_the_faster_one() {
        let support = large().with((0xD, 1), 0b1110, 0, 0).support();
        assert!(support.has_xsave() && !support.xsaveopt);
        assert_eq!(support.instruction(), "xsave");
    }

    #[test]
    fn an_emulator_that_does_not_let_xsave_be_switched_on() {
        let machine = |processor: Processor, name: &[u8; 12]| {
            let word = |at: usize| u32::from_le_bytes(name[at..at + 4].try_into().unwrap());
            let mut processor = processor.with((0x4000_0000, 0), 0x4000_0001, word(0), word(4));
            processor.0.last_mut().unwrap().1.edx = word(8);
            processor.support()
        };
        let without = || large().with((0xD, 1), 0, 0, 0);
        let support = machine(without(), b"TCGTCGTCGTCG");
        assert_eq!((support.bytes, support.instruction()), (512, "fxsave"));
        // One of the later instructions is enough for it.
        assert_eq!(machine(large(), b"TCGTCGTCGTCG").instruction(), "xsaveopt");
        let support = machine(large().with((0xD, 1), 0b100, 0, 0), b"TCGTCGTCGTCG");
        assert_eq!(support.instruction(), "xsave");
        // Nobody else is like that.
        assert_eq!(machine(without(), b"KVMKVMKVM\0\0\0").instruction(), "xsave");
        assert_eq!(without().support().instruction(), "xsave");
    }

    #[test]
    fn processors_that_leave_the_address_of_an_x87_instruction() {
        let amd = |maker| Processor::new(maker, 0x10).with((1, 0), 0, 0, XSAVE);
        assert!(amd(b"AuthenticAMD").support().leaves_x87_address);
        assert!(amd(b"HygonGenuine").support().leaves_x87_address);
        assert!(!amd(b"GenuineIntel").support().leaves_x87_address);
        // Later ones say that they load it.
        let extended = amd(b"AuthenticAMD").with((0x8000_0000, 0), 0x8000_0008, 0, 0);
        assert!(extended.support().leaves_x87_address);
        assert!(!extended.with((0x8000_0008, 0), 0, 1 << 2, 0).support().leaves_x87_address);
    }

    #[test]
    fn a_clean_set_of_registers() {
        let clean = Clean::new();
        assert_eq!(&raw const clean as usize % 64, 0);
        let bytes = clean.bytes();
        assert_eq!(bytes.len(), 576);
        assert_eq!(bytes[..2], [0x7F, 0x03]);
        assert_eq!(bytes[24..28], [0x80, 0x1F, 0, 0]);
        assert_eq!(bytes.iter().filter(|&&byte| byte != 0).count(), 4);
    }
}
