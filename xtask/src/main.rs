//! Build tool for DuffOS.
//!
//! ```text
//! cargo xtask build            build the kernel and the boot manager (UEFI executables)
//!                              and the programs
//! cargo xtask image            build everything and the bootable disk image
//! cargo xtask iso              build everything and the bootable ISO image
//! cargo xtask run [options]    build everything and boot it in QEMU
//! cargo xtask script <file>    run a scripted headless QEMU session
//! cargo xtask test [filter...] run the test scenarios in tests/scenarios,
//!                              several machines at once
//! cargo xtask vmware           build everything and write a VMware virtual machine
//! cargo xtask update-file      build everything and the file of an update to this version
//! cargo xtask dist             build everything and collect the files of a release
//! cargo xtask volume <what>    make, read, change, check or repair a volume
//! cargo xtask words            say which texts have no translation
//! cargo xtask docs             write the table of docs/README.md anew, and say what the documents name
//!                              that is not there
//! cargo xtask licences         say what others have written in the system, under which licences
//! cargo xtask keygen <file>    make a key that packages are signed with
//! cargo xtask sign <file>...   sign packages, updates, and a catalogue of programs
//! cargo xtask catalogue <folder>
//!                              make the catalogue of the packages in a folder
//! cargo xtask acpi-tables      make the ACPI tables of the tests anew
//! ```
//!
//! Run `cargo xtask help` for all options.

mod accounts;
mod acpi;
mod catalogue;
mod disks;
mod dist;
mod docs;
mod fatfix;
mod fonts;
mod image;
mod iso;
mod lab;
mod lab_knocks;
mod lab_printer;
mod lab_six;
mod lab_tls;
mod languages;
mod licences;
mod programs;
mod qemu;
mod scenarios;
mod script;
mod secure_boot;
mod signing;
mod sound;
mod update;
mod usblab;
mod vmware;
mod volume;
mod words;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::{Arc, Mutex};

use disks::files;
use duffos_fs::VolumeKind;
use image::MadeFor;
use qemu::disk::{Bus, Media};
use qemu::network::Network;

/// Error type used throughout the tool: any error, shown to the user as text.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Where the lines of a scenario go: to the terminal as they come, or kept
/// until the scenario has ended, when several scenarios run at once and
/// their lines would mix. The lab's thread writes here as well.
#[derive(Clone, Default)]
pub struct Output {
    kept: Option<Arc<Mutex<String>>>,
}

impl Output {
    /// Lines go to the terminal at once.
    pub fn live() -> Self {
        Self { kept: None }
    }

    /// Lines are kept until [`Output::take`].
    pub fn kept() -> Self {
        Self {
            kept: Some(Arc::default()),
        }
    }

    /// Says one line.
    pub fn line(&self, text: &str) {
        match &self.kept {
            None => println!("{text}"),
            Some(kept) => {
                let mut kept = kept.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                kept.push_str(text);
                kept.push('\n');
            }
        }
    }

    /// The lines kept so far, each ending with a line feed; they are gone
    /// from here afterwards.
    pub fn take(&self) -> String {
        match &self.kept {
            None => String::new(),
            Some(kept) => std::mem::take(&mut *kept.lock().unwrap_or_else(|poisoned| poisoned.into_inner())),
        }
    }
}

/// Directories of the repository.
pub struct Paths {
    /// Repository root.
    pub root: PathBuf,
    /// Output directory for images, logs and screenshots.
    pub build: PathBuf,
    /// The folder of the programs, if `--apps` names one.
    pub apps: Option<PathBuf>,
    /// The key that the kernel and the boot manager are signed with, if there is one.
    pub signer: Option<secure_boot::Signer>,
}

const KERNEL_TARGET: &str = "x86_64-unknown-uefi";

const HELP: &str = "\
DuffOS build tool

USAGE:
    cargo xtask <command> [options]

