//! What is in a logical unit of a storage device: nothing, or a medium, and which one.
//!
//! A card reader stays where it is while its cards come and go, and nobody but the reader
//! says so. It says it once, to whichever command comes next ("medium may have changed"), or
//! as long as a slot is empty ("no medium"). Whoever sends that command by itself once more
//! after the first of the two writes what was meant for one card to another.
//!
//! So a unit counts its media here. What the driver makes of a medium, a disk in the list of
//! the disks, keeps the number that the medium had, and is about that one and no other: when
//! the count has gone on the disk is gone, as if the device had been pulled out. The same card
//! that was put back is another medium as well. Somebody may have written to it elsewhere
//! meanwhile, and nothing on it says so.
//!
//! What to do next is decided here too ([`Unit::due`]), apart from how it is done.

use crate::scsi::Sense;

/// How long to wait until the unit is asked again whether it has a medium: soon as long as
/// there is none, for somebody may be waiting for that, and less often otherwise.
const EMPTY_MS: u64 = 1_000;
const FULL_MS: u64 = 2_000;

/// How soon a unit is looked into again: at once, but for one that says of the same medium again and
/// again that it was changed, as soon as anybody reads from it. Something is wrong with that one,
/// and every time costs a disk, tasks and lines in the log.
const SHORTEST_PAUSE_MS: u64 = 1_000;
const LONGEST_PAUSE_MS: u64 = 64_000;

/// What the driver has made of the medium that is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    /// There is none, or nobody has looked at it yet.
    Unknown,
    /// It is a disk of the system.
    Disk,
    /// Nothing can be done with it.
    None,
}

/// What there is to do about a unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Nothing, until it was asked again.
    Wait,
    /// The disk that was made of its medium is gone.
    Lost,
    /// A medium is there that nobody has looked at.
    Look,
}

/// A logical unit of a storage device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    /// How often its medium was another one, or may have been.
    number: u32,
    /// The device has said that a medium is there, and since then nothing else.
    has_medium: bool,
    /// The medium can be taken out: the device says so of itself, as sticks do too, or there was
    /// none at some moment.
    is_removable: bool,
    /// What the driver has made of the medium with the number `known`.
    used_as: Use,
    known: u32,
}

impl Unit {
    pub const fn new() -> Self {
        Self { number: 0, has_medium: false, is_removable: false, used_as: Use::Unknown, known: 0 }
    }

    /// Notes whether the medium can be taken out, which the device says when it is asked what
    /// it is. Where there was none once it can, whatever is said later: a case that disks are
    /// put into may call every one of them fixed.
    pub fn set_removable(&mut self, is_removable: bool) {
        self.is_removable |= is_removable;
    }

    /// Whether the medium can be taken out: then the unit has to be asked now and then
    /// whether it is still there.
    pub fn is_removable(&self) -> bool {
        self.is_removable
    }

    /// The number of its medium. While this stays the same it is the same medium.
    pub fn number(&self) -> u32 {
        self.number
    }

    pub fn has_medium(&self) -> bool {
        self.has_medium
    }

    /// The device has said that it is ready.
    pub fn is_ready(&mut self) {
        self.has_medium = true;
    }

    /// The device has said that it is ready, and that it has no sectors: some readers say
    /// that of an empty slot.
    pub fn has_no_sectors(&mut self) {
        self.has_medium = false;
    }

    /// The device has said why a command has failed. Returns whether the command is to be
    /// sent once more, because something has happened to the device that says nothing about
    /// its medium.
    pub fn hear(&mut self, why: &Sense) -> bool {
        if why.is_no_medium() {
            self.number += u32::from(self.has_medium);
            self.has_medium = false;
            // Whatever it has said of itself: somebody may put one in.
            self.is_removable = true;
            return false;
        }
        // Disks in a case of their own say this of a medium that nobody can take out, when they
        // have been asleep.
        if why.is_medium_changed() && self.is_removable {
            self.number += 1;
            return false;
        }
        why.is_unit_attention()
    }

