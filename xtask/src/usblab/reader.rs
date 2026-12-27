//! A card reader, as "Universal Serial Bus Mass Storage Class, Bulk-Only Transport" and SCSI
//! describe it. QEMU has sticks of its own, but their medium cannot be taken out, and only the
//! machine that starts with one can have it locked.
//!
//! The cards are the further disks of the machine that `option target-disk` has made with the word
//! `card`. What the machine writes goes to their files at once, so that `host-same` and `host-file`
//! find afterwards what has reached which card.
//!
//! The words behind `plug` say what is in the slots, one after the other: the name of a card,
//! `empty`, or `unusable` for a card that is broken, or of a kind that the reader does not know.
//! Without any it has one empty slot. Among them can stand
//!
//! - `locked`: the switches of the cards are on. The reader says so when it is asked (MODE SENSE),
//!   and refuses to write;
//! - `locked-silently`: it does not know that question, and refuses to write nevertheless, also
//!   what a cache would still have to write;
//! - `restless`: it answers everything that is asked about a card, and says of every sector that is
//!   to be read that the card may have been changed.
//!
//! Steps:
//!
//! - `card <name> [in <slot>]`: put this card in, or one that is `unusable`, after taking out the
//!   one that is there. The slots are counted from 1, which is the usual one;
//! - `card <name> [in <slot>] after <n> writes`: the same, as soon as so many further commands to
//!   write to that slot were done. The next command already meets the other card;
//! - `card out [of <slot>]`: take it out;
//! - `lock` and `unlock`: move the switches of all cards, which is noticed like a card that was
//!   changed.
//!
//! After a card was put in, the first command that is about it fails, with "medium may have
//! changed" as the reason; without a card every one fails, with "no medium". With an unusable one
//! every one fails as well, with "incompatible medium", and nothing says before that it is another
//! card. INQUIRY and REQUEST SENSE never fail.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::Result;
use crate::qemu::disk::Lock;

use super::Device;
use super::descriptors::{Answer, BULK, Descriptors, Setup, configuration, device, endpoint, interface_of};

pub const NAME: &str = "card-reader";
const PRODUCT: u16 = 0x20;
const CLASS_STORAGE: u8 = 8;
/// A device that takes SCSI commands over two bulk endpoints.
const SCSI: u8 = 6;
const BULK_ONLY: u8 = 0x50;
const TO_IT: u8 = 0x02;
const FROM_IT: u8 = 0x81;
/// The bytes of a packet, at 480 Mbit/s.
const PACKET: u16 = 512;
const SECTOR: usize = 512;
/// A device can have so many units, and a slot is one.
const MOST_SLOTS: usize = 16;

const COMMAND_BYTES: usize = 31;
const COMMAND_BEGINS: &[u8] = b"USBC";
const STATUS_BEGINS: &[u8] = b"USBS";

/// Why a command fails: the kind of error, and what exactly was wrong.
type Sense = (u8, u8);
const NO_SENSE: Sense = (0, 0);
const NO_MEDIUM: Sense = (2, 0x3A);
const UNUSABLE: Sense = (3, 0x30);
const UNKNOWN_COMMAND: Sense = (5, 0x20);
const OUT_OF_RANGE: Sense = (5, 0x21);
const MEDIUM_CHANGED: Sense = (6, 0x28);
const PROTECTED: Sense = (7, 0x27);

/// A card: a disk of the machine that only this reader has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    pub file: PathBuf,
}

/// What a scenario calls a card that the reader can do nothing with.
const UNUSABLE_CARD: &str = "unusable";

/// A card in its slot.
struct Inserted {
    name: String,
    is_usable: bool,
    /// `None` while the words of a scenario are only tried.
    file: Option<File>,
    sectors: u32,
    /// Whether something was written to it since it was put in.
    is_written_to: bool,
}

/// Another card that is put in later.
struct Exchange {
    card: String,
    /// After so many writes.
    writes: u32,
}

#[derive(Default)]
struct Slot {
    card: Option<Inserted>,
    /// The machine was not told yet that there is another card now.
    is_new: bool,
    /// Why its last command failed.
    sense: Sense,
    exchange: Option<Exchange>,
}

