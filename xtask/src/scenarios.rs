//! Runs the scenarios of `tests/scenarios` (`cargo xtask test`): which of
//! them, how many machines at once, and which part of them, when the CI
//! divides them among several jobs.
//!
//! Everything a scenario starts is built first, one thing after the other:
//! the programs, the boot manager, and a kernel for each set of features the
//! scenarios ask for. Then the machines run, each in a folder of its own, and whichever is
//! free takes the next scenario in the order of their names. Nothing is
//! built while machines run, so `cargo` never runs twice at once.

use std::collections::VecDeque;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::disks::files;
use crate::qemu::Need;
use crate::script::{ForAll, PackageToMake, PartOfPort, PortToMake, ScriptOptions};
use crate::secure_boot::Signature;
use crate::{Output, Paths, Result, disks, image, iso, languages, licences, programs, qemu, script, update};

/// At most this many machines run at once unless `--jobs` says more.
const MOST_JOBS: usize = 6;

/// The name of the kernel built without features.
const PLAIN: &str = "plain";

/// What is built before any machine starts: the programs, the boot manager, and
/// the kernel for each set of features the scenarios ask for. Cargo builds every
/// kernel into the same file, so each is copied to a file of its own,
/// `build/kernels/<features>.efi`, with its link map beside it
/// (`<features>.map`), where the addresses on a panic screen can be looked
/// up. If a scenario has a disk with another system, the program that plays it
/// is built too. What a scenario wants signed lies beside the file that nobody has
/// signed ([`signed`]).
pub struct Built {
    rootfs: PathBuf,
    programs: Vec<programs::Program>,
    languages: Vec<languages::LanguageFile>,
    /// The licences of what others have written in it.
    licences: String,
    /// The boot manager of this version, and that of the later one that an update is, if
    /// one of the scenarios has one.
    boot_manager: PathBuf,
    next_boot_manager: Option<PathBuf>,
    /// The name of each set of features, and its kernel.
    kernels: Vec<(String, PathBuf)>,
    /// The program that plays another system, if one of the scenarios has a
    /// disk with one.
    stand_in: Option<PathBuf>,
    /// The programs in C that the scenarios put on their volumes and what belongs to them, by the folder of each port.
    ports: Vec<(String, PartOfPort, PathBuf)>,
}

/// What a machine is to start with, of all that was built.
#[derive(Debug, Clone, Copy)]
pub struct Wanted<'a> {
    /// The features of the kernel.
    pub features: Option<&'a str>,
    /// Who has signed it, and the boot manager.
    pub signature: Signature,
}

/// The file with a program that is signed like this, beside the one that nobody has signed.
fn signed(program: &Path, signature: Signature) -> PathBuf {
    match (signature, program.file_stem()) {
        (Signature::Nobody, _) | (_, None) => program.into(),
        (_, Some(name)) => program.with_file_name(format!("{}-signed-{}.efi", name.display(), signature.name())),
    }
}

/// Adds a file under this path on the volume, or everything that is in a folder.
fn add_with_all_in_it(from: &Path, volume_path: &[String], files: &mut Vec<image::AddedFile>) -> Result<()> {
    if !from.is_dir() {
        files.push(image::AddedFile { file: from.into(), volume_path: volume_path.into() });
        return Ok(());
    }
    let mut entries = fs::read_dir(from)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name().into_string().map_err(|name| format!("{name:?} is no name for a file on the volume"))?;
        add_with_all_in_it(&entry.path(), &[volume_path, &[name]].concat(), files)?;
    }
    Ok(())
}

/// What a scenario needs that not every computer has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// This accelerator and, if one is named, what QEMU needs besides.
    Qemu(String, Option<&'static Need>),
    /// This of a port, a program in C: the folder of the port says which.
    Port(String, PartOfPort),
}

impl Asked {
    /// What stands in the way of it on this computer, in words. Nothing if it can be had.
    pub fn obstacle(&self, paths: &Paths) -> Result<Option<String>> {
        match self {
            Asked::Qemu(accel, need) => qemu::obstacle(accel, *need),
            Asked::Port(folder, part) => programs::no_port(paths, folder, *part),
        }
    }
}

