//! Random numbers: what the kernel collects for them, and the way everybody
//! gets to them.
//!
//! There is one source of random numbers in the system. How numbers are made
//! from what was collected, and what each thing that is collected is worth,
//! is in the crate `duffos-random`, which is tested on the build machine. Here
//! is what only the kernel can collect:
//!
//! 1. The generator that is built into the processor (`RDSEED`, else
//!    `RDRAND`).
//! 2. The generator of the firmware, which is asked while the firmware still
//!    runs ([`add_from_firmware`]).
//! 3. A seed that the last run of the system left in [`SEED_FILE`]. Only a
//!    computer that has neither of the first two gets such a file, so that an
//!    ordinary one writes nothing for this ([`load_seed`], [`stop`]).
//! 4. Timing: the moments at which a port of the board answers, as many as it
//!    takes at the start, and from then on the moment of every tick, of what
//!    the keyboard and the mouse report, and of every frame from the network
//!    ([`stir`]).
//! 5. The date, and the address of the network adapter: no secret, but no two
//!    computers begin with the same.
//!
//! Inside the kernel [`fill`], [`u64`] and [`below`] always answer. Whoever
//! makes something from them that has to stay secret waits first
//! ([`wait_until_ready`]), as the system call does.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use duffos_fs::{FsError, WriteMode};
pub use duffos_random::Event;
use duffos_random::{Numbers, SEED_BYTES, Seed, Source, next_seed, repeats};

use crate::arch::random::Generator;
use crate::arch::{cpu, pit};
use crate::drivers::rtc;
use crate::klog::{log_info, log_ok, log_warn};
use crate::sync::SpinLock;
use crate::{fs, task, time};

/// The seed for the next start, on a computer without a generator. No program
/// is given what is in it.
pub const SEED_FILE: &str = "/System/random seed";
/// The folder it is in, which a volume of an early DuffOS does not have.
const SEED_FOLDER: &str = "/System";

/// What the sources are worth, in bits. `RDSEED`, the firmware and a seed of
/// the last run are taken at their word: they give as much as a seed holds.
/// `RDRAND` is a generator itself, whose own seed has 128 bits: timing has to
/// bring the rest, or `RDRAND` a second answer ([`is_ready`]). Timing is looked
/// at stamp by stamp ([`duffos_random::Timing`]), and what everybody can find
/// out is worth nothing.
const WORTH_RDSEED: u32 = 256;
const WORTH_RDRAND: u32 = 128;
const WORTH_FIRMWARE: u32 = 256;
const WORTH_SEED_FILE: u32 = 256;
const WORTH_NOTHING: u32 = 0;

/// How many of the last moments of each kind of event are kept.
const KEPT: usize = 64;
/// How many time stamps of the board are taken in a row, with nothing locked.
/// Each row is looked at by itself, and its first stamps are not counted.
const ROW: usize = 256;
/// How many rows are taken at the start in any case.
const ROWS_AT_START: usize = 4;
/// How many are taken at most, one after the other, until there is enough. A
/// board that answers nearly evenly is worth a bit in thirty stamps, not in
/// four, so this has room for a good deal less than that. A longer look makes
/// nothing of a machine that repeats itself. A stamp takes about a
/// microsecond, so this ends after some 30 ms.
const MOST_ROWS: usize = 128;
/// A step of a wait, in milliseconds.
const STEP_MS: u64 = 20;

/// Everything that was collected. The lock is held for as long as it takes to
/// make some numbers, which is a few microseconds.
struct Collected {
    numbers: Numbers,
    /// How many of the moments in each of the [`MOMENTS`] were taken out.
    taken: [usize; Event::ALL.len()],
    /// The generator of the processor, if it has one that works.
    processor: Option<Generator>,
    /// The firmware has given numbers.
    firmware: bool,
}

static COLLECTED: SpinLock<Collected> = SpinLock::new(
    "random",
    Collected {
        numbers: Numbers::new(),
        taken: [0; Event::ALL.len()],
        processor: None,
        firmware: false,
    },
);

/// The last moments at which one kind of event happened. Interrupt handlers
/// write here, so there is no lock. What nobody has taken out is written over
/// by what is newer: more than these is not needed at once, once there is
/// enough.
struct Moments {
    stamps: [AtomicU64; KEPT],
    /// How many there were since the start.
    count: AtomicUsize,
}

