//! The computer as the firmware shows it.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;
use core::mem;

use duffos_boot::entry::Variables;
use duffos_boot::manager::{Computer, Question, Refusal};
use duffos_boot::options::Options;
use duffos_boot::origin::{HardDrive, Origin};
use duffos_boot::record::RECORD_BYTES;
use duffos_boot::volume::{self, BOOT_MANAGER, RECORD, WITHOUT_ENTRY};
use duffos_bootui::{console, files};
use uefi::boot::{self, LoadImageSource, OpenProtocolAttributes, OpenProtocolParams, ScopedProtocol};
use uefi::proto::BootPolicy;
use uefi::proto::ProtocolPointer;
use uefi::proto::device_path::DevicePath;
use uefi::proto::device_path::build::{self, DevicePathBuilder};
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::media::file::{Directory, File, FileAttribute, FileHandle, FileMode, RegularFile};
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::runtime::{self, VariableAttributes, VariableVendor};
use uefi::{CString16, Handle, Status};

use crate::list::List;

/// What the firmware does with whatever it starts by itself: if that stands still before
/// it has taken over the computer, the computer starts again after five minutes.
const WATCHDOG_SECONDS: usize = 5 * 60;
/// What the watchdog is known by in the log of the firmware. Lower numbers are its own.
const WATCHDOG_CODE: u64 = 0x1_0000;
/// No boot program is larger than this.
const LARGEST_PROGRAM: u64 = 64 * 1024 * 1024;

/// Asks for a protocol and leaves the device with its driver.
fn protocol<P: ProtocolPointer + ?Sized>(handle: Handle) -> uefi::Result<ScopedProtocol<P>> {
    let params = OpenProtocolParams { handle, agent: boot::image_handle(), controller: None };
    // SAFETY: everybody in this module is done with the protocol before anything is
    // called that could take the device away, and nobody else runs.
    unsafe { boot::open_protocol::<P>(params, OpenProtocolAttributes::GetProtocol) }
}

/// What the firmware said, in one word.
fn word(error: uefi::Error) -> String {
    format!("{:?}", error.status())
}

/// A text as the firmware wants it.
fn wide(text: &str) -> Result<CString16, Status> {
    CString16::try_from(text).map_err(|_| Status::INVALID_PARAMETER)
}

/// The firmware, and the volume the boot manager was started from.
pub struct Firmware {
    volume: Handle,
    partition: Option<HardDrive>,
    list: List,
}

impl Firmware {
    /// `None` if the firmware does not say which volume that is.
    pub fn new() -> Option<Self> {
        let volume = files::own_volume()?;
        let path = protocol::<DevicePath>(volume).ok();
        let origin = path.as_ref().and_then(|path| path.get()).map(|path| Origin::parse(path.as_bytes()));
        Some(Self { volume, partition: origin.and_then(|origin| origin.partition), list: List::new(volume) })
    }

    fn root(&self) -> uefi::Result<Directory> {
        let mut file_system = protocol::<SimpleFileSystem>(self.volume)?;
        file_system.get_mut().ok_or(Status::UNSUPPORTED)?.open_volume()
    }

    /// Opens a file or a folder, whose path is written as everywhere in DuffOS.
    fn open(&self, path: &str, mode: FileMode) -> uefi::Result<FileHandle> {
        self.root()?.open(&wide(&volume::firmware_path(path))?, mode, FileAttribute::empty())
    }

    /// Opens a file and says how long it is. `None` if there is none.
    fn open_file(&self, path: &str, mode: FileMode) -> uefi::Result<Option<(RegularFile, u64)>> {
        let handle = match self.open(path, mode) {
            Err(error) if error.status() == Status::NOT_FOUND => return Ok(None),
            handle => handle?,
        };
        let mut file = handle.into_regular_file().ok_or(Status::UNSUPPORTED)?;
        file.set_position(RegularFile::END_OF_FILE)?;
        let bytes = file.get_position()?;
        file.set_position(0)?;
        Ok(Some((file, bytes)))
    }