impl Built {
    /// Builds what the machines of `scripts` need: the programs, and a kernel
    /// for each set of features (one that comes twice is built once).
    pub fn build<'a>(paths: &Paths, scripts: impl IntoIterator<Item = &'a ScriptOptions>) -> Result<Self> {
        let programs = programs::build(paths)?;
        let folder = paths.build.join("kernels");
        fs::create_dir_all(&folder)?;
        // Cargo builds this one into the same file as well.
        let build_boot_manager = |features: Option<&str>, name: &str| -> Result<PathBuf> {
            let copy = folder.join(name);
            fs::copy(crate::build_boot_manager(paths, features)?, &copy)
                .map_err(|e| format!("cannot copy the boot manager to {}: {e}", copy.display()))?;
            Ok(copy)
        };
        let boot_manager = build_boot_manager(None, "bootmgr.efi")?;
        // Nothing here needs it, but whoever looks at a volume that a machine has left.
        crate::build_duff_reader(paths)?;
        let mut ports: Vec<(String, PartOfPort, PathBuf)> = Vec::new();
        let mut next_boot_manager = None;
        let mut kernels: Vec<(String, PathBuf)> = Vec::new();
        let mut stand_in = None;
        // What is to be signed, and by whom.
        let mut to_sign: Vec<(PathBuf, Signature)> = Vec::new();
        for options in scripts {
            let signature = options.signature();
            for port in &options.disk.ports {
                if !ports.iter().any(|(known, part, _)| *known == port.folder && *part == port.part) {
                    let number = ports.len();
                    let made = folder.join(match port.part {
                        PartOfPort::Program => format!("port-{number}.app"),
                        PartOfPort::Package => format!("port-{number}.{}", duffos_pack::ENDING),
                        PartOfPort::Tests => format!("port-{number}-tests"),
                    });
                    // From another run, with the tests of another port perhaps.
                    if made.is_dir() {
                        fs::remove_dir_all(&made)?;
                    }
                    programs::build_port(paths, &port.folder, port.part, &made)?;
                    ports.push((port.folder.clone(), port.part, made));
                }
            }
            if options.disk.needs_stand_in() && stand_in.is_none() {
                stand_in = Some(crate::build_stand_in(paths)?);
            }
            let on_the_disk = [options.features.as_deref()].into_iter().chain(options.disk.update().map(Some));
            let on_the_disk = on_the_disk.map(|features| (features, signature));
            let in_files = options.packages.iter().filter(|package| package.update().is_some());
            let in_files = in_files.map(|package| (package.update(), package.kernel_signature().unwrap_or(signature)));
            for (features, signature) in on_the_disk.chain(in_files) {
                let is_next = crate::is_next_version(features);
                if is_next && next_boot_manager.is_none() {
                    next_boot_manager = Some(build_boot_manager(features, "bootmgr-next-version.efi")?);
                }
                let (name, cargo_features) = features_name(features);
                let copy = folder.join(format!("{name}.efi"));
                let manager = next_boot_manager.as_ref().filter(|_| is_next).unwrap_or(&boot_manager);
                to_sign.extend([(copy.clone(), signature), (manager.clone(), signature)]);
                if kernels.iter().any(|(known, _)| *known == name) {
                    continue;
                }
                let efi = crate::build_kernel(paths, cargo_features.as_deref(), &programs)?;
                fs::copy(&efi, &copy).map_err(|e| format!("cannot copy the kernel to {}: {e}", copy.display()))?;
                let _ = fs::copy(paths.build.join("duffos-kernel.map"), folder.join(format!("{name}.map")));
                kernels.push((name, copy));
            }
        }
        to_sign.retain(|&(_, signature)| signature != Signature::Nobody);
        to_sign.sort();
        to_sign.dedup();
        for (program, signature) in to_sign {
            let contents = signature
                .apply(&fs::read(&program)?)
                .map_err(|e| format!("{} cannot be signed: {e}", program.display()))?;
            fs::write(signed(&program, signature), contents)?;
        }
        Ok(Self {
            rootfs: paths.root.join("rootfs"),
            languages: languages::all(paths, &programs)?,
            licences: licences::page(paths)?,
            programs,
            boot_manager,
            next_boot_manager,
            kernels,
            stand_in,
            ports,
        })
    }

    /// The programs in C that a scenario puts on its volume.
    pub fn ports(&self, wanted: &[PortToMake]) -> Result<Vec<image::AddedFile>> {
        let mut files = Vec::new();
        for port in wanted {
            let made = self.ports.iter().find(|(known, part, _)| *known == port.folder && *part == port.part);
            let (.., made) = made.ok_or_else(|| format!("{} was not made", port.folder))?;
            add_with_all_in_it(made, &port.volume_path, &mut files)?;
        }
        Ok(files)
    }

    fn kernel(&self, features: Option<&str>) -> Result<&Path> {
        let (name, _) = features_name(features);
        match self.kernels.iter().find(|(known, _)| *known == name) {
            Some((_, file)) => Ok(file),
            None => Err(format!("no kernel was built with the features {name}").into()),
        }
    }

    /// The file of this computer that is on the volume at this place, as the file of a
    /// program or as its package.
    pub fn program_at(&self, volume_path: &[String]) -> Option<&Path> {
        self.programs.iter().find(|program| program.volume_path == volume_path).map(|program| program.file.as_path())
    }

    fn contents<'a>(&'a self, boot_files: &'a image::BootFiles, added: &'a image::Added) -> image::Contents<'a> {
        image::Contents {
            rootfs: &self.rootfs,
            programs: &self.programs,
            languages: &self.languages,
            licences: &self.licences,
            boot_files: Some(boot_files),
            added,
        }
    }

    /// What a computer starts with that this system is installed on.
    fn boot_files(&self, wanted: Wanted<'_>) -> Result<image::BootFiles> {
        let Wanted { features, signature } = wanted;
        let manager = match &self.next_boot_manager {
            Some(next) if crate::is_next_version(features) => next,
            _ => &self.boot_manager,
        };
        Ok(image::BootFiles {
            version: crate::version_of(features),
            kernel: signed(self.kernel(features)?, signature),
            manager: signed(manager, signature),
            certificate: signature.certificate().map(Vec::from),
        })
    }

    /// An update to the version of the kernel that is wanted: what it brings.
    pub fn update(&self, wanted: Wanted<'_>) -> Result<disks::Update> {
        let boot_files = self.boot_files(wanted)?;
        let kernel = fs::read(&boot_files.kernel)?;
        let files = self.contents(&boot_files, &image::Added::default()).of_the_version()?;
        Ok(disks::Update { version: boot_files.version, kernel, files })
    }

    /// The file that such an update comes in. Nobody has signed the file yet.
    pub fn update_file(&self, wanted: Wanted<'_>) -> Result<Vec<u8>> {
        update::build(&self.contents(&self.boot_files(wanted)?, &image::Added::default()), update::About::default())
    }

    /// Writes the disk image of the system with the kernel that is wanted
    /// and what a scenario adds.
    pub fn disk_image(
        &self,
        wanted: Wanted<'_>,
        added: &image::Added,
        made_for: image::MadeFor,
        out: &Path,
    ) -> Result<()> {
        let boot_files = self.boot_files(wanted)?;
        image::build_image(&boot_files.kernel, &self.contents(&boot_files, added), made_for, out)
    }

    /// Writes the ISO image of the system with the kernel that is wanted,
    /// what a scenario adds and what it tells the kernel.
    pub fn iso_image(
        &self,
        wanted: Wanted<'_>,
        added: &image::Added,
        for_the_kernel: &[disks::ForTheKernel],
        out: &Path,
    ) -> Result<()> {
        let boot_files = self.boot_files(wanted)?;
        let mut boot_volume = image::build_live_boot_volume(&boot_files.kernel, &self.contents(&boot_files, added))?;
        disks::put_for_the_kernel(&mut boot_volume, for_the_kernel)?;
        iso::build_iso(&boot_volume, wanted.signature.owner(), out)
    }

    /// The program that plays another system.
    pub fn stand_in(&self) -> Result<Vec<u8>> {
        let file = self.stand_in.as_ref().ok_or("the stand-in for another system was not built")?;
        Ok(fs::read(file)?)
    }
}