/// What [`stir`] was told of, for each kind of event at the place of its number.
static MOMENTS: [Moments; Event::ALL.len()] = [const {
    Moments {
        stamps: [const { AtomicU64::new(0) }; KEPT],
        count: AtomicUsize::new(0),
    }
}; Event::ALL.len()];
/// The volume holds a seed for the next start.
static KEEPS_SEED: AtomicBool = AtomicBool::new(false);
/// The log was told that not enough was collected.
static TOLD_SHORT: AtomicBool = AtomicBool::new(false);

/// Notes that something happened now which nobody outside can know the exact
/// moment of. May be called from an interrupt handler.
pub fn stir(event: Event) {
    let moments = &MOMENTS[event as usize];
    let index = moments.count.fetch_add(1, Ordering::Relaxed) % KEPT;
    moments.stamps[index].store(cpu::rdtsc(), Ordering::Relaxed);
    // While something is missing, nothing is written over that was not looked
    // at: somebody may be moving the mouse for just that.
    if index == KEPT - 1
        && TOLD_SHORT.load(Ordering::Relaxed)
        && let Some(mut collected) = COLLECTED.try_lock()
    {
        collected.take_stamps();
    }
}

/// The bytes of eight numbers.
fn bytes_of(numbers: &[u64; 8]) -> [u8; 64] {
    let mut bytes = [0; 64];
    for (room, number) in bytes.as_chunks_mut::<8>().0.iter_mut().zip(numbers) {
        *room = number.to_le_bytes();
    }
    bytes
}

impl Collected {
    /// Takes the moments out that came since the last time.
    fn take_stamps(&mut self) {
        for ((event, moments), taken) in Event::ALL.into_iter().zip(&MOMENTS).zip(&mut self.taken) {
            let end = moments.count.load(Ordering::Relaxed);
            let count = end.wrapping_sub(*taken).min(KEPT);
            let mut stamps = [0; KEPT];
            for (index, stamp) in stamps[..count].iter_mut().enumerate() {
                let place = end.wrapping_sub(count).wrapping_add(index) % KEPT;
                *stamp = moments.stamps[place].load(Ordering::Relaxed);
            }
            self.numbers.add_stamps(event, &stamps[..count]);
            *taken = end;
        }
    }

    /// Asks a generator of the processor. `false` if it gave nothing that can
    /// be used.
    fn ask(&mut self, generator: Generator) -> bool {
        let Some(numbers) = generator.numbers() else {
            return false;
        };
        let worth = match generator {
            _ if repeats(&numbers) => WORTH_NOTHING,
            Generator::RdSeed => WORTH_RDSEED,
            Generator::RdRand => WORTH_RDRAND,
        };
        self.numbers.add(Source::Processor, &bytes_of(&numbers), worth);
        worth != WORTH_NOTHING
    }

    /// Makes everything ready for numbers to be taken: what has come in the
    /// meantime is stirred in, and if it is time for a new seed, the generator
    /// of the processor is asked again.
    fn prepare(&mut self) -> &mut Numbers {
        self.take_stamps();
        if self.numbers.wants_a_seed(time::uptime_ms())
            && let Some(generator) = self.processor
        {
            self.ask(generator);
        }
        &mut self.numbers
    }
}

/// Stirs in what the generator of the firmware gave. Called before the
/// firmware is left.
pub fn add_from_firmware(bytes: &[u8; 64]) {
    let mut numbers = [0; 8];
    for (number, bytes) in numbers.iter_mut().zip(bytes.as_chunks::<8>().0) {
        *number = u64::from_le_bytes(*bytes);
    }
    let works = !repeats(&numbers);
    if !works {
        log_warn!("Random numbers — the generator of the firmware gives the same number again; it is not counted");
    }
    let mut collected = COLLECTED.lock();
    collected.numbers.add(Source::Firmware, bytes, if works { WORTH_FIRMWARE } else { WORTH_NOTHING });
    collected.firmware = works;
}

/// Stirs in something that tells this computer from others and is no secret.
pub fn add_from_machine(bytes: &[u8]) {
    COLLECTED.lock().numbers.add(Source::Machine, bytes, WORTH_NOTHING);
}

