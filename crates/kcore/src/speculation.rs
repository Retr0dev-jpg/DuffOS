//! What has to be done because processors guess, and which one needs what.
//!
//! A processor does not wait where it does not know yet how to go on: it
//! guesses, goes on, and takes everything back if it was wrong. What it has
//! read on the way stays in its caches, though, and how long a later access
//! takes tells what that was. So a program that brings the processor to guess
//! wrong can find out things that it could never read:
//!
//! * **Meltdown**: some processors read for a program what its page tables
//!   forbid, and only say no afterwards. Against that the kernel must not be in
//!   the tables that a program runs with.
//! * **Bounds** ("Spectre, variant 1"): the kernel compares a number of a
//!   program with how many of something there are, and the processor goes on
//!   with the number before the answer is there. Against that the kernel waits
//!   after the comparison ([`barrier`]).
//! * **Branches** ("variant 2"): where a jump leads that the processor has to
//!   look up, it guesses by what it has seen before, and that can come from a
//!   program. It can be told not to use in the kernel what it has learned from
//!   programs (IBRS), to forget all of it (IBPB), and to keep the two threads
//!   of a core apart (STIBP). Where a function returns to it guesses from a
//!   buffer of its own, which can be filled.
//! * **Buffers** ("MDS" and its relatives): what was read last is still in
//!   buffers on the way to the caches, and some processors hand it to whoever
//!   reads next. Against that they are emptied on the way to a program (`verw`).
//!
//! Each processor needs its own part of that, and each part costs time. So
//! [`Cpu::of`] asks the processor what it is, and [`measures`] says what it
//! needs, from what its maker has published. The one that the kernel runs on
//! need not give everything: an old one learns the registers for it from new
//! microcode, and may not have got it. What is left open then is for the log
//! ([`Measures::open`]).
//!
//! Not looked at: reads that overtake a write to the same place ("variant 4"),
//! because they show a program only what is its own; what the memory of devices
//! leaves behind in the buffers ("MMIO stale data"), because no program is given
//! any; and the holes that new microcode closes by itself.

#[cfg(target_arch = "x86_64")]
use core::arch::asm;
use core::fmt;

use crate::fpu::Answer;

/// Waits until everything that comes before it in the program has happened, so
/// that nothing behind it is done on a guess.
///
/// It belongs between the look whether a number is a good one and its first use
/// as a place in memory, wherever the number comes from a program: the number of
/// a system call or of a socket, an offset in a file, an address. It costs some
/// ten nanoseconds at most, and is not needed for a number that is only counted
/// or compared.
#[inline]
pub fn barrier() {
    // SAFETY: the instruction only waits. Nothing that reads memory may be moved
    // to the other side of it, hence no `nomem`.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        asm!("lfence", options(nostack, preserves_flags));
    }
}

/// Who has made a processor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vendor {
    Intel,
    /// AMD, or Hygon, which builds what AMD has designed.
    Amd,
    Other,
}

/// What a processor says it can do, as far as it matters here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bits {
    /// It can be told not to use in the kernel what it has learned from programs.
    pub ibrs: bool,
    /// To say so once is enough. (Those of Intel say it in the capabilities.)
    pub ibrs_once: bool,
    /// It does that by itself once it is told to, whatever runs.
    pub automatic_ibrs: bool,
    /// It can be told not to guess in the kernel by the branches that a program
    /// has taken last.
    pub own_history: bool,
    /// It can be told to forget all it has learned about branches.
    pub ibpb: bool,
    /// It can be told to keep apart what the threads of a core learn.
    pub stibp: bool,
    /// Its cores run more than one thread at a time.
    pub threads: bool,
    /// `lfence` waits, and need not be told to. (Those of Intel do not say it.)
    pub lfence_waits: bool,
    /// `verw` empties the buffers.
    pub empties_buffers: bool,
    /// It has transactions in memory (TSX), with which the buffers can be seen on
    /// some processors that are safe otherwise.
    pub transactions: bool,
    /// It has none of the holes that AMD has named "TSA".
    pub no_tsa: bool,
    /// What a program does has no say in where it guesses that functions of the
    /// kernel return to (AMD's "SRSO").
    pub no_srso: bool,
}

/// A processor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cpu {
    pub vendor: Vendor,
    pub family: u32,
    pub model: u32,
    /// The register ARCH_CAPABILITIES, if there is one: there the later ones of
    /// Intel say what they do not need any more.
    pub capabilities: Option<u64>,
    pub bits: Bits,
}