    /// What there is to do now. To be asked again until it is nothing.
    pub fn due(&mut self) -> Next {
        if self.known != self.number {
            self.known = self.number;
            if core::mem::replace(&mut self.used_as, Use::Unknown) == Use::Disk {
                return Next::Lost;
            }
        }
        if self.used_as == Use::Unknown && self.has_medium { Next::Look } else { Next::Wait }
    }

    /// The medium with this number is a disk now. If it is not there any more by now,
    /// [`Self::due`] says so.
    pub fn is_disk(&mut self, number: u32) {
        (self.known, self.used_as) = (number, Use::Disk);
    }

    /// Nothing can be done with the medium that is there. Nobody looks at it again. If the
    /// device has not even said that there is one, it is looked at as soon as it does: a card
    /// that the reader cannot get to work is no medium to it, and the reader may not say that it
    /// was taken out.
    pub fn is_of_no_use(&mut self) {
        (self.known, self.used_as) = (self.number, if self.has_medium { Use::None } else { Use::Unknown });
    }

    /// How many milliseconds may go by until it is asked again. `None` if there is nothing to
    /// ask.
    pub fn rests_ms(&self) -> Option<u64> {
        self.is_removable.then_some(if self.has_medium { FULL_MS } else { EMPTY_MS })
    }
}

impl Default for Unit {
    fn default() -> Self {
        Self::new()
    }
}

/// How often a unit is looked into. Twice in a row the pause between is short, and then longer each
/// time, until a medium has stayed for a while.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pace {
    /// When that was done last, in milliseconds since any moment, and how long to wait after it.
    last_ms: Option<u64>,
    pause_ms: u64,
}

impl Pace {
    /// For how many milliseconds nobody is to look into the unit yet.
    pub fn left_ms(&self, now_ms: u64) -> u64 {
        self.last_ms.map_or(0, |last| (last + self.pause_ms).saturating_sub(now_ms))
    }