COMMANDS:
    build                Build the kernel (target/x86_64-unknown-uefi/release/duffos-kernel.efi),
                         the boot manager (duffos-bootmgr.efi beside it) and the programs
    image                Build everything and the disk image (build/duffos.img)
    iso                  Build everything and the ISO image (build/duffos.iso), a live
                         medium: started from it, DuffOS keeps its files in memory
    run                  Build everything and boot it in QEMU
    script <file>        Run a scripted, headless QEMU session (see xtask/src/script)
    test [filter...]     Run the test scenarios in tests/scenarios whose name contains
                         one of the filters (all of them without one), and those
                         before them whose disks they go on with, several machines
                         at once; serial logs go to build/logs
    vmware               Build everything and write a VMware virtual machine (build/vmware/DuffOS.vmx)
                         with a SATA disk, a PS/2 keyboard and mouse, and a network
                         adapter on VMware's NAT network
    update-file          Build everything and the file that an installed DuffOS is updated to
                         this version with (build/DuffOS-<version>.dsu). It is signed if
                         DUFFOS_SIGNING_KEY names a key, and has to be before any
                         DuffOS takes it
    dist                 Build everything and collect the files of a release in build/dist:
                         the ISO image, the update, a folder for VMware and one for QEMU
    volume <what> ...    Work with the volume in a file or on a Linux block device: a
                         volume alone, or the partition DuffOS of a disk image. Both
                         file systems are understood. Builds nothing
        make <file>          Make an empty volume, or one with a folder of this computer
        list <file> [<path>] List a folder, the root folder if none is said
        read <file> <path> [<to>]
                             Write a file of the volume to one of this computer, or out
        write <file> <path> <from>
                             Put a file of this computer on the volume
        check <file>         Say what is wrong with it, and change nothing
        repair <file>        Put it in order
    words                Say which texts of the system and its programs have no translation
                         in one of the languages in the folders `languages`, and what
                         is wrong in the files there. Builds nothing
    docs                 Write the table in docs/README.md anew that leads from the code to its
                         pages, and say which links and paths of the documents lead nowhere.
    licences             Say which crates of others are in the system and its programs, under
                         which licences and what those want, and which crates only take part
                         while they are built; write the file that goes on the volume
                         (build/licences.txt). It is an error if a crate names no licence,
                         one that nobody has looked at, or has no text of it. Builds nothing
    keygen <file>        Make a key that packages, updates and the catalogue are signed with:
                         a file with its secret half, which the passphrase opens that is
                         asked for, and the line for crates/pack/src/keys.rs with the
                         public half. The file cannot be in a folder that Git keeps
    sign <file>...       Sign packages (.duff) and updates of the system (.dsu), which have
                         the signature inside, and a catalogue of programs, which has
                         it in a file beside it (.sig). Those that are there stay
    catalogue <folder>   Write the catalogue of the packages (.duff) and the updates (.dsu) in
                         a folder, and in the folders in it, into that folder: the newest
                         version of each. The folder is then what a web server shows, and
                         its address what stands in the registry of a DuffOS as
                         system/update/source. Signed with a key as `sign` does it
    acpi-tables          Compile the ACPI tables of the tests (tests/acpi) and write down
                         what another interpreter answers about them. Needs iasl and
                         acpiexec of ACPICA; the tests need neither. Builds nothing
    help                 Show this text