/// Bits of ARCH_CAPABILITIES.
mod capability {
    /// Not open to Meltdown.
    pub const NO_MELTDOWN: u64 = 1 << 0;
    /// Setting IBRS once is enough.
    pub const IBRS_ONCE: u64 = 1 << 1;
    /// Nothing can be seen in the buffers.
    pub const NO_MDS: u64 = 1 << 5;
    /// Not with transactions either.
    pub const NO_TAA: u64 = 1 << 8;
    /// It does not guess in the kernel by the branches that a program has taken.
    pub const NO_BHI: u64 = 1 << 20;
    /// Nothing can be seen of what was in the registers of another one.
    pub const NO_RFDS: u64 = 1 << 27;
    /// It can, and `verw` empties them.
    pub const EMPTIES_REGISTERS: u64 = 1 << 28;
}

/// Models of Intel, all of family 6, that do everything in its order and guess
/// nothing far enough to matter: the Atoms up to 2012.
const IN_ORDER: [u32; 5] = [0x1C, 0x26, 0x27, 0x35, 0x36];
/// Those that keep nothing in their buffers and are too old to say so: the Atoms
/// with the core Goldmont.
const NOTHING_IN_BUFFERS: [u32; 3] = [0x5C, 0x5F, 0x7A];
/// Those in which what was in the registers can be seen ("RFDS"): the Atoms with the
/// cores Goldmont, Tremont and Gracemont, and the larger ones that have such cores
/// beside others (Alder Lake, Raptor Lake). With the microcode that lets `verw`
/// empty the registers they say so themselves.
const REGISTERS_SEEN: [u32; 12] = [0x5C, 0x5F, 0x7A, 0x86, 0x96, 0x9C, 0xBE, 0x97, 0x9A, 0xB7, 0xBA, 0xBF];

/// The first of the numbers of `cpuid` that AMD has added.
const EXTENDED: u32 = 0x8000_0000;

/// The family and the model of a processor, out of the first word it answers to
/// `cpuid` 1.
pub fn family_and_model(signature: u32) -> (u32, u32) {
    let (family, model) = (signature >> 8 & 0xF, signature >> 4 & 0xF);
    (
        if family == 0xF { family + (signature >> 20 & 0xFF) } else { family },
        if matches!(family, 0x6 | 0xF) { model | (signature >> 16 & 0xF) << 4 } else { model },
    )
}

impl Cpu {
    /// Asks a processor through `cpuid`, which is given the two numbers of a
    /// question. `capabilities` reads the register ARCH_CAPABILITIES. It is only
    /// called if the processor says that it has one.
    pub fn of(cpuid: impl Fn(u32, u32) -> Answer, capabilities: impl FnOnce() -> Option<u64>) -> Self {
        // A question beyond the last one that a processor knows is answered with
        // whatever it likes.
        let first = cpuid(0, 0);
        let known = |leaf: u32, part: u32| if leaf <= first.eax { cpuid(leaf, part) } else { Answer::default() };
        let last_extended = cpuid(EXTENDED, 0).eax;
        let extended =
            |leaf: u32| if EXTENDED + leaf <= last_extended { cpuid(EXTENDED + leaf, 0) } else { Answer::default() };

        let maker = [first.ebx, first.edx, first.ecx].map(u32::to_le_bytes);
        let vendor = if maker == [*b"Genu", *b"ineI", *b"ntel"] {
            Vendor::Intel
        } else if maker == [*b"Auth", *b"enti", *b"cAMD"] || maker == [*b"Hygo", *b"nGen", *b"uine"] {
            Vendor::Amd
        } else {
            Vendor::Other
        };
        let (family, model) = family_and_model(cpuid(1, 0).eax);
        let features = known(7, 0);
        let more = if features.eax >= 2 { known(7, 2) } else { Answer::default() };
        let (amd, amd_later) = (extended(0x8), extended(0x21));
        let topology = known(0xB, 0);
        let has = |word: u32, bit: u32| word & 1 << bit != 0;
        Self {
            vendor,
            family,
            model,
            capabilities: if has(features.edx, 29) { capabilities() } else { None },
            bits: Bits {
                ibrs: has(features.edx, 26) || has(amd.ebx, 14),
                ibrs_once: has(amd.ebx, 16),
                automatic_ibrs: has(amd_later.eax, 8),
                own_history: has(more.edx, 4),
                ibpb: has(features.edx, 26) || has(amd.ebx, 12),
                stibp: has(features.edx, 27) || has(amd.ebx, 15),
                threads: topology.ebx & 0xFFFF > 1 || extended(0x1E).ebx >> 8 & 0xFF != 0,
                lfence_waits: has(amd_later.eax, 2),
                empties_buffers: has(features.edx, 10) || has(amd_later.eax, 5),
                transactions: has(features.ebx, 11),
                no_tsa: has(amd_later.ecx, 1) && has(amd_later.ecx, 2),
                no_srso: has(amd_later.eax, 29),
            },
        }
    }
}

