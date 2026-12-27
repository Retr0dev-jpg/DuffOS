//! How this start came about: what the kernel was started from, what it was
//! told to do, and whether the firmware asks for signatures.
//!
//! Only the firmware knows, and only for as long as boot services run. What it
//! says is copied then ([`ask`]), because there is no heap yet to take it apart
//! with; [`understand`] does that as soon as there is one. What it means is
//! decided in [`duffos_boot`]. Which of the disks that was, and which one has the
//! volume of the system, is only known once the disks are there: whoever finds out
//! notes it here.

use core::fmt;

use duffos_boot::next::{self, NextStart};
use duffos_boot::options::{Options, Wish};
use duffos_boot::origin::Origin;
use duffos_boot::record::Once;
use duffos_boot::sector::SECTOR_BYTES;
use duffos_boot::secure::SecureBoot;
use duffos_bootui::files;
use duffos_fs::gpt::Guid;
use uefi::boot::{self, OpenProtocolAttributes, OpenProtocolParams};
use uefi::proto::device_path::DevicePath;
use uefi::proto::loaded_image::LoadedImage;
use uefi::runtime::{self, VariableVendor};
use uefi::{CStr16, Handle, Status, cstr16};

use crate::klog::{log_ok, log_warn};
use crate::sync::InitCell;

/// Where a person can say something to a kernel that the firmware has started
/// by itself: on the volume it was started from.
pub const OPTIONS_PATH: &CStr16 = cstr16!("\\DUFFOS\\OPTIONS.TXT");
/// The same path, for the log.
pub const OPTIONS_NAME: &str = "\\DUFFOS\\OPTIONS.TXT";
/// Where the running system writes down what the next start is asked for, if there is no
/// boot manager ([`duffos_boot::next`]).
const NEXT_PATH: &CStr16 = cstr16!("\\DUFFOS\\NEXT.TXT");
/// The same path, for the log.
pub const NEXT_NAME: &str = "\\DUFFOS\\NEXT.TXT";

/// Room for what the firmware says about the way to the volume, and for what
/// the kernel was told. Both are a tenth of that. A path that is longer is
/// taken for one that says nothing, and of a text the beginning counts.
const COPIED_BYTES: usize = 1024;

/// The beginning of something the firmware has, copied without the heap.
pub struct Copied {
    bytes: [u8; COPIED_BYTES],
    length: usize,
}

impl Copied {
    const fn new() -> Self {
        Self {
            bytes: [0; COPIED_BYTES],
            length: 0,
        }
    }

    /// Adds as much of `more` as there is room for.
    fn push(&mut self, more: &[u8]) {
        let taken = more.len().min(COPIED_BYTES - self.length);
        self.bytes[self.length..self.length + taken].copy_from_slice(&more[..taken]);
        self.length += taken;
    }

    fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

/// What the firmware says about this start, as it says it.
pub struct Answers {
    /// The device path of the volume the kernel was started from.
    path: Copied,
    /// What the kernel was started with.
    load_options: Copied,
    /// What is in the file for that, if the volume has it.
    file: Option<Copied>,
    /// Whether it asks for signatures.
    pub secure_boot: SecureBoot,
    /// Whether it shows its settings if a system asks for them.
    pub has_settings: bool,
    /// What is still in the file for the next start.
    left_over: Option<LeftOver>,
    /// What is wanted of this start, and who has said so. Both are others once somebody
    /// has chosen something ([`super::choices`]).
    pub wish: Wish,
    pub said_by: SaidBy,
    /// This start was asked for a check of the volume, which goes with whatever is chosen.
    check: bool,
}

/// Who has told the kernel what to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaidBy {
    Nobody,
    /// Whoever has started it, in the load options: the boot manager.
    Starter,
    /// Whoever has restarted the computer, for this start only.
    Before,
    /// Somebody who has written the file.
    File,
    /// Somebody who has chosen it from the list.
    Choice,
}

impl fmt::Display for SaidBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SaidBy::Nobody => "nobody",
            SaidBy::Starter => "whoever has started the kernel",
            SaidBy::Before => NEXT_NAME,
            SaidBy::File => OPTIONS_NAME,
            SaidBy::Choice => "the choices of this start",
        })
    }
}