OPTIONS for run:
    --iso                Boot from the ISO image in a CD drive, without the disk
    --usb                Make the disk, the keyboard and the mouse USB devices on an
                         xHCI controller, and leave out the PS/2 controller
    --headless           No window; serial output goes to build/serial.log
    --accel <name>       QEMU accelerator: tcg (default) or whpx
    --cpu <model>        QEMU CPU model (default: max with tcg, qemu64 with whpx)
    --memory <MiB>       Guest RAM in MiB (default: 512)
    --smp <n>            How many processors the machine has (default: 1)
    --no-reboot          Exit QEMU instead of rebooting the guest
    --no-network         Leave out the network adapter. With it (an Intel 82574L,
                         QEMU's e1000e) the machine is on QEMU's own network and
                         reaches what this computer reaches

OPTIONS for test:
    --jobs <n>           How many machines run at once (default: a quarter of the
                         processors of this computer, at most 6). Each machine has
                         the folder build/machines/<number> for its images and its
                         serial log; when only one runs, that folder is build/
    --part <k>/<n>       Only the k-th of n parts of the scenarios: every n-th in
                         the order of their names, beginning with the k-th. A
                         scenario that keeps the image of the one before it stays
                         with that one. The CI runs each part in a job of its own

OPTIONS for test and script:
    --smp <n>            Give every machine n processors whose scenario does not say
                         itself how many it has (`option qemu -smp ...`)
    --cpu <model>        Give every machine processors of this model of QEMU whose scenario
                         does not name one itself (`option cpu ...`). With Haswell, for
                         example, programs run with page tables of their own
    --disk-bus <bus>     Attach the disk of every machine by sata, usb, usb2 or nvme whose
                         scenario does not say itself how (`option disk-bus ...`), to
                         run whole sessions on such a disk
    --patience <n>       Wait n times as long as the scenarios say for what they wait for,
                         on a computer that is busy with other things
    --sector-size <n>    Give the disk every machine starts from sectors of n bytes, 512
                         or 4096, unless its scenario says itself how the disk is
                         attached. QEMU has such disks on nvme, usb and virtio only

OPTIONS for image, run, vmware, test and script:
    --file-system <name> What the volume of the system is on the disk image: duff,
                         DuffFS (default), or fat32. A scenario that says it itself
                         (`option file-system ...`) stays with that. The ISO image has
                         FAT32

OPTIONS for image, run and vmware:
    --swap <MiB>         Give the disk image a partition of that size that memory of
                         programs is moved to, as the installation makes it (default:
                         none). In a scenario that is `option swap <MiB>`

OPTIONS for volume:
    --partition <name>   Which partition of a disk image is meant, by its name or its
                         number (default: DuffOS)
    --password <text>    The password of a volume that is encrypted, or its recovery key
    --file-system <name> For make: duff (default) or fat32
    --size <MiB>         For make: how large the volume is (default: 64)
    --label <name>       For make: what the volume is called (default: DUFFOS)
    --from <folder>      For make: put everything in this folder on the volume

OPTIONS for update-file:
    --about <text>       A line about the version, for whoever is asked whether to take it
    --from <version>     The oldest version that can take it (default: the oldest that
                         knows how)

OPTIONS for sign and catalogue:
    --key <file>         The file of the key, as keygen has made it (default: the one that
                         DUFFOS_SIGNING_KEY names). tests/keys/test-maker.key is for tests:
                         everybody has it, and only a test build of DuffOS believes it

OPTIONS for acpi-tables:
    --check              Change nothing, and say what is not as it would be made. What
                         a program is needed for that is not here is not looked at

OPTIONS for vmware:
    --usb                Write another machine (build/vmware-usb/DuffOS.vmx): no SATA disk,
                         but a USB controller (xHCI) with the disk as a USB disk and a
                         USB keyboard

OPTIONS for build, image, iso, run, vmware and update-file:
    --features <list>    Cargo features for the kernel (for example crash-test)

OPTIONS for build, image, iso, run, vmware, update-file and dist:
    --sign-key <file>    Sign the kernel and the boot manager for Secure Boot with this
                         key, one for RSA with 2048 bits, in the form PEM or DER. The key
                         comes from the standard input for `-`. docs/SECURE-BOOT.md says
                         how to make one and how to give it to the firmware
    --sign-cert <file>   The certificate that belongs to the key

OPTIONS for every command that builds, and for words and licences:
    --apps <folder>      Where the programs are built from. An image holds the
                         system and its programs, which are a Cargo workspace of
                         their own: by default the folder `DuffOS Apps` next to
                         this repository

ENVIRONMENT:
    DUFFOS_APPS          The folder of the programs, where --apps does not name it
    QEMU                 Path to qemu-system-x86_64
    OVMF_CODE, OVMF_VARS Paths to the UEFI firmware image and variable store
    DUFFOS_SIGNING_KEY   The file of the key that `sign` and `catalogue` sign with, and
                         `update-file` and `dist` the update
    DUFFOS_SECURE_BOOT_KEY, DUFFOS_SECURE_BOOT_CERT
                         The key and the certificate for Secure Boot, where --sign-key
                         and --sign-cert do not name them
    IASL, ACPIEXEC       Paths to the compiler and the interpreter of ACPICA
";

fn paths() -> Paths {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in a subdirectory of the repository")
        .to_path_buf();
    let build = root.join("build");
    Paths { root, build, apps: None, signer: None }
}

/// Builds the kernel and returns the path of the EFI executable. The
/// programs are built before it, because the kernel carries a copy of one
/// of them: the Command Prompt, for when the volume cannot be read.
///
/// The linker also writes a map file (`build/duffos-kernel.map`) that lists
/// the address of every function, for looking up the "kernel image + offset"
/// addresses shown on the panic screen.
pub fn build_kernel(paths: &Paths, features: Option<&str>, programs: &[programs::Program]) -> Result<PathBuf> {
    fs::create_dir_all(&paths.build)?;
    let map_file = paths.build.join("duffos-kernel.map");
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command.current_dir(&paths.root);
    match programs.iter().find(|program| program.is_at(programs::CARRIED_BY_THE_KERNEL)) {
        Some(program) => {
            command.env(programs::CARRIED_VARIABLE, programs::copy_for_the_kernel(program, &paths.build)?);
        }
        None => {
            println!(
                "Note: no program goes to {}, so the kernel carries no copy of the Command Prompt.",
                programs::CARRIED_BY_THE_KERNEL
            );
            command.env_remove(programs::CARRIED_VARIABLE);
        }
    }
    command.env(programs::VOUCHED_VARIABLE, programs::sums_for_the_kernel(programs, &paths.build)?);
    command.args(["rustc", "--package", "duffos-kernel", "--release", "--target", KERNEL_TARGET]);
    if let Some(features) = features {
        command.args(["--features", features]);
    }
    command.arg("--").arg("-C").arg(format!("link-arg=/MAP:{}", map_file.display()));
    if !command.status()?.success() {
        return Err("kernel build failed".into());
    }
    Ok(paths
        .root
        .join("target")
        .join(KERNEL_TARGET)
        .join("release")
        .join("duffos-kernel.efi"))
}

/// Builds a program for the firmware, a package of the workspace, and returns
/// the path of the EFI executable.
fn build_efi_program(paths: &Paths, package: &str, features: Option<&str>) -> Result<PathBuf> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command.current_dir(&paths.root);
    command.args(["build", "--package", package, "--release", "--target", KERNEL_TARGET]);
    if let Some(features) = features {
        command.args(["--features", features]);
    }
    if !command.status()?.success() {
        return Err(format!("the build of {package} failed").into());
    }
    Ok(paths.root.join("target").join(KERNEL_TARGET).join("release").join(format!("{package}.efi")))
}