/// Whether `lfence` waits, which is what [`barrier`] counts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lfence {
    /// It does.
    Waits,
    /// It does once a bit has been set that says so.
    WaitsIfTold,
    /// The processor needs the bit and does not take it.
    Uncertain,
}

/// What keeps a program from teaching the processor where the jumps of the kernel
/// lead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    /// Nothing is needed.
    NotNeeded,
    /// The processor would need something and has nothing to offer.
    Missing,
    /// IBRS, which has to be set again on every way into the kernel, and is taken back
    /// on every way out: it would slow programs down.
    Ibrs,
    /// IBRS, set once.
    IbrsOnce,
    /// Automatic IBRS, switched on once.
    AutomaticIbrs,
}

/// Something that a processor may need.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remedy {
    NotNeeded,
    /// It is needed, and the processor has it.
    Offered,
    /// It is needed, and the processor does not have it.
    Missing,
}

impl Remedy {
    fn new(needed: bool, offered: bool) -> Self {
        match (needed, offered) {
            (false, _) => Remedy::NotNeeded,
            (true, true) => Remedy::Offered,
            (true, false) => Remedy::Missing,
        }
    }
}

/// What a processor needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measures {
    /// The pages of the kernel must not be in the tables that a program runs
    /// with: Meltdown.
    pub split_tables: bool,
    pub lfence: Lfence,
    pub branch: Branch,
    /// A program that cannot choose where a jump of the kernel leads can still
    /// choose which of the known places the processor guesses, by the branches it
    /// takes before ("BHI"). A bit keeps them apart.
    pub history: Remedy,
    /// Before another program runs, everything learned about branches is
    /// forgotten.
    pub ibpb: bool,
    /// Before another task runs, the buffer from which returns are guessed is filled
    /// with places where nothing is.
    pub fill_returns: bool,
    /// What a program does decides where the processor guesses that functions of the
    /// kernel return to, and the buffer above does not help: "Retbleed" on those of
    /// AMD before Zen 3, "SRSO" up to Zen 4. Against that every return of the kernel
    /// would have to be made in another way.
    pub returns: bool,
    /// The threads of a core have to be kept apart, as soon as more than one
    /// processor runs.
    pub stibp: Remedy,
    /// The buffers have to be emptied on the way to a program.
    pub buffers: Remedy,
}

/// What a processor needs. One whose maker has said nothing is taken for open.
pub fn measures(cpu: &Cpu) -> Measures {
    let Cpu { vendor, family, model, bits, .. } = *cpu;
    let says = |bit: u64| cpu.capabilities.unwrap_or(0) & bit != 0;
    let (intel, amd) = (vendor == Vendor::Intel, vendor == Vendor::Amd);
    if intel && family == 6 && IN_ORDER.contains(&model) {
        return Measures {
            split_tables: false,
            lfence: Lfence::Waits,
            branch: Branch::NotNeeded,
            history: Remedy::NotNeeded,
            ibpb: false,
            fill_returns: false,
            returns: false,
            stibp: Remedy::NotNeeded,
            buffers: Remedy::NotNeeded,
        };
    }
    let ibrs_once = says(capability::IBRS_ONCE);
    let is_one_of = |models: &[u32]| intel && family == 6 && models.contains(&model);
    let in_buffers = if amd {
        family == 0x19 && !bits.no_tsa
    } else {
        let not_by_itself = says(capability::NO_MDS) || is_one_of(&NOTHING_IN_BUFFERS);
        !not_by_itself || bits.transactions && !says(capability::NO_TAA)
    };
    let empties_registers = says(capability::EMPTIES_REGISTERS);
    let in_registers = empties_registers || is_one_of(&REGISTERS_SEEN) && !says(capability::NO_RFDS);
    Measures {
        split_tables: !amd && !says(capability::NO_MELTDOWN),
        // Those of AMD of the families 15 and 17 have no such bit and wait anyway.
        lfence: if amd && !matches!(family, 0xF | 0x11) && !bits.lfence_waits { Lfence::WaitsIfTold } else { Lfence::Waits },
        branch: match bits {
            Bits { automatic_ibrs: true, .. } => Branch::AutomaticIbrs,
            Bits { ibrs: true, .. } if ibrs_once || bits.ibrs_once => Branch::IbrsOnce,
            Bits { ibrs: true, .. } => Branch::Ibrs,
            _ => Branch::Missing,
        },
        history: Remedy::new(!amd && ibrs_once && !says(capability::NO_BHI), bits.own_history),
        ibpb: bits.ibpb,
        fill_returns: true,
        returns: amd && (matches!(family, 0x15..=0x18) || family == 0x19 && !bits.no_srso),
        // Those of Intel for which IBRS once is enough keep the threads apart
        // with it.
        stibp: Remedy::new(bits.threads && !ibrs_once, bits.stibp),
        // An older microcode may know how to empty the one and not the other.
        buffers: Remedy::new(
            in_buffers || in_registers,
            (bits.empties_buffers || !in_buffers) && (empties_registers || !in_registers),
        ),
    }
}

