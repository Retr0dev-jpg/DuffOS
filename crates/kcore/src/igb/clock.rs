//! The clock of the chip that drives the cable, in an I210 or I211 that has no
//! memory of its own for its settings.
//!
//! After the power comes on this clock (Intel calls it the PLL) runs at a wrong
//! speed now and then, and such an adapter never gets a link. Intel's way out
//! is to send the adapter to sleep for a moment with another word among its
//! settings, wake it, and give it the right word back, until the clock is well.
//!
//! **No emulator has such an adapter, and this was never run on one.** It is
//! written from what Linux does (`igb`), and run against a made-up adapter in
//! the tests. It begins with a question, and an adapter that does not answer
//! that its clock is wrong is left alone.

use super::reg;

/// What is needed of the adapter.
pub trait Parts {
    fn read(&self, register: usize) -> u32;
    fn write(&self, register: usize, value: u32);
    /// Reads and writes a register of the chip that drives the cable. `None` if
    /// it does not answer.
    fn read_phy(&self, register: u32) -> Option<u16>;
    fn write_phy(&self, register: u32, value: u16) -> Option<()>;
    /// Sends the adapter to sleep for a millisecond (the state D3) and wakes it.
    fn nap(&self);
}

/// How the clock is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clock {
    /// It is not one that can be wrong, or it is well.
    Well,
    /// It was wrong, and is well after this many naps.
    Repaired(u32),
    /// It stays wrong.
    Wrong,
}

/// `EECD`: there is a memory for the settings.
const HAS_FLASH: u32 = 1 << 19;
/// `MDICNFG`: the chip that is asked is not the one inside the adapter.
const OUTSIDE: u32 = 1 << 31;
/// `CTRL`: resets the chip that drives the cable.
const RESET_PHY: u32 = 1 << 31;
/// `CTRL_EXT`: that chip, and what is between it and the adapter, may be
/// switched off while the adapter sleeps.
const SWITCH_OFF: u32 = 1 << 20 | 1 << 18;

/// The register that says which registers the others are, and the number of
/// those with the state of the clock; which of them has it, and what is there
/// if the clock is wrong.
const PAGE: u32 = 0x16;
const PAGE_OF_CLOCK: u16 = 0xFC;
const STATE_OF_CLOCK: u32 = 0x0E;
const CLOCK_IS_WRONG: u16 = 0xFF;

/// The setting that is changed: its number, what it is if nobody has set it, and
/// the bit that is changed in it.
const SETTING: u32 = 0x0A;
const SETTING_OF_FACTORY: u16 = 0x202F;
const OTHER_CLOCK: u16 = 1 << 4;

/// How often it is tried.
const TRIES: u32 = 5;

/// Sees to it that the clock is well.
pub fn repair(parts: &impl Parts) -> Clock {
    if parts.read(reg::EECD) & HAS_FLASH != 0 {
        return Clock::Well;
    }
    let config = parts.read(reg::MDICNFG);
    parts.write(reg::MDICNFG, config & !OUTSIDE);
    let clock = repair_inside(parts);
    parts.write_phy(PAGE, 0);
    parts.write(reg::MDICNFG, config);
    clock
}

fn repair_inside(parts: &impl Parts) -> Clock {
    // One that does not answer is not said to be wrong.
    let is_wrong = || parts.read_phy(STATE_OF_CLOCK).is_some_and(|state| state & 0xFF == CLOCK_IS_WRONG);
    if parts.write_phy(PAGE, PAGE_OF_CLOCK).is_none() || !is_wrong() {
        return Clock::Well;
    }
    let wakes_for = parts.read(reg::WUC);
    let word = setting(|index| parts.read(reg::INVM + index * 4));
    let load = |word: u16| parts.write(reg::EEARBC, SETTING << 4 | (word as u32) << 16);
    for naps in 1..=TRIES {
        parts.write(reg::CTRL, parts.read(reg::CTRL) | RESET_PHY);
        parts.write(reg::CTRL_EXT, parts.read(reg::CTRL_EXT) | SWITCH_OFF);
        parts.write(reg::WUC, 0);
        load(word | OTHER_CLOCK);
        parts.nap();
        load(word);
        parts.write(reg::WUC, wakes_for);
        if !is_wrong() {
            return Clock::Repaired(naps);
        }
    }
    Clock::Wrong
}

