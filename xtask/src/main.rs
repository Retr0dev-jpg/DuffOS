//! Build tool for DuffOS.
//!
//! ```text
//! cargo xtask build            build the kernel (a UEFI executable)
//! cargo xtask image            build the kernel and the bootable disk image
//! cargo xtask run [options]    build everything and boot it in QEMU
//! cargo xtask script <file>    run a scripted headless QEMU session
//! cargo xtask test [filter]    run the test scenarios in tests/scenarios
//! cargo xtask vmware           build everything and write a VMware virtual machine
//! ```
//!
//! Run `cargo xtask help` for all options.

mod image;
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
}

const KERNEL_TARGET: &str = "x86_64-unknown-uefi";

const HELP: &str = "\
DuffOS build tool

USAGE:
    cargo xtask <command> [options]

COMMANDS:
    build                Build the kernel (target/x86_64-unknown-uefi/release/duffos-kernel.efi)
    image                Build the kernel and the disk image (build/duffos.img)
    run                  Build everything and boot it in QEMU
    script <file>        Run a scripted, headless QEMU session (see xtask/src/script.rs)
    test [filter]        Run the test scenarios in tests/scenarios whose name contains
                         <filter> (all of them without one); serial logs go to build/logs
    vmware               Build everything and write a VMware virtual machine (build/vmware/DuffOS.vmx)
    help                 Show this text

OPTIONS for run:
    --headless           No window; serial output goes to build/serial.log
    --accel <name>       QEMU accelerator: tcg (default) or whpx
    --cpu <model>        QEMU CPU model (default: max with tcg, qemu64 with whpx)
    --memory <MiB>       Guest RAM in MiB (default: 512)
    --no-reboot          Exit QEMU instead of rebooting the guest

OPTIONS for build, image, run and vmware:
    --features <list>    Cargo features for the kernel (for example crash-test)

ENVIRONMENT:
    QEMU                 Path to qemu-system-x86_64
    OVMF_CODE, OVMF_VARS Paths to the UEFI firmware image and variable store
";

fn paths() -> Paths {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in a subdirectory of the repository")
        .to_path_buf();
    let build = root.join("build");
    Paths { root, build }
}

/// Builds the kernel and returns the path of the EFI executable.
///
/// The linker also writes a map file (`build/duffos-kernel.map`) that lists
/// the address of every function, for looking up the "kernel image + offset"
/// addresses shown on the panic screen.
pub fn build_kernel(paths: &Paths, features: Option<&str>) -> Result<PathBuf> {
    fs::create_dir_all(&paths.build)?;
    let map_file = paths.build.join("duffos-kernel.map");
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command.current_dir(&paths.root);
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

/// Builds the kernel and the disk image and returns the image path.
pub fn make_image(paths: &Paths, features: Option<&str>) -> Result<PathBuf> {
    let kernel = build_kernel(paths, features)?;
    fs::create_dir_all(&paths.build)?;
    let image = paths.build.join("duffos.img");
    image::build_image(&kernel, &paths.root.join("rootfs"), &image)?;
    println!("Disk image: {}", image.display());
    Ok(image)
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
    let paths = paths();
    let features = take_option(&mut args, "--features")?;

    match command.as_str() {
        "help" | "--help" | "-h" => print!("{HELP}"),
        "build" => {
            reject_leftovers(&args)?;
            let kernel = build_kernel(&paths, features.as_deref())?;
            println!("Kernel: {}", kernel.display());
        }
        "image" => {
            reject_leftovers(&args)?;
            make_image(&paths, features.as_deref())?;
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
            reject_leftovers(&args)?;
            make_image(&paths, features.as_deref())?;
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
            reject_leftovers(&args)?;
            let image = make_image(&paths, features.as_deref())?;
            let vmx = vmware::write_vm(&paths, &image)?;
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
            let filter = if args.is_empty() { None } else { Some(args.remove(0)) };
            reject_leftovers(&args)?;
            if features.is_some() {
                return Err("the scenarios choose their own features".into());
            }
            run_scenarios(&paths, filter.as_deref())?;
        }
        other => return Err(format!("unknown command {other:?} (see `cargo xtask help`)").into()),
    }
    Ok(())
}

/// Runs the scenarios in `tests/scenarios` whose name contains `filter`, in
/// the order of their names, and keeps the serial log of each of them in
/// `build/logs`. Scenarios that need the Windows hypervisor are skipped on
/// other hosts.
fn run_scenarios(paths: &Paths, filter: Option<&str>) -> Result<()> {
    let directory = paths.root.join("tests").join("scenarios");
    let mut scenarios: Vec<(String, PathBuf)> = Vec::new();
    for entry in fs::read_dir(&directory).map_err(|e| format!("cannot read {}: {e}", directory.display()))? {
        let path = entry?.path();
        let name = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        let is_script = path.extension().is_some_and(|extension| extension == "txt");
        if is_script && filter.is_none_or(|filter| name.contains(filter)) {
            scenarios.push((name, path));
        }
    }
    scenarios.sort();
    if scenarios.is_empty() {
        return Err(format!("no scenario in {} matches", directory.display()).into());
    }
    let logs = paths.build.join("logs");
    fs::create_dir_all(&logs)?;

    let (mut passed, mut skipped, mut failed) = (0, Vec::new(), Vec::new());
    for (name, path) in &scenarios {
        if !cfg!(windows) && script::accelerator(path)? == "whpx" {
            println!("=== {name}: skipped (needs the Windows Hypervisor Platform)");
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