impl Slot {
    /// One into which this card was just put.
    fn with(card: Option<Inserted>) -> Self {
        Self { is_new: card.as_ref().is_some_and(|card| card.is_usable), card, ..Self::default() }
    }
}

/// Where in a command the reader is.
enum Phase {
    /// It waits for one.
    Command,
    /// It has data for the machine, and how the command has ended.
    Give { data: Vec<u8>, status: Status },
    /// It takes the data of a write.
    Take { slot: usize, sector: u32, wanted: usize, data: Vec<u8>, tag: [u8; 4] },
    /// It refuses the endpoint that the data would come from, and then says how the command has ended.
    Refuse(Status),
    Status(Status),
}

/// How a command has ended.
#[derive(Clone, Copy)]
struct Status {
    tag: [u8; 4],
    /// Bytes that the machine wanted to have, and did not get.
    left: u32,
    has_failed: bool,
}

pub struct Reader {
    descriptors: Descriptors,
    cards: Vec<Card>,
    slots: Vec<Slot>,
    lock: Lock,
    is_restless: bool,
    phase: Phase,
    said: Vec<String>,
}

fn described() -> Descriptors {
    let mut interface = interface_of(CLASS_STORAGE, 0, 0, 2);
    (interface[6], interface[7]) = (SCSI, BULK_ONLY);
    let body = [interface, endpoint(TO_IT, BULK, PACKET, 0), endpoint(FROM_IT, BULK, PACKET, 0)].concat();
    Descriptors {
        device: device(PRODUCT, 1),
        configurations: vec![configuration(1, 1, &body)],
        product: "Lab Card Reader",
        texts: Vec::new(),
        report: None,
    }
}

impl Inserted {
    fn open(name: &str, file: &Path) -> Result<Self> {
        let in_words = |error| format!("the card {name}, {}: {error}", file.display());
        let file = OpenOptions::new().read(true).write(true).open(file).map_err(in_words)?;
        let sectors = u32::try_from(file.metadata().map_err(in_words)?.len() / SECTOR as u64)?;
        Ok(Self { file: Some(file), sectors, ..Self::without_file(name) })
    }

    fn without_file(name: &str) -> Self {
        Self { name: name.into(), is_usable: name != UNUSABLE_CARD, file: None, sectors: 0, is_written_to: false }
    }

    /// Whether all of these sectors are there.
    fn has(&self, sector: u32, count: usize) -> bool {
        sector as usize + count <= self.sectors as usize
    }

    fn read(&mut self, sector: u32, count: usize) -> std::io::Result<Vec<u8>> {
        let mut data = vec![0; count * SECTOR];
        if let Some(file) = &mut self.file {
            file.seek(SeekFrom::Start(u64::from(sector) * SECTOR as u64))?;
            file.read_exact(&mut data)?;
        }
        Ok(data)
    }

    fn write(&mut self, sector: u32, data: &[u8]) -> std::io::Result<()> {
        let Some(file) = &mut self.file else {
            return Ok(());
        };
        file.seek(SeekFrom::Start(u64::from(sector) * SECTOR as u64))?;
        file.write_all(data)
    }
}

impl Reader {
    pub fn new() -> Self {
        Self {
            descriptors: described(),
            cards: Vec::new(),
            slots: vec![Slot::default()],
            lock: Lock::Off,
            is_restless: false,
            phase: Phase::Command,
            said: Vec::new(),
        }
    }

    /// The card with this name, to be put in.
    fn card(&self, name: &str) -> Result<Inserted> {
        if self.cards.is_empty() || name == UNUSABLE_CARD {
            return Ok(Inserted::without_file(name));
        }
        let card = self.cards.iter().find(|card| card.name == name).ok_or_else(|| format!("there is no card {name:?}"))?;
        Inserted::open(name, &card.file)
    }

    /// Puts a card into a slot, or takes out the one that is there.
    fn exchange(&mut self, index: usize, name: Option<&str>) -> Result<()> {
        let new = name.map(|name| self.card(name)).transpose()?;
        let slot = &mut self.slots[index];
        let old = slot.card.take();
        self.said.push(match (&new, &old) {
            (Some(new), Some(old)) => format!("slot {}: {} instead of {}", index + 1, new.name, old.name),
            (Some(new), None) => format!("slot {}: {}", index + 1, new.name),
            (None, Some(old)) => format!("slot {}: {} was taken out", index + 1, old.name),
            (None, None) => format!("slot {}: nothing was in it", index + 1),
        });
        *slot = Slot::with(new);
        Ok(())
    }

