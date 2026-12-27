//! What a script says about its machine before it starts, and the options
//! about the machine itself and its kernel:
//!
//! ```text
//! option cpu <model>            CPU model (default: max, or qemu64 with whpx)
//! option accel <name>           accelerator: tcg (default) or whpx. A scenario whose
//!                               accelerator QEMU cannot use here is skipped
//! option memory <MiB>           guest RAM (default: 512)
//! option clock <date> <time>    what the clock of the machine shows when it starts, as
//!                               2026-07-01 10:20:00 (default: the time of this
//!                               computer): for what depends on the time of day. It
//!                               goes on from there; on a busy computer it can be a
//!                               minute later before the desktop is there
//! option acpi-table <name>      gives the firmware a further ACPI table, tests/acpi/<name>.aml.
//!                               The machine then also has four bytes at the ports 0xe0
//!                               to 0xe3 that say what the devices in it do; at first
//!                               all are 0. `monitor "o /b 0xe1 55"` writes one of them.
//!                               The source of the table, tests/acpi/<name>.asl, says
//!                               what they mean
//! option features <list>        kernel cargo features
//! option no-reboot              make QEMU exit when the guest resets
//! option needs <what>           say that the scenario needs something that not every
//!                               QEMU gives: where it is missing, the scenario is
//!                               skipped, and the reason is printed. Known are the
//!                               names of `qemu::NEEDS`: x2apic, a processor whose
//!                               local APIC has the x2APIC mode
//! option qemu <arguments>       further QEMU arguments, passed on as they are.
//!                               `-smp <n>` among them gives the machine that many
//!                               processors, whatever `cargo xtask test --smp` says
//! ```

use duffos_fs::VolumeKind;

use crate::Result;
use crate::acpi;
use crate::lab;
use crate::qemu::disk::{Bus, Media};
use crate::qemu::firmware::{self, SecureBoot};
use crate::secure_boot::Signature;
use crate::qemu::{self, Need, QemuConfig};
use crate::scenarios::{self, Asked};
use crate::usblab::Wanted;

use super::disk::DiskOptions;
use super::network::NetworkOptions;
use super::packages::PackageToMake;
use super::{Area, Words};

pub(super) const AREA: Area = Area {
    options: &[
        ("cpu", cpu),
        ("accel", accel),
        ("memory", memory),
        ("clock", clock),
        ("acpi-table", acpi_table),
        ("features", features),
        ("no-reboot", no_reboot),
        ("needs", needs),
        ("qemu", qemu_arguments),
    ],
    steps: &[],
    check_options: |_| Ok(()),
    check_step: |_, _| Ok(()),
};

/// Options a script can set before the virtual machine starts.
pub struct ScriptOptions {
    /// The machine, as QEMU is told.
    pub config: QemuConfig,
    /// The features of its kernel.
    pub features: Option<String>,
    /// Who has signed what it starts, if the script says it.
    pub(super) signature: Option<Signature>,
    /// What the scenario needs of QEMU.
    needs: Vec<&'static Need>,
    /// What is done to its disks before it starts.
    pub disk: DiskOptions,
    /// The packages that are signed for its volume.
    pub packages: Vec<PackageToMake>,
    /// What the other end of its network cable is.
    pub network: NetworkOptions,
    /// The USB device that the runner plays, if the machine has one.
    pub usb_lab: Option<Wanted>,
}

impl Default for ScriptOptions {
    fn default() -> Self {
        let mut config = QemuConfig::default();
        config.console.headless = true;
        Self {
            config,
            features: None,
            signature: None,
            needs: Vec::new(),
            disk: DiskOptions::default(),
            packages: Vec::new(),
            network: NetworkOptions::default(),
            usb_lab: None,
        }
    }
}

impl ScriptOptions {
    /// The file system of the volume that the machine has as `/`: a live medium brings
    /// its own along, which is always FAT32.
    pub fn root_is_on(&self) -> VolumeKind {
        if self.config.disks.media.has_iso() { VolumeKind::Fat32 } else { self.disk.system_is_on() }
    }

    /// Who has signed the system: on a computer that asks for a signature somebody it
    /// knows, unless the script says otherwise.
    pub fn signature(&self) -> Signature {
        let is_asked_for = self.config.firmware.secure_boot == Some(SecureBoot::TestKeys);
        self.signature.unwrap_or(if is_asked_for { Signature::Test } else { Signature::Nobody })
    }

