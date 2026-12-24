//! The protocol of the embedded controller (chapter 12 of the ACPI
//! specification, 6.5).
//!
//! Most laptops have a small computer on the board that looks after the battery,
//! the fans, the keys for the brightness and the lid. It has 256 bytes that can be
//! read and written, one at a time, by way of two registers: one for commands,
//! which shows a status when it is read, and one for data. And it can say that
//! something has happened; the system asks what, and gets a number.
//!
//! A [`Transaction`] knows what has to be done one after the other. It does
//! nothing itself: an [`Asker`] carries out each [`Step`] with the [`Registers`] and
//! tells it what came of it. [`pause`] says how to wait for the controller, which
//! takes its time, and [`Silence`] when to stop asking one that does not answer.

/// Bits of the status.
pub mod status {
    /// There is a byte in the data register for the system.
    pub const OUTPUT_FULL: u8 = 1 << 0;
    /// The controller has not taken the last command or byte yet.
    pub const INPUT_FULL: u8 = 1 << 1;
    /// It does nothing but answer, for as long as the system wants it to.
    pub const BURST: u8 = 1 << 4;
    /// Something has happened: a [`query`](super::Transaction::query) says what.
    pub const EVENT: u8 = 1 << 5;
}

/// The commands. Two more, for the burst mode, are not used here: it is for whoever
/// reads many bytes in a row, and some controllers get it wrong.
const READ: u8 = 0x80;
const WRITE: u8 = 0x81;
const QUERY: u8 = 0x84;

/// What has to be done next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The status has to be read until all bits of `set` are 1 in it and all of
    /// `clear` are 0. The answer is that status.
    ReadStatusUntil { set: u8, clear: u8 },
    /// The byte goes to the register for commands. There is no answer.
    WriteCommand(u8),
    /// The byte goes to the register for data. There is no answer.
    WriteData(u8),
    /// The answer is what stands in the data register.
    ReadData,
    /// All is done. This is what was read, or 0 after a write.
    Done(u8),
}

/// Before each command and each byte: the controller has taken the last one.
const READY: Step = Step::ReadStatusUntil { set: 0, clear: status::INPUT_FULL };
/// Before an answer is read: it is there.
const ANSWERED: Step = Step::ReadStatusUntil { set: status::OUTPUT_FULL, clear: 0 };

/// How many bytes that nobody has asked for are taken out of the data register
/// before a command. More come only from something that is no controller.
const MOST_LEFT_OVER: u8 = 8;

/// Where a transaction is: what the step was that is being carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    New,
    /// Waits until a command can be given.
    WaitsToBegin,
    /// Reads a byte that somebody has left there.
    ThrowsAway,
    HasSent,
    /// Waits until the last thing that was sent has been taken.
    WaitsToGoOn,
    WaitsForAnswer,
    ReadsAnswer,
    Finished(u8),
}

/// One byte that is read or written, or one question what has happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transaction {
    command: u8,
    /// What goes to the data register after the command: so many of these bytes.
    data: [u8; 2],
    count: u8,
    /// How many of them have gone there.
    sent: u8,
    state: State,
    /// How many bytes have been thrown away, see [`MOST_LEFT_OVER`].
    left_over: u8,
}

impl Transaction {
    const fn new(command: u8, data: [u8; 2], count: u8) -> Self {
        Self { command, data, count, sent: 0, state: State::New, left_over: 0 }
    }

    /// Reads the byte at `address`.
    pub const fn read(address: u8) -> Self {
        Self::new(READ, [address, 0], 1)
    }

    /// Writes the byte at `address`.
    pub const fn write(address: u8, value: u8) -> Self {
        Self::new(WRITE, [address, value], 2)
    }

    /// Asks what has happened. The answer is the number of the method that knows
    /// what to do (`_Q1D` for 0x1d), or 0 if there is nothing more. To be asked
    /// again for as long as the status has [`status::EVENT`].
    pub const fn query() -> Self {
        Self::new(QUERY, [0; 2], 0)
    }

