//! Looking for devices.

use alloc::string::String;

use crate::address::Address;
use crate::class::Class;
use crate::hci::{Command, Found, INQUIRY_MS, Paging};

use super::{Host, News};

/// The most devices that are kept. If there are more, the ones with the
/// strongest signal stay: what somebody wants to pair is near.
pub const MAX_NEIGHBOURS: usize = 64;
/// A device that has not answered for this long is not there any more.
const FORGET_MS: u64 = 60_000;
/// How long to wait for the end of an inquiry that should be over, and for a
/// name. A device that does not answer is called for about five seconds.
const GRACE_MS: u64 = 5000;
const NAME_MS: u64 = 15_000;
/// How long to wait after an inquiry, and after one that was refused.
const REST_MS: u64 = 250;
const REST_AFTER_REFUSAL_MS: u64 = 1000;
/// How many names are asked for between two inquiries, and how often one that is
/// not told.
const NAMES_AT_ONCE: u8 = 4;
const MAX_NAME_TRIES: u8 = 3;
/// A signal that has changed by less, in dB, is no news.
const STRENGTH_STEP: i16 = 10;

/// A device that somebody can see from here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Neighbour {
    pub address: Address,
    pub class: Class,
    /// As it can be shown. `None` until the device has said it.
    pub name: Option<String>,
    /// How strong its signal is, in dBm: the more below zero, the weaker. Old
    /// adapters do not say.
    pub strength: Option<i8>,
}

/// A neighbour, and what is only needed to speak to it.
#[derive(Debug)]
pub(super) struct Sighting {
    pub(super) neighbour: Neighbour,
    pub(super) paging: Paging,
    /// When it has last answered.
    at: u64,
    name_tries: u8,
}

/// What the adapter is doing. It does one of them at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Running {
    Inquiry { until: u64 },
    Name { address: Address, until: u64 },
}

/// The search for devices.
#[derive(Debug, Default)]
pub(super) struct Scan {
    is_wanted: bool,
    running: Option<Running>,
    /// Nothing is begun before this time.
    rest_until: u64,
    /// How many names can still be asked for before the next inquiry.
    names_left: u8,
    /// A paired device was called after the last inquiry.
    was_put_off: bool,
}

impl Scan {
    pub(super) fn forget_what_ran(&mut self) {
        self.running = None;
    }

    /// Whether the next inquiry comes before the next call. Paired devices that are
    /// away take five seconds each, and somebody who looks for a new one is not to
    /// wait for all of them.
    pub(super) fn is_next(&self) -> bool {
        self.is_wanted && self.was_put_off
    }

    pub(super) fn put_off(&mut self) {
        self.was_put_off = true;
    }
}

impl Host {
    /// The devices that were found, in no order.
    pub fn neighbours(&self) -> impl Iterator<Item = &Neighbour> {
        self.sightings.iter().map(|sighting| &sighting.neighbour)
    }

    pub(super) fn begin_scan(&mut self) {
        if !self.scan.is_wanted {
            self.scan.is_wanted = true;
            self.sightings.clear();
        }
    }

    /// Ends the search. What was found stays, for it is what can be paired.
    pub(super) fn stop_scan(&mut self) {
        self.scan.is_wanted = false;
        self.break_off_scan();
    }

    /// Ends what is running, so that the adapter has time for something else.
    pub(super) fn break_off_scan(&mut self) {
        match self.scan.running.take() {
            Some(Running::Inquiry { .. }) => self.tell(Command::InquiryCancel),
            Some(Running::Name { address, .. }) => self.tell(Command::AskNameCancel(address)),
            None => {}
        }
    }

    pub(super) fn sighting(&self, address: Address) -> Option<&Sighting> {
        self.sightings.iter().find(|sighting| sighting.neighbour.address == address)
    }

    /// Whether the radio is taken: it looks for devices, calls one, or pairs one.
    pub(super) fn is_busy_with_radio(&self) -> bool {
        self.scan.running.is_some() || self.pairing.is_some() || self.is_calling()
    }