/// Asks the firmware what the kernel was started from and what it was told.
/// The second answer is why the file with the options could not be read, if it
/// is there.
pub fn ask() -> (Answers, Option<Status>) {
    let agent = boot::image_handle();
    let get = |handle| OpenProtocolParams {
        handle,
        agent,
        controller: None,
    };
    let mut answers = Answers {
        path: Copied::new(),
        load_options: Copied::new(),
        file: None,
        secure_boot: secure_boot(),
        has_settings: super::choices::can_open_settings(),
        left_over: None,
        wish: Wish::default(),
        said_by: SaidBy::Nobody,
        check: false,
    };
    // SAFETY: GetProtocol on our own image handle; the protocol is only read,
    // and only within this function.
    if let Ok(image) = unsafe { boot::open_protocol::<LoadedImage>(get(agent), OpenProtocolAttributes::GetProtocol) }
        && let Some(options) = image.get().and_then(LoadedImage::load_options_as_bytes)
    {
        answers.load_options.push(options);
    }
    // What the firmware hands over can be something that is not for DuffOS.
    if let Some(wish) = Wish::from_load_options(answers.load_options.as_slice()) {
        (answers.wish, answers.said_by) = (wish, SaidBy::Starter);
    }
    let Some(volume) = files::own_volume() else {
        return (answers, None);
    };
    // SAFETY: GetProtocol leaves the volume with the firmware's own drivers;
    // the protocol is only read, and only within this function.
    if let Ok(path) = unsafe { boot::open_protocol::<DevicePath>(get(volume), OpenProtocolAttributes::GetProtocol) }
        && let Some(path) = path.get()
    {
        answers.path.push(path.as_bytes());
    }
    // The boot manager has the same in its record.
    if answers.said_by == SaidBy::Nobody {
        match take_next(volume) {
            Next::Nothing => {}
            Next::Asked(once) => {
                (answers.wish, answers.said_by) = (next::wish(once), SaidBy::Before);
                answers.check = once == Once::Check;
            }
            Next::Stays(what) => answers.left_over = Some(what),
        }
    }
    let mut file = Copied::new();
    let failure = match files::read_pieces(volume, OPTIONS_PATH, COPIED_BYTES, &mut |piece| file.push(piece)) {
        Ok(true) => {
            if answers.said_by == SaidBy::Nobody {
                (answers.wish, answers.said_by) = (Wish::from_file(file.as_slice()), SaidBy::File);
            }
            answers.file = Some(file);
            None
        }
        Ok(false) => None,
        Err(status) => Some(status),
    };
    (answers, failure)
}

/// What the file for the next start says, which is this one.
enum Next {
    Nothing,
    Asked(Once),
    /// It is not done, and it is still there.
    Stays(LeftOver),
}

/// What stays in the file for the next start, until the running system takes it out.
#[derive(Clone, Copy, PartialEq)]
pub enum LeftOver {
    /// This start was asked for something, and it was not done.
    Wish,
    /// Nobody knows what it says.
    Unusable,
}

/// Takes out of the file what this start was asked for.
fn take_next(volume: Handle) -> Next {
    // A byte more than it has is enough to see that it is something else.
    let mut bytes = [0; SECTOR_BYTES + 1];
    let once = match files::read_beginning(volume, NEXT_PATH, &mut bytes).map(|read| read.map(|read| next::parse(&bytes[..read]))) {
        Ok(None | Some(Ok(None))) => return Next::Nothing,
        Ok(Some(Ok(Some(once)))) => once,
        Ok(Some(Err(error))) => {
            log_warn!("What this start was asked for — {NEXT_NAME} is not used: {error}");
            return Next::Stays(LeftOver::Unusable);
        }
        Err(status) => {
            log_warn!("What this start was asked for — the firmware cannot read {NEXT_NAME} ({status:?})");
            // If it can the next time, it would do then what was meant for this start.
            return Next::Stays(LeftOver::Unusable);
        }
    };
    let asked = NextStart::from_once(once);
    // Before anything is done of it: if this start ends in a panic, or the power goes, the
    // next one is to be like any other.
    if let Err(status) = files::overwrite(volume, NEXT_PATH, &next::NOTHING) {
        log_warn!(
            "This start was asked for {asked} — the firmware cannot take that out of {NEXT_NAME} ({status:?}), and every start would do it again; it is not done"
        );
        return Next::Stays(LeftOver::Wish);
    }
    log_ok!("This start was asked for {asked}, and only this one ({NEXT_NAME})");
    Next::Asked(once)
}