/// Builds the program that plays another system in the scenarios (see
/// `tests/stand-in`).
pub fn build_stand_in(paths: &Paths) -> Result<PathBuf> {
    build_efi_program(paths, "duffos-stand-in", None)
}

/// Builds the program that reads DuffFS volumes and shares nothing with the driver (see
/// `crates/fs/tests/duff_reader`). `scripts/check-images.sh` holds the images against what
/// it says, and runs as root, where there may be no Cargo that could build it.
pub fn build_duff_reader(paths: &Paths) -> Result<()> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command.current_dir(&paths.root);
    command.args(["build", "--package", "duffos-duff-reader"]);
    if command.status()?.success() { Ok(()) } else { Err("the build of the reader of DuffFS failed".into()) }
}

/// Builds the boot manager, which starts the kernel on a disk that DuffOS is
/// installed on (see `bootmgr/`): the one of the same version as a kernel with these
/// features.
pub fn build_boot_manager(paths: &Paths, features: Option<&str>) -> Result<PathBuf> {
    build_efi_program(paths, "duffos-bootmgr", is_next_version(features).then_some(NEXT_VERSION))
}

/// The feature that makes a kernel and a boot manager a later version, for updates in
/// the scenarios.
pub const NEXT_VERSION: &str = "next-version";

/// Whether that feature is among these.
pub fn is_next_version(features: Option<&str>) -> bool {
    features.unwrap_or("").split(',').any(|feature| feature.trim() == NEXT_VERSION)
}

