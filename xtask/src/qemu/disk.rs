//! The disks of a virtual machine: what it starts from, how the disk is
//! attached, a sector that fails, and the further disks beside it.

use std::fs;
use std::path::Path;

use crate::disks::{self, SYSTEM_PARTITION, recording};
use crate::image::USUAL_SECTOR_BYTES;
use crate::Result;

use super::usb;

/// The disks of a machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disks {
    /// What the machine starts from.
    pub media: Media,
    /// How the disk it starts from is attached.
    pub bus: Bus,
    /// Bytes in the sectors of that disk.
    pub sector_bytes: u32,
    /// A sector of a disk that fails, to test how DuffOS copes with it.
    pub fault: Option<DiskFault>,
    /// Whether QEMU writes down what a disk is told to write.
    pub is_recorded: bool,
    /// The switch against writing of the disk it starts from, as a stick can have one.
    pub lock: Lock,
    /// The further disk that this is about; without one it is the medium the system has its
    /// files on.
    pub special: Option<Special>,
    /// The disks beside it, in the order of their numbers.
    pub targets: Vec<Target>,
}

impl Default for Disks {
    fn default() -> Self {
        Self {
            media: Media::Disk,
            bus: Bus::Sata,
            sector_bytes: USUAL_SECTOR_BYTES,
            fault: None,
            is_recorded: false,
            lock: Lock::Off,
            special: None,
            targets: Vec::new(),
        }
    }
}

/// The switch of a stick or a card against writing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lock {
    Off,
    On,
    /// It is on, and nobody hears of it before writing.
    Silent,
}

/// What a virtual machine starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Media {
    /// The disk image.
    Disk,
    /// The ISO image in a CD drive; there is no disk.
    Iso,
    /// The ISO image in a CD drive, which the firmware starts from, and the
    /// disk image as well.
    IsoAndDisk,
    /// The ISO image as the contents of a disk, the way it is on a USB
    /// stick it was written to. The file itself is not written to.
    IsoAsDisk,
    /// The first of the further disks ([`Disks::targets`]), without the
    /// disk image: a computer DuffOS was installed on.
    Target,
}

impl Media {
    /// The name a script uses for it.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "disk" => Some(Media::Disk),
            "iso" => Some(Media::Iso),
            "iso+disk" => Some(Media::IsoAndDisk),
            "iso-as-disk" => Some(Media::IsoAsDisk),
            "target" => Some(Media::Target),
            _ => None,
        }
    }

    /// Whether the machine has the disk image.
    pub fn has_disk_image(self) -> bool {
        matches!(self, Media::Disk | Media::IsoAndDisk)
    }

    /// Whether the machine has the ISO image, in whichever form.
    pub fn has_iso(self) -> bool {
        matches!(self, Media::Iso | Media::IsoAndDisk | Media::IsoAsDisk)
    }
}

/// How a disk is attached to the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    /// To the AHCI controller of the chipset.
    Sata,
    /// To the USB controller, which talks to it at the speed of USB 3.
    Usb,
    /// The same on a USB controller that has no USB 3 ports.
    Usb2,
    /// To a certain port of the USB controller, or to one of a hub.
    UsbPort(usb::Port),
    /// To an NVMe controller of its own.
    Nvme,
    /// To a virtio controller of its own, which DuffOS has no driver for:
    /// to test how it copes with a disk like that.
    Virtio,
    /// To nothing in QEMU: it is a card for the reader of the USB lab.
    Card,
}

impl Bus {
    /// The name a script uses for it.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "sata" => Some(Bus::Sata),
            "usb" => Some(Bus::Usb),
            "usb2" => Some(Bus::Usb2),
            "nvme" => Some(Bus::Nvme),
            "virtio" => Some(Bus::Virtio),
            _ => match usb::name_and_port(name)? {
                ("usb", Some(port)) => Some(Bus::UsbPort(port)),
                _ => None,
            },
        }
    }

    pub fn is_usb(self) -> bool {
        matches!(self, Bus::Usb | Bus::Usb2 | Bus::UsbPort(_))
    }

    /// The USB port it is on, if it is on a certain one.
    fn usb_port(self) -> Option<usb::Port> {
        match self {
            Bus::UsbPort(port) => Some(port),
            _ => None,
        }
    }
}