/// The name of a set of features, for the file of its kernel, and the
/// features as Cargo is given them: in the order of their names, each once.
/// The name joins them with "+"; a kernel without features is "plain".
fn features_name(features: Option<&str>) -> (String, Option<String>) {
    let mut names: Vec<&str> = features
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    names.sort_unstable();
    names.dedup();
    if names.is_empty() {
        (PLAIN.into(), None)
    } else {
        (names.join("+"), Some(names.join(",")))
    }
}

/// One part of the scenarios: the CI runs each part in a job of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    /// Which part, counted from 1.
    pub number: usize,
    /// Of how many.
    pub of: usize,
}

impl Part {
    /// Reads a part as `--part` takes it: "2/6".
    pub fn parse(text: &str) -> Result<Self> {
        let wrong = || format!("--part takes a part and the number of parts, as 2/6, not {text:?}");
        let (number, of) = text.split_once('/').ok_or_else(wrong)?;
        let number: usize = number.trim().parse().map_err(|_| wrong())?;
        let of: usize = of.trim().parse().map_err(|_| wrong())?;
        if number == 0 || number > of {
            return Err(wrong().into());
        }
        Ok(Self { number, of })
    }

    /// Whether the chain at `index`, counted from 0 in the order of names,
    /// is in this part: every n-th, beginning with the k-th.
    fn holds(self, index: usize) -> bool {
        index % self.of == self.number - 1
    }
}