/// The setting as the adapter was made with it. It is in a memory that is
/// written once, as a list of records: `read` reads a word of it.
fn setting(read: impl Fn(usize) -> u32) -> u16 {
    /// How many words that memory has.
    const WORDS: usize = 64;
    let mut index = 0;
    while index < WORDS {
        let record = read(index);
        // The kind of the record; some are longer than a word.
        index += match record & 0x7 {
            0 => break,
            1 if record >> 9 & 0x7F == SETTING => return (record >> 16) as u16,
            2 => 2,
            4 => 9,
            _ => 1,
        };
    }
    SETTING_OF_FACTORY
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    /// An adapter whose clock is wrong until it has slept often enough, each
    /// time in the way it has to.
    struct Fake {
        registers: BTreeMap<usize, u32>,
        page: u16,
        naps_needed: u32,
        naps: u32,
        answers: bool,
    }

    const WAKES_FOR: u32 = 0x5;

    impl Fake {
        fn new(naps_needed: u32) -> RefCell<Self> {
            let registers = BTreeMap::from([
                (reg::EECD, 0x0000_0100),
                (reg::MDICNFG, 0x8020_0000),
                (reg::CTRL, 0x0010_0241),
                (reg::CTRL_EXT, 0x0000_1000),
                (reg::WUC, WAKES_FOR),
                (reg::EEARBC, 0),
            ]);
            RefCell::new(Self {
                registers,
                page: 0,
                naps_needed,
                naps: 0,
                answers: true,
            })
        }
    }

    impl Parts for RefCell<Fake> {
        fn read(&self, register: usize) -> u32 {
            if (reg::INVM..reg::INVM + 0x100).contains(&register) {
                return 0;
            }
            self.borrow().registers[&register]
        }

        fn write(&self, register: usize, value: u32) {
            let mut fake = self.borrow_mut();
            assert!(fake.registers.contains_key(&register), "{register:#x}");
            fake.registers.insert(register, value);
        }

        fn read_phy(&self, register: u32) -> Option<u16> {
            let fake = self.borrow();
            assert_eq!(fake.registers[&reg::MDICNFG], 0x0020_0000, "another chip is asked");
            assert_eq!((fake.page, register), (0xFC, 0x0E));
            fake.answers.then_some(if fake.naps < fake.naps_needed { 0x12FF } else { 0x1234 })
        }

        fn write_phy(&self, register: u32, value: u16) -> Option<()> {
            let mut fake = self.borrow_mut();
            assert_eq!(register, 0x16);
            fake.page = value;
            fake.answers.then_some(())
        }

        fn nap(&self) {
            let mut fake = self.borrow_mut();
            let held = [reg::CTRL, reg::CTRL_EXT, reg::WUC, reg::EEARBC].map(|register| fake.registers[&register]);
            assert_eq!(held, [0x8010_0241, 0x0014_1000, 0, 0x203F_00A0]);
            // Waking takes back the bit that resets the chip for the cable.
            fake.registers.insert(reg::CTRL, 0x0010_0241);
            fake.naps += 1;
        }
    }

    #[test]
    fn a_wrong_clock_is_repaired() {
        for naps in 1..=5 {
            let fake = Fake::new(naps);
            assert_eq!(repair(&fake), Clock::Repaired(naps));
            let fake = fake.borrow();
            // The word of the factory is back, and all else is as it was.
            assert_eq!(fake.registers[&reg::EEARBC], 0x202F_00A0);
            assert_eq!(fake.registers[&reg::WUC], WAKES_FOR);
            assert_eq!(fake.registers[&reg::MDICNFG], 0x8020_0000);
            assert_eq!(fake.page, 0);
        }
        let hopeless = Fake::new(100);
        assert_eq!(repair(&hopeless), Clock::Wrong);
        assert_eq!(hopeless.borrow().naps, 5);
    }

    #[test]
    fn an_adapter_that_is_well_is_left_alone() {
        let well = Fake::new(0);
        let with_flash = Fake::new(1);
        with_flash.borrow_mut().registers.insert(reg::EECD, 0x0008_0100);
        let silent = Fake::new(1);
        silent.borrow_mut().answers = false;
        for fake in [well, with_flash, silent] {
            let before = fake.borrow().registers.clone();
            assert_eq!(repair(&fake), Clock::Well);
            assert_eq!((fake.borrow().naps, fake.borrow().page), (0, 0));
            assert_eq!(fake.borrow().registers, before);
        }
    }

    #[test]
    fn finds_the_setting_the_adapter_was_made_with() {
        let find = |words: &[u32]| setting(|index| words.get(index).copied().unwrap_or(0));
        assert_eq!(find(&[]), 0x202F);
        // Another setting, a register with its value, a key of eight words that
        // look like the setting, and then the setting itself.
        let looks_like_it = 0x1111_1401;
        let mut words = vec![0x2222_1601, 0x0000_0002, looks_like_it, 0x0000_0004];
        words.extend([looks_like_it; 8]);
        words.push(0x0000_000F);
        words.push(0x4A5B_1401);
        assert_eq!(find(&words), 0x4A5B);
        // What comes after the end does not count, and the memory has an end.
        assert_eq!(find(&[0x2222_1601, 0, looks_like_it]), 0x202F);
        assert_eq!(setting(|index| if index < 64 { 0x2222_1601 } else { panic!("beyond the end") }), 0x202F);
    }
}