impl Measures {
    /// Whether some of it has to be done on every way into the kernel and on every way
    /// out: then the kernel takes its careful one. The others keep the short one, which
    /// costs nothing.
    pub fn on_every_way(&self) -> bool {
        self.split_tables || self.branch == Branch::Ibrs || self.buffers == Remedy::Offered
    }
}

/// What there is against each of the holes, for the log. Those that are left open
/// are not named here: see [`Measures::open`].
impl fmt::Display for Measures {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.branch == Branch::NotNeeded {
            return f.write_str("this processor needs nothing");
        }
        f.write_str(if self.split_tables { "Meltdown: separate page tables; " } else { "Meltdown: not affected; " })?;
        if self.lfence != Lfence::Uncertain {
            f.write_str("bounds: lfence; ")?;
        }
        f.write_str("branches: ")?;
        for (holds, name) in [
            (self.branch == Branch::Ibrs, "IBRS on every way in, "),
            (self.branch == Branch::IbrsOnce, "IBRS, "),
            (self.branch == Branch::AutomaticIbrs, "automatic IBRS, "),
            (self.history == Remedy::Offered, "BHI_DIS_S, "),
            (self.ibpb, "IBPB, "),
        ] {
            f.write_str(if holds { name } else { "" })?;
        }
        f.write_str("a filled return buffer")?;
        f.write_str(match self.buffers {
            Remedy::NotNeeded => "; buffers: not affected",
            Remedy::Offered => "; buffers: emptied on every way out",
            Remedy::Missing => "",
        })
    }
}

impl Measures {
    /// What is left open if two threads of a core run and nothing keeps them apart.
    /// It is not among [`Self::open`]: that is asked while one processor runs.
    pub const THREADS: &str =
        "branches of the other thread of a core (the processor offers no STIBP; newer firmware may bring it)";

    /// What is left open, each with the reason, for the log.
    pub fn open(&self) -> impl Iterator<Item = &'static str> {
        let guesses = self.branch != Branch::NotNeeded;
        [
            (self.lfence == Lfence::Uncertain, "bounds (the processor needs to be told that `lfence` waits, and does not take it)"),
            (
                self.branch == Branch::Missing,
                "branches in the kernel (the processor offers no IBRS; newer firmware may bring it)",
            ),
            (
                self.history == Remedy::Missing,
                "branches in the kernel, guessed by those before them (the processor offers no BHI_DIS_S)",
            ),
            (self.returns, "returns in the kernel (a program can teach this processor where they lead)"),
            (guesses && !self.ibpb, "branches of another program (the processor offers no IBPB; newer firmware may bring it)"),
            (
                self.buffers == Remedy::Missing,
                "buffers (the processor offers nothing to empty them; newer firmware may bring it)",
            ),
        ]
        .into_iter()
        .filter_map(|(holds, what)| holds.then_some(what))
    }
}

#[cfg(test)]
mod tests {
    use super::capability::*;
    use super::*;

    const NOTHING: Bits = Bits {
        ibrs: false,
        ibrs_once: false,
        automatic_ibrs: false,
        own_history: false,
        ibpb: false,
        stibp: false,
        threads: false,
        lfence_waits: false,
        empties_buffers: false,
        transactions: false,
        no_tsa: false,
        no_srso: false,
    };
    /// A processor of Intel from before 2018 whose microcode is from after.
    const INTEL_UPDATED: Bits = Bits { ibrs: true, ibpb: true, stibp: true, threads: true, empties_buffers: true, ..NOTHING };

    fn intel(model: u32, capabilities: u64, bits: Bits) -> Cpu {
        Cpu {
            vendor: Vendor::Intel,
            family: 6,
            model,
            capabilities: (capabilities != 0).then_some(capabilities),
            bits,
        }
    }

