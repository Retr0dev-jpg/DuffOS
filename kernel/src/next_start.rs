//! What the next start is to do, for whoever asks here.
//!
//! Who does what, and why it holds for one start only, is in [`duffos_boot::next`]. Here
//! it is written down where the one who does it looks: in the boot record for the boot
//! manager, in a file for the next kernel where there is none, and in a variable for the
//! firmware ([`ask`]).
//!
//! There is one wish at a time. Another one takes its place, so nobody gets into the
//! settings of the computer first and into safe mode afterwards. What was asked for is
//! known here for as long as the system runs ([`asked`]): neither the disk nor the
//! firmware is asked for it again.
//!
//! The boot record belongs to others as well: a start that has proved itself is noted there
//! ([`crate::proof`]), and an update is entered by a program. Each of them claims the
//! partition for as long as it reads the record and writes it again, so none of them writes
//! over what another one has just written.

use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicU32, Ordering};

use duffos_abi::boot;
use duffos_boot::next::{self, NextStart, WhyNot, Ways};
use duffos_boot::record::Once;
use duffos_boot::variables::OS_INDICATIONS;
use duffos_boot::volume;
use duffos_desk::notices::Kind;
use duffos_fs::{FileSystem, FsError};
use duffos_lang::{Say, Speaker, say, tr};

use crate::boot::origin::{self, LeftOver};
use crate::esp::{self, NoEsp, Place};
use crate::gui::desktop::{self, Notification};
use crate::klog::{log_info, log_ok, log_warn};
use crate::start::Handoff;
use crate::sync::{InitCell, Mutex};
use crate::time::Deadline;
use crate::{VERSION, firmware, proof, task};

/// How long somebody who asks waits for a program that uses the partition, and how often it
/// is tried meanwhile. What the system does there itself is over sooner.
const PATIENCE_MS: u64 = 2_000;
const AGAIN_MS: u64 = 50;

/// Who there is to do something. Nobody changes that while the system runs.
static WAYS: InitCell<Ways> = InitCell::new();
/// For whoever changes [`ASKED`].
static ASKING: Mutex<()> = Mutex::new("next-start", ());
/// The number of what was asked for.
static ASKED: AtomicU32 = AtomicU32::new(boot::NEXT_NOTHING);

/// Why the next start will not do it.
pub enum Failure {
    Not(WhyNot),
    /// The boot record is not one that can be used.
    Record,
    Esp(NoEsp),
    Firmware(firmware::Failure),
}

impl Say for Failure {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Failure::Not(why) => why.say(to),
            Failure::Record => say!(to, "the boot record cannot be read; the next start asks what is to be done"),
            Failure::Esp(why) => why.say(to),
            Failure::Firmware(failure) => failure.say(to),
        }
    }
}

/// For the log.
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl From<firmware::Failure> for Failure {
    fn from(failure: firmware::Failure) -> Self {
        Failure::Firmware(failure)
    }
}

/// Finds out who there is to do something. Once the disks are there.
pub fn start(handoff: &Handoff) {
    let Some(start) = origin::start() else {
        return;
    };
    let ways = Ways {
        manager: start.options.manager,
        live: handoff.live_image.is_some(),
        partition: esp::place().is_some(),
        settings: start.has_settings && firmware::has_variables(),
    };
    if start.left_over.is_some() {
        // The firmware could not write there. If it can the next time, nobody waits for that
        // any more.
        match write_down(ways, None) {
            Ok(place) if start.left_over == Some(LeftOver::Unusable) => {
                log_ok!("Put {} on {place} in order: nothing is asked for", origin::NEXT_NAME);
            }
            Ok(place) => log_ok!("Took out what this start was asked for ({} on {place})", origin::NEXT_NAME),
            Err(error) => log_warn!("What this start was asked for — {error}; it stays in {}", origin::NEXT_NAME),
        }
    }
    // By the words of the command `reboot`. Whether there is a version before is said once
    // this start has proved itself.
    let words: Vec<&str> = ways.offers(true).map(NextStart::word).collect();
    if words.is_empty() {
        log_info!("What the next start does: it cannot be asked for anything");
    } else {
        log_info!("What the next start does: it can be asked for {}", words.join(", "));
    }
    // It is the only time.
    let _ = WAYS.set(ways);
}

/// Says that this start was asked for something and did not do it, if that is known from the
/// beginning. The language stands on the volume, so it is said once that is known.
pub fn tell() {
    if origin::start().is_some_and(|start| start.left_over == Some(LeftOver::Wish)) {
        tell_that_it_was_not_done();
    }
}

/// Tells whoever has asked for something why this start is one like any other: whoever starts
/// the kernel could not take the wish out, and did not do it for that reason. The list of the
/// choices needs nothing to be written.
pub fn tell_that_it_was_not_done() {
    desktop::notify_as(Kind::Warning, Notification {
        title: tr("This start is not the one you asked for"),
        text: tr("The computer could not note that it was for one start only, so every start would have been the same. \
                  F8 at the start of the computer shows what there is to choose from."),
    });
}