    /// Whether a command that is about the card in this slot can begin, or why it cannot.
    fn begin(&mut self, slot: usize) -> std::result::Result<&mut Inserted, Sense> {
        let Slot { card, is_new, .. } = &mut self.slots[slot];
        let card = card.as_mut().ok_or(NO_MEDIUM)?;
        if !card.is_usable {
            return Err(UNUSABLE);
        }
        if std::mem::take(is_new) { Err(MEDIUM_CHANGED) } else { Ok(card) }
    }

    /// Carries out a command that is not a write, and returns the data that comes of it.
    fn carry_out(&mut self, slot: usize, block: &[u8]) -> std::result::Result<Vec<u8>, Sense> {
        let sector = u32::from_be_bytes([block[2], block[3], block[4], block[5]]);
        let is_locked = if self.lock == Lock::Off { 0 } else { 0x80 };
        Ok(match block[0] {
            // INQUIRY: a disk whose medium can be taken out.
            0x12 => {
                let mut data = vec![0, 0x80, 4, 2, 31, 0, 0, 0];
                data.extend(format!("{:<8}{:<16}{:<4}", "Lab", format!("Card Reader {}", slot + 1), "1.0").bytes());
                data
            }
            // REQUEST SENSE, which forgets what it has told.
            0x03 => {
                let (key, code) = std::mem::replace(&mut self.slots[slot].sense, NO_SENSE);
                let mut data = vec![0; 18];
                (data[0], data[2], data[7], data[12]) = (0x70, key, 10, code);
                data
            }
            // SYNCHRONIZE CACHE, by a reader that takes it for a write like any other.
            0x35 if self.lock == Lock::Silent => self.begin(slot).and(Err(PROTECTED))?,
            // TEST UNIT READY, START STOP UNIT, PREVENT ALLOW MEDIUM REMOVAL, SYNCHRONIZE CACHE.
            0x00 | 0x1B | 0x1E | 0x35 => self.begin(slot).map(|_| Vec::new())?,
            // READ CAPACITY: the last sector, and how large they are.
            0x25 => {
                let last = self.begin(slot)?.sectors.saturating_sub(1);
                [last.to_be_bytes(), (SECTOR as u32).to_be_bytes()].concat()
            }
            // MODE SENSE in its short and its long form, of which it knows only the front.
            0x1A | 0x5A if self.lock == Lock::Silent => return Err(UNKNOWN_COMMAND),
            0x1A => self.begin(slot).map(|_| vec![3, 0, is_locked, 0])?,
            0x5A => self.begin(slot).map(|_| vec![0, 6, 0, is_locked, 0, 0, 0, 0])?,
            0x28 if self.is_restless => return Err(MEDIUM_CHANGED),
            // READ.
            0x28 => {
                let count = usize::from(u16::from_be_bytes([block[7], block[8]]));
                let card = self.begin(slot)?;
                if !card.has(sector, count) {
                    return Err(OUT_OF_RANGE);
                }
                card.read(sector, count).map_err(|_| OUT_OF_RANGE)?
            }
            _ => return Err(UNKNOWN_COMMAND),
        })
    }

    /// Takes a command, and does it if no data comes with it.
    fn command(&mut self, wrapper: &[u8]) -> Phase {
        let tag = [wrapper[4], wrapper[5], wrapper[6], wrapper[7]];
        let wanted = u32::from_le_bytes([wrapper[8], wrapper[9], wrapper[10], wrapper[11]]);
        let (gives, slot, block) = (wrapper[12] & 0x80 != 0, usize::from(wrapper[13] & 0xF), &wrapper[15..]);
        let failed = Status { tag, left: wanted, has_failed: true };
        let refused = if wanted > 0 && gives { Phase::Refuse(failed) } else { Phase::Status(failed) };
        if slot >= self.slots.len() {
            return refused;
        }
        if wanted > 0 && !gives {
            let sector = u32::from_be_bytes([block[2], block[3], block[4], block[5]]);
            return Phase::Take { slot, sector, wanted: wanted as usize, data: Vec::new(), tag };
        }
        match self.carry_out(slot, block) {
            Ok(mut data) => {
                data.truncate(wanted as usize);
                let status = Status { tag, left: wanted - data.len() as u32, has_failed: false };
                if data.is_empty() { Phase::Status(status) } else { Phase::Give { data, status } }
            }
            Err(sense) => {
                self.slots[slot].sense = sense;
                refused
            }
        }
    }