/// Takes the moments at which a port of the board answers, a row at a time.
fn time_the_board(rows: usize) {
    for _ in 0..rows {
        let mut stamps = [0; ROW];
        for stamp in &mut stamps {
            pit::read_port_b();
            *stamp = cpu::rdtsc();
        }
        COLLECTED.lock().numbers.add_row(&stamps);
    }
}

/// Goes on taking them until there is enough, or until it has gone on for long
/// enough.
fn time_the_board_until_ready() {
    for _ in 0..MOST_ROWS {
        if is_ready() {
            break;
        }
        time_the_board(1);
    }
}

/// Whether nobody can guess the numbers any more. If something is missing yet
/// and the processor has a generator, it is asked for it: a computer that has
/// `RDRAND` is not left without numbers because its board answers evenly.
fn is_ready() -> bool {
    let mut collected = COLLECTED.lock();
    collected.take_stamps();
    if !collected.numbers.is_ready()
        && let Some(generator) = collected.processor
    {
        collected.ask(generator);
    }
    collected.numbers.is_ready()
}

/// `a`, `a and b`, `a, b and c`.
fn listed(words: &[&str]) -> String {
    match words {
        [] => String::from("nothing"),
        [one] => String::from(*one),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// Collects enough to begin with. Called once, before there is a program.
pub fn start() {
    let mut has_generator = false;
    for generator in Generator::ALL.into_iter().filter(|generator| generator.is_there()) {
        has_generator = true;
        let works = {
            let mut collected = COLLECTED.lock();
            let works = collected.ask(generator);
            if works {
                collected.processor = Some(generator);
            }
            works
        };
        if works {
            break;
        }
        log_warn!(
            "Random numbers — the processor has {} and gives no number with it, or the same one again; it is not counted",
            generator.name()
        );
    }
    if let Ok(now) = rtc::now() {
        let [year_low, year_high] = now.year.to_le_bytes();
        add_from_machine(&[year_low, year_high, now.month, now.day, now.hour, now.minute, now.second]);
    }
    time_the_board(ROWS_AT_START);
    time_the_board_until_ready();

    let (processor, firmware) = {
        let collected = COLLECTED.lock();
        (collected.processor, collected.firmware)
    };
    let of_the_processor = processor.map(|generator| format!("the processor ({})", generator.name()));
    let mut sources = Vec::new();
    sources.extend(of_the_processor.as_deref());
    sources.extend(firmware.then_some("the firmware"));
    sources.push("timing");
    log_ok!(
        "Started random numbers (seeded by {}{})",
        listed(&sources),
        if has_generator { "" } else { "; this processor has no generator of its own" }
    );
    if !is_ready() {
        TOLD_SHORT.store(true, Ordering::Relaxed);
        log_warn!(
            "Random numbers — this computer repeats itself, and not enough was collected yet; programs that ask for some have to wait"
        );
    }
}

/// Says in the log that there is enough now, if it said before that there is
/// not.
fn tell_if_ready() {
    if TOLD_SHORT.load(Ordering::Relaxed) && is_ready() && TOLD_SHORT.swap(false, Ordering::Relaxed) {
        log_info!("Enough has been collected for random numbers now, {} ms after the start", time::uptime_ms());
    }
}

/// Reads the seed that the last run has left. `None` if there is none, or if
/// what there is was cut short.
fn read_seed() -> Result<Option<Seed>, FsError> {
    // One byte more than a seed has shows a file that is none.
    let mut bytes = [0; SEED_BYTES + 1];
    let count = match fs::read_at(SEED_FILE, 0, &mut bytes) {
        Ok(count) => count,
        Err(FsError::NotFound) => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut seed = [0; SEED_BYTES];
    seed.copy_from_slice(&bytes[..SEED_BYTES]);
    Ok((count == SEED_BYTES && seed != [0; SEED_BYTES]).then_some(seed))
}

/// Puts a seed in the place of the one that is there. Once this has answered,
/// the new one is on the disk and not only on its way there: if the power goes
/// then, the next start does not begin with the old one.
fn write_seed(seed: &Seed) -> Result<(), FsError> {
    match fs::create_dir(SEED_FOLDER) {
        Ok(()) | Err(FsError::AlreadyExists) => {}
        Err(error) => return Err(error),
    }
    fs::write(SEED_FILE, seed, WriteMode::Replace)?;
    fs::sync(SEED_FILE)
}

/// Stirs in the seed that the last run has left on the volume, and puts
/// another in its place. Does nothing on a computer that has a generator.
///
/// A seed is used once: two starts from the same one would have too much in
/// common. So it only counts once another has taken its place. A file is only
/// written with numbers nobody can guess, so one that is there is worth a
/// whole seed. (A copy of the volume in another computer begins with the same
/// one; what tells the two apart is the timing.)
pub fn load_seed() {
    {
        let collected = COLLECTED.lock();
        if collected.processor.is_some() || collected.firmware {
            return;
        }
    }
    if !fs::is_mounted() {
        return;
    }
    let old = match read_seed() {
        Ok(old) => old,
        Err(error) => {
            log_warn!("Random seed — {SEED_FILE} cannot be read ({error}); the start is made without it");
            return;
        }
    };
    if old.is_none() && !is_ready() {
        // Nothing worth keeping yet; the shutdown may have something.
        KEEPS_SEED.store(true, Ordering::Relaxed);
        log_info!("There is no random seed of an earlier run; the shutdown leaves one if enough was collected by then");
        return;
    }
    let mut seed = [0; SEED_BYTES];
    fill(&mut seed);
    if let Some(old) = &old {
        seed = next_seed(old, &seed);
    }
    let written = write_seed(&seed);
    if let Some(old) = &old {
        let worth = if written.is_ok() { WORTH_SEED_FILE } else { WORTH_NOTHING };
        let mut collected = COLLECTED.lock();
        collected.numbers.add(Source::SeedFile, old, worth);
        // What is handed out from now on is made from it, also if timing had
        // been taken for enough before.
        collected.numbers.renew();
    }
    match (written, old) {
        (Ok(()), Some(_)) => {
            log_ok!("Read the random seed of the last run ({SEED_FILE}; a new one has taken its place)");
        }
        (Ok(()), None) => log_ok!("Wrote a random seed for the next start ({SEED_FILE})"),
        (Err(error), Some(_)) => log_warn!(
            "Random seed — no new one can be written to {SEED_FILE} ({error}); the one of the last run is not counted"
        ),
        (Err(error), None) => log_warn!("Random seed — {SEED_FILE} cannot be written ({error})"),
    }
    KEEPS_SEED.store(written.is_ok(), Ordering::Relaxed);
    tell_if_ready();
}

/// Leaves a seed for the next start, where one is kept. For the shutdown,
/// while the volume is still there.
pub fn stop() {
    let keeps_seed = KEEPS_SEED.load(Ordering::Relaxed);
    if keeps_seed {
        time_the_board_until_ready();
    }
    if keeps_seed && is_ready() {
        let mut seed = [0; SEED_BYTES];
        fill(&mut seed);
        match write_seed(&seed) {
            Ok(()) => {
                log_ok!("Stopped random numbers (a seed for the next start is in {SEED_FILE})");
                return;
            }
            Err(error) => {
                log_warn!("Random seed — {SEED_FILE} cannot be written ({error}); the next start uses what is there");
            }
        }
    }
    log_ok!("Stopped random numbers");
}

/// Waits until nobody can guess the numbers any more, `timeout_ms` at the
/// longest, and collects meanwhile. `stop` says when the caller is being
/// ended. Answers whether it is so.
pub fn wait_until_ready(timeout_ms: u64, stop: &dyn Fn() -> bool) -> bool {
    let end = time::uptime_ms().saturating_add(timeout_ms);
    while !is_ready() {
        if stop() || time::uptime_ms() >= end {
            return false;
        }
        time_the_board(1);
        task::wait_timeout(STEP_MS);
    }
    tell_if_ready();
    true
}

/// Fills `out` with random numbers.
pub fn fill(out: &mut [u8]) {
    COLLECTED.lock().prepare().fill(out, time::uptime_ms());
}

/// A random number.
pub fn u64() -> u64 {
    COLLECTED.lock().prepare().number(time::uptime_ms())
}

/// A random number below `limit`, each as likely as the others.
pub fn below(limit: u64) -> u64 {
    COLLECTED.lock().prepare().below(limit, time::uptime_ms())
}