    fn amd(family: u32, model: u32, bits: Bits) -> Cpu {
        Cpu { vendor: Vendor::Amd, family, model, capabilities: None, bits }
    }

    /// An older processor of Intel that has everything there is for it.
    const OPEN_INTEL: Measures = Measures {
        split_tables: true,
        lfence: Lfence::Waits,
        branch: Branch::Ibrs,
        history: Remedy::NotNeeded,
        ibpb: true,
        fill_returns: true,
        returns: false,
        stibp: Remedy::Offered,
        buffers: Remedy::Offered,
    };
    /// One that has nothing, and one thread for each core.
    const OPEN_INTEL_OLD_MICROCODE: Measures = Measures {
        branch: Branch::Missing,
        ibpb: false,
        stibp: Remedy::NotNeeded,
        buffers: Remedy::Missing,
        ..OPEN_INTEL
    };
    /// One of AMD that has nothing.
    const OPEN_AMD: Measures = Measures {
        split_tables: false,
        lfence: Lfence::WaitsIfTold,
        buffers: Remedy::NotNeeded,
        ..OPEN_INTEL_OLD_MICROCODE
    };

    #[test]
    fn each_processor_gets_what_it_needs() {
        let ice_lake = NO_MELTDOWN | IBRS_ONCE | NO_MDS;
        let table = [
            ("Nehalem", intel(0x1A, 0, NOTHING), OPEN_INTEL_OLD_MICROCODE),
            ("Haswell", intel(0x3C, 0, NOTHING), OPEN_INTEL_OLD_MICROCODE),
            (
                "Haswell with two threads for each core",
                intel(0x3C, 0, Bits { threads: true, ..NOTHING }),
                Measures { stibp: Remedy::Missing, ..OPEN_INTEL_OLD_MICROCODE },
            ),
            ("Haswell with new microcode", intel(0x3C, 0, INTEL_UPDATED), OPEN_INTEL),
            ("Skylake with new microcode", intel(0x5E, 0, Bits { transactions: true, ..INTEL_UPDATED }), OPEN_INTEL),
            (
                "Coffee Lake without a second thread",
                intel(0x9E, 0, Bits { threads: false, ..INTEL_UPDATED }),
                Measures { stibp: Remedy::NotNeeded, ..OPEN_INTEL },
            ),
            (
                // The first for which IBRS once is enough; it still has transactions.
                "Cascade Lake",
                intel(0x55, ice_lake, Bits { transactions: true, ..INTEL_UPDATED }),
                Measures {
                    split_tables: false,
                    branch: Branch::IbrsOnce,
                    history: Remedy::Missing,
                    stibp: Remedy::NotNeeded,
                    ..OPEN_INTEL
                },
            ),
            (
                "Ice Lake",
                intel(0x7E, ice_lake, INTEL_UPDATED),
                Measures {
                    split_tables: false,
                    branch: Branch::IbrsOnce,
                    history: Remedy::Missing,
                    stibp: Remedy::NotNeeded,
                    buffers: Remedy::NotNeeded,
                    ..OPEN_INTEL
                },
            ),
            (
                "Alder Lake",
                intel(0x9A, ice_lake | NO_TAA | EMPTIES_REGISTERS, Bits { own_history: true, ..INTEL_UPDATED }),
                Measures {
                    split_tables: false,
                    branch: Branch::IbrsOnce,
                    history: Remedy::Offered,
                    stibp: Remedy::NotNeeded,
                    ..OPEN_INTEL
                },
            ),
            (
                "Atom (Bonnell)",
                intel(0x1C, 0, Bits { threads: true, ..NOTHING }),
                Measures {
                    split_tables: false,
                    lfence: Lfence::Waits,
                    branch: Branch::NotNeeded,
                    history: Remedy::NotNeeded,
                    ibpb: false,
                    fill_returns: false,
                    returns: false,
                    stibp: Remedy::NotNeeded,
                    buffers: Remedy::NotNeeded,
                },
            ),
            (
                "Alder Lake with old microcode",
                intel(0x9A, ice_lake | NO_TAA, Bits { own_history: true, ..INTEL_UPDATED }),
                Measures {
                    split_tables: false,
                    branch: Branch::IbrsOnce,
                    history: Remedy::Offered,
                    stibp: Remedy::NotNeeded,
                    buffers: Remedy::Missing,
                    ..OPEN_INTEL
                },
            ),
            (
                "Atom (Goldmont)",
                intel(0x5C, EMPTIES_REGISTERS, Bits { threads: false, empties_buffers: false, ..INTEL_UPDATED }),
                Measures { stibp: Remedy::NotNeeded, ..OPEN_INTEL },
            ),
            (
                "Atom (Goldmont) with old microcode",
                intel(0x5C, 0, Bits { threads: false, empties_buffers: false, ..INTEL_UPDATED }),
                Measures { stibp: Remedy::NotNeeded, buffers: Remedy::Missing, ..OPEN_INTEL },
            ),
            (
                "Zen 1",
                amd(0x17, 0x01, Bits { ibpb: true, threads: true, ..NOTHING }),
                Measures { ibpb: true, returns: true, stibp: Remedy::Missing, ..OPEN_AMD },
            ),
            (
                "Zen 2",
                amd(0x17, 0x31, Bits { ibpb: true, stibp: true, threads: true, ..NOTHING }),
                Measures { ibpb: true, returns: true, stibp: Remedy::Offered, ..OPEN_AMD },
            ),
            (
                "Zen 3",
                amd(0x19, 0x21, Bits { ibrs: true, ibpb: true, stibp: true, threads: true, ..NOTHING }),
                Measures {
                    branch: Branch::Ibrs,
                    ibpb: true,
                    returns: true,
                    stibp: Remedy::Offered,
                    buffers: Remedy::Missing,
                    ..OPEN_AMD
                },
            ),
            (
                "Zen 4",
                amd(
                    0x19,
                    0x61,
                    Bits {
                        ibrs: true,
                        automatic_ibrs: true,
                        ibpb: true,
                        stibp: true,
                        threads: true,
                        lfence_waits: true,
                        empties_buffers: true,
                        ..NOTHING
                    },
                ),
                Measures {
                    lfence: Lfence::Waits,
                    branch: Branch::AutomaticIbrs,
                    ibpb: true,
                    returns: true,
                    stibp: Remedy::Offered,
                    buffers: Remedy::Offered,
                    ..OPEN_AMD
                },
            ),
            (
                "Zen 5",
                amd(
                    0x1A,
                    0x44,
                    Bits {
                        ibrs: true,
                        automatic_ibrs: true,
                        ibpb: true,
                        stibp: true,
                        threads: true,
                        lfence_waits: true,
                        ..NOTHING
                    },
                ),
                Measures {
                    lfence: Lfence::Waits,
                    branch: Branch::AutomaticIbrs,
                    ibpb: true,
                    stibp: Remedy::Offered,
                    ..OPEN_AMD
                },
            ),
            ("QEMU, qemu64", amd(0xF, 0x6B, NOTHING), Measures { lfence: Lfence::Waits, ..OPEN_AMD }),
            // AMD has never made one of 64 bits with this number.
            ("QEMU, max", amd(0x6, 0x06, NOTHING), OPEN_AMD),
            ("QEMU, phenom", amd(0x10, 0x02, NOTHING), OPEN_AMD),
        ];
        for (name, cpu, needs) in table {
            assert_eq!(measures(&cpu), needs, "{name}");
        }
    }