/// A further disk that something is done to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Special {
    /// Its index in [`Disks::targets`].
    pub index: usize,
    /// The partition that is meant on it.
    pub partition: String,
}

/// One sector of a disk that it reports an error for whenever a request touches it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskFault {
    /// Whether writing fails; otherwise reading does.
    pub write: bool,
    /// How many requests fail before the disk is all right again. `None` if it never is.
    pub times: Option<usize>,
    pub place: FaultPlace,
}

impl DiskFault {
    /// The rules that make this sector fail. One that is for once is gone after it was
    /// used, and the next one counts.
    fn rules(self, sector: u64) -> String {
        let kind = if self.write { "write" } else { "read" };
        let once = if self.times.is_some() { "once = \"on\"\n" } else { "" };
        let rule = format!(
            "[inject-error]\nevent = \"{kind}_aio\"\niotype = \"{kind}\"\nerrno = \"5\"\nsector = \"{sector}\"\n{once}"
        );
        rule.repeat(self.times.unwrap_or(1))
    }
}

/// The rule that has every write fail for want of room (ENOSPC). A stick of QEMU says "write
/// protected" to that, and not before.
const NOTHING_IS_WRITTEN: &str = "[inject-error]\nevent = \"write_aio\"\niotype = \"write\"\nerrno = \"28\"\n";

/// Which sector it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultPlace {
    /// Counted from the start of the disk.
    Sector(u64),
    /// Counted from where the free room of the system's volume begins, or of the first
    /// volume on a disk with files, as it is before the machine starts. What a scenario writes goes there one after
    /// the other, however much the system itself takes by now.
    Free(u64),
    /// Counted from the first page on that memory of programs is moved to.
    Swap(u64),
    /// The first one of this file on the partition the firmware starts from, as the
    /// boot record.
    BootFile(&'static str),
    /// One in the middle of the kernel of the version that is used.
    UsedKernel,
}

/// A further disk of a machine. Its file is `<name>.img`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    pub bus: Bus,
    /// Bytes in its sectors.
    pub sector_bytes: u32,
    /// It is only plugged in while the machine runs, if it ever is.
    pub comes_late: bool,
}

impl Target {
    /// The name of the further disk with this index, counted from 0:
    /// `target`, `target2`, `target3` ...
    pub fn name_of(index: usize) -> String {
        match index {
            0 => "target".into(),
            more => format!("target{}", more + 1),
        }
    }

    /// The file it is kept in, in the folder of the machine.
    pub fn file(&self) -> String {
        format!("{}.img", self.name)
    }

    /// Whether it can be plugged in and pulled out while the machine runs.
    pub fn is_on_usb(&self) -> bool {
        self.bus.is_usb()
    }

    /// What the monitor of QEMU has to be told to plug it in while the machine runs, into
    /// the port `port` if one is said. What its file is described with is gone each time
    /// that it is pulled out, along with the device.
    pub fn plug(&self, port: Option<usb::Port>) -> Result<Vec<String>> {
        let Target { name, sector_bytes, .. } = self;
        let bus = port.map_or(self.bus, Bus::UsbPort);
        let mut commands = vec![format!("drive_add 0 if=none,id={name},{}", raw_file(&self.file()))];
        let devices = devices(name, name, bus, 0, *sector_bytes)?;
        commands.extend(devices.iter().map(|device| format!("device_add {device}")));
        // One that says by itself which disk it has is only there for the guest once that
        // is complete.
        if devices.len() > 1 {
            commands.push(format!("qom-set /machine/peripheral/{} attached true", usb::device_id(name)));
        }
        Ok(commands)
    }
}

/// The file with the rules of QEMU's "blkdebug" driver, in the folder of
/// the machine.
const FAULT_RULES: &str = "blkdebug.conf";
/// The file in the CD drive.
const CD: &str = "duffos.iso";
/// The name QEMU knows the drive of the first disk by, which the command
/// `block_set_io_throttle` of its monitor takes.
const FIRST_DRIVE: &str = "disk0";
/// The first port of the chipset's AHCI controller that a further disk can
/// have: the disk image is on port 0, the CD drive on port 1.
const FIRST_FREE_PORT: usize = 2;
/// How many ports that controller has.
const SATA_PORTS: usize = 6;