    /// The system the machine starts with.
    pub fn wanted(&self) -> scenarios::Wanted<'_> {
        scenarios::Wanted { features: self.features.as_deref(), signature: self.signature() }
    }

    /// All that the scenario needs and this computer may not have.
    pub fn asked(&self) -> impl Iterator<Item = Asked> {
        let of_qemu = self.asked_of_qemu().map(|(accel, need)| Asked::Qemu(accel.into(), need));
        of_qemu.chain(self.disk.ports.iter().map(|port| Asked::Port(port.folder.clone(), port.part)))
    }

    /// What [`qemu::obstacle`] has to be asked before the scenario can run:
    /// the accelerator alone, and with each thing the scenario needs.
    pub fn asked_of_qemu(&self) -> impl Iterator<Item = (&str, Option<&'static Need>)> {
        let accel = self.config.machine.accel.as_str();
        let needs = self.needs.iter().copied().chain(self.config.firmware.secure_boot.map(|_| &firmware::SECURE_BOOT));
        let needs = needs.chain(self.usb_lab.as_ref().map(|_| &qemu::usb::LAB));
        std::iter::once((accel, None)).chain(needs.map(move |need| (accel, Some(need))))
    }

    /// What of the scenario before this one it goes on with, in words, if it
    /// does: the two run one after the other on one machine.
    pub fn goes_on_with(&self) -> Option<&'static str> {
        match (self.disk.keep_image, self.config.firmware.keep_variables) {
            (true, _) => Some("the disks"),
            (false, true) => Some("the firmware"),
            (false, false) => None,
        }
    }
}

/// What the command line says about the machines of all scripts, whatever
/// is in them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ForAll {
    /// How many processors a machine has whose script does not say it.
    pub processors: Option<u32>,
    /// The model of the processors of a machine whose script does not name one.
    pub cpu: Option<String>,
    /// How the disk is attached that a machine starts from, if its script does
    /// not say it.
    pub disk_bus: Option<Bus>,
    /// How many times as long as a script says its steps wait.
    pub patience: Option<u32>,
    /// How long the sectors of that disk are, unless its script says how it is
    /// attached or it does not hold the disk image.
    pub sector_bytes: Option<u32>,
    /// The file system of the system's volumes, unless its script names one.
    pub file_system: Option<VolumeKind>,
}

impl ForAll {
    pub(super) fn apply_to(&self, options: &mut ScriptOptions) {
        if !options.config.names_its_processors() {
            options.config.machine.processors = self.processors;
        }
        if options.config.machine.cpu.is_none() {
            options.config.machine.cpu.clone_from(&self.cpu);
        }
        if let Some(bus) = self.disk_bus
            && !options.disk.names_its_bus
        {
            options.config.disks.bus = bus;
        }
        if let Some(bytes) = self.sector_bytes
            && !options.disk.names_its_bus
            && options.config.disks.media.has_disk_image()
        {
            options.config.disks.sector_bytes = bytes;
        }
        // What the program of the system has installed is what was chosen there.
        if options.config.disks.media != Media::Target || options.disk.is_first_one_made_with_it() {
            options.disk.file_system = options.disk.file_system.or(self.file_system);
        }
    }
}

fn cpu(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.config.machine.cpu = Some(words.text(0)?.into());
    Ok(())
}

fn accel(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.config.machine.accel = words.text(0)?.into();
    Ok(())
}

fn memory(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.config.machine.memory_mib = words.number(0)?;
    Ok(())
}

fn clock(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.config.machine.clock = Some(lab::date_of(words.text(0)?, words.text(1)?)?);
    Ok(())
}

fn acpi_table(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.config.machine.acpi_tables.push(acpi::table(words.text(0)?)?);
    Ok(())
}

fn features(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.features = Some(words.text(0)?.into());
    Ok(())
}

fn no_reboot(options: &mut ScriptOptions, _: &Words) -> Result<()> {
    options.config.console.no_reboot = true;
    Ok(())
}

fn needs(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let name = words.text(0)?;
    let need = qemu::NEEDS.iter().find(|need| need.name == name);
    options.needs.push(need.ok_or_else(|| format!("nothing a scenario can need is called {name:?}"))?);
    Ok(())
}