    /// The next step. `answer` is what came of the last one: the status after
    /// [`Step::ReadStatusUntil`], the byte after [`Step::ReadData`]. The others
    /// have none, and neither has the first call.
    ///
    /// A step that comes to no end, because the controller is silent, ends the
    /// transaction. Nothing has to be done for that: what it may have left behind the
    /// next one clears away.
    pub fn next(&mut self, answer: Option<u8>) -> Step {
        let (state, step) = match self.state {
            State::New | State::ThrowsAway => (State::WaitsToBegin, READY),
            State::WaitsToBegin => {
                // The answer to a question that was given up came after all, or
                // the firmware has left something. It would be taken for the
                // answer to this one, and every later one would be a byte late.
                let left = answer.is_some_and(|status| status & status::OUTPUT_FULL != 0);
                if left && self.left_over < MOST_LEFT_OVER {
                    self.left_over += 1;
                    (State::ThrowsAway, Step::ReadData)
                } else {
                    (State::HasSent, Step::WriteCommand(self.command))
                }
            }
            State::HasSent if self.sent == self.count && self.command != WRITE => (State::WaitsForAnswer, ANSWERED),
            State::HasSent => (State::WaitsToGoOn, READY),
            State::WaitsToGoOn => match self.data.get(self.sent as usize).filter(|_| self.sent < self.count) {
                Some(&byte) => {
                    self.sent += 1;
                    (State::HasSent, Step::WriteData(byte))
                }
                None => (State::Finished(0), Step::Done(0)),
            },
            State::WaitsForAnswer => (State::ReadsAnswer, Step::ReadData),
            State::ReadsAnswer => {
                let byte = answer.unwrap_or(0);
                (State::Finished(byte), Step::Done(byte))
            }
            State::Finished(byte) => (State::Finished(byte), Step::Done(byte)),
        };
        self.state = state;
        step
    }
}

/// How to wait before the status is looked at once more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    /// A moment, without letting anybody else work.
    StallUs(u32),
    /// Others can work meanwhile.
    SleepMs(u32),
}

/// How long a controller has for one transaction, all its steps together.
pub const LONGEST_US: u64 = 500_000;
/// For so long the status is looked at all the time in each step.
const QUICK_US: u64 = 200;
/// And for so long nobody sleeps in it.
const AWAKE_US: u64 = 1_000;

/// How to wait in a step that began `step_us` ago, in a transaction that began
/// `since_us` ago. `None` if that is too long: the controller does not answer.
///
/// Most do a step at once, within some ten microseconds, others need a few hundred.
/// Whoever sleeps does so until the clock has ticked, which is ten milliseconds and
/// more. Reading a battery takes some twenty questions of three steps each, and would
/// take a second if each step were slept for. One that is busy needs longer than all
/// that, and nobody should wait for it in a loop.
pub const fn pause(step_us: u64, since_us: u64) -> Option<Pause> {
    match step_us {
        _ if since_us >= LONGEST_US => None,
        0..QUICK_US => Some(Pause::StallUs(10)),
        QUICK_US..AWAKE_US => Some(Pause::StallUs(50)),
        _ => Some(Pause::SleepMs(1)),
    }
}

/// Counts how often in a row a controller has not answered. One that never does
/// would otherwise make everything slow that asks it, for as long as the computer
/// runs: reading a battery alone takes some twenty questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Silence {
    in_a_row: u8,
}

impl Silence {
    /// After so many it is given up.
    const MOST: u8 = 3;

    pub const fn new() -> Self {
        Self { in_a_row: 0 }
    }

    /// It has answered.
    pub fn answered(&mut self) {
        if !self.is_given_up() {
            self.in_a_row = 0;
        }
    }

    /// It has not. `true` for the one after which it is given up, so that it
    /// can be said once.
    pub fn did_not_answer(&mut self) -> bool {
        let before = self.is_given_up();
        self.in_a_row = self.in_a_row.saturating_add(1);
        self.is_given_up() && !before
    }

    /// It is not to be asked any more.
    pub const fn is_given_up(&self) -> bool {
        self.in_a_row >= Self::MOST
    }
}