    #[test]
    fn the_careful_way_is_for_those_that_need_something_on_it() {
        assert!(measures(&intel(0x3C, 0, NOTHING)).on_every_way());
        assert!(OPEN_INTEL.on_every_way());
        let nothing = Measures { split_tables: false, branch: Branch::IbrsOnce, buffers: Remedy::NotNeeded, ..OPEN_INTEL };
        assert!(!nothing.on_every_way());
        // Each of the three is reason enough.
        assert!(Measures { split_tables: true, ..nothing }.on_every_way());
        assert!(Measures { branch: Branch::Ibrs, ..nothing }.on_every_way());
        assert!(Measures { buffers: Remedy::Offered, ..nothing }.on_every_way());
        // What the processor does not offer cannot be done on any way.
        assert!(!Measures { branch: Branch::Missing, buffers: Remedy::Missing, ..nothing }.on_every_way());
        assert!(!measures(&intel(0x1C, 0, NOTHING)).on_every_way());
        assert!(!measures(&amd(0x17, 0x31, NOTHING)).on_every_way());
    }

    #[test]
    fn a_processor_nobody_has_said_anything_about_is_taken_for_open() {
        let unknown = Cpu { vendor: Vendor::Other, ..intel(0x3C, 0, NOTHING) };
        assert_eq!(measures(&unknown), OPEN_INTEL_OLD_MICROCODE);
        // Unless it says itself that it is not.
        let safe = Cpu { capabilities: Some(NO_MELTDOWN | NO_MDS), ..unknown };
        assert_eq!(
            measures(&safe),
            Measures { split_tables: false, buffers: Remedy::NotNeeded, ..OPEN_INTEL_OLD_MICROCODE }
        );
        // The models of one maker are not those of another.
        assert!(measures(&Cpu { model: 0x1C, ..unknown }).split_tables);
        assert!(measures(&Cpu { family: 0xF, ..intel(0x1C, 0, NOTHING) }).split_tables);
    }

