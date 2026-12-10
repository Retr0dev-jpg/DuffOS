//! Build tool for DuffOS.
//!
//! ```text
//! cargo xtask build            build the kernel (a UEFI executable) and the programs
//! cargo xtask image            build everything and the bootable disk image
//! cargo xtask iso              build everything and the bootable ISO image
//! cargo xtask run [options]    build everything and boot it in QEMU
//! cargo xtask script <file>    run a scripted headless QEMU session
//! cargo xtask test [filter...] run the test scenarios in tests/scenarios
//! cargo xtask vmware           build everything and write a VMware virtual machine
//! cargo xtask dist             build everything and collect the files of a release
//! ```
//!
//! Run `cargo xtask help` for all options.

mod dist;
mod fatfix;
mod image;
mod iso;
mod lab;
mod programs;
mod qemu;
mod script;
mod vmware;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Error type used throughout the tool: any error, shown to the user as text.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Directories of the repository.
pub struct Paths {
    /// Repository root.
    pub root: PathBuf,
    /// Output directory for images, logs and screenshots.
    pub build: PathBuf,
    /// The folder of the programs, if `--apps` names one.
    pub apps: Option<PathBuf>,
}

const KERNEL_TARGET: &str = "x86_64-unknown-uefi";

const HELP: &str = "\
DuffOS build tool

USAGE:
    cargo xtask <command> [options]

COMMANDS:
    build                Build the kernel (target/x86_64-unknown-uefi/release/duffos-kernel.efi)
                         and the programs
    image                Build everything and the disk image (build/duffos.img)
    iso                  Build everything and the ISO image (build/duffos.iso), a live
                         medium: started from it, DuffOS keeps its files in memory
    run                  Build everything and boot it in QEMU
    script <file>        Run a scripted, headless QEMU session (see xtask/src/script.rs)
    test [filter...]     Run the test scenarios in tests/scenarios whose name contains
                         one of the filters (all of them without one); serial logs
                         go to build/logs
    vmware               Build everything and write a VMware virtual machine (build/vmware/DuffOS.vmx)
                         with a SATA disk, a PS/2 keyboard and mouse, and a network
                         adapter on VMware's NAT network
    dist                 Build everything and collect the files of a release in build/dist:
                         the ISO image, a folder for VMware and a folder for QEMU
    help                 Show this text

OPTIONS for run:
    --iso                Boot from the ISO image in a CD drive, without the disk
    --usb                Make the disk, the keyboard and the mouse USB devices on an
                         xHCI controller, and leave out the PS/2 controller
    --headless           No window; serial output goes to build/serial.log
    --accel <name>       QEMU accelerator: tcg (default) or whpx
    --cpu <model>        QEMU CPU model (default: max with tcg, qemu64 with whpx)
    --memory <MiB>       Guest RAM in MiB (default: 512)
    --no-reboot          Exit QEMU instead of rebooting the guest
    --no-network         Leave out the network adapter. With it (an Intel 82574L,
                         QEMU's e1000e) the machine is on QEMU's own network and
                         reaches what this computer reaches

OPTIONS for vmware:
    --usb                Write another machine (build/vmware-usb/DuffOS.vmx): no SATA disk,
                         but a USB controller (xHCI) with the disk as a USB disk and a
                         USB keyboard

OPTIONS for build, image, iso, run and vmware:
    --features <list>    Cargo features for the kernel (for example crash-test)

OPTIONS for every command that builds:
    --apps <folder>      Where the programs are built from. An image holds the
                         system and its programs, which are a Cargo workspace of
                         their own: by default the folder `DuffOS Apps` next to
                         this repository

ENVIRONMENT:
    DUFFOS_APPS          The folder of the programs, where --apps does not name it
    QEMU                 Path to qemu-system-x86_64
    OVMF_CODE, OVMF_VARS Paths to the UEFI firmware image and variable store
";

fn paths() -> Paths {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in a subdirectory of the repository")
        .to_path_buf();
    let build = root.join("build");
    Paths { root, build, apps: None }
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
            command.env(programs::CARRIED_VARIABLE, &program.file);
        }
        None => {
            println!(
                "Note: no program goes to {}, so the kernel carries no copy of the Command Prompt.",
                programs::CARRIED_BY_THE_KERNEL
            );
            command.env_remove(programs::CARRIED_VARIABLE);
        }
    }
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