/// What can be asked for. The version before is there once the boot record was read, some
/// ten seconds after the desktop has come.
pub fn offers() -> impl Iterator<Item = NextStart> {
    let has_before = proof::others().is_some_and(|others| others.before.is_some());
    WAYS.get().into_iter().flat_map(move |ways| ways.offers(has_before))
}

/// What was asked for until now.
pub fn asked() -> Option<NextStart> {
    NextStart::from_number(ASKED.load(Ordering::SeqCst))
}

/// Whether nobody has asked for anything that stands in the boot record, nor is just about
/// to. What is there then is from an earlier start: the firmware keeps its own wish itself,
/// and there are never to be two. For whoever has claimed the partition.
pub fn is_unasked() -> bool {
    let asking = ASKING.try_lock();
    asking.is_some() && asked().and_then(NextStart::once).is_none()
}

fn note(what: Option<NextStart>) {
    ASKED.store(what.map_or(boot::NEXT_NOTHING, NextStart::number), Ordering::SeqCst);
}

/// Has the next start do this; `None` takes back what was asked for. Nothing has changed if
/// that fails, except that the wish before may be gone.
pub fn ask(what: Option<NextStart>) -> Result<(), Failure> {
    let ways = WAYS.get().copied().ok_or(Failure::Esp(NoEsp::NotFound))?;
    if let Some(next) = what {
        ways.check(next).map_err(Failure::Not)?;
    }
    let _asking = ASKING.lock();
    let result = change(ways, what);
    if let Err(error) = &result
        && !matches!(error, Failure::Not(_))
    {
        match what {
            Some(next) => log_warn!("The next start — it cannot be asked for {next}: {error}"),
            None => log_warn!("The next start — what it was asked for cannot be taken back: {error}"),
        }
    }
    result
}

fn change(ways: Ways, what: Option<NextStart>) -> Result<(), Failure> {
    let before = asked();
    let is_for_the_firmware = |next: Option<NextStart>| next == Some(NextStart::Firmware);
    // What somebody else would do is taken back first: never are there two.
    if is_for_the_firmware(before) && !is_for_the_firmware(what) {
        ask_the_firmware(false)?;
        note(None);
        log_ok!("The next start does not go to the settings of the computer any more ({OS_INDICATIONS})");
    }
    if is_for_the_firmware(what) {
        if before.is_some_and(|before| before.once().is_some()) {
            write_down(ways, None)?;
            note(None);
        }
        ask_the_firmware(true)?;
        note(what);
        log_ok!("The next start was asked for {} ({OS_INDICATIONS})", NextStart::Firmware);
        return Ok(());
    }
    if what.is_none() && asked().is_none() {
        return Ok(());
    }
    let place = write_down(ways, what.and_then(NextStart::once))?;
    note(what);
    let file = if ways.manager { "boot record" } else { origin::NEXT_NAME };
    match what {
        Some(next) => log_ok!("The next start was asked for {next} ({file} on {place})"),
        None => log_ok!("The next start is one like any other again ({file} on {place})"),
    }
    Ok(())
}

fn ask_the_firmware(settings: bool) -> Result<(), firmware::Failure> {
    let now = firmware::read(OS_INDICATIONS)?;
    firmware::write(OS_INDICATIONS, &next::indications(now.as_deref(), settings))
}

/// Writes it where the boot manager looks for it, or the next kernel.
fn write_down(ways: Ways, once: Option<Once>) -> Result<Place, Failure> {
    let patience = Deadline::after_ms(PATIENCE_MS);
    loop {
        let written = esp::with_esp(|volume, place| {
            if ways.manager {
                return into_the_record(volume, once).map(|written| written.map(|()| place));
            }
            volume::write_next(volume, once).map(|()| Ok(place))
        });
        match written {
            Err(NoEsp::InUse) if !patience.expired() => task::sleep_ms(AGAIN_MS),
            Err(error) => return Err(Failure::Esp(error)),
            Ok(written) => return written,
        }
    }
}

/// The inner result says whether the record can be used, and has a version before this one if
/// that is what was asked for.
fn into_the_record(volume: &mut dyn FileSystem, once: Option<Once>) -> Result<Result<(), Failure>, FsError> {
    let mut record = match volume::read_record(volume) {
        Ok(record) => record,
        Err(volume::NoRecord::File(error)) if !matches!(error, FsError::NotFound | FsError::Disk(_)) => return Err(error),
        // One in a sector that the disk does not give out any more is as good as none, for
        // the boot manager and for the repair of the start too.
        Err(error) => {
            log_warn!("Boot record — {error}");
            return Ok(Err(Failure::Record));
        }
    };
    if once == Some(Once::Previous) {
        let kernels = volume::kernels(volume)?;
        // This one may be the version before, if it was started for once.
        if record.version_before(&kernels).is_none_or(|before| before.eq_ignore_ascii_case(VERSION)) {
            return Ok(Err(Failure::Not(WhyNot::NoVersion)));
        }
    }
    // Also if it says so already, from a start before: a disk that does not take it now will
    // not let the boot manager take it out either, and then it is not done.
    record.ask_once(once);
    volume::write_record(volume, &record)?;
    Ok(Ok(()))
}

/// The last word before the computer is turned off or restarted.
pub fn stop() {
    if let Some(next) = asked() {
        log_info!("The next start was asked for {next}, and only that one");
    }
}