    #[test]
    fn what_a_processor_says_of_itself_counts_more_than_its_model() {
        let new = NO_MELTDOWN | IBRS_ONCE | NO_MDS | NO_TAA;
        let needs = |capabilities| measures(&intel(0xB7, capabilities, INTEL_UPDATED));
        assert_eq!(needs(new).history, Remedy::Missing);
        assert_eq!(needs(new | NO_BHI).history, Remedy::NotNeeded);
        // A Raptor Lake without the small cores.
        assert_eq!(needs(new | NO_RFDS).buffers, Remedy::NotNeeded);
        // To empty the buffers is not to empty the registers, nor the other way round.
        assert_eq!(needs(new).buffers, Remedy::Missing);
        assert_eq!(needs(new | EMPTIES_REGISTERS).buffers, Remedy::Offered);
        let neither = Bits { empties_buffers: false, ..INTEL_UPDATED };
        assert_eq!(measures(&intel(0xB7, EMPTIES_REGISTERS, neither)).buffers, Remedy::Missing);

        let zen_3 = Bits { no_srso: true, no_tsa: true, ..NOTHING };
        assert_eq!(measures(&amd(0x19, 0x21, zen_3)), OPEN_AMD);
    }

    #[test]
    fn one_of_amd_that_wants_ibrs_to_stay_on_gets_it_once() {
        let cpu = amd(0x19, 0x01, Bits { ibrs: true, ibrs_once: true, ..NOTHING });
        assert_eq!(measures(&cpu).branch, Branch::IbrsOnce);
        // That is no word of Intel's about the branches before.
        assert_eq!(measures(&cpu).history, Remedy::NotNeeded);
    }

    /// The answers of a processor. Questions that are not in it have the answer to
    /// the last one, as with Intel.
    struct Processor(Vec<((u32, u32), [u32; 4])>);

    impl Processor {
        fn cpu(&self, capabilities: Option<u64>) -> Cpu {
            Cpu::of(
                |leaf, part| {
                    let found = self.0.iter().find(|(question, _)| *question == (leaf, part));
                    let [eax, ebx, ecx, edx] = found.map_or([u32::MAX; 4], |(_, answer)| *answer);
                    Answer { eax, ebx, ecx, edx }
                },
                || capabilities,
            )
        }
    }

    fn word(text: &[u8; 4]) -> u32 {
        u32::from_le_bytes(*text)
    }

    #[test]
    fn a_processor_of_intel_is_asked() {
        let (ebx, edx, ecx) = (word(b"Genu"), word(b"ineI"), word(b"ntel"));
        // Family 6, model 0x5E; IBRS and IBPB, STIBP, `verw`, and the register.
        let features = 1 << 26 | 1 << 27 | 1 << 29 | 1 << 10;
        let skylake = Processor(vec![
            ((0, 0), [0x16, ebx, ecx, edx]),
            ((1, 0), [0x0005_06E3, 0, 0, 0]),
            ((7, 0), [0, 1 << 11, 0, features]),
            ((0xB, 0), [1, 2, 0x100, 0]),
            ((0x8000_0000, 0), [0x8000_0008, 0, 0, 0]),
            ((0x8000_0008, 0), [0x3027, 0, 0, 0]),
        ]);
        assert_eq!(
            skylake.cpu(Some(1 << 3)),
            Cpu {
                vendor: Vendor::Intel,
                family: 6,
                model: 0x5E,
                capabilities: Some(1 << 3),
                bits: Bits { transactions: true, ..INTEL_UPDATED }
            }
        );
        // The register is there and cannot be read.
        assert_eq!(skylake.cpu(None).capabilities, None);
    }

    #[test]
    fn an_old_processor_is_not_asked_what_it_does_not_know() {
        let (ebx, edx, ecx) = (word(b"Genu"), word(b"ineI"), word(b"ntel"));
        // Every question behind the last one has the answer with all bits set.
        let old = Processor(vec![
            ((0, 0), [6, ebx, ecx, edx]),
            ((1, 0), [0x0001_06A5, 0, 0, 0]),
            ((0x8000_0000, 0), [0x8000_0001, 0, 0, 0]),
        ]);
        let cpu = old.cpu(Some(u64::MAX));
        assert_eq!(cpu, intel(0x1A, 0, NOTHING));
        assert_eq!(measures(&cpu), OPEN_INTEL_OLD_MICROCODE);
    }