    /// Somebody looks into it now.
    pub fn looks(&mut self, now_ms: u64) {
        let is_soon = self.last_ms.is_some_and(|last| now_ms.saturating_sub(last) <= 2 * self.pause_ms);
        self.pause_ms = if is_soon { (2 * self.pause_ms).min(LONGEST_PAUSE_MS) } else { SHORTEST_PAUSE_MS };
        self.last_ms = Some(now_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sense(key: u8, code: u8) -> Sense {
        Sense { key, code, qualifier: 0 }
    }

    /// A slot of a card reader.
    fn slot() -> Unit {
        let mut unit = Unit::new();
        unit.set_removable(true);
        unit
    }

    /// One with a card that is a disk by now, and the number of the card.
    fn in_use() -> (Unit, u32) {
        let mut unit = slot();
        unit.is_ready();
        assert_eq!(unit.due(), Next::Look);
        let number = unit.number();
        unit.is_disk(number);
        assert_eq!(unit.due(), Next::Wait);
        (unit, number)
    }

    #[test]
    fn an_empty_slot_waits_for_a_card() {
        let mut unit = slot();
        for _ in 0..3 {
            assert!(!unit.hear(&sense(2, 0x3A)));
            assert_eq!((unit.due(), unit.rests_ms()), (Next::Wait, Some(EMPTY_MS)));
        }
        // It is put in, which the reader says first.
        assert!(!unit.hear(&sense(6, 0x28)));
        assert_eq!(unit.due(), Next::Wait);
        unit.is_ready();
        assert_eq!(unit.due(), Next::Look);
        unit.is_disk(unit.number());
        assert_eq!((unit.due(), unit.rests_ms()), (Next::Wait, Some(FULL_MS)));
    }

    #[test]
    fn a_card_that_was_taken_out_never_comes_back() {
        let (mut unit, number) = in_use();
        assert!(!unit.hear(&sense(2, 0x3A)));
        assert!(unit.number() != number && !unit.has_medium());
        assert_eq!((unit.due(), unit.due()), (Next::Lost, Next::Wait));
        // It is put back, and the reader has nothing more to say about that than that it is ready.
        let empty = unit.number();
        assert!(!unit.hear(&sense(2, 0x3A)));
        assert_eq!(unit.number(), empty);
        unit.is_ready();
        assert_eq!(unit.due(), Next::Look);
    }

    #[test]
    fn a_card_that_was_changed_is_another_one() {
        let (mut unit, number) = in_use();
        // Between two commands: the reader says that there is a medium, and that it was changed.
        assert!(!unit.hear(&sense(6, 0x28)));
        assert_ne!(unit.number(), number);
        assert_eq!(unit.due(), Next::Lost);
        assert_eq!(unit.due(), Next::Look);
        let second = unit.number();
        // Again, while it is looked at.
        assert!(!unit.hear(&sense(6, 0x28)));
        unit.is_disk(second);
        assert_eq!(unit.due(), Next::Lost);
        assert_eq!(unit.due(), Next::Look);
    }

    #[test]
    fn what_is_of_no_use_is_looked_at_once() {
        let mut unit = slot();
        unit.is_ready();
        assert_eq!(unit.due(), Next::Look);
        unit.is_of_no_use();
        unit.is_ready();
        assert_eq!(unit.due(), Next::Wait);
        assert!(!unit.hear(&sense(6, 0x28)));
        assert_eq!(unit.due(), Next::Look);
        // One that the reader cannot get to work is asked again and again, and so is what is put in
        // for it, whether the reader says that it is another one or not.
        let mut broken = slot();
        assert!(!broken.hear(&sense(3, 0x30)));
        broken.is_of_no_use();
        assert_eq!((broken.due(), broken.rests_ms()), (Next::Wait, Some(EMPTY_MS)));
        broken.is_ready();
        assert_eq!(broken.due(), Next::Look);
        // An empty slot that says it was ready is asked again and again.
        unit.has_no_sectors();
        assert_eq!((unit.due(), unit.rests_ms()), (Next::Wait, Some(EMPTY_MS)));
        unit.is_ready();
        assert_eq!(unit.due(), Next::Look);
    }

    #[test]
    fn what_says_nothing_about_the_medium_is_no_reason() {
        let (mut unit, number) = in_use();
        // The device was reset; its settings are others; a sector is damaged; it is write-protected.
        assert!(unit.hear(&sense(6, 0x29)) && unit.hear(&sense(6, 0x2A)));
        assert!(!unit.hear(&sense(3, 0x11)) && !unit.hear(&sense(7, 0x27)));
        assert_eq!((unit.number(), unit.due()), (number, Next::Wait));

        // A disk in a case: nobody takes its medium out, and nobody asks it about that.
        let mut disk = Unit::new();
        disk.is_ready();
        disk.is_disk(disk.number());
        assert!(disk.hear(&sense(6, 0x28)));
        assert_eq!((disk.due(), disk.rests_ms()), (Next::Wait, None));
        // If it says that there is none, that is so.
        assert!(!disk.hear(&sense(2, 0x3A)));
        assert_eq!((disk.due(), disk.rests_ms()), (Next::Lost, Some(EMPTY_MS)));
        // From then on somebody has to ask, also after the next one was put in and called fixed.
        disk.is_ready();
        disk.set_removable(false);
        disk.is_disk(disk.number());
        assert_eq!((disk.due(), disk.rests_ms()), (Next::Wait, Some(FULL_MS)));
        assert!(!disk.hear(&sense(6, 0x28)));
        assert_eq!(disk.due(), Next::Lost);
    }

    #[test]
    fn a_unit_without_rest_is_looked_into_less_and_less() {
        let mut pace = Pace::default();
        assert_eq!(pace.left_ms(5), 0, "the first card is not kept waiting");
        let mut now = 5;
        let mut pauses = Vec::new();
        for _ in 0..9 {
            pace.looks(now);
            pauses.push(pace.left_ms(now));
            now += pace.left_ms(now);
            assert_eq!(pace.left_ms(now), 0);
        }
        assert_eq!(pauses, [1_000, 2_000, 4_000, 8_000, 16_000, 32_000, 64_000, 64_000, 64_000]);
        // One that has stayed for a while is a card like any other, and so is the next.
        now += 70_000;
        pace.looks(now);
        assert_eq!((pace.left_ms(now), pace.left_ms(now + 400), pace.left_ms(now + 3_000)), (1_000, 600, 0));
    }
}