/// How many machines run at once when `--jobs` says nothing: a quarter of
/// the processors of this computer, at most six. A computer of four
/// processors, as GitHub's runners are, runs one, as the runner did before
/// it could run more.
pub fn default_jobs() -> usize {
    jobs_for(std::thread::available_parallelism().map_or(1, |count| count.get()))
}

fn jobs_for(processors: usize) -> usize {
    (processors / 4).clamp(1, MOST_JOBS)
}

/// Reads the number of `--jobs`.
pub fn parse_jobs(text: &str) -> Result<usize> {
    match text.trim().parse::<usize>() {
        Ok(jobs) if jobs > 0 => Ok(jobs),
        _ => Err(format!("--jobs takes how many machines run at once, 1 or more, not {text:?}").into()),
    }
}

/// A scenario as the runner sees it before it starts.
struct Scenario {
    name: String,
    path: PathBuf,
    /// What it asks for before it starts.
    options: ScriptOptions,
}

impl Scenario {
    /// Whether it goes on with something the scenario before it left: the
    /// disks (`option keep-image`), the variables of the firmware (`option
    /// keep-firmware`) or both.
    fn goes_on(&self) -> bool {
        self.options.goes_on_with().is_some()
    }
}

/// The scenarios in runs that are not taken apart: a scenario that goes on
/// with what the one before it left runs right after that one, in the same
/// machine. One with nothing before it begins a run of its own.
fn chains(scenarios: Vec<Scenario>) -> Vec<Vec<Scenario>> {
    let mut chains: Vec<Vec<Scenario>> = Vec::new();
    for scenario in scenarios {
        match chains.last_mut() {
            Some(chain) if scenario.goes_on() => chain.push(scenario),
            _ => chains.push(vec![scenario]),
        }
    }
    chains
}

/// The folders of `machines` machines: `build/` itself for one, as it was
/// before several could run, so that what a scenario left is where it was;
/// `build/machines/1`, `build/machines/2` ... for more.
fn machine_folders(build: &Path, machines: usize) -> Vec<PathBuf> {
    if machines <= 1 {
        vec![build.to_path_buf()]
    } else {
        (1..=machines)
            .map(|number| build.join("machines").join(number.to_string()))
            .collect()
    }
}

/// How a scenario ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Passed,
    Failed,
    Skipped,
}