    #[test]
    fn a_processor_of_amd_is_asked() {
        let (ebx, edx, ecx) = (word(b"Auth"), word(b"enti"), word(b"cAMD"));
        // Family 0x19, model 0x11; the bits as QEMU gives them to its EPYC-Genoa.
        let zen_4 = Processor(vec![
            ((0, 0), [0xD, ebx, ecx, edx]),
            ((1, 0), [0x00A1_0F10, 0, 0, 0]),
            ((7, 0), [0, 0, 0, 0]),
            ((0xB, 0), [0, 1, 0x100, 0]),
            ((0x8000_0000, 0), [0x8000_0021, 0, 0, 0]),
            ((0x8000_0008, 0), [0, 1 << 12 | 1 << 14 | 1 << 15 | 1 << 17, 0, 0]),
            ((0x8000_001E, 0), [0, 0x100, 0, 0]),
            ((0x8000_0021, 0), [1 << 2 | 1 << 8, 0, 0, 0]),
        ]);
        let cpu = zen_4.cpu(Some(u64::MAX));
        assert_eq!(
            cpu,
            amd(
                0x19,
                0x11,
                Bits {
                    ibrs: true,
                    automatic_ibrs: true,
                    ibpb: true,
                    stibp: true,
                    threads: true,
                    lfence_waits: true,
                    ..NOTHING
                }
            )
        );
        assert!(!measures(&cpu).open().any(|what| what.starts_with("bounds")));
        // One with a name of its own, built after the same plans.
        let mut hygon = zen_4;
        hygon.0[0].1 = [0xD, word(b"Hygo"), word(b"uine"), word(b"nGen")];
        assert_eq!(hygon.cpu(None).vendor, Vendor::Amd);
    }

    #[test]
    fn family_and_model_are_put_together_from_their_parts() {
        assert_eq!(family_and_model(0x0000_0F48), (0xF, 0x4));
        assert_eq!(family_and_model(0x0001_06A5), (0x6, 0x1A));
        assert_eq!(family_and_model(0x0080_0F11), (0x17, 0x01));
        // The upper half of the model only counts in the families 6 and 15.
        assert_eq!(family_and_model(0x000F_0513), (0x5, 0x1));
    }

    #[test]
    fn the_log_names_what_guards_and_what_is_open() {
        // Of what is open, the word in front of the reason.
        let says = |measures: Measures| {
            let open: Vec<&str> = measures.open().map(|what| what.split_once(" (").unwrap().0).collect();
            (measures.to_string(), open.join("; "))
        };
        let expect = |guards: &str, open: &str| (guards.to_string(), open.to_string());

        assert_eq!(says(measures(&intel(0x1C, 0, NOTHING))), expect("this processor needs nothing", ""));
        assert_eq!(
            says(OPEN_INTEL_OLD_MICROCODE),
            expect(
                "Meltdown: separate page tables; bounds: lfence; branches: a filled return buffer",
                "branches in the kernel; branches of another program; buffers"
            )
        );
        assert_eq!(
            says(OPEN_INTEL),
            expect(
                "Meltdown: separate page tables; bounds: lfence; branches: IBRS on every way in, IBPB, a filled return \
                 buffer; buffers: emptied on every way out",
                ""
            )
        );
        let new = Measures {
            split_tables: false,
            branch: Branch::IbrsOnce,
            history: Remedy::Offered,
            buffers: Remedy::NotNeeded,
            ..OPEN_INTEL
        };
        assert_eq!(
            says(new),
            expect(
                "Meltdown: not affected; bounds: lfence; branches: IBRS, BHI_DIS_S, IBPB, a filled return buffer; \
                 buffers: not affected",
                ""
            )
        );
        assert_eq!(
            says(Measures { branch: Branch::AutomaticIbrs, history: Remedy::Missing, lfence: Lfence::Uncertain, ..new }),
            expect(
                "Meltdown: not affected; branches: automatic IBRS, IBPB, a filled return buffer; buffers: not affected",
                "bounds; branches in the kernel, guessed by those before them"
            )
        );
        assert_eq!(
            says(Measures { ibpb: true, returns: true, ..OPEN_AMD }),
            expect(
                "Meltdown: not affected; bounds: lfence; branches: IBPB, a filled return buffer; buffers: not affected",
                "branches in the kernel; returns in the kernel"
            )
        );
    }
}