/// The part of a `-drive` option that names the file of a drive, whose
/// bytes are the bytes of the drive.
///
/// QEMU locks such a file on every system but Windows, so that no two
/// machines write to it. The scenarios that show one image to the system
/// twice, as a disk and as a stick, could not start then. No two machines
/// share a file here in any case: each has a folder of its own.
pub(super) fn raw_file(file: &str) -> String {
    let unlocked = if cfg!(unix) { ",file.locking=off" } else { "" };
    format!("format=raw{unlocked},file={}", file.replace(',', ",,"))
}

/// The same for a file behind the "blkdebug" driver, which sits between a
/// virtual drive and its file and fails the requests its rules describe.
fn faulty_file(file: &str) -> String {
    let unlocked = if cfg!(unix) { ",file.image.locking=off" } else { "" };
    format!("format=raw{unlocked},file=blkdebug:{FAULT_RULES}:{file}")
}

/// The same for a file behind the "blklogwrites" driver, which writes down every
/// write and every flush in the order in which the machine asks for them.
fn recorded_file(file: &str) -> String {
    let writes = recording::file_of(Path::new(file)).display().to_string().replace(',', ",,");
    let unlocked = |part: &str| if cfg!(unix) { format!(",{part}.locking=off") } else { String::new() };
    format!(
        "driver=blklogwrites,file.driver=raw,file.file.driver=file,file.file.filename={}{},log.driver=file,log.filename={writes}{}",
        file.replace(',', ",,"),
        unlocked("file.file"),
        unlocked("log")
    )
}

impl Disks {
    /// The disks that are on USB, each with its port if it has a certain one, and
    /// whether the controller is to be one without USB 3 ports.
    pub(super) fn on_usb(&self) -> (Vec<Option<usb::Port>>, bool) {
        let first = self.first_disk().map(|_| self.bus);
        let buses: Vec<Bus> = first.into_iter().chain(self.at_first().map(|target| target.bus)).collect();
        let ports = buses.iter().filter(|bus| bus.is_usb()).map(|bus| bus.usb_port()).collect();
        (ports, buses.contains(&Bus::Usb2))
    }

    /// The further disks that are there when the machine starts.
    fn at_first(&self) -> impl Iterator<Item = &Target> {
        self.targets.iter().filter(|target| !target.comes_late && target.bus != Bus::Card)
    }