/// Builds the kernel, the programs and the disk image and returns the
/// image path.
pub fn make_image(paths: &Paths, features: Option<&str>) -> Result<PathBuf> {
    let programs = programs::build(paths)?;
    let kernel = build_kernel(paths, features, &programs)?;
    fs::create_dir_all(&paths.build)?;
    let image = paths.build.join("duffos.img");
    let rootfs = paths.root.join("rootfs");
    let contents = image::Contents {
        rootfs: &rootfs,
        programs: &programs,
    };
    image::build_image(&kernel, &contents, &image)?;
    println!("Disk image: {}", image.display());
    Ok(image)
}

/// Builds the kernel, the programs and the ISO image and returns the image
/// path.
pub fn make_iso(paths: &Paths, features: Option<&str>) -> Result<PathBuf> {
    let programs = programs::build(paths)?;
    let kernel = build_kernel(paths, features, &programs)?;
    fs::create_dir_all(&paths.build)?;
    let iso = paths.build.join("duffos.iso");
    let rootfs = paths.root.join("rootfs");
    let contents = image::Contents {
        rootfs: &rootfs,
        programs: &programs,
    };
    let boot_volume = image::build_live_boot_volume(&kernel, &contents)?;
    iso::build_iso(&boot_volume, &iso)?;
    println!("ISO image: {}", iso.display());
    Ok(iso)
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

    match command.as_str() {
        "help" | "--help" | "-h" => print!("{HELP}"),
        "build" => {
            reject_leftovers(&args)?;
            let programs = programs::build(&paths)?;
            let kernel = build_kernel(&paths, features.as_deref(), &programs)?;
            println!("Kernel: {}", kernel.display());
        }
        "image" => {
            reject_leftovers(&args)?;
            make_image(&paths, features.as_deref())?;
        }
        "iso" => {
            reject_leftovers(&args)?;
            make_iso(&paths, features.as_deref())?;
        }
        "run" => {
            let mut config = qemu::QemuConfig {
                headless: take_flag(&mut args, "--headless"),
                no_reboot: take_flag(&mut args, "--no-reboot"),
                ..qemu::QemuConfig::default()
            };
            if let Some(accel) = take_option(&mut args, "--accel")? {
                config.accel = accel;
            }
            if let Some(cpu) = take_option(&mut args, "--cpu")? {
                config.cpu = Some(cpu);
            }
            if let Some(memory) = take_option(&mut args, "--memory")? {
                config.memory_mib = memory.parse()?;
            }
            if take_flag(&mut args, "--iso") {
                config.media = qemu::Media::Iso;
            }
            if !take_flag(&mut args, "--no-network") {
                // The adapter of most machines of today, on the network
                // QEMU makes out of the host's.
                config.network = qemu::Network::User { closed: false };
                config.adapter = "e1000e".into();
            }
            if take_flag(&mut args, "--usb") {
                // What most computers look like: no PS/2 ports, and here no
                // SATA disk either.
                config.disk_bus = "usb".into();
                config.usb = Some(vec!["keyboard".into(), "mouse".into()]);
                config.extra_args.extend(["-machine".into(), "i8042=off".into()]);
            }
            reject_leftovers(&args)?;
            if config.media == qemu::Media::Iso {
                make_iso(&paths, features.as_deref())?;
            } else {
                make_image(&paths, features.as_deref())?;
            }
            let _ = fs::remove_file(paths.build.join("serial.log"));
            if config.headless {
                println!("Serial log: {}", paths.build.join("serial.log").display());
                println!("Running headless; press Ctrl+C to stop.");
            }
            let status = qemu::spawn(&paths, &config)?.wait()?;
            if !status.success() {
                return Err(format!("QEMU exited with {status}").into());
            }
        }
        "vmware" => {
            let usb = take_flag(&mut args, "--usb");
            reject_leftovers(&args)?;
            let image = make_image(&paths, features.as_deref())?;
            let folder = if usb { "vmware-usb" } else { "vmware" };
            let vmx = vmware::write_vm(&paths.build.join(folder), &image, usb)?;
            println!("VMware virtual machine: {}", vmx.display());
            println!("Open it in VMware Workstation or Player (File > Open) and power it on.");
        }
        "script" => {
            if args.is_empty() {
                return Err("script needs a file argument".into());
            }
            let file = PathBuf::from(args.remove(0));
            reject_leftovers(&args)?;
            if features.is_some() {
                return Err("use `option features <list>` inside the script".into());
            }
            script::run_script(&paths, &file)?;
        }
        "test" => {
            if features.is_some() {
                return Err("the scenarios choose their own features".into());
            }
            if let Some(option) = args.iter().find(|arg| arg.starts_with('-')) {
                return Err(format!("unexpected argument {option:?} (see `cargo xtask help`)").into());
            }
            run_scenarios(&paths, &args)?;
        }
        "dist" => {
            reject_leftovers(&args)?;
            if features.is_some() {
                return Err("a release is built without kernel features".into());
            }
            let dist = dist::write_dist(&paths)?;
            println!("Release files: {}", dist.display());
        }
        other => return Err(format!("unknown command {other:?} (see `cargo xtask help`)").into()),
    }
    Ok(())
}

