//! Starting an adapter, and switching it off.

use crate::class::Class;
use crate::hci::{self, Command, Detail, Features, Status};

use super::{Host, News, Trouble};

/// How often an adapter is started until it is given up. One that has worked for
/// a while gets as many tries again.
const MAX_STARTS: u8 = 3;
const WORKED_FOR_A_WHILE_MS: u64 = 10 * 60 * 1000;
/// How long everything gets to be ended in order when it is switched off.
const STOP_MS: u64 = 2000;

/// Where an adapter is between off and on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Power {
    Off,
    /// It is told and asked one thing after the other.
    Starting(Step),
    On {
        since: u64,
    },
    /// What runs is brought to its end, until `until` at the latest.
    Stopping {
        until: u64,
    },
    /// The last thing it is told is to reset itself, which makes it silent.
    Silencing,
}

/// What an adapter is told while it is started, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Step {
    Reset,
    Version,
    Features,
    Buffers,
    Address,
    Events,
    Pairing,
    Found,
    Name,
    Class,
    Links,
}

impl Step {
    /// `None` after the last one.
    fn next(self) -> Option<Self> {
        Some(match self {
            Self::Reset => Self::Version,
            Self::Version => Self::Features,
            Self::Features => Self::Buffers,
            Self::Buffers => Self::Address,
            Self::Address => Self::Events,
            Self::Events => Self::Pairing,
            Self::Pairing => Self::Found,
            Self::Found => Self::Name,
            Self::Name => Self::Class,
            Self::Class => Self::Links,
            Self::Links => return None,
        })
    }

    /// Whether an adapter that does not do this is of no use. The specification
    /// has had all of these since its beginning. The last one some refuse all the
    /// same, and get by without it, but none may keep silent about it.
    fn is_needed(self) -> bool {
        self <= Self::Events
    }
}

impl Host {
    pub(super) fn is_on(&self) -> bool {
        matches!(self.power, Power::On { .. })
    }

    /// Whether it is on, or was and is being switched off: there can be
    /// connections.
    pub(super) fn is_running(&self) -> bool {
        matches!(self.power, Power::On { .. } | Power::Stopping { .. })
    }

    pub(super) fn turn_on(&mut self) {
        if matches!(self.power, Power::Off | Power::Stopping { .. } | Power::Silencing) {
            self.starts = 0;
            self.start();
        }
    }

    /// Starts the adapter from nothing, whatever there was.
    fn start(&mut self) {
        self.forget_what_ran();
        self.starts += 1;
        self.begin(Step::Reset, Command::Reset);
    }

    fn begin(&mut self, step: Step, command: Command) {
        self.power = Power::Starting(step);
        self.tell(command);
    }

    /// Everything that was only true for the adapter as it was running.
    fn forget_what_ran(&mut self) {
        self.forget_links();
        self.events.clear();
        self.data.clear();
        self.waiting.clear();
        self.sent = None;
        self.no_room_until = None;
        self.scan.forget_what_ran();
    }

    /// The command of a step; `None` if the adapter cannot do that.
    fn command_of(&self, step: Step) -> Option<Command> {
        let if_it_can = |feature, command| self.features.has(feature).then_some(command);
        match step {
            Step::Reset => Some(Command::Reset),
            Step::Version => Some(Command::ReadVersion),
            Step::Features => Some(Command::ReadFeatures),
            Step::Buffers => Some(Command::ReadBuffers),
            Step::Address => Some(Command::ReadAddress),
            Step::Events => Some(Command::ChooseEvents(self.features)),
            Step::Pairing => if_it_can(Features::SIMPLE_PAIRING, Command::AllowSimplePairing),
            Step::Found => if_it_can(Features::EXTENDED_INQUIRY, Command::ReportFound(Detail::Extended))
                .or_else(|| if_it_can(Features::STRENGTH, Command::ReportFound(Detail::WithStrength))),
            Step::Name => Some(Command::SetName(self.name.clone())),
            Step::Class => Some(Command::SetClass(Class::COMPUTER)),
            Step::Links => Some(Command::AllowOnLinks {
                switching: self.features.has(Features::ROLE_SWITCH),
                sleeping: self.features.has(Features::SNIFF),
            }),
        }
    }

    /// Goes on with the first step behind `step` that the adapter can do. Behind
    /// the last one it is on.
    fn start_after(&mut self, step: Step) {
        let mut steps = core::iter::successors(step.next(), |step| step.next());
        match steps.find_map(|step| Some((step, self.command_of(step)?))) {
            Some((step, command)) => self.begin(step, command),
            None => {
                self.power = Power::On { since: self.now };
                self.news.push_back(News::Ready(self.adapter));
            }
        }
    }