    /// Writes what has come to the card.
    fn write(&mut self, slot: usize, sector: u32, data: &[u8]) -> std::result::Result<(), Sense> {
        let lock = self.lock;
        let card = self.begin(slot)?;
        let name = card.name.clone();
        if lock != Lock::Off {
            self.said.push(format!("slot {}: a write to {name} is refused", slot + 1));
            return Err(PROTECTED);
        }
        if !card.has(sector, data.len() / SECTOR) {
            return Err(OUT_OF_RANGE);
        }
        card.write(sector, data).map_err(|_| OUT_OF_RANGE)?;
        if !std::mem::replace(&mut card.is_written_to, true) {
            self.said.push(format!("slot {}: the first write to {name}", slot + 1));
        }
        let exchange = self.slots[slot].exchange.as_mut().and_then(|exchange| {
            exchange.writes -= 1;
            (exchange.writes == 0).then(|| exchange.card.clone())
        });
        if let Some(card) = exchange
            && let Err(error) = self.exchange(slot, Some(&card))
        {
            self.said.push(error.to_string());
        }
        Ok(())
    }

    /// The index of the slot that a scenario counts from 1.
    fn slot(&self, number: &str) -> Result<usize> {
        let index = number.parse::<usize>().ok().and_then(|number| number.checked_sub(1));
        index.filter(|index| *index < self.slots.len()).ok_or_else(|| format!("the reader has no slot {number:?}").into())
    }
}

impl Device for Reader {
    fn descriptors(&self) -> &Descriptors {
        &self.descriptors
    }

    fn is_fast(&self) -> bool {
        true
    }

    fn has_cards(&mut self, cards: &[Card]) {
        self.cards = cards.to_vec();
    }

    fn plug(&mut self, words: &[String]) -> Result<()> {
        let mut new = Self { cards: std::mem::take(&mut self.cards), slots: Vec::new(), ..Self::new() };
        for word in words {
            match word.as_str() {
                "locked" => new.lock = Lock::On,
                "locked-silently" => new.lock = Lock::Silent,
                "restless" => new.is_restless = true,
                "empty" => new.slots.push(Slot::default()),
                name if name.starts_with("target") || name == UNUSABLE_CARD => {
                    new.slots.push(Slot::with(Some(new.card(name)?)));
                }
                _ => return Err(format!("{NAME} cannot be plugged in as: {}", words.join(" ")).into()),
            }
        }
        if new.slots.is_empty() {
            new.slots.push(Slot::default());
        }
        if new.slots.len() > MOST_SLOTS {
            return Err(format!("{NAME} has at most {MOST_SLOTS} slots").into());
        }
        *self = new;
        Ok(())
    }

    fn reset(&mut self) {
        self.phase = Phase::Command;
    }

    fn control(&mut self, setup: Setup, _data: &[u8], _said: &mut Vec<String>) -> Answer {
        match setup.what() {
            // The number of the last unit.
            (0xA1, 0xFE) => Answer::Data(vec![self.slots.len() as u8 - 1]),
            // It is to forget the command it is at.
            (0x21, 0xFF) => {
                self.phase = Phase::Command;
                Answer::DONE
            }
            _ => Answer::Stall,
        }
    }