/// The chains with a scenario whose name contains one of `filters` (all of
/// them without a filter), as far as the last such scenario. The ones before
/// it come along whatever they are called: it goes on with what they leave,
/// and would find somebody else's disks without them.
fn chosen(chains: Vec<Vec<Scenario>>, filters: &[String]) -> Vec<Vec<Scenario>> {
    let asked_for = |scenario: &Scenario| {
        filters.is_empty() || filters.iter().any(|filter| scenario.name.contains(filter.as_str()))
    };
    let mut chosen = Vec::new();
    for mut chain in chains {
        if let Some(last) = chain.iter().rposition(asked_for) {
            chain.truncate(last + 1);
            chosen.push(chain);
        }
    }
    chosen
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Runs the scenarios whose name contains one of `filters` (all of them
/// without a filter), and those before them whose disks they go on with,
/// `jobs` machines at once; with `part`, only that part of them. `for_all` is what the command line says about every machine. The
/// serial log of each is kept as `build/logs/<name>.log`. A scenario that
/// asks for an accelerator QEMU cannot use on this computer (the Windows
/// hypervisor on another system, or where it is switched off), or that needs
/// something this QEMU does not give, is skipped, and the reason is printed.
pub fn run(paths: &Paths, filters: &[String], jobs: usize, part: Option<Part>, for_all: &ForAll) -> Result<()> {
    let started = Instant::now();
    let directory = paths.root.join("tests").join("scenarios");
    let mut scenarios = Vec::new();
    for entry in fs::read_dir(&directory).map_err(|e| format!("cannot read {}: {e}", directory.display()))? {
        let path = entry?.path();
        let name = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        let is_script = path.extension().is_some_and(|extension| extension == "txt");
        if is_script {
            let options = script::options(&path)?;
            scenarios.push(Scenario { name, path, options });
        }
    }
    scenarios.sort_by(|a, b| a.name.cmp(&b.name));
    let mut chains = chosen(chains(scenarios), filters);
    if chains.is_empty() {
        return Err(format!("no scenario in {} matches", directory.display()).into());
    }
    let matching: usize = chains.iter().map(Vec::len).sum();
    if let Some(part) = part {
        chains = chains
            .into_iter()
            .enumerate()
            .filter(|(index, _)| part.holds(*index))
            .map(|(_, chain)| chain)
            .collect();
        let count: usize = chains.iter().map(Vec::len).sum();
        println!("Part {} of {}: {count} of the {matching} scenarios", part.number, part.of);
        if chains.is_empty() {
            return Ok(());
        }
    }

    if let Some(processors) = for_all.processors {
        println!("Processors: {processors}, but for the scenarios that say themselves how many they want");
    }
    if let Some(kind) = for_all.file_system {
        println!("The system is on {}, but for the scenarios that say themselves what it is on", files::name_of(kind));
    }
    if let Some(bytes) = for_all.sector_bytes {
        println!("The disk has sectors of {bytes} bytes, but for the scenarios that say themselves how it is attached");
    }
    if let Some(bus) = for_all.disk_bus {
        println!("The disk is attached by {bus:?}, but for the scenarios that say themselves how it is");
    }

    // Whether QEMU gives what the scenarios ask for. It is asked once for
    // each thing.
    let mut answers: Vec<Answer> = Vec::new();
    for asked in chains.iter().flatten().flat_map(|scenario| scenario.options.asked()) {
        if !answers.iter().any(|known| known.asked == asked) {
            let obstacle = asked.obstacle(paths)?;
            answers.push(Answer { asked, obstacle });
        }
    }

    // For what is skipped nothing is built: it may be just that which cannot be.
    let run = chains.iter().flat_map(|chain| chain.iter().zip(reasons_to_skip(chain, &answers)));
    let built = Built::build(paths, run.filter(|(_, reason)| reason.is_none()).map(|(scenario, _)| &scenario.options))?;

    let count: usize = chains.iter().map(Vec::len).sum();
    let machines = jobs.min(chains.len());
    let folders = machine_folders(&paths.build, machines);
    for folder in &folders {
        fs::create_dir_all(folder)?;
    }
    let logs = paths.build.join("logs");
    fs::create_dir_all(&logs)?;
    if machines > 1 {
        println!(
            "{count} scenarios, {machines} machines at once, in build/machines/1 to {machines}; \
             the lines of each scenario come when it has ended"
        );
    }

    // Whichever machine is free takes the next run of scenarios.
    let queue = Mutex::new(VecDeque::from(chains));
    let results: Mutex<Vec<(String, Outcome)>> = Mutex::new(Vec::new());
    let each = Machine {
        paths,
        built: &built,
        answers: &answers,
        for_all,
        logs: &logs,
        kept: machines > 1,
    };
    std::thread::scope(|scope| {
        for folder in &folders {
            let (each, queue, results) = (&each, &queue, &results);
            scope.spawn(move || {
                loop {
                    let Some(chain) = locked(queue).pop_front() else {
                        break;
                    };
                    let reasons = reasons_to_skip(&chain, each.answers);
                    for (scenario, reason) in chain.iter().zip(reasons) {
                        let outcome = each.run(scenario, reason.as_deref(), folder);
                        locked(results).push((scenario.name.clone(), outcome));
                    }
                }
            });
        }
    });

    let mut results = results.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner());
    results.sort_by(|a, b| a.0.cmp(&b.0));
    let named = |wanted: Outcome| -> Vec<&str> {
        results
            .iter()
            .filter(|(_, outcome)| *outcome == wanted)
            .map(|(name, _)| name.as_str())
            .collect()
    };
    let (passed, failed, skipped) = (named(Outcome::Passed), named(Outcome::Failed), named(Outcome::Skipped));
    println!();
    println!("{} passed, {} failed, {} skipped", passed.len(), failed.len(), skipped.len());
    println!("{}", took(started.elapsed(), machines));
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("failed scenarios: {}", failed.join(", ")).into())
    }
}

/// What QEMU said about something the scenarios ask of it.
struct Answer {
    asked: Asked,
    /// What stands in the way of it on this computer, if anything.
    obstacle: Option<String>,
}

/// Why a scenario cannot run on this computer, if it cannot: what stands in
/// the way of the first thing it asks for that QEMU does not give.
fn reason_to_skip<'a>(options: &ScriptOptions, answers: &'a [Answer]) -> Option<&'a str> {
    options.asked().find_map(|asked| answers.iter().find(|answer| answer.asked == asked)?.obstacle.as_deref())
}