/// The version that a kernel with these features says it is.
pub fn version_of(features: Option<&str>) -> String {
    if is_next_version(features) { format!("{}.1", dist::VERSION) } else { dist::VERSION.into() }
}

/// Builds what a computer starts with that DuffOS is installed on, and signs it if there is
/// a key.
fn build_boot_files(
    paths: &Paths,
    features: Option<&str>,
    programs: &[programs::Program],
) -> Result<image::BootFiles> {
    let files = image::BootFiles {
        version: version_of(features),
        kernel: build_kernel(paths, features, programs)?,
        manager: build_boot_manager(paths, features)?,
        certificate: None,
    };
    match &paths.signer {
        Some(signer) => signer.sign_boot_files(paths, files),
        None => Ok(files),
    }
}

/// Builds the kernel, the programs and the disk image for `made_for`, and returns the image path.
pub fn make_image(paths: &Paths, features: Option<&str>, made_for: MadeFor) -> Result<PathBuf> {
    let programs = programs::build(paths)?;
    let boot_files = build_boot_files(paths, features, &programs)?;
    fs::create_dir_all(&paths.build)?;
    let image = paths.build.join("duffos.img");
    let rootfs = paths.root.join("rootfs");
    let contents = image::Contents {
        rootfs: &rootfs,
        programs: &programs,
        languages: &languages::all(paths, &programs)?,
        licences: &licences::page(paths)?,
        boot_files: Some(&boot_files),
        added: &image::Added::default(),
    };
    image::build_image(&boot_files.kernel, &contents, made_for, &image)?;
    build_duff_reader(paths)?;
    println!("Disk image: {}", image.display());
    Ok(image)
}

/// Builds the kernel, the programs and the ISO image and returns the image
/// path.
pub fn make_iso(paths: &Paths, features: Option<&str>) -> Result<PathBuf> {
    let programs = programs::build(paths)?;
    let boot_files = build_boot_files(paths, features, &programs)?;
    fs::create_dir_all(&paths.build)?;
    let iso = paths.build.join("duffos.iso");
    let rootfs = paths.root.join("rootfs");
    let contents = image::Contents {
        rootfs: &rootfs,
        programs: &programs,
        languages: &languages::all(paths, &programs)?,
        licences: &licences::page(paths)?,
        boot_files: Some(&boot_files),
        added: &image::Added::default(),
    };
    let boot_volume = image::build_live_boot_volume(&boot_files.kernel, &contents)?;
    iso::build_iso(&boot_volume, paths.signer.as_ref().map(|signer| signer.name()), &iso)?;
    println!("ISO image: {}", iso.display());
    Ok(iso)
}

/// Builds the kernel, the boot manager, the programs and the file of an update to this
/// version, and returns its path.
pub fn make_update(paths: &Paths, features: Option<&str>, about: update::About) -> Result<PathBuf> {
    let programs = programs::build(paths)?;
    let boot_files = build_boot_files(paths, features, &programs)?;
    let contents = image::Contents {
        rootfs: &paths.root.join("rootfs"),
        programs: &programs,
        languages: &languages::all(paths, &programs)?,
        licences: &licences::page(paths)?,
        boot_files: Some(&boot_files),
        added: &image::Added::default(),
    };
    let file = update::write(&contents, about, &paths.build)?;
    println!("Update: {}", file.display());
    Ok(file)
}

/// Removes `--name value` from the argument list and returns the value.
fn take_option(args: &mut Vec<String>, name: &str) -> Result<Option<String>> {
    match args.iter().position(|arg| arg == name) {
        None => Ok(None),
        Some(index) if index + 1 < args.len() => {
            args.remove(index);
            Ok(Some(args.remove(index)))
        }
        Some(_) => Err(format!("{name} needs a value").into()),
    }
}

/// Removes `--name` from the argument list and reports whether it was there.
fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    match args.iter().position(|arg| arg == name) {
        Some(index) => {
            args.remove(index);
            true
        }
        None => false,
    }
}

/// Removes `--smp <n>` from the argument list and returns the number.
fn take_processors(args: &mut Vec<String>) -> Result<Option<u32>> {
    take_number(args, "--smp", "how many processors a machine has")
}