    fn take(&mut self, _endpoint: u8, data: &[u8]) -> Answer {
        match std::mem::replace(&mut self.phase, Phase::Command) {
            Phase::Command if data.len() == COMMAND_BYTES && data.starts_with(COMMAND_BEGINS) => {
                self.phase = self.command(data);
                Answer::DONE
            }
            Phase::Take { slot, sector, wanted, data: mut before, tag } => {
                before.extend(data);
                self.phase = if before.len() < wanted {
                    Phase::Take { slot, sector, wanted, data: before, tag }
                } else {
                    let ended = self.write(slot, sector, &before[..wanted]);
                    if let Err(sense) = ended {
                        self.slots[slot].sense = sense;
                    }
                    let left = if ended.is_ok() { 0 } else { wanted as u32 };
                    Phase::Status(Status { tag, left, has_failed: ended.is_err() })
                };
                Answer::DONE
            }
            _ => Answer::Stall,
        }
    }

    fn give(&mut self, _endpoint: u8, most: usize) -> Answer {
        match std::mem::replace(&mut self.phase, Phase::Command) {
            Phase::Give { mut data, status } => {
                let rest = data.split_off(most.min(data.len()));
                self.phase = if rest.is_empty() { Phase::Status(status) } else { Phase::Give { data: rest, status } };
                Answer::Data(data)
            }
            Phase::Refuse(status) => {
                self.phase = Phase::Status(status);
                Answer::Stall
            }
            Phase::Status(Status { tag, left, has_failed }) => {
                Answer::Data([STATUS_BEGINS, &tag, &left.to_le_bytes(), &[u8::from(has_failed)]].concat())
            }
            // The machine asks before it has sent the command: it is asked again.
            waiting => {
                self.phase = waiting;
                Answer::Nothing
            }
        }
    }

    fn go_on(&mut self, _now: std::time::Instant, said: &mut Vec<String>) {
        said.append(&mut self.said);
    }