    /// The file of the disk that hangs where a computer has its first one,
    /// if the machine has such a disk.
    fn first_disk(&self) -> Option<&'static str> {
        match self.media {
            Media::Disk | Media::IsoAndDisk => Some("duffos.img"),
            Media::IsoAsDisk => Some("duffos.iso"),
            Media::Iso | Media::Target => None,
        }
    }

    /// Writes the rules for what fails, if anything does, to the folder the machine runs in.
    pub(super) fn write_fault_rules(&self, folder: &Path) -> Result<()> {
        if self.lock == Lock::Silent {
            fs::write(folder.join(FAULT_RULES), NOTHING_IS_WRITTEN)?;
        }
        let Some(fault) = self.fault else {
            return Ok(());
        };
        let disk = || match self.special_medium() {
            Some(file) if file != CD => Ok(folder.join(file)),
            _ => Err("where something is on a volume is only known of a disk"),
        };
        let sector = match fault.place {
            FaultPlace::Sector(sector) => sector,
            FaultPlace::Free(sectors) => disks::first_free_sector(&disk()?, self.special_partition())? + sectors,
            FaultPlace::Swap(sectors) => disks::first_sector_of_swap(&disk()?)? + sectors,
            FaultPlace::BootFile(file) => disks::sector_of(&disk()?, file)?,
            FaultPlace::UsedKernel => disks::sector_of_used_kernel(&disk()?)?,
        };
        fs::write(folder.join(FAULT_RULES), fault.rules(sector))?;
        Ok(())
    }

    /// The file in the CD drive, if the machine has one.
    fn cd(&self) -> Option<&'static str> {
        matches!(self.media, Media::Iso | Media::IsoAndDisk).then_some(CD)
    }

    /// The file of the medium that has a sector that fails, or that is recorded: the
    /// further disk that was named, or the one the system has its files on.
    pub fn special_medium(&self) -> Option<String> {
        if let Some(special) = &self.special {
            return self.targets.get(special.index).map(Target::file);
        }
        match self.media {
            Media::Target => self.targets.first().map(Target::file),
            _ => self.first_disk().or(self.cd()).map(String::from),
        }
    }

    /// The partition of that one that is meant.
    pub fn special_partition(&self) -> &str {
        self.special.as_ref().map_or(SYSTEM_PARTITION, |special| &special.partition)
    }

    /// Bytes in the sectors of that one.
    pub fn special_sector_bytes(&self) -> u32 {
        let further = self.special.as_ref().and_then(|special| self.targets.get(special.index));
        further.map_or(self.sector_bytes, |target| target.sector_bytes)
    }

    /// QEMU's options for the disks and the CD drive. `order_is_kept` says that
    /// the firmware has variables from an earlier start, and in them the order
    /// in which it starts things.
    pub(super) fn arguments(&self, order_is_kept: bool) -> Result<Vec<String>> {
        let cd = self.cd();
        let first = self.first_disk();
        let special = self.special_medium();
        let contents = |file: &str| match &special {
            Some(special) if special == file && self.fault.is_some() => faulty_file(file),
            Some(special) if special == file && self.is_recorded => recorded_file(file),
            _ => raw_file(file),
        };

        // The firmware is told what to start from where there is a choice:
        // the CD drive before the disk, the disk before the further ones. The one
        // for virtual machines does not know what is meant if one of them is a
        // disk behind a USB hub, and may start none of them then. So it is left to
        // find the system by itself. Nor is it told anything if it has an order of
        // its own: what it is told takes the place of that, for good.
        let drives = usize::from(cd.is_some()) + usize::from(first.is_some()) + self.at_first().count();
        let is_understood = !self.on_usb().0.into_iter().flatten().any(|port| port.is_behind_a_hub());
        let mut place = 0..;
        let mut boot_order = || match place.next() {
            Some(index) if drives > 1 && is_understood && !order_is_kept => format!(",bootindex={index}"),
            _ => String::new(),
        };

        let mut arguments = Vec::new();
        // What the firmware is told is about the last of the devices, which has the
        // drive.
        let mut add = |drive: String, devices: Vec<String>, boot_order: String| {
            arguments.extend(["-drive".into(), drive]);
            arguments.extend(devices.into_iter().flat_map(|device| ["-device".into(), device]));
            if let Some(disk) = arguments.last_mut() {
                disk.push_str(&boot_order);
            }
        };
        if let Some(file) = cd {
            add(
                format!("id=cd0,if=none,media=cdrom,readonly=on,{}", contents(file)),
                vec!["ide-cd,drive=cd0,bus=ide.1".into()],
                boot_order(),
            );
        }
        if let Some(file) = first {
            // What is written to the ISO image as a disk goes to a
            // temporary file.
            let (how, contents) = match (self.lock, self.media) {
                (Lock::On, _) => (",readonly=on", raw_file(file)),
                // Without that QEMU would stop the machine and wait for room.
                (Lock::Silent, _) => (",werror=report", faulty_file(file)),
                (Lock::Off, Media::IsoAsDisk) => (",snapshot=on", contents(file)),
                (Lock::Off, _) => ("", contents(file)),
            };
            add(
                format!("id={FIRST_DRIVE},if=none{how},{contents}"),
                devices(FIRST_DRIVE, usb::DISK, self.bus, 0, self.sector_bytes)?,
                boot_order(),
            );
        }
        let mut port = FIRST_FREE_PORT;
        for target in self.at_first() {
            if target.bus == Bus::Sata && port >= SATA_PORTS {
                return Err(format!("no SATA port is left for the disk {}", target.name).into());
            }
            add(
                format!("id={},if=none,{}", target.name, contents(&target.file())),
                devices(&target.name, &target.name, target.bus, port, target.sector_bytes)?,
                boot_order(),
            );
            port += usize::from(target.bus == Bus::Sata);
        }
        Ok(arguments)
    }
}