/// The same for each scenario of a chain. One that goes on with the disks or
/// the firmware of the scenario before it cannot run either if that one was
/// skipped: what lies in the folder of the machine then is somebody else's.
fn reasons_to_skip(chain: &[Scenario], answers: &[Answer]) -> Vec<Option<String>> {
    let mut before: Option<&str> = None;
    let mut reasons = Vec::new();
    for scenario in chain {
        let reason = match (reason_to_skip(&scenario.options, answers), before) {
            (Some(reason), _) => Some(reason.to_string()),
            (None, Some(before)) => {
                let what = scenario.options.goes_on_with().unwrap_or("the machine");
                Some(format!("it goes on with {what} of {before}, which was skipped"))
            }
            (None, None) => None,
        };
        before = reason.is_some().then_some(scenario.name.as_str());
        reasons.push(reason);
    }
    reasons
}

/// What every machine needs to run a scenario.
struct Machine<'a> {
    paths: &'a Paths,
    built: &'a Built,
    /// What QEMU said about what the scenarios ask of it.
    answers: &'a [Answer],
    /// What the command line says about every machine.
    for_all: &'a ForAll,
    logs: &'a Path,
    /// Whether the lines of a scenario are kept until it has ended,
    /// because several run at once.
    kept: bool,
}

impl Machine<'_> {
    /// Runs one scenario in the machine whose folder is `folder`, unless
    /// there is a reason to skip it, and prints what it did.
    fn run(&self, scenario: &Scenario, skip: Option<&str>, folder: &Path) -> Outcome {
        let name = &scenario.name;
        if let Some(reason) = skip {
            print_block(&format!("=== {name}: skipped ({reason})\n"));
            return Outcome::Skipped;
        }
        let output = if self.kept { Output::kept() } else { Output::live() };
        if !self.kept {
            println!("=== {name}");
        }
        let result = script::run_in(self.paths, &scenario.path, folder, self.built, self.for_all, &output);
        let _ = fs::copy(folder.join("serial.log"), self.logs.join(format!("{name}.log")));
        let (outcome, last) = match result {
            Ok(()) => (Outcome::Passed, format!("=== {name}: passed")),
            Err(error) => (Outcome::Failed, format!("=== {name}: FAILED: {error}")),
        };
        if self.kept {
            print_block(&format!("=== {name}\n{}{last}\n", output.take()));
        } else {
            println!("{last}");
        }
        outcome
    }
}

/// Prints the lines of a scenario at once, so that those of another one
/// that ends at the same moment do not come between them.
fn print_block(text: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(text.as_bytes());
    let _ = stdout.flush();
}