/// The two registers of a controller and the time that goes by: what an [`Asker`]
/// needs of whoever has them.
pub trait Registers {
    /// What is read where the commands are written.
    fn status(&mut self) -> u8;
    fn write_command(&mut self, command: u8);
    fn read_data(&mut self) -> u8;
    fn write_data(&mut self, byte: u8);
    /// The time since some moment.
    fn now_us(&mut self) -> u64;
    fn wait(&mut self, pause: Pause);
}

/// The controller did not answer in time, or was given up before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoAnswer {
    /// This was the time after which it is given up, so that it can be said once.
    pub given_up_now: bool,
}

/// Asks a controller, one thing after the other, until it is given up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Asker {
    silence: Silence,
}

impl Asker {
    pub const fn new() -> Self {
        Self { silence: Silence::new() }
    }

    /// Whether it is not asked any more.
    pub const fn has_given_up(&self) -> bool {
        self.silence.is_given_up()
    }

    /// Carries out a transaction: what was read, or 0 after a write. After the
    /// controller was given up that is over at once, and its registers are left alone.
    pub fn carry_out(&mut self, registers: &mut impl Registers, transaction: Transaction) -> Result<u8, NoAnswer> {
        if self.has_given_up() {
            return Err(NoAnswer { given_up_now: false });
        }
        let answer = carry_out(registers, transaction);
        match answer {
            Some(byte) => {
                self.silence.answered();
                Ok(byte)
            }
            None => Err(self.no_answer()),
        }
    }

    /// The controller could not even be asked, because the firmware talks to it without
    /// an end. That counts as if it had not answered.
    pub fn no_answer(&mut self) -> NoAnswer {
        NoAnswer { given_up_now: self.silence.did_not_answer() }
    }

    /// Whether the controller says that something has happened. Then a
    /// [`Transaction::query`] is due, and after it this has to be asked again.
    pub fn has_news(&self, registers: &mut impl Registers) -> bool {
        !self.has_given_up() && registers.status() & status::EVENT != 0
    }
}