/// The description of a disk for QEMU's `-device` option: `drive` is the
/// name of its `-drive`, `name` the one a script knows it by, `port` the port of
/// the AHCI controller it has on SATA, and `sector_bytes` how long its sectors are.
/// It can take two devices, of which the last one is the disk.
fn devices(drive: &str, name: &str, bus: Bus, port: usize, sector_bytes: u32) -> Result<Vec<String>> {
    // The ones it takes requests in, and the ones on the medium.
    let sectors = match sector_bytes {
        USUAL_SECTOR_BYTES => String::new(),
        _ => format!(",logical_block_size={sector_bytes},physical_block_size={sector_bytes}"),
    };
    Ok(match bus {
        // QEMU refuses to start with such a disk.
        Bus::Sata if !sectors.is_empty() => {
            return Err(format!("QEMU has no SATA disk with sectors of {sector_bytes} bytes, only nvme, usb and virtio").into());
        }
        // The disk hangs off the AHCI controller built into the Q35 chipset.
        Bus::Sata => vec![format!("ide-hd,drive={drive},bus=ide.{port}")],
        Bus::Nvme => vec![format!("nvme,drive={drive},serial={drive}{sectors}")],
        Bus::Virtio => vec![format!("virtio-blk-pci,drive={drive}{sectors}")],
        Bus::Card => return Err(format!("{name} is a card, and no device of QEMU").into()),
        Bus::Usb | Bus::Usb2 | Bus::UsbPort(_) => {
            let (id, port) = (usb::device_id(name), usb::on_port(bus.usb_port()));
            if sectors.is_empty() {
                vec![format!("usb-storage,id={id},drive={drive},{port}")]
            } else {
                // That one takes such sizes and does nothing about them before QEMU
                // 9.0. This is the same device, with the disk behind it said by itself.
                vec![format!("usb-bot,id={id},{port}"), format!("scsi-hd,bus={id}.0,drive={drive}{sectors}")]
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The options as they are where QEMU locks no files.
    fn arguments(disks: &Disks) -> Vec<String> {
        let unlocked = |option: String| option.replace(",file.locking=off", "").replace(",file.image.locking=off", "");
        disks.arguments(false).unwrap().into_iter().map(unlocked).collect()
    }

    fn target(index: usize, bus: Bus) -> Target {
        Target { name: Target::name_of(index), bus, sector_bytes: 512, comes_late: false }
    }

    #[test]
    fn a_disk_can_have_larger_sectors_where_qemu_has_such_ones() {
        let large = |bus: &str| {
            let bus = Bus::parse(bus).unwrap();
            let disks = Disks { bus, sector_bytes: 4096, ..Disks::default() };
            disks.arguments(false).map(|arguments| arguments[2..].join(" ")).map_err(|error| error.to_string())
        };
        let sizes = "logical_block_size=4096,physical_block_size=4096";
        assert_eq!(large("nvme").unwrap(), format!("-device nvme,drive=disk0,serial=disk0,{sizes}"));
        assert_eq!(
            large("usb@2").unwrap(),
            format!("-device usb-bot,id=usb-disk,bus=xhci.0,port=2 -device scsi-hd,bus=usb-disk.0,drive=disk0,{sizes}")
        );
        assert!(large("sata").unwrap_err().starts_with("QEMU has no SATA disk with sectors of 4096 bytes"));
        // Each disk has its own.
        let further = Target { sector_bytes: 4096, ..target(0, Bus::Usb) };
        let disks = Disks { targets: vec![further], ..Disks::default() };
        let arguments = arguments(&disks);
        assert_eq!(arguments[3], "ide-hd,drive=disk0,bus=ide.0,bootindex=0");
        // What the firmware is told belongs to the disk, not to what it is behind.
        assert_eq!(arguments[7], "usb-bot,id=usb-target,bus=xhci.0");
        assert_eq!(arguments[9], format!("scsi-hd,bus=usb-target.0,drive=target,{sizes},bootindex=1"));
    }

    #[test]
    fn a_disk_can_come_later() {
        let late = Target { comes_late: true, ..target(0, Bus::Usb) };
        let plug = |target: &Target, port: Option<&str>| {
            let commands = target.plug(port.map(|port| usb::Port::parse(port).unwrap())).unwrap();
            commands.join("; ").replace(",file.locking=off", "")
        };
        let drive = "drive_add 0 if=none,id=target,format=raw,file=target.img";
        assert_eq!(plug(&late, None), format!("{drive}; device_add usb-storage,id=usb-target,drive=target,bus=xhci.0"));
        assert_eq!(
            plug(&late, Some("1.2")),
            format!("{drive}; device_add usb-storage,id=usb-target,drive=target,bus=xhci.0,port=1.2")
        );
        let large = plug(&Target { sector_bytes: 4096, ..late.clone() }, None);
        assert!(large.contains("; device_add scsi-hd,bus=usb-target.0,drive=target,"), "{large}");
        assert!(large.ends_with("; qom-set /machine/peripheral/usb-target attached true"), "{large}");
        // Nothing of it is there when the machine starts, and it takes no place. Of a card
        // QEMU knows nothing at all.
        let disks = Disks { targets: vec![late, target(1, Bus::Usb), target(2, Bus::Card)], ..Disks::default() };
        assert_eq!(disks.on_usb(), (vec![None], false));
        let arguments = arguments(&disks).join(" ");
        assert!(!arguments.contains("target.img") && arguments.contains("target2.img"), "{arguments}");
        assert!(!arguments.contains("target3") && !target(2, Bus::Card).is_on_usb(), "{arguments}");
    }

    #[test]
    fn a_machine_starts_from_what_it_is_told_to() {
        let with = |media: Media| arguments(&Disks { media, ..Disks::default() });
        let disk = "id=disk0,if=none,format=raw,file=duffos.img";
        let cd = "id=cd0,if=none,media=cdrom,readonly=on,format=raw,file=duffos.iso";
        assert_eq!(with(Media::Disk), ["-drive", disk, "-device", "ide-hd,drive=disk0,bus=ide.0"]);
        assert_eq!(with(Media::Iso), ["-drive", cd, "-device", "ide-cd,drive=cd0,bus=ide.1"]);
        assert_eq!(
            with(Media::IsoAndDisk),
            [
                "-drive",
                cd,
                "-device",
                "ide-cd,drive=cd0,bus=ide.1,bootindex=0",
                "-drive",
                disk,
                "-device",
                "ide-hd,drive=disk0,bus=ide.0,bootindex=1"
            ]
        );
        assert_eq!(
            with(Media::IsoAsDisk),
            [
                "-drive",
                "id=disk0,if=none,snapshot=on,format=raw,file=duffos.iso",
                "-device",
                "ide-hd,drive=disk0,bus=ide.0"
            ]
        );
    }

    #[test]
    fn a_disk_hangs_on_the_bus_it_is_put_on() {
        for (name, device) in [
            ("sata", "ide-hd,drive=disk0,bus=ide.0"),
            ("usb", "usb-storage,id=usb-disk,drive=disk0,bus=xhci.0"),
            ("usb2", "usb-storage,id=usb-disk,drive=disk0,bus=xhci.0"),
            ("nvme", "nvme,drive=disk0,serial=disk0"),
            ("virtio", "virtio-blk-pci,drive=disk0"),
        ] {
            let bus = Bus::parse(name).unwrap();
            let disks = Disks { bus, ..Disks::default() };
            assert_eq!(arguments(&disks)[3], device);
            assert_eq!(disks.on_usb(), (vec![None; usize::from(name.starts_with("usb"))], name == "usb2"));
        }
        for wrong in ["ide", "usb@", "usb@0", "sata@1", "usb2@1"] {
            assert_eq!(Bus::parse(wrong), None, "{wrong:?}");
        }
        let locked = |lock| arguments(&Disks { bus: Bus::Usb, lock, ..Disks::default() }).swap_remove(1);
        assert_eq!(locked(Lock::On), "id=disk0,if=none,readonly=on,format=raw,file=duffos.img");
        let silent = "id=disk0,if=none,werror=report,format=raw,file=blkdebug:blkdebug.conf:duffos.img";
        assert_eq!(locked(Lock::Silent), silent);
        // Behind a hub.
        let disks = Disks { bus: Bus::parse("usb@1.3").unwrap(), ..Disks::default() };
        assert_eq!(arguments(&disks)[3], "usb-storage,id=usb-disk,drive=disk0,bus=xhci.0,port=1.3");
        assert_eq!(disks.on_usb(), (vec![usb::Port::parse("1.3")], false));
        // The firmware is told what to try first, unless one is behind a hub.
        for (bus, told) in [("usb@1", true), ("usb@1.4", false)] {
            let further = target(0, Bus::parse(bus).unwrap());
            let disks = Disks { targets: vec![further], ..Disks::default() };
            assert!(arguments(&disks).iter().all(|argument| {
                !argument.contains("bus=") || argument.contains("bootindex=") == told
            }));
        }
        // The bus of a disk that is not there does not count.
        let disks = Disks { media: Media::Iso, bus: Bus::Usb2, ..Disks::default() };
        assert_eq!(disks.on_usb(), (vec![], false));
    }

    #[test]
    fn further_disks_come_after_the_one_the_machine_starts_from() {
        let targets = vec![target(0, Bus::Sata), target(1, Bus::Usb), target(2, Bus::Sata)];
        let disks = Disks { targets: targets.clone(), ..Disks::default() };
        assert_eq!(
            arguments(&disks)[2..],
            [
                "-device",
                "ide-hd,drive=disk0,bus=ide.0,bootindex=0",
                "-drive",
                "id=target,if=none,format=raw,file=target.img",
                "-device",
                "ide-hd,drive=target,bus=ide.2,bootindex=1",
                "-drive",
                "id=target2,if=none,format=raw,file=target2.img",
                "-device",
                "usb-storage,id=usb-target2,drive=target2,bus=xhci.0,bootindex=2",
                "-drive",
                "id=target3,if=none,format=raw,file=target3.img",
                "-device",
                "ide-hd,drive=target3,bus=ide.3,bootindex=3"
            ]
        );
        assert_eq!(disks.on_usb(), (vec![None], false));
        // A firmware that has an order already keeps it.
        let kept = disks.arguments(true).unwrap();
        assert_eq!(kept.len(), 16);
        assert!(!kept.iter().any(|argument| argument.contains("bootindex")));

        // A computer the system was installed on has that disk alone.
        let alone = Disks { media: Media::Target, targets: vec![target(0, Bus::Sata)], ..Disks::default() };
        assert_eq!(
            arguments(&alone),
            [
                "-drive",
                "id=target,if=none,format=raw,file=target.img",
                "-device",
                "ide-hd,drive=target,bus=ide.2"
            ]
        );
        // The controller has six ports, of which four are for further disks.
        let four = Disks { targets: (0..4).map(|index| target(index, Bus::Sata)).collect(), ..Disks::default() };
        assert!(four.arguments(false).is_ok());
        let five = Disks { targets: (0..5).map(|index| target(index, Bus::Sata)).collect(), ..Disks::default() };
        assert!(five.arguments(false).unwrap_err().to_string().contains("target5"));
    }

    #[test]
    fn a_sector_fails_on_the_medium_with_the_files_of_the_system() {
        let fault = Some(DiskFault { write: false, times: None, place: FaultPlace::Sector(100_000) });
        for (media, faulty) in [
            (Media::Disk, "duffos.img"),
            (Media::Iso, "duffos.iso"),
            (Media::IsoAndDisk, "duffos.img"),
            (Media::IsoAsDisk, "duffos.iso"),
            (Media::Target, "target.img"),
        ] {
            let targets = vec![target(0, Bus::Sata), target(1, Bus::Sata)];
            let arguments = arguments(&Disks { media, fault, targets, ..Disks::default() });
            let behind: Vec<&String> = arguments.iter().filter(|argument| argument.contains("blkdebug")).collect();
            assert_eq!(behind.len(), 1, "{media:?}: {arguments:?}");
            assert!(behind[0].ends_with(&format!(",format=raw,file=blkdebug:blkdebug.conf:{faulty}")), "{behind:?}");
        }
        // Or on a further one that is named.
        let targets = vec![target(0, Bus::Sata), target(1, Bus::Sata)];
        let arguments = arguments(&Disks { fault, special: Some(Special { index: 1, partition: "STICK".into() }), targets, ..Disks::default() });
        let behind: Vec<&String> = arguments.iter().filter(|argument| argument.contains("blkdebug")).collect();
        assert!(behind.len() == 1 && behind[0].ends_with(":target2.img"), "{behind:?}");
    }

    #[test]
    fn a_sector_fails_for_ever_or_for_a_while() {
        let read = DiskFault { write: false, times: None, place: FaultPlace::Sector(7) };
        let rule = "[inject-error]\nevent = \"read_aio\"\niotype = \"read\"\nerrno = \"5\"\nsector = \"7\"\n";
        assert_eq!(read.rules(7), rule);
        let once = rule.replace("read", "write") + "once = \"on\"\n";
        assert_eq!(DiskFault { write: true, times: Some(2), ..read }.rules(7), once.repeat(2));
    }

    #[test]
    #[cfg(unix)]
    fn no_image_is_locked() {
        assert_eq!(raw_file("a,b.img"), "format=raw,file.locking=off,file=a,,b.img");
        assert_eq!(faulty_file("a.img"), "format=raw,file.image.locking=off,file=blkdebug:blkdebug.conf:a.img");
    }
}