/// Removes `--patience <n>` from the argument list and returns the number.
fn take_patience(args: &mut Vec<String>) -> Result<Option<u32>> {
    take_number(args, "--patience", "how many times as long a step waits")
}

/// Removes an option with a number from 1 on from the argument list and returns
/// the number, of which `meaning` says what it is.
fn take_number(args: &mut Vec<String>, name: &str, meaning: &str) -> Result<Option<u32>> {
    let Some(value) = take_option(args, name)? else {
        return Ok(None);
    };
    match value.parse() {
        Ok(number) if number > 0 => Ok(Some(number)),
        _ => Err(format!("{name} takes {meaning}, 1 or more, not {value:?}").into()),
    }
}

/// Removes `--disk-bus <bus>` from the argument list and returns the bus.
fn take_disk_bus(args: &mut Vec<String>) -> Result<Option<Bus>> {
    let Some(value) = take_option(args, "--disk-bus")? else {
        return Ok(None);
    };
    Bus::parse(&value).map(Some).ok_or_else(|| format!("unknown disk bus {value:?}").into())
}

/// Removes `--sector-size <n>` from the argument list and returns the size.
fn take_sector_size(args: &mut Vec<String>) -> Result<Option<u32>> {
    take_option(args, "--sector-size")?.as_deref().map(script::sector_bytes_of).transpose()
}

/// Removes `--file-system <name>` from the argument list and returns the file system.
fn take_file_system(args: &mut Vec<String>) -> Result<Option<VolumeKind>> {
    take_option(args, "--file-system")?.as_deref().map(files::kind_of).transpose()
}

/// Removes from the argument list what it says about the disk image.
fn take_made_for(args: &mut Vec<String>) -> Result<MadeFor> {
    let file_system = take_file_system(args)?.unwrap_or(MadeFor::USUAL.file_system);
    let swap_mib = take_option(args, "--swap")?.map_or(Ok(0), |mib| {
        mib.parse().map_err(|_| format!("{mib:?} is not a number of MiB for the partition for swap"))
    })?;
    Ok(MadeFor { file_system, swap_mib, ..MadeFor::USUAL })
}

/// Removes from the argument list what it says about the machines of all scripts.
fn take_for_all(args: &mut Vec<String>) -> Result<script::ForAll> {
    Ok(script::ForAll {
        processors: take_processors(args)?,
        cpu: take_option(args, "--cpu")?,
        disk_bus: take_disk_bus(args)?,
        patience: take_patience(args)?,
        sector_bytes: take_sector_size(args)?,
        file_system: take_file_system(args)?,
    })
}

fn reject_leftovers(args: &[String]) -> Result<()> {
    match args.first() {
        Some(arg) => Err(format!("unexpected argument {arg:?} (see `cargo xtask help`)").into()),
        None => Ok(()),
    }
}