/// Does one step after the other. `None` if the controller does not answer.
fn carry_out(registers: &mut impl Registers, mut transaction: Transaction) -> Option<u8> {
    let began = registers.now_us();
    let mut answer = None;
    loop {
        match transaction.next(answer.take()) {
            Step::Done(byte) => return Some(byte),
            Step::WriteCommand(command) => registers.write_command(command),
            Step::WriteData(byte) => registers.write_data(byte),
            Step::ReadData => answer = Some(registers.read_data()),
            Step::ReadStatusUntil { set, clear } => {
                let step_began = registers.now_us();
                answer = loop {
                    let status = registers.status();
                    if status & set == set && status & clear == 0 {
                        break Some(status);
                    }
                    let now = registers.now_us();
                    registers.wait(pause(now.saturating_sub(step_began), now.saturating_sub(began))?);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// What a controller is doing while it lets others wait.
    #[derive(Clone, Copy)]
    enum Work {
        /// Takes what lies in its input register.
        Taking,
        Answering(u8),
    }

    /// A controller, and the time that goes by.
    struct Controller {
        bytes: [u8; 256],
        events: VecDeque<u8>,
        status: u8,
        /// The data register is two: what goes in, and what comes out.
        input: u8,
        output: u8,
        /// What it has taken of the transaction that is under way.
        taken: Vec<u8>,
        work: Option<(u64, Work)>,
        /// How long it takes for each piece of work.
        takes_us: u64,
        /// It stops for ever after so many of them.
        works_for: u32,
        /// This event happens while the next byte is being read.
        in_the_middle: Option<u8>,
        now_us: u64,
        /// How often somebody has looked at the status, and slept in between.
        looks: u32,
        sleeps: u32,
    }

    fn in_memory(address: u8) -> u8 {
        address ^ 0x5a
    }

    impl Controller {
        fn new(takes_us: u64) -> Self {
            Self {
                bytes: core::array::from_fn(|address| in_memory(address as u8)),
                events: VecDeque::new(),
                status: 0,
                input: 0,
                output: 0,
                taken: Vec::new(),
                work: None,
                takes_us,
                works_for: u32::MAX,
                in_the_middle: None,
                now_us: 0,
                looks: 0,
                sleeps: 0,
            }
        }

        fn happens(&mut self, event: u8) {
            self.events.push_back(event);
            self.status |= status::EVENT;
        }

        fn begin(&mut self, work: Work) {
            self.work = Some((self.now_us + self.takes_us, work));
        }

        /// Does what there has been time for.
        fn go_on(&mut self) {
            while let Some((until, work)) = self.work
                && self.now_us >= until
                && self.works_for > 0
            {
                self.works_for -= 1;
                self.work = None;
                match work {
                    Work::Answering(byte) => {
                        self.output = byte;
                        self.status |= status::OUTPUT_FULL;
                    }
                    Work::Taking => {
                        self.status &= !status::INPUT_FULL;
                        self.taken.push(self.input);
                        self.think();
                    }
                }
            }
        }

        fn think(&mut self) {
            match self.taken[..] {
                [QUERY] => {
                    let event = self.events.pop_front().unwrap_or(0);
                    if self.events.is_empty() {
                        self.status &= !status::EVENT;
                    }
                    self.begin(Work::Answering(event));
                }
                [READ, address] => {
                    if let Some(event) = self.in_the_middle.take() {
                        self.happens(event);
                    }
                    self.begin(Work::Answering(self.bytes[address as usize]));
                }
                [WRITE, address, value] => self.bytes[address as usize] = value,
                // Not all of it is there yet.
                _ => return,
            }
            self.taken.clear();
        }

        fn take(&mut self, byte: u8, is_command: bool) {
            assert_eq!(self.status & status::INPUT_FULL, 0, "it has not taken the last one yet");
            if is_command {
                self.taken.clear();
            }
            self.input = byte;
            self.status |= status::INPUT_FULL;
            self.begin(Work::Taking);
        }

        /// Asks it once. `None`: no answer.
        fn run(&mut self, transaction: Transaction) -> Option<u8> {
            Asker::new().carry_out(self, transaction).ok()
        }
    }

    impl Registers for Controller {
        fn status(&mut self) -> u8 {
            self.go_on();
            self.looks += 1;
            self.status
        }

        fn write_command(&mut self, command: u8) {
            self.take(command, true);
        }

        fn read_data(&mut self) -> u8 {
            self.status &= !status::OUTPUT_FULL;
            self.output
        }

        fn write_data(&mut self, byte: u8) {
            self.take(byte, false);
        }

        fn now_us(&mut self) -> u64 {
            self.now_us
        }

        fn wait(&mut self, pause: Pause) {
            self.now_us += match pause {
                Pause::StallUs(us) => u64::from(us),
                Pause::SleepMs(ms) => {
                    self.sleeps += 1;
                    1000 * u64::from(ms)
                }
            };
        }
    }

    /// All steps of a transaction whose answers are these.
    fn steps(mut transaction: Transaction, answers: &[Option<u8>]) -> Vec<Step> {
        let mut steps = vec![transaction.next(None)];
        steps.extend(answers.iter().map(|&answer| transaction.next(answer)));
        steps
    }

    /// The controller of these tests has the same names for the bits as the code,
    /// so only the numbers themselves show that they are the right ones.
    #[test]
    fn the_bits_and_the_time_are_those_of_the_specification_and_the_design() {
        assert_eq!(READY, Step::ReadStatusUntil { set: 0, clear: 0x02 });
        assert_eq!(ANSWERED, Step::ReadStatusUntil { set: 0x01, clear: 0 });
        assert_eq!((status::BURST, status::EVENT), (0x10, 0x20));
        let step = |step_us| pause(step_us, 100_000);
        assert_eq!([0, 199].map(step), [Some(Pause::StallUs(10)); 2]);
        assert_eq!([200, 999].map(step), [Some(Pause::StallUs(50)); 2]);
        assert_eq!([1_000, 100_000].map(step), [Some(Pause::SleepMs(1)); 2]);
        // However quick the steps were, all of them have to be over in time.
        assert_eq!((pause(0, 499_999), pause(0, 500_000)), (Some(Pause::StallUs(10)), None));
    }

    #[test]
    fn the_steps_of_each_transaction() {
        let ready = Some(0);
        let full = Some(status::OUTPUT_FULL);
        let read = steps(Transaction::read(0x23), &[ready, None, ready, None, full, Some(0x77), None]);
        let done = Step::Done(0x77);
        assert_eq!(
            read,
            [READY, Step::WriteCommand(0x80), READY, Step::WriteData(0x23), ANSWERED, Step::ReadData, done, done]
        );
        let write = steps(Transaction::write(0x23, 0x99), &[ready, None, ready, None, ready, None, ready]);
        assert_eq!(
            write,
            [
                READY,
                Step::WriteCommand(0x81),
                READY,
                Step::WriteData(0x23),
                READY,
                Step::WriteData(0x99),
                READY,
                Step::Done(0)
            ]
        );
        let query = steps(Transaction::query(), &[ready, None, full, Some(0x1d)]);
        assert_eq!(query, [READY, Step::WriteCommand(0x84), ANSWERED, Step::ReadData, Step::Done(0x1d)]);
    }

    #[test]
    fn a_quick_controller_is_not_slept_for() {
        let mut controller = Controller::new(20);
        assert_eq!(controller.run(Transaction::read(7)), Some(in_memory(7)));
        assert_eq!(controller.run(Transaction::write(7, 0xee)), Some(0));
        assert_eq!(controller.run(Transaction::read(7)), Some(0xee));
        assert_eq!(controller.run(Transaction::read(8)), Some(in_memory(8)));
        assert_eq!(controller.sleeps, 0);
        assert!(controller.now_us < 400, "{}", controller.now_us);
        // One that needs a while for each step, as many do: a whole battery is read before
        // the clock has ticked a few times, and nobody has slept.
        let mut controller = Controller::new(300);
        for address in 0..60 {
            assert_eq!(controller.run(Transaction::read(address)), Some(in_memory(address)));
        }
        assert_eq!(controller.sleeps, 0);
        assert!((54_000..70_000).contains(&controller.now_us), "{}", controller.now_us);
    }

    #[test]
    fn a_slow_one_gets_its_time_and_leaves_it_to_others() {
        let mut controller = Controller::new(30_000);
        assert_eq!(controller.run(Transaction::write(200, 1)), Some(0));
        assert_eq!(controller.run(Transaction::read(200)), Some(1));
        assert!(controller.sleeps >= 170, "{}", controller.sleeps);
        // Nobody has looked at it in a loop for all that time: only at the beginning of
        // each step.
        assert!(controller.looks < 400, "{}", controller.looks);
        // One that is slower still is not waited for.
        assert_eq!(Controller::new(200_000).run(Transaction::read(1)), None);
    }

    #[test]
    fn one_that_is_not_there_is_given_up() {
        // Nobody drives the lines, so all bits are 1.
        let mut nobody = Controller::new(1);
        (nobody.status, nobody.works_for) = (0xff, 0);
        let mut asker = Asker::new();
        // All of its bits are 1, and that is news, too.
        assert!(asker.has_news(&mut nobody));
        for given_up_now in [false, false, true] {
            assert!(!asker.has_given_up());
            assert_eq!(asker.carry_out(&mut nobody, Transaction::read(1)), Err(NoAnswer { given_up_now }));
        }
        assert!(asker.has_given_up() && !asker.has_news(&mut nobody));
        assert_eq!(nobody.now_us / 1000, 3 * LONGEST_US / 1000);
        // From here on it takes no time any more, and is not said again.
        let looks = nobody.looks;
        for _ in 0..1000 {
            assert_eq!(asker.carry_out(&mut nobody, Transaction::write(1, 2)), Err(NoAnswer { given_up_now: false }));
        }
        assert_eq!((nobody.now_us / 1000, nobody.looks), (3 * LONGEST_US / 1000, looks));
        // Not even an answer would change it.
        (nobody.status, nobody.works_for) = (0, u32::MAX);
        assert!(asker.carry_out(&mut nobody, Transaction::read(1)).is_err());
        let mut silence = asker.silence;
        silence.answered();
        assert!(silence.is_given_up());
    }

    #[test]
    fn one_that_answers_now_and_then_is_kept() {
        let mut controller = Controller::new(20);
        let mut asker = Asker::new();
        for _ in 0..50 {
            controller.works_for = 0;
            assert_eq!(asker.carry_out(&mut controller, Transaction::read(9)), Err(NoAnswer { given_up_now: false }));
            assert!(asker.carry_out(&mut controller, Transaction::read(9)).is_err());
            controller.works_for = u32::MAX;
            assert_eq!(asker.carry_out(&mut controller, Transaction::read(9)), Ok(in_memory(9)));
        }
        assert!(!asker.has_given_up());
        // It is not to be had for whatever reason.
        assert!(!asker.no_answer().given_up_now && !asker.no_answer().given_up_now && asker.no_answer().given_up_now);
        assert!(asker.has_given_up());
    }

    #[test]
    fn a_question_without_an_answer_now_and_then_is_no_silence() {
        let mut silence = Silence::new();
        for _ in 0..100 {
            assert!(!silence.did_not_answer() && !silence.did_not_answer());
            silence.answered();
        }
        assert!(!silence.is_given_up());
    }

    #[test]
    fn something_happens_in_the_middle_of_a_read() {
        let mut controller = Controller::new(500);
        controller.in_the_middle = Some(0x1d);
        assert_eq!(controller.run(Transaction::read(0x40)), Some(in_memory(0x40)));
        controller.happens(0x2a);
        let mut asker = Asker::new();
        let mut events = Vec::new();
        while asker.has_news(&mut controller) {
            events.push(asker.carry_out(&mut controller, Transaction::query()).unwrap());
        }
        assert_eq!(events, [0x1d, 0x2a]);
        // Whoever asks although nothing has happened hears so.
        assert_eq!(controller.run(Transaction::query()), Some(0));
        assert_eq!(controller.run(Transaction::read(0x41)), Some(in_memory(0x41)));
    }

    #[test]
    fn what_nobody_has_asked_for_is_no_answer() {
        let mut controller = Controller::new(50);
        // Something the firmware has left there.
        (controller.output, controller.status) = (0xaa, status::OUTPUT_FULL);
        assert_eq!(controller.run(Transaction::read(3)), Some(in_memory(3)));
        // The controller stops with the answer nearly ready, and comes back later.
        controller.works_for = 2;
        assert_eq!(controller.run(Transaction::read(4)), None);
        controller.works_for = u32::MAX;
        assert_eq!(controller.run(Transaction::read(5)), Some(in_memory(5)));
        // One that always has another byte does not hold up the system for ever.
        let mut transaction = Transaction::read(1);
        let mut answer = None;
        let steps = (0..100).map(|_| {
            let step = transaction.next(answer);
            answer = matches!(step, Step::ReadStatusUntil { .. } | Step::ReadData).then_some(status::OUTPUT_FULL);
            step
        });
        assert_eq!(steps.take_while(|step| *step != Step::WriteCommand(READ)).count(), 1 + 2 * MOST_LEFT_OVER as usize);
    }

    #[test]
    fn many_transactions_of_all_kinds() {
        let mut controller = Controller::new(0);
        let mut wanted = controller.bytes;
        let mut happened = VecDeque::new();
        let mut number = 1u64;
        for _ in 0..20_000 {
            number = number.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let [address, value, kind, how_long, ..] = (number >> 20).to_le_bytes();
            controller.takes_us = [0, 10, 95, 3_000][how_long as usize % 4];
            match kind % 8 {
                0 => {
                    let event = value.max(1);
                    controller.happens(event);
                    happened.push_back(event);
                }
                1 => assert_eq!(controller.run(Transaction::query()), Some(happened.pop_front().unwrap_or(0))),
                2..5 => {
                    assert_eq!(controller.run(Transaction::write(address, value)), Some(0));
                    wanted[address as usize] = value;
                }
                _ => assert_eq!(controller.run(Transaction::read(address)), Some(wanted[address as usize])),
            }
            assert_eq!(controller.status & status::EVENT != 0, !happened.is_empty());
        }
        assert_eq!(controller.bytes, wanted);
    }
}