    /// Goes on with the search: asks for the names that are missing, and looks
    /// again.
    pub(super) fn scan_on(&mut self) {
        match self.scan.running {
            Some(Running::Inquiry { until } | Running::Name { until, .. }) if !self.is_past(until) => return,
            // The adapter has said nothing of its end.
            Some(_) => self.break_off_scan(),
            None => {}
        }
        if !self.scan.is_wanted || !self.is_past(self.scan.rest_until) || self.is_busy_with_radio() {
            return;
        }
        // The nearest first.
        let has_no_name = |sighting: &&mut Sighting| sighting.neighbour.name.is_none() && sighting.name_tries < MAX_NAME_TRIES;
        let unnamed = self.sightings.iter_mut().filter(has_no_name).max_by_key(|sighting| sighting.neighbour.strength);
        if self.scan.names_left > 0
            && let Some(sighting) = unnamed
        {
            sighting.name_tries += 1;
            let (address, paging) = (sighting.neighbour.address, sighting.paging);
            self.scan.names_left -= 1;
            self.scan.running = Some(Running::Name {
                address,
                until: self.after(NAME_MS),
            });
            self.tell(Command::AskName { address, paging });
        } else {
            self.scan.names_left = NAMES_AT_ONCE;
            self.scan.was_put_off = false;
            self.scan.running = Some(Running::Inquiry {
                until: self.after(INQUIRY_MS + GRACE_MS),
            });
            self.tell(Command::Inquiry);
        }
    }

    pub(super) fn on_inquiry_over(&mut self) {
        if matches!(self.scan.running, Some(Running::Inquiry { .. })) {
            self.scan.running = None;
            self.scan.rest_until = self.after(REST_MS);
            let now = self.now;
            self.sightings.retain(|sighting| now.saturating_sub(sighting.at) < FORGET_MS);
        }
    }

    pub(super) fn on_inquiry_refused(&mut self) {
        self.scan.running = None;
        self.scan.rest_until = self.after(REST_AFTER_REFUSAL_MS);
    }

    pub(super) fn on_found(&mut self, found: Found) {
        // Some devices are still reported when nobody looks any more.
        if !self.scan.is_wanted {
            return;
        }
        let now = self.now;
        let known = self.sightings.iter_mut().find(|sighting| sighting.neighbour.address == found.address);
        let Some(sighting) = known else {
            return self.on_new(found);
        };
        sighting.at = now;
        sighting.paging = found.paging;
        let neighbour = &mut sighting.neighbour;
        let is_news = neighbour.class != found.class
            || (found.name.is_some() && neighbour.name != found.name)
            || match (neighbour.strength, found.strength) {
                (Some(before), Some(now)) => (i16::from(before) - i16::from(now)).abs() >= STRENGTH_STEP,
                (before, now) => before != now,
            };
        if is_news {
            neighbour.class = found.class;
            neighbour.strength = found.strength;
            if found.name.is_some() {
                neighbour.name = found.name;
            }
            self.news.push_back(News::Seen(neighbour.clone()));
        }
    }

    fn on_new(&mut self, found: Found) {
        if self.sightings.len() >= MAX_NEIGHBOURS {
            // Somebody can play any number of devices. The real one beside the
            // computer is heard better than most.
            let weakest = (0..self.sightings.len()).min_by_key(|&index| self.sightings[index].neighbour.strength);
            match weakest {
                Some(index) if self.sightings[index].neighbour.strength < found.strength => {
                    self.sightings.swap_remove(index);
                }
                _ => return,
            }
        }
        let neighbour = Neighbour {
            address: found.address,
            class: found.class,
            name: found.name,
            strength: found.strength,
        };
        self.news.push_back(News::Seen(neighbour.clone()));
        self.sightings.push(Sighting {
            neighbour,
            paging: found.paging,
            at: self.now,
            name_tries: 0,
        });
    }

    /// A device has said its name, or did not.
    pub(super) fn on_name(&mut self, address: Address, name: Option<String>) {
        if matches!(self.scan.running, Some(Running::Name { address: asked, .. }) if asked == address) {
            self.scan.running = None;
        }
        if let Some(name) = &name {
            self.take_name(address, name);
        }
        let sighting = self.sightings.iter_mut().find(|sighting| sighting.neighbour.address == address);
        if let Some(Sighting { neighbour, .. }) = sighting
            && name.is_some()
            && neighbour.name != name
        {
            neighbour.name = name;
            self.news.push_back(News::Seen(neighbour.clone()));
        }
    }
}
