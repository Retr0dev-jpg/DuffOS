//! How this start came about: what the kernel was started from, what it was
//! told to do, and whether the firmware asks for signatures.
//!
//! Only the firmware knows, and only for as long as boot services run. What it
//! says is copied then ([`ask`]), because there is no heap yet to take it apart
//! with; [`understand`] does that as soon as there is one. What it means is
//! decided in [`duffos_boot`].

use duffos_boot::options::Options;
use duffos_boot::origin::Origin;
use duffos_boot::secure::SecureBoot;
use uefi::boot::{self, OpenProtocolAttributes, OpenProtocolParams};
use uefi::proto::device_path::DevicePath;
use uefi::proto::loaded_image::LoadedImage;
use uefi::runtime::{self, VariableVendor};
use uefi::{CStr16, Status, cstr16};

use super::{boot_volume, read_pieces};
use crate::sync::InitCell;

/// Where a person can say something to a kernel that the firmware has started
/// by itself: on the volume it was started from.
const OPTIONS_PATH: &CStr16 = cstr16!("\\DUFFOS\\OPTIONS.TXT");
/// The same path, for the log.
pub const OPTIONS_NAME: &str = "\\DUFFOS\\OPTIONS.TXT";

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
    };
    // SAFETY: GetProtocol on our own image handle; the protocol is only read,
    // and only within this function.
    if let Ok(image) = unsafe { boot::open_protocol::<LoadedImage>(get(agent), OpenProtocolAttributes::GetProtocol) }
        && let Some(options) = image.get().and_then(LoadedImage::load_options_as_bytes)
    {
        answers.load_options.push(options);
    }
    let Some(volume) = boot_volume() else {
        return (answers, None);
    };
    // SAFETY: GetProtocol leaves the volume with the firmware's own drivers;
    // the protocol is only read, and only within this function.
    if let Ok(path) = unsafe { boot::open_protocol::<DevicePath>(get(volume), OpenProtocolAttributes::GetProtocol) }
        && let Some(path) = path.get()
    {
        answers.path.push(path.as_bytes());
    }
    let mut file = Copied::new();
    let failure = match read_pieces(volume, OPTIONS_PATH, COPIED_BYTES, &mut |piece| file.push(piece)) {
        Ok(true) => {
            answers.file = Some(file);
            None
        }
        Ok(false) => None,
        Err(status) => Some(status),
    };
    (answers, failure)
}

/// Asks the firmware whether it starts only what is signed.
pub fn secure_boot() -> SecureBoot {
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
    /// Whether it is what somebody has written into the file, and not what the
    /// one who has started the kernel has said.
    pub options_from_file: bool,
}

static START: InitCell<Start> = InitCell::new();

/// Takes apart what the firmware has said and keeps it. Takes a heap. `None`
/// if that was done before.
pub fn understand(answers: &Answers) -> Option<&'static Start> {
    let (options, options_from_file) = match Options::from_load_options(answers.load_options.as_slice()) {
        Some(options) => (options, false),
        // The firmware hands over something that is not for DuffOS, or
        // nothing.
        None => match &answers.file {
            Some(file) => (Options::from_file(file.as_slice()), true),
            None => (Options::default(), false),
        },
    };
    let start = Start {
        origin: Origin::parse(answers.path.as_slice()),
        options,
        options_from_file,
    };
    START.set(start).ok()?;
    START.get()
}

/// What is known about this start, after [`understand`].
pub fn start() -> Option<&'static Start> {
    START.get()
}

impl Answers {
    /// The device path of the volume the kernel was started from, for the log.
    /// Empty if the firmware does not say.
    pub fn path(&self) -> &[u8] {
        self.path.as_slice()
    }
}