fn run() -> Result<()> {
    let mut args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        print!("{HELP}");
        return Ok(());
    }
    let command = args.remove(0);
    let mut paths = paths();
    let features = take_option(&mut args, "--features")?;
    paths.apps = take_option(&mut args, "--apps")?.map(PathBuf::from);
    let (key, certificate) = (take_option(&mut args, "--sign-key")?, take_option(&mut args, "--sign-cert")?);
    if ["build", "image", "iso", "run", "vmware", "update-file", "dist"].contains(&command.as_str()) {
        // Before anything is built: the key may come from the standard input, where
        // somebody waits to be asked for a passphrase.
        paths.signer = secure_boot::Signer::wanted(key.map(PathBuf::from), certificate.map(PathBuf::from))?;
    } else if key.is_some() || certificate.is_some() {
        return Err(format!("nothing that `{command}` makes is signed with a key of yours").into());
    }

    match command.as_str() {
        "help" | "--help" | "-h" => print!("{HELP}"),
        "build" => {
            reject_leftovers(&args)?;
            let programs = programs::build(&paths)?;
            let boot_files = build_boot_files(&paths, features.as_deref(), &programs)?;
            println!("Kernel: {}", boot_files.kernel.display());
            println!("Boot manager: {}", boot_files.manager.display());
        }
        "image" => {
            let made_for = take_made_for(&mut args)?;
            reject_leftovers(&args)?;
            make_image(&paths, features.as_deref(), made_for)?;
        }
        "iso" => {
            reject_leftovers(&args)?;
            make_iso(&paths, features.as_deref())?;
        }
        "run" => {
            let mut config = qemu::QemuConfig::default();
            config.console.headless = take_flag(&mut args, "--headless");
            config.console.no_reboot = take_flag(&mut args, "--no-reboot");
            if let Some(accel) = take_option(&mut args, "--accel")? {
                config.machine.accel = accel;
            }
            if let Some(cpu) = take_option(&mut args, "--cpu")? {
                config.machine.cpu = Some(cpu);
            }
            if let Some(memory) = take_option(&mut args, "--memory")? {
                config.machine.memory_mib = memory.parse()?;
            }
            config.machine.processors = take_processors(&mut args)?;
            let made_for = take_made_for(&mut args)?;
            if take_flag(&mut args, "--iso") {
                config.disks.media = Media::Iso;
            }
            if !take_flag(&mut args, "--no-network") {
                // The adapter of most machines of today, on the network
                // QEMU makes out of the host's.
                config.network.network = Network::User { closed: false };
                config.network.adapter = "e1000e".into();
            }
            if take_flag(&mut args, "--usb") {
                // What most computers look like: no PS/2 ports, and here no
                // SATA disk either.
                config.disks.bus = Bus::Usb;
                config.usb.devices = Some(vec!["keyboard".into(), "mouse".into()]);
                config.extra_args.extend(["-machine".into(), "i8042=off".into()]);
            }
            reject_leftovers(&args)?;
            if config.disks.media != Media::Iso {
                make_image(&paths, features.as_deref(), made_for)?;
            } else if made_for != MadeFor::USUAL {
                return Err("the volume of the ISO image is always FAT32, and there is no swap on it".into());
            } else {
                make_iso(&paths, features.as_deref())?;
            }
            let _ = fs::remove_file(paths.build.join("serial.log"));
            if config.console.headless {
                println!("Serial log: {}", paths.build.join("serial.log").display());
                println!("Running headless; press Ctrl+C to stop.");
            }
            let status = qemu::spawn(&paths.build, &config)?.wait()?;
            if !status.success() {
                return Err(format!("QEMU exited with {status}").into());
            }
        }
        "vmware" => {
            let usb = take_flag(&mut args, "--usb");
            let made_for = take_made_for(&mut args)?;
            reject_leftovers(&args)?;
            let image = make_image(&paths, features.as_deref(), made_for)?;
            let folder = if usb { "vmware-usb" } else { "vmware" };
            let vmx = vmware::write_vm(&paths.build.join(folder), &image, usb)?;
            println!("VMware virtual machine: {}", vmx.display());
            println!("Open it in VMware Workstation or Player (File > Open) and power it on.");
        }
        "script" => {
            let for_all = take_for_all(&mut args)?;
            if args.is_empty() {
                return Err("script needs a file argument".into());
            }
            let file = PathBuf::from(args.remove(0));
            reject_leftovers(&args)?;
            if features.is_some() {
                return Err("use `option features <list>` inside the script".into());
            }
            script::run_script(&paths, &file, &for_all)?;
        }
        "test" => {
            if features.is_some() {
                return Err("the scenarios choose their own features".into());
            }
            let jobs = match take_option(&mut args, "--jobs")? {
                Some(value) => scenarios::parse_jobs(&value)?,
                None => scenarios::default_jobs(),
            };
            let part = take_option(&mut args, "--part")?
                .map(|value| scenarios::Part::parse(&value))
                .transpose()?;
            let for_all = take_for_all(&mut args)?;
            if let Some(option) = args.iter().find(|arg| arg.starts_with('-')) {
                return Err(format!("unexpected argument {option:?} (see `cargo xtask help`)").into());
            }
            scenarios::run(&paths, &args, jobs, part, &for_all)?;
        }
        "update-file" => {
            let mut about = update::About::default();
            if let Some(text) = take_option(&mut args, "--about")? {
                about.about = text;
            }
            if let Some(version) = take_option(&mut args, "--from")? {
                about.from = version;
            }
            reject_leftovers(&args)?;
            make_update(&paths, features.as_deref(), about)?;
        }
        "dist" => {
            reject_leftovers(&args)?;
            if features.is_some() {
                return Err("a release is built without kernel features".into());
            }
            let dist = dist::write_dist(&paths)?;
            println!("Release files: {}", dist.display());
        }
        "acpi-tables" => {
            let check = take_flag(&mut args, "--check");
            reject_leftovers(&args)?;
            acpi::run(&paths, check)?;
        }
        "volume" => volume::run(args)?,
        "words" => {
            reject_leftovers(&args)?;
            words::run(&paths)?;
        }
        "docs" => {
            reject_leftovers(&args)?;
            docs::run(&paths)?;
        }
        "licences" => {
            reject_leftovers(&args)?;
            licences::run(&paths)?;
        }
        "keygen" => {
            if args.is_empty() {
                return Err("keygen needs the name of the file for the secret half of the key".into());
            }
            let file = PathBuf::from(args.remove(0));
            reject_leftovers(&args)?;
            signing::keygen(&paths.root, &file)?;
        }
        "sign" => {
            let key = take_option(&mut args, "--key")?.map(PathBuf::from);
            let files: Vec<PathBuf> = args.iter().map(PathBuf::from).collect();
            signing::sign(&files, key)?;
        }
        "catalogue" => {
            let key = take_option(&mut args, "--key")?.map(PathBuf::from);
            if args.is_empty() {
                return Err("catalogue needs the folder with the packages".into());
            }
            let folder = PathBuf::from(args.remove(0));
            reject_leftovers(&args)?;
            catalogue::run(&paths, &folder, key)?;
        }
        other => return Err(format!("unknown command {other:?} (see `cargo xtask help`)").into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    // Cargo calls this tool in the place of the compiler when it builds the programs.
    if let Some(code) = duffos_pack::host::stand_in_for_the_compiler() {
        return code;
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_processors_are_a_number_from_one_on() {
        let take = |args: &[&str]| {
            let mut args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
            take_processors(&mut args).map(|processors| (processors, args)).map_err(|error| error.to_string())
        };
        assert_eq!(take(&["m2"]).unwrap(), (None, vec!["m2".into()]));
        assert_eq!(take(&["m2", "--smp", "4", "m3"]).unwrap(), (Some(4), vec!["m2".into(), "m3".into()]));
        for wrong in [&["--smp"][..], &["--smp", "0"], &["--smp", "-1"], &["--smp", "all"]] {
            assert!(take(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn what_is_said_about_all_machines_is_taken_out_of_the_words() {
        let words = |text: &str| text.split(' ').map(String::from).collect::<Vec<_>>();
        let mut args = words("m4-shell --disk-bus nvme m7-disk --smp 2 --patience 3");
        let for_all = take_for_all(&mut args).unwrap();
        assert_eq!((for_all.processors, for_all.disk_bus, for_all.patience), (Some(2), Some(Bus::Nvme), Some(3)));
        assert_eq!(args, words("m4-shell m7-disk"));
        assert_eq!(take_for_all(&mut words("m4-shell")).unwrap(), script::ForAll::default());
        assert!(take_for_all(&mut words("--disk-bus floppy")).is_err());
        assert_eq!(take_for_all(&mut words("k- --cpu Haswell")).unwrap().cpu.as_deref(), Some("Haswell"));
        assert!(take_for_all(&mut words("k- --cpu")).is_err());
        assert!(take_for_all(&mut words("--patience 0")).is_err());
        let large = take_for_all(&mut words("--sector-size 4096")).unwrap();
        assert_eq!(large.sector_bytes, Some(4096));
        assert!(take_for_all(&mut words("--sector-size 2048")).is_err());
        let duff = take_for_all(&mut words("--file-system duff")).unwrap();
        assert_eq!(duff.file_system, Some(VolumeKind::Duff));
        assert!(take_for_all(&mut words("--file-system ntfs")).is_err());
    }
}