    /// Reads a whole file. `None` if there is none.
    fn read_file(&self, path: &str, most: u64) -> uefi::Result<Option<Vec<u8>>> {
        let Some((mut file, bytes)) = self.open_file(path, FileMode::Read)? else {
            return Ok(None);
        };
        let mut contents = vec![0; bytes.min(most) as usize];
        let mut done = 0;
        while done < contents.len() {
            match file.read(&mut contents[done..])? {
                0 => break,
                read => done += read,
            }
        }
        contents.truncate(done);
        Ok(Some(contents))
    }

    /// Writes the record over the one that is there. Only a file of another length is
    /// removed first, because what is behind the record would stay.
    fn put_record(&self, bytes: &[u8]) -> uefi::Result<()> {
        let mut file = match self.open_file(RECORD, FileMode::ReadWrite)? {
            Some((file, length)) if length == bytes.len() as u64 => file,
            found => {
                if let Some((file, _)) = found {
                    file.delete()?;
                }
                self.open(RECORD, FileMode::CreateReadWrite)?.into_regular_file().ok_or(Status::UNSUPPORTED)?
            }
        };
        file.write(bytes).map_err(|error| error.to_err_without_payload())?;
        file.flush()
    }

    fn list_kernels(&self) -> uefi::Result<Vec<String>> {
        let folder = BOOT_MANAGER.rsplit_once('/').map_or(BOOT_MANAGER, |(folder, _)| folder);
        let mut folder = self.open(folder, FileMode::Read)?.into_directory().ok_or(Status::UNSUPPORTED)?;
        let mut kernels = Vec::new();
        while let Some(entry) = folder.read_entry_boxed()? {
            let name = entry.file_name().to_string();
            if let Some(version) = volume::kernel_version(&name).filter(|_| !entry.is_directory()) {
                kernels.push(version.to_owned());
            }
        }
        Ok(kernels)
    }

    /// Has the firmware read a program on this volume, check its signature, and make it
    /// ready to be started.
    fn read_program(&self, path: &str) -> uefi::Result<Handle> {
        let name = wide(&volume::firmware_path(path))?;
        let volume = protocol::<DevicePath>(self.volume)?;
        let mut bytes = Vec::new();
        let mut whole = DevicePathBuilder::with_vec(&mut bytes);
        for node in volume.get().ok_or(Status::UNSUPPORTED)?.node_iter() {
            whole = whole.push(&node).map_err(|_| Status::OUT_OF_RESOURCES)?;
        }
        let whole = whole.push(&build::media::FilePath { path_name: &name }).map_err(|_| Status::OUT_OF_RESOURCES)?;
        let device_path = whole.finalize().map_err(|_| Status::OUT_OF_RESOURCES)?;
        // It is not the choice of the firmware but of this program, so the file has to be
        // exactly this one.
        let source = LoadImageSource::FromDevicePath { device_path, boot_policy: BootPolicy::ExactMatch };
        boot::load_image(boot::image_handle(), source)
    }
}

impl Variables for Firmware {
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let name = wide(name).map_err(|status| word(status.into()))?;
        match runtime::get_variable_boxed(&name, &VariableVendor::GLOBAL_VARIABLE) {
            Ok((value, _)) => Ok(Some(value.into_vec())),
            Err(error) if error.status() == Status::NOT_FOUND => Ok(None),
            Err(error) => Err(word(error)),
        }
    }

    fn write(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        let name = wide(name).map_err(|status| word(status.into()))?;
        let kept = VariableAttributes::NON_VOLATILE | VariableAttributes::BOOTSERVICE_ACCESS | VariableAttributes::RUNTIME_ACCESS;
        runtime::set_variable(&name, &VariableVendor::GLOBAL_VARIABLE, kept, data).map_err(word)
    }
}