/// Runs the scenarios in `tests/scenarios` whose name contains one of the
/// `filters` (all scenarios if there is none), in the order of their names,
/// and keeps the serial log of each of them in `build/logs`. A scenario that
/// asks for an accelerator QEMU cannot use on this computer (the Windows
/// hypervisor on another system, or where it is switched off) is skipped,
/// and the reason is printed.
fn run_scenarios(paths: &Paths, filters: &[String]) -> Result<()> {
    let directory = paths.root.join("tests").join("scenarios");
    let mut scenarios: Vec<(String, PathBuf)> = Vec::new();
    for entry in fs::read_dir(&directory).map_err(|e| format!("cannot read {}: {e}", directory.display()))? {
        let path = entry?.path();
        let name = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        let is_script = path.extension().is_some_and(|extension| extension == "txt");
        if is_script && (filters.is_empty() || filters.iter().any(|filter| name.contains(filter.as_str()))) {
            scenarios.push((name, path));
        }
    }
    scenarios.sort();
    if scenarios.is_empty() {
        return Err(format!("no scenario in {} matches", directory.display()).into());
    }
    let logs = paths.build.join("logs");
    fs::create_dir_all(&logs)?;

    // What stands in the way of each accelerator a scenario asked for. Plain
    // emulation ("tcg") is part of every QEMU and is not looked into.
    let mut accelerators: Vec<(String, Option<String>)> = vec![("tcg".into(), None)];
    let (mut passed, mut skipped, mut failed) = (0, Vec::new(), Vec::new());
    for (name, path) in &scenarios {
        let accelerator = script::accelerator(path)?;
        let problem = match accelerators.iter().find(|(known, _)| *known == accelerator) {
            Some((_, problem)) => problem.clone(),
            None => {
                let problem = qemu::accelerator_problem(&accelerator)?;
                accelerators.push((accelerator.clone(), problem.clone()));
                problem
            }
        };
        if let Some(problem) = problem {
            println!("=== {name}: skipped (QEMU cannot use the accelerator {accelerator} here: {problem})");
            skipped.push(name.as_str());
            continue;
        }
        println!("=== {name}");
        let result = script::run_script(paths, path);
        let _ = fs::copy(paths.build.join("serial.log"), logs.join(format!("{name}.log")));
        match result {
            Ok(()) => {
                println!("=== {name}: passed");
                passed += 1;
            }
            Err(error) => {
                println!("=== {name}: FAILED: {error}");
                failed.push(name.as_str());
            }
        }
    }
    println!();
    println!("{passed} passed, {} failed, {} skipped", failed.len(), skipped.len());
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("failed scenarios: {}", failed.join(", ")).into())
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