    fn order(&mut self, words: &[String]) -> Result<()> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        match words[..] {
            ["card", "out"] => self.exchange(0, None),
            ["card", "out", "of", slot] => self.exchange(self.slot(slot)?, None),
            ["card", name] => self.exchange(0, Some(name)),
            ["card", name, "in", slot] => self.exchange(self.slot(slot)?, Some(name)),
            ["card", name, ref place @ .., "after", writes, "writes"] => {
                let slot = match place {
                    [] => 0,
                    ["in", slot] => self.slot(slot)?,
                    _ => return Err(format!("{NAME} does not know: {}", words.join(" ")).into()),
                };
                let writes: u32 = writes.parse()?;
                if writes == 0 {
                    return Err("a card is changed after one write or more".into());
                }
                // That there is such a card is said now, and not when it is wanted.
                self.card(name)?;
                self.slots[slot].exchange = Some(Exchange { card: name.into(), writes });
                Ok(())
            }
            ["lock"] | ["unlock"] => {
                self.lock = if words[0] == "lock" { Lock::On } else { Lock::Off };
                self.slots.iter_mut().for_each(|slot| slot.is_new = slot.card.is_some());
                Ok(())
            }
            _ => Err(format!("{NAME} does not know: {}", words.join(" ")).into()),
        }
    }

    fn report(&mut self, _now: std::time::Instant) -> Option<Vec<u8>> {
        None
    }

    fn is_at_rest(&self) -> bool {
        self.said.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The files of two cards, which are gone at the end.
    struct Cards(Vec<Card>);

    impl Cards {
        /// Every sector is full of the number of its card.
        fn new(test: &str) -> Self {
            let folder = std::env::temp_dir();
            let card = |number: u8| {
                let name = Target(number).name();
                let file = folder.join(format!("duffos-{}-{test}-{name}.img", std::process::id()));
                std::fs::write(&file, vec![number; 8 * SECTOR]).unwrap();
                Card { name, file }
            };
            Self((1..=2).map(card).collect())
        }

        fn contents(&self, index: usize) -> Vec<u8> {
            std::fs::read(&self.0[index].file).unwrap()
        }
    }

    /// The number of a card in the script.
    struct Target(u8);

    impl Target {
        fn name(&self) -> String {
            if self.0 == 1 { "target".into() } else { format!("target{}", self.0) }
        }
    }

    impl Drop for Cards {
        fn drop(&mut self) {
            self.0.iter().for_each(|card| drop(std::fs::remove_file(&card.file)));
        }
    }

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    fn reader(cards: &Cards, plugged: &str) -> Reader {
        let mut reader = Reader::new();
        reader.has_cards(&cards.0);
        reader.plug(&words(plugged)).unwrap();
        reader
    }

    fn wrapper(slot: u8, block: &[u8], bytes: usize, to_host: bool) -> Vec<u8> {
        let mut wrapper = [b"USBC", &[7, 0, 0, 0][..], &(bytes as u32).to_le_bytes()].concat();
        wrapper.extend([if to_host { 0x80 } else { 0 }, slot, block.len() as u8]);
        wrapper.extend(block);
        wrapper.resize(COMMAND_BYTES, 0);
        wrapper
    }

    /// Whether a command has gone well: what stands in its status.
    fn ended(reader: &mut Reader) -> bool {
        let Answer::Data(status) = reader.give(FROM_IT, 13) else { panic!("no status") };
        assert_eq!((status.len(), &status[..8]), (13, &b"USBS\x07\0\0\0"[..]));
        status[12] == 0
    }

    /// Asks for data, or for nothing with `bytes` zero. `None` for what fails.
    fn ask(reader: &mut Reader, slot: u8, block: &[u8], bytes: usize) -> Option<Vec<u8>> {
        assert_eq!(reader.take(TO_IT, &wrapper(slot, block, bytes, true)), Answer::DONE);
        let mut data = Vec::new();
        if bytes > 0 {
            match reader.give(FROM_IT, bytes) {
                Answer::Data(given) => data = given,
                answer => assert_eq!(answer, Answer::Stall),
            }
        }
        ended(reader).then_some(data)
    }

    fn write(reader: &mut Reader, sector: u8, byte: u8) -> bool {
        let block = [0x2A, 0, 0, 0, 0, sector, 0, 0, 1, 0];
        assert_eq!(reader.take(TO_IT, &wrapper(0, &block, SECTOR, false)), Answer::DONE);
        assert_eq!(reader.take(TO_IT, &[byte; SECTOR]), Answer::DONE);
        ended(reader)
    }

    /// The reason of the last failure.
    fn sense(reader: &mut Reader, slot: u8) -> Sense {
        let data = ask(reader, slot, &[3, 0, 0, 0, 18, 0], 18).unwrap();
        (data[2], data[12])
    }

    const READY: [u8; 6] = [0; 6];
    const MODE: [u8; 6] = [0x1A, 0, 0x3F, 0, 192, 0];

    #[test]
    fn a_new_card_is_told_of_once() {
        let cards = Cards::new("told");
        let mut reader = reader(&cards, "empty");
        assert_eq!(ask(&mut reader, 0, &[0x12, 0, 0, 0, 36, 0], 36).unwrap()[8..24], *b"Lab     Card Rea");
        for _ in 0..2 {
            assert_eq!(ask(&mut reader, 0, &READY, 0), None);
            assert_eq!(sense(&mut reader, 0), NO_MEDIUM);
        }
        reader.order(&words("card target")).unwrap();
        assert_eq!(ask(&mut reader, 0, &READY, 0), None);
        assert_eq!((sense(&mut reader, 0), sense(&mut reader, 0)), (MEDIUM_CHANGED, NO_SENSE));
        assert_eq!(ask(&mut reader, 0, &READY, 0), Some(vec![]));
        assert_eq!(ask(&mut reader, 0, &[0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0], 8), Some(vec![0, 0, 0, 7, 0, 0, 2, 0]));
        assert_eq!(ask(&mut reader, 0, &[0x28, 0, 0, 0, 0, 7, 0, 0, 1, 0], SECTOR), Some(vec![1; SECTOR]));
        assert_eq!(ask(&mut reader, 0, &[0x28, 0, 0, 0, 0, 7, 0, 0, 2, 0], 2 * SECTOR), None);
        assert_eq!(sense(&mut reader, 0), OUT_OF_RANGE);
        reader.order(&words("card out")).unwrap();
        reader.order(&words("card out")).unwrap();
        assert!(reader.order(&words("card target3")).is_err());
        assert_eq!(reader.said, ["slot 1: target", "slot 1: target was taken out", "slot 1: nothing was in it"]);
    }

    #[test]
    fn a_card_is_changed_between_two_writes() {
        let cards = Cards::new("between");
        let mut reader = reader(&cards, "target");
        assert!(!write(&mut reader, 0, 9) && sense(&mut reader, 0) == MEDIUM_CHANGED);
        reader.order(&words("card target2 after 2 writes")).unwrap();
        assert!(write(&mut reader, 0, 9) && write(&mut reader, 1, 9));
        // The next command meets the other card and says so; the one after it is done.
        assert!(!write(&mut reader, 2, 9) && sense(&mut reader, 0) == MEDIUM_CHANGED);
        assert!(cards.contents(1).iter().all(|byte| *byte == 2));
        assert!(write(&mut reader, 2, 9));
        let written = |index: usize| cards.contents(index).iter().filter(|byte| **byte == 9).count();
        assert_eq!((written(0), written(1)), (2 * SECTOR, SECTOR));
        let said = ["slot 1: the first write to target", "slot 1: target2 instead of target", "slot 1: the first write to target2"];
        assert_eq!(reader.said, said);
    }

    #[test]
    fn a_locked_card_is_not_written_to() {
        let cards = Cards::new("locked");
        for (plugged, tells) in [("target locked", true), ("target locked-silently", false)] {
            let mut reader = reader(&cards, plugged);
            assert_eq!(ask(&mut reader, 0, &READY, 0), None);
            assert_eq!(ask(&mut reader, 0, &MODE, 192), tells.then(|| vec![3, 0, 0x80, 0]));
            assert!(!write(&mut reader, 0, 9) && sense(&mut reader, 0) == PROTECTED);
            // Nor what a cache may still have, where the machine cannot know that there is nothing.
            assert_eq!(ask(&mut reader, 0, &[0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0).is_some(), tells);
            assert_eq!(cards.contents(0), [1; 8 * SECTOR]);
        }
        let mut reader = reader(&cards, "target locked");
        reader.order(&words("unlock")).unwrap();
        assert!(ask(&mut reader, 0, &READY, 0).is_none() && ask(&mut reader, 0, &MODE, 192) == Some(vec![3, 0, 0, 0]));
        assert!(write(&mut reader, 0, 9) && cards.contents(0)[0] == 9);
    }

    #[test]
    fn a_card_that_cannot_be_used_is_never_ready() {
        let cards = Cards::new("unusable");
        let mut reader = reader(&cards, "unusable");
        for _ in 0..2 {
            assert_eq!(ask(&mut reader, 0, &READY, 0), None);
            assert_eq!(sense(&mut reader, 0), UNUSABLE);
        }
        assert!(ask(&mut reader, 0, &[0x12, 0, 0, 0, 36, 0], 36).is_some());
        reader.order(&words("card target")).unwrap();
        assert!(ask(&mut reader, 0, &READY, 0).is_none() && sense(&mut reader, 0) == MEDIUM_CHANGED);
        assert!(ask(&mut reader, 0, &READY, 0).is_some());
        reader.order(&words("card unusable")).unwrap();
        assert!(ask(&mut reader, 0, &READY, 0).is_none() && sense(&mut reader, 0) == UNUSABLE);
    }

    #[test]
    fn each_slot_has_its_own_card() {
        let cards = Cards::new("slots");
        let mut reader = reader(&cards, "empty target2");
        let setup = Setup { request_type: 0xA1, request: 0xFE, value: 0, index: 0, length: 1 };
        assert_eq!(reader.control(setup, &[], &mut Vec::new()), Answer::Data(vec![1]));
        assert!(ask(&mut reader, 0, &READY, 0).is_none() && ask(&mut reader, 1, &READY, 0).is_none());
        assert_eq!((sense(&mut reader, 0), sense(&mut reader, 1)), (NO_MEDIUM, MEDIUM_CHANGED));
        assert_eq!(ask(&mut reader, 1, &[0x28, 0, 0, 0, 0, 0, 0, 0, 1, 0], SECTOR), Some(vec![2; SECTOR]));
        reader.order(&words("card out of 2")).unwrap();
        assert!(ask(&mut reader, 1, &READY, 0).is_none() && sense(&mut reader, 1) == NO_MEDIUM);
        // There is no third one.
        assert_eq!(ask(&mut reader, 2, &READY, 0), None);
    }
}