/// Asks the firmware whether it starts only what is signed.
fn secure_boot() -> SecureBoot {
    /// Reads a variable that is one byte long.
    fn byte(name: &CStr16) -> Option<[u8; 1]> {
        let mut byte = [0; 1];
        let (read, _) = runtime::get_variable(name, &VariableVendor::GLOBAL_VARIABLE, &mut byte).ok()?;
        (read.len() == 1).then_some(byte)
    }
    let secure_boot = byte(cstr16!("SecureBoot"));
    let setup_mode = byte(cstr16!("SetupMode"));
    SecureBoot::read(secure_boot.as_ref().map(|byte| &byte[..]), setup_mode.as_ref().map(|byte| &byte[..]))
}

/// What is known about this start.
pub struct Start {
    /// What the kernel was started from.
    pub origin: Origin,
    /// What it was told to do.
    pub options: Options,
    /// Who has said so.
    pub said_by: SaidBy,
    /// Whether the firmware asks for signatures.
    pub secure_boot: SecureBoot,
    /// Whether it shows its settings if a system asks for them.
    pub has_settings: bool,
    /// What is still in the file for the next start.
    pub left_over: Option<LeftOver>,
}

static START: InitCell<Start> = InitCell::new();

/// Takes apart what the firmware has said and keeps it. Takes a heap. `None`
/// if that was done before.
pub fn understand(answers: &Answers) -> Option<&'static Start> {
    #[cfg(feature = "test-unlock")]
    if let Some(file) = &answers.file {
        crate::disklock::test_unlock::look_into(file.as_slice());
    }
    let mut options = Options::from_load_options(answers.load_options.as_slice())
        .or_else(|| answers.file.as_ref().map(|file| Options::from_file(file.as_slice())))
        .unwrap_or_default()
        .with(answers.wish);
    options.check |= answers.check;
    let start = Start {
        origin: Origin::parse(answers.path.as_slice()),
        options,
        said_by: answers.said_by,
        secure_boot: answers.secure_boot,
        has_settings: answers.has_settings,
        left_over: answers.left_over,
    };
    START.set(start).ok()?;
    START.get()
}

/// What is known about this start, after [`understand`].
pub fn start() -> Option<&'static Start> {
    START.get()
}

/// Where the volume of the system is.
#[derive(Clone, Copy)]
pub struct Root {
    /// The number of the disk.
    pub disk: usize,
    /// The partition, by its number and its GUID.
    pub partition: u32,
    pub guid: Guid,
    /// Where it is on the disk, in units of 512 bytes.
    pub first: u64,
    pub sectors: u64,
}

static STARTED_FROM: InitCell<usize> = InitCell::new();
static ROOT: InitCell<Root> = InitCell::new();

/// Notes which disk the firmware has started the kernel from. The disks are looked
/// through once, so nobody has been here before.
pub fn note_disk(number: usize) {
    let _ = STARTED_FROM.set(number);
}

/// The disk the firmware has started the kernel from. `None` if it is none that
/// DuffOS has a driver for, or no disk at all.
pub fn disk() -> Option<usize> {
    STARTED_FROM.get().copied()
}

/// Notes which volume has become the root.
pub fn note_root(root: Root) {
    let _ = ROOT.set(root);
}

/// The volume of the system, if there is one.
pub fn root() -> Option<Root> {
    ROOT.get().copied()
}

/// Whether the system was started from the disk with this number, or runs from it.
pub fn is_of_the_system(disk: usize) -> bool {
    self::disk() == Some(disk) || root().is_some_and(|root| root.disk == disk)
}

impl Answers {
    /// The device path of the volume the kernel was started from, for the log.
    /// Empty if the firmware does not say.
    pub fn path(&self) -> &[u8] {
        self.path.as_slice()
    }

    /// What the kernel was started with, for whoever may have to know it before
    /// [`understand`].
    pub fn load_options(&self) -> &[u8] {
        self.load_options.as_slice()
    }

    /// How many KiB of the free memory a test build is to take, if somebody has said so in the file.
    #[cfg(feature = "crash-test")]
    pub fn free_memory(&self) -> Option<u64> {
        duffos_boot::options::free_memory_in_file(self.file.as_ref()?.as_slice())
    }
}
