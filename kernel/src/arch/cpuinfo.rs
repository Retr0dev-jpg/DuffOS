//! CPU identification through CPUID.

use duffos_kcore::speculation::{Cpu, family_and_model};

use super::cpu::{CpuidResult, cpuid};
use crate::util::FixedString;

/// Feature flags the kernel cares about. What a CPU offers against programs that
/// watch it guess (from `md-clear` on) is for the log: whether it is used is decided
/// in [`super::speculation`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Features {
    pub tsc: bool,
    pub msr: bool,
    pub pae: bool,
    pub apic: bool,
    pub pge: bool,
    pub pat: bool,
    pub x2apic: bool,
    pub no_execute: bool,
    pub gigabyte_pages: bool,
    pub invariant_tsc: bool,
    pub five_level_paging: bool,
    pub hypervisor: bool,
    pub pcid: bool,
    pub invpcid: bool,
    pub rdrand: bool,
    pub rdseed: bool,
    pub umip: bool,
    pub md_clear: bool,
    pub ibrs: bool,
    pub automatic_ibrs: bool,
    pub ibpb: bool,
    pub stibp: bool,
    pub ssbd: bool,
    pub arch_capabilities: bool,
}

impl Features {
    /// Names of the features that are present, for the boot log.
    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        [
            (self.tsc, "tsc"),
            (self.msr, "msr"),
            (self.pae, "pae"),
            (self.apic, "apic"),
            (self.pge, "pge"),
            (self.pat, "pat"),
            (self.x2apic, "x2apic"),
            (self.no_execute, "nx"),
            (self.gigabyte_pages, "pdpe1gb"),
            (self.invariant_tsc, "invariant-tsc"),
            (self.five_level_paging, "la57"),
            (self.hypervisor, "hypervisor"),
            (self.pcid, "pcid"),
            (self.invpcid, "invpcid"),
            (self.rdrand, "rdrand"),
            (self.rdseed, "rdseed"),
            (self.umip, "umip"),
            (self.md_clear, "md-clear"),
            (self.ibrs, "ibrs"),
            (self.automatic_ibrs, "automatic-ibrs"),
            (self.ibpb, "ibpb"),
            (self.stibp, "stibp"),
            (self.ssbd, "ssbd"),
            (self.arch_capabilities, "arch-capabilities"),
        ]
        .into_iter()
        .filter_map(|(present, name)| present.then_some(name))
    }

    /// The first feature DuffOS cannot run without that is missing, if any.
    pub fn missing_requirement(&self) -> Option<&'static str> {
        [(self.tsc, "tsc"), (self.msr, "msr"), (self.apic, "apic")]
            .into_iter()
            .find_map(|(present, name)| (!present).then_some(name))
    }
}

/// Identification of the boot CPU.
pub struct CpuInfo {
    /// Vendor string, e.g. `GenuineIntel`.
    pub vendor: FixedString<12>,
    /// Marketing name of the processor.
    pub brand: FixedString<48>,
    pub family: u32,
    pub model: u32,
    pub stepping: u32,
    pub features: Features,
    /// Signature of the hypervisor, if the CPU reports running under one.
    pub hypervisor: Option<FixedString<12>>,
}

/// Appends the four bytes of a CPUID register as text, skipping padding.
fn push_register<const N: usize>(text: &mut FixedString<N>, value: u32) {
    for byte in value.to_le_bytes() {
        if byte.is_ascii_graphic() || byte == b' ' {
            text.push(byte as char);
        }
    }
}

/// Copies `text` without leading and trailing spaces.
fn trimmed<const N: usize>(text: &FixedString<N>) -> FixedString<N> {
    let mut out = FixedString::new();
    out.push_str(text.as_str().trim());
    out
}

/// Queries CPUID for vendor, model and features.
pub fn detect() -> CpuInfo {
    let none = CpuidResult::default();

    let leaf0 = cpuid(0, 0);
    let mut vendor = FixedString::<12>::new();
    push_register(&mut vendor, leaf0.ebx);
    push_register(&mut vendor, leaf0.edx);
    push_register(&mut vendor, leaf0.ecx);

    let leaf1 = cpuid(1, 0);
    let (family, model) = family_and_model(leaf1.eax);

    let max_extended = cpuid(0x8000_0000, 0).eax;
    let extended1 = if max_extended >= 0x8000_0001 { cpuid(0x8000_0001, 0) } else { none };
    let extended7 = if max_extended >= 0x8000_0007 { cpuid(0x8000_0007, 0) } else { none };
    let extended8 = if max_extended >= 0x8000_0008 { cpuid(0x8000_0008, 0) } else { none };
    let leaf7 = if leaf0.eax >= 7 { cpuid(7, 0) } else { none };

    let mut brand = FixedString::<48>::new();
    if max_extended >= 0x8000_0004 {
        for leaf in 0x8000_0002..=0x8000_0004u32 {
            let part = cpuid(leaf, 0);
            for register in [part.eax, part.ebx, part.ecx, part.edx] {
                push_register(&mut brand, register);
            }
        }
    }
    let mut brand = trimmed(&brand);
    if brand.is_empty() {
        brand.push_str("unknown model");
    }

    // The register that this one could name says nothing for the log.
    let guesses = Cpu::of(|leaf, part| cpuid(leaf, part).into(), || None).bits;
    let features = Features {
        tsc: leaf1.edx & (1 << 4) != 0,
        msr: leaf1.edx & (1 << 5) != 0,
        pae: leaf1.edx & (1 << 6) != 0,
        apic: leaf1.edx & (1 << 9) != 0,
        pge: leaf1.edx & (1 << 13) != 0,
        pat: leaf1.edx & (1 << 16) != 0,
        x2apic: leaf1.ecx & (1 << 21) != 0,
        hypervisor: leaf1.ecx & (1 << 31) != 0,
        no_execute: extended1.edx & (1 << 20) != 0,
        gigabyte_pages: extended1.edx & (1 << 26) != 0,
        invariant_tsc: extended7.edx & (1 << 8) != 0,
        five_level_paging: leaf7.ecx & (1 << 16) != 0,
        pcid: leaf1.ecx & (1 << 17) != 0,
        invpcid: leaf7.ebx & (1 << 10) != 0,
        rdrand: leaf1.ecx & (1 << 30) != 0,
        rdseed: leaf7.ebx & (1 << 18) != 0,
        umip: leaf7.ecx & (1 << 2) != 0,
        md_clear: guesses.empties_buffers,
        ibrs: guesses.ibrs,
        automatic_ibrs: guesses.automatic_ibrs,
        ibpb: guesses.ibpb,
        stibp: guesses.stibp,
        ssbd: leaf7.edx & (1 << 31) != 0 || extended8.ebx & (1 << 24) != 0,
        arch_capabilities: leaf7.edx & (1 << 29) != 0,
    };

    let hypervisor = features.hypervisor.then(|| {
        let leaf = cpuid(0x4000_0000, 0);
        let mut name = FixedString::<12>::new();
        push_register(&mut name, leaf.ebx);
        push_register(&mut name, leaf.ecx);
        push_register(&mut name, leaf.edx);
        trimmed(&name)
    });

    CpuInfo {
        vendor: trimmed(&vendor),
        brand,
        family,
        model,
        stepping: leaf1.eax & 0xF,
        features,
        hypervisor,
    }
}