impl Computer for Firmware {
    type Kernel = Kernel;

    fn version(&self) -> &str {
        crate::version!()
    }

    fn read_record(&mut self) -> Result<Option<Vec<u8>>, String> {
        // A byte more than a record has is enough to see that it is none.
        self.read_file(RECORD, RECORD_BYTES as u64 + 1).map_err(word)
    }

    fn write_record(&mut self, bytes: &[u8; RECORD_BYTES]) -> Result<(), String> {
        self.put_record(bytes).map_err(|error| {
            // The file system of EDK II, which most firmware is made from, gives up a
            // volume on which something could not be written: then there are no kernels
            // either. It takes the volume again after it was told to let go of it. If it
            // does not, the next one to read a file says so.
            let _ = boot::disconnect_controller(self.volume, None, None);
            let _ = boot::connect_controller(self.volume, &[], None, true);
            word(error)
        })
    }

    fn kernels(&mut self) -> Result<Vec<String>, String> {
        self.list_kernels().map_err(word)
    }

    fn partition(&self) -> Option<HardDrive> {
        self.partition
    }

    fn starts_us_without_entry(&mut self) -> bool {
        // One that cannot be read is not ours: then somebody can still choose it.
        matches!(self.read_file(WITHOUT_ENTRY, LARGEST_PROGRAM), Ok(Some(program)) if volume::is_of_duffos(&program))
    }

    fn is_key_pressed(&mut self) -> bool {
        console::is_asked_for_in_half_a_second()
    }

    fn ask(&mut self, question: &Question<'_>) -> Option<usize> {
        self.list.show(question)
    }

    fn load(&mut self, version: &str, options: &Options) -> Result<Kernel, Refusal> {
        let image = self.read_program(&volume::kernel_path(version)).map_err(|error| match error.status() {
            Status::SECURITY_VIOLATION | Status::ACCESS_DENIED => Refusal::Signature,
            _ => Refusal::Other(word(error)),
        })?;
        let kernel = Kernel { image: Some(image), options: options.load_options() };
        kernel.tell_options().map_err(|error| Refusal::Other(word(error)))?;
        Ok(kernel)
    }

    fn say(&mut self, line: fmt::Arguments<'_>) {
        console::say(line);
    }
}

/// A kernel that the firmware has in memory, and what it is told.
pub struct Kernel {
    /// `None` once it was started.
    image: Option<Handle>,
    options: Vec<u16>,
}

impl Kernel {
    fn tell_options(&self) -> uefi::Result<()> {
        let mut image = protocol::<LoadedImage>(self.image.ok_or(Status::NOT_FOUND)?)?;
        let image = image.get_mut().ok_or(Status::UNSUPPORTED)?;
        let bytes = mem::size_of_val(self.options.as_slice()) as u32;
        // SAFETY: the text stays where it is until `self` goes, and with it goes the
        // program, unless that has ended already.
        unsafe { image.set_load_options(self.options.as_ptr().cast(), bytes) };
        Ok(())
    }

    /// Starts it. It only comes back if it has ended by itself or was not started, and
    /// says why.
    pub fn start(mut self) -> String {
        // What stands still from here on ends as it does with everything the firmware
        // starts. A kernel that takes over the computer ends the watchdog as well.
        let _ = boot::set_watchdog_timer(WATCHDOG_SECONDS, WATCHDOG_CODE, None);
        let started = self.image.take().map_or(Err(Status::NOT_FOUND.into()), boot::start_image);
        let _ = boot::set_watchdog_timer(0, 0, None);
        match started {
            Ok(()) => "SUCCESS".into(),
            Err(error) => word(error),
        }
    }
}

/// A kernel that was not started after all makes room.
impl Drop for Kernel {
    fn drop(&mut self) {
        if let Some(image) = self.image.take() {
            let _ = boot::unload_image(image);
        }
    }
}