/// How long the run took, in words.
fn took(time: Duration, machines: usize) -> String {
    let seconds = time.as_secs();
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    let machines = match machines {
        1 => "one machine".to_string(),
        many => format!("{many} machines at once"),
    };
    format!("That took {minutes} min {seconds} s, with {machines}.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scenario(name: &str, keeps_image: bool) -> Scenario {
        let mut options = ScriptOptions::default();
        options.disk.keep_image = keeps_image;
        Scenario { name: name.into(), path: PathBuf::new(), options }
    }

    fn names(chains: &[Vec<Scenario>]) -> Vec<Vec<&str>> {
        chains
            .iter()
            .map(|chain| chain.iter().map(|scenario| scenario.name.as_str()).collect())
            .collect()
    }

    #[test]
    fn a_part_is_read_as_its_number_and_how_many_there_are() {
        assert_eq!(Part::parse("2/6").unwrap(), Part { number: 2, of: 6 });
        assert_eq!(Part::parse("1/1").unwrap(), Part { number: 1, of: 1 });
        assert_eq!(Part::parse("6/6").unwrap(), Part { number: 6, of: 6 });
        for wrong in ["0/6", "7/6", "2", "2/", "/6", "two/6", "2/six", "2/0", "-1/6", ""] {
            assert!(Part::parse(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn the_parts_take_every_chain_once() {
        for of in 1..=8 {
            for count in 0..40 {
                for index in 0..count {
                    let holding: Vec<usize> = (1..=of)
                        .filter(|&number| Part { number, of }.holds(index))
                        .collect();
                    assert_eq!(holding, [index % of + 1], "chain {index} of {count} in {of} parts");
                }
            }
        }
    }

    #[test]
    fn a_scenario_that_keeps_the_image_stays_with_the_one_before_it() {
        let made = chains(vec![
            scenario("a", false),
            scenario("b", true),
            scenario("c", true),
            scenario("d", false),
            scenario("e", false),
            scenario("f", true),
        ]);
        assert_eq!(names(&made), [vec!["a", "b", "c"], vec!["d"], vec!["e", "f"]]);
        // With nothing before it, it begins a chain of its own.
        let made = chains(vec![scenario("a-2", true), scenario("b", false)]);
        assert_eq!(names(&made), [vec!["a-2"], vec!["b"]]);
        // The same goes for the variables of the firmware alone.
        let mut switched_on_again = scenario("a-2", false);
        switched_on_again.options.config.firmware.keep_variables = true;
        let made = chains(vec![scenario("a", false), switched_on_again, scenario("b", false)]);
        assert_eq!(names(&made), [vec!["a", "a-2"], vec!["b"]]);
        assert!(chains(Vec::new()).is_empty());
    }

    #[test]
    fn a_scenario_brings_those_along_whose_disks_it_goes_on_with() {
        let run = |filters: &[&str]| {
            let all = [("disk", false), ("disk-2", true), ("disk-3", true), ("k-old", false), ("m2", false)];
            let scenarios = all.map(|(name, keeps_image)| scenario(name, keeps_image));
            let filters: Vec<String> = filters.iter().map(|filter| filter.to_string()).collect();
            let chosen = chosen(chains(scenarios.into()), &filters);
            chosen.into_iter().flatten().map(|scenario| scenario.name).collect::<Vec<_>>()
        };
        assert_eq!(run(&[]), ["disk", "disk-2", "disk-3", "k-old", "m2"]);
        assert_eq!(run(&["disk-2"]), ["disk", "disk-2"]);
        // "k-" is in "disk-2" as well.
        assert_eq!(run(&["k-"]), ["disk", "disk-2", "disk-3", "k-old"]);
        assert_eq!(run(&["old", "m2"]), ["k-old", "m2"]);
        assert!(run(&["none"]).is_empty());
    }

    /// The scenarios as they are: each can be read, each is in exactly one
    /// of six parts, and the chains of `option keep-image` stay whole.
    #[test]
    fn the_scenarios_of_the_repository_fall_into_parts() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/scenarios");
        let mut scenarios = Vec::new();
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|extension| extension == "txt") {
                let options = script::options(&path).unwrap();
                let name = path.file_stem().unwrap().to_string_lossy().into_owned();
                scenarios.push(Scenario { name, path, options });
            }
        }
        scenarios.sort_by(|a, b| a.name.cmp(&b.name));
        let all: Vec<String> = scenarios.iter().map(|scenario| scenario.name.clone()).collect();
        let keeping: Vec<String> = scenarios
            .iter()
            .filter(|scenario| scenario.goes_on())
            .map(|scenario| scenario.name.clone())
            .collect();
        assert!(all.len() > 100, "{} scenarios", all.len());
        assert!(!keeping.is_empty());
        let made = chains(scenarios);
        // Whoever goes on with the variables of a firmware has that firmware.
        for pair in made.iter().flat_map(|chain| chain.windows(2)) {
            let [before, after] = [&pair[0], &pair[1]].map(|scenario| &scenario.options.config.firmware);
            assert!(!after.keep_variables || after.secure_boot == before.secure_boot, "{}", pair[1].name);
            // And whoever goes on with the disks names none that the one
            // before it does not have: what lies in the folder of the machine
            // under that name is somebody else's.
            let [before, after] = [&pair[0], &pair[1]].map(|scenario| &scenario.options);
            let has_image = |options: &ScriptOptions| options.config.disks.media.has_disk_image();
            let known = before.disk.targets.starts_with(&after.disk.targets) && (has_image(before) || !has_image(after));
            assert!(!after.disk.keep_image || known, "{} keeps a disk that {} has not", pair[1].name, pair[0].name);
        }
        let mut seen: Vec<(String, usize)> = Vec::new();
        for (index, chain) in made.iter().enumerate() {
            let parts: Vec<usize> = (1..=6).filter(|&number| Part { number, of: 6 }.holds(index)).collect();
            assert_eq!(parts.len(), 1);
            for scenario in chain {
                seen.push((scenario.name.clone(), parts[0]));
            }
        }
        let names: Vec<String> = seen.iter().map(|(name, _)| name.clone()).collect();
        assert_eq!(names, all, "every scenario once, in the order of names");
        // Each one that keeps an image is in the part of the one before it.
        for name in &keeping {
            let at = seen.iter().position(|(known, _)| known == name).unwrap();
            assert!(at > 0, "{name} has nothing before it");
            assert_eq!(seen[at].1, seen[at - 1].1, "{name} is not in the part of {}", seen[at - 1].0);
        }
    }

    #[test]
    fn one_machine_runs_in_the_build_folder_and_more_in_folders_of_their_own() {
        let build = Path::new("build");
        assert_eq!(machine_folders(build, 1), [PathBuf::from("build")]);
        assert_eq!(
            machine_folders(build, 3),
            [
                build.join("machines").join("1"),
                build.join("machines").join("2"),
                build.join("machines").join("3")
            ]
        );
    }

    #[test]
    fn the_number_of_machines_follows_the_processors() {
        assert_eq!(jobs_for(1), 1);
        assert_eq!(jobs_for(4), 1);
        assert_eq!(jobs_for(8), 2);
        assert_eq!(jobs_for(24), 6);
        assert_eq!(jobs_for(128), MOST_JOBS);
        assert_eq!(parse_jobs("3").unwrap(), 3);
        assert_eq!(parse_jobs("12").unwrap(), 12);
        for wrong in ["0", "-1", "three", ""] {
            assert!(parse_jobs(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_scenario_is_skipped_for_the_first_thing_qemu_does_not_give() {
        let asked = |script: &str| script::options_of(script).unwrap();
        let x2apic = qemu::NEEDS.iter().find(|need| need.name == "x2apic");
        assert!(x2apic.is_some());
        let answer = |accel: &str, need: Option<&'static Need>, obstacle: Option<&str>| {
            Answer { asked: Asked::Qemu(accel.into(), need), obstacle: obstacle.map(String::from) }
        };
        let answers = [
            answer("tcg", None, None),
            answer("tcg", x2apic, Some("too old")),
            answer("whpx", None, Some("no hypervisor")),
            answer("whpx", x2apic, Some("no hypervisor either")),
        ];
        for (script, reason) in [
            ("sleep 5\n", None),
            ("option needs x2apic\n", Some("too old")),
            ("option accel whpx\n", Some("no hypervisor")),
            ("option needs x2apic\noption accel whpx\n", Some("no hypervisor")),
        ] {
            assert_eq!(reason_to_skip(&asked(script), &answers), reason, "{script:?}");
        }
        // What goes on with the disks of a skipped one is skipped too.
        let chain = |scripts: &[&str]| -> Vec<Option<String>> {
            let scenarios = ["a", "a-2", "a-3"].iter().zip(scripts);
            let chain: Vec<Scenario> = scenarios
                .map(|(name, script)| Scenario { name: (*name).into(), path: PathBuf::new(), options: asked(script) })
                .collect();
            reasons_to_skip(&chain, &answers)
        };
        assert_eq!(
            chain(&["option needs x2apic\n", "option keep-image\n", "option keep-image\n"]),
            [
                Some("too old".to_string()),
                Some("it goes on with the disks of a, which was skipped".into()),
                Some("it goes on with the disks of a-2, which was skipped".into())
            ]
        );
        assert_eq!(
            chain(&["sleep 5\n", "option keep-image\noption needs x2apic\n"]),
            [None, Some("too old".to_string())]
        );
        assert_eq!(chain(&["sleep 5\n", "option keep-image\n"]), [None, None]);
        assert_eq!(
            chain(&["option needs x2apic\n", "option keep-firmware\n"])[1].as_deref(),
            Some("it goes on with the firmware of a, which was skipped")
        );
    }

    #[test]
    fn a_set_of_features_has_one_name_whatever_its_order() {
        assert_eq!(features_name(None), ("plain".to_string(), None));
        assert_eq!(features_name(Some("")), ("plain".to_string(), None));
        let wanted = ("start-windows+test-mirror".to_string(), Some("start-windows,test-mirror".to_string()));
        assert_eq!(features_name(Some("test-mirror,start-windows")), wanted);
        assert_eq!(features_name(Some(" start-windows , test-mirror,test-mirror")), wanted);
    }

    #[test]
    fn kept_lines_wait_for_the_end_of_the_scenario() {
        let output = Output::kept();
        output.line("[   0.00s] wait-serial ...");
        output.clone().line("            lab: DHCP: gave ...");
        assert_eq!(output.take(), "[   0.00s] wait-serial ...\n            lab: DHCP: gave ...\n");
        assert_eq!(output.take(), "");
        assert_eq!(Output::live().take(), "");
    }

    #[test]
    fn the_time_of_a_run_is_said_in_minutes_and_seconds() {
        assert_eq!(took(Duration::from_secs(712), 6), "That took 11 min 52 s, with 6 machines at once.");
        assert_eq!(took(Duration::from_secs(59), 1), "That took 0 min 59 s, with one machine.");
    }
}