fn qemu_arguments(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.config.extra_args.extend(words.words.iter().cloned());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;

    #[test]
    fn a_scenario_says_what_it_needs_of_qemu() {
        let (options, _) = parse("option accel whpx\noption needs x2apic\n").unwrap();
        let asked: Vec<(&str, Option<&str>)> =
            options.asked_of_qemu().map(|(accel, need)| (accel, need.map(|need| need.name))).collect();
        assert_eq!(asked, [("whpx", None), ("whpx", Some("x2apic"))]);
        let (options, _) = parse("sleep 5\n").unwrap();
        assert_eq!(options.asked_of_qemu().collect::<Vec<_>>(), [("tcg", None)]);
        assert!(parse("option needs luck\n").is_err());
        assert!(parse("option needs\n").is_err());
    }

    #[test]
    fn the_clock_is_set_to_a_moment_there_is() {
        let clock = |script: &str| parse(script).map(|(options, _)| options.config.machine.clock.map(|date| date.to_string()));
        assert_eq!(clock("sleep 5\n").unwrap(), None);
        assert_eq!(clock("option clock 2026-07-01 10:20:00\n").unwrap().as_deref(), Some("2026-07-01 10:20:00"));
        for wrong in ["", " 2026-07-01", " 2026-02-29 10:20:00", " 2026-07-01 24:00:00", " 2026-07-01 10:20", " now now"] {
            assert!(clock(&format!("option clock{wrong}\n")).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn the_acpi_tables_of_a_scenario_are_there() {
        let (options, _) = parse("option acpi-table laptop\noption acpi-table i2c\n").unwrap();
        let tables = &options.config.machine.acpi_tables;
        assert!(tables[0].ends_with("tests/acpi/laptop.aml") && tables[1].ends_with("tests/acpi/i2c.aml"));
        assert!(parse("option acpi-table\n").is_err());
        let error = parse("sleep 1\noption acpi-table fridge\n").map(drop).unwrap_err().to_string();
        assert!(error.starts_with("line 2: there is no table \"fridge\""), "{error}");
    }

    #[test]
    fn the_processors_of_all_are_not_for_a_machine_that_names_its_own() {
        let processors = |script: &str, for_all: Option<u32>| {
            let (mut options, _) = parse(script).unwrap();
            ForAll { processors: for_all, ..ForAll::default() }.apply_to(&mut options);
            options.config.machine.processors
        };
        assert_eq!(processors("sleep 5\n", None), None);
        assert_eq!(processors("sleep 5\n", Some(4)), Some(4));
        assert_eq!(processors("option cpu qemu64\noption qemu -vga std\n", Some(4)), Some(4));
        assert_eq!(processors("option qemu -smp 2,sockets=2\n", Some(4)), None);
    }

    #[test]
    fn the_model_of_all_is_not_for_a_machine_that_names_its_own() {
        let cpu = |script: &str, for_all: Option<&str>| {
            let (mut options, _) = parse(script).unwrap();
            ForAll { cpu: for_all.map(String::from), ..ForAll::default() }.apply_to(&mut options);
            options.config.machine.cpu
        };
        assert_eq!(cpu("sleep 5\n", None), None);
        assert_eq!(cpu("sleep 5\n", Some("Haswell")).as_deref(), Some("Haswell"));
        assert_eq!(cpu("option cpu EPYC\n", Some("Haswell")).as_deref(), Some("EPYC"));
        assert_eq!(cpu("option cpu EPYC\n", None).as_deref(), Some("EPYC"));
    }

    #[test]
    fn the_sectors_of_all_are_not_for_a_disk_whose_script_names_a_bus() {
        let size = |script: &str| {
            let (mut options, _) = parse(script).unwrap();
            ForAll { sector_bytes: Some(4096), ..ForAll::default() }.apply_to(&mut options);
            options.config.disks.sector_bytes
        };
        assert_eq!(size("sleep 5\n"), 4096);
        assert_eq!(size("option disk-bus sata\n"), 512);
        assert_eq!(size("option media iso\n"), 512);
    }

    #[test]
    fn the_file_system_of_all_is_not_for_a_script_that_names_one() {
        let kind = |script: &str| {
            let (mut options, _) = parse(script).unwrap();
            ForAll { file_system: Some(VolumeKind::Duff), ..ForAll::default() }.apply_to(&mut options);
            options.disk.file_system
        };
        assert_eq!(kind("sleep 5\n"), Some(VolumeKind::Duff));
        assert_eq!(kind("option file-system fat32\n"), Some(VolumeKind::Fat32));
    }

    #[test]
    fn a_live_medium_has_its_own_file_system() {
        let root = |script: &str, file_system: Option<VolumeKind>| {
            let (mut options, _) = parse(script).unwrap();
            ForAll { file_system, ..ForAll::default() }.apply_to(&mut options);
            options.root_is_on()
        };
        let (duff, fat32) = (Some(VolumeKind::Duff), Some(VolumeKind::Fat32));
        for (asked_for, there) in [(None, VolumeKind::Duff), (duff, VolumeKind::Duff), (fat32, VolumeKind::Fat32)] {
            assert_eq!(root("sleep 5\n", asked_for), there);
            for contents in ["160 installed", "520 setup"] {
                assert_eq!(root(&format!("option media target\noption target-disk {contents}\n"), asked_for), there);
            }
            // The program of the system has installed it there, and somebody chose FAT32.
            let installed = "option media target\noption target-disk 600\n";
            assert_eq!(root(installed, asked_for), VolumeKind::Duff);
            assert_eq!(root(&format!("{installed}option file-system fat32\n"), asked_for), VolumeKind::Fat32);
            for media in ["iso", "iso+disk", "iso-as-disk"] {
                assert_eq!(root(&format!("option media {media}\n"), asked_for), VolumeKind::Fat32, "{media}");
            }
        }
        assert_eq!(root("option file-system fat32\n", duff), VolumeKind::Fat32);
    }

    #[test]
    fn the_bus_of_all_is_not_for_a_disk_whose_script_names_one() {
        let bus = |script: &str, disk_bus: Option<Bus>| {
            let (mut options, _) = parse(script).unwrap();
            ForAll { disk_bus, ..ForAll::default() }.apply_to(&mut options);
            options.config.disks.bus
        };
        assert_eq!(bus("sleep 5\n", None), Bus::Sata);
        assert_eq!(bus("sleep 5\n", Some(Bus::Nvme)), Bus::Nvme);
        assert_eq!(bus("option disk-bus usb\n", Some(Bus::Nvme)), Bus::Usb);
        assert_eq!(bus("option disk-bus sata\n", Some(Bus::Nvme)), Bus::Sata);
    }
}