    pub(super) fn on_start_answer(&mut self, step: Step, result: Result<&[u8], Status>) {
        match result {
            // Adapters of the first years do not let anybody choose, and report what
            // Bluetooth 2.0 has. What came later would go unheard, so it is not
            // switched on.
            Err(_) if step == Step::Events => {
                let later = [Features::EXTENDED_INQUIRY, Features::SIMPLE_PAIRING, Features::LOW_ENERGY];
                self.features = later.into_iter().fold(self.features, Features::without);
            }
            // What an adapter does not have to be able to do it may refuse.
            Err(_) if !step.is_needed() => {}
            // Every adapter knows the others. One that does not know them is
            // waiting to be sent its program.
            Err(Status::UNKNOWN_COMMAND) => return self.give_up(self.needs_firmware(step)),
            Err(status) => return self.give_up(News::Failed(Trouble::Refused(status))),
            Ok(answer) => {
                if let Err(trouble) = self.learn(step, answer) {
                    return self.give_up(News::Failed(trouble));
                }
            }
        }
        self.start_after(step);
    }

    /// Reads what the adapter says of itself.
    fn learn(&mut self, step: Step, answer: &[u8]) -> Result<(), Trouble> {
        const NONSENSE: Trouble = Trouble::Refused(Status::UNSPECIFIED);
        match step {
            Step::Version => (self.adapter.version, self.adapter.maker) = hci::read_version(answer).ok_or(NONSENSE)?,
            Step::Features => {
                self.features = hci::read_features(answer).ok_or(NONSENSE)?;
                if self.features.has(Features::NOT_CLASSIC) {
                    return Err(Trouble::NotClassic);
                }
            }
            Step::Buffers => {
                self.buffers = hci::read_buffers(answer).ok_or(NONSENSE)?;
                self.room = self.buffers.count;
            }
            Step::Address => {
                self.adapter.address = hci::read_address(answer).ok_or(NONSENSE)?;
                if self.adapter.address.is_nobody() {
                    return Err(Trouble::NoAddress);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// An adapter that does not get past `step`.
    fn needs_firmware(&self, step: Step) -> News {
        News::NeedsFirmware {
            maker: (step > Step::Version).then_some(self.adapter.maker),
        }
    }

    /// A command was not answered in time.
    pub(super) fn on_silence(&mut self) {
        match self.power {
            Power::Starting(step) if !step.is_needed() => self.start_after(step),
            // It says who it is and then nothing more, time after time.
            Power::Starting(step) if step > Step::Version && self.starts == MAX_STARTS => self.give_up(self.needs_firmware(step)),
            Power::Silencing => self.stopped(),
            _ => self.on_trouble(Trouble::NoAnswer),
        }
    }

    /// The adapter does not work as it should: it is started again, but not for
    /// ever.
    pub(super) fn on_trouble(&mut self, trouble: Trouble) {
        match self.power {
            Power::Off => return,
            // It is on its way out in any case.
            Power::Stopping { .. } | Power::Silencing => return self.stopped(),
            Power::On { since } if self.is_past(since.saturating_add(WORKED_FOR_A_WHILE_MS)) => self.starts = 0,
            _ => {}
        }
        if self.starts < MAX_STARTS {
            self.start();
        } else {
            self.give_up(News::Failed(trouble));
        }
    }

    fn give_up(&mut self, why: News) {
        self.forget_what_ran();
        self.power = Power::Off;
        self.news.push_back(why);
    }

    pub(super) fn turn_off(&mut self) {
        self.stop_scan();
        match self.power {
            Power::Off => self.news.push_back(News::Stopped),
            Power::Starting(_) => {
                self.waiting.clear();
                self.power = Power::Stopping { until: self.now };
            }
            Power::On { .. } => {
                self.leave_all();
                self.power = Power::Stopping {
                    until: self.after(STOP_MS),
                };
            }
            Power::Stopping { .. } | Power::Silencing => {}
        }
    }

    /// Resets the adapter as soon as nothing runs any more, or it is time.
    pub(super) fn stop_on(&mut self) {
        let Power::Stopping { until } = self.power else { return };
        if self.is_past(until) || (self.links.is_empty() && self.waiting.is_empty() && self.sent.is_none()) {
            self.forget_what_ran();
            self.power = Power::Silencing;
            self.tell(Command::Reset);
        }
    }

    pub(super) fn stopped(&mut self) {
        self.give_up(News::Stopped);
    }
}
