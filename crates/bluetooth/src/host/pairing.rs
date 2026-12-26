//! Pairing: how a device and this computer come to a key that they share.
//!
//! The key is made by the two adapters. What is decided here is who may take part
//! at all, and what the user is asked. There are three ways, and which one it is
//! follows from what the device can do:
//!
//! * It has a display, too: both show a number, and the user says whether it is
//!   the same.
//! * It has keys and no display: this computer shows a number, and the user types
//!   it there. Keyboards of before Bluetooth 2.1 do the same with a code.
//! * It has neither: it is taken as it is. The user has chosen it from a list, and
//!   that is all that can be known. For an old mouse the code is 0000.
//!
//! In the last case somebody between the two ends, or one who has given his device
//! the name of another one, goes unseen. For a mouse that is little; but what can
//! type can do whatever the user can. So a device that says of itself that it has
//! keys, whatever it calls itself, is used only after the user was told and has
//! said yes.
//!
//! Only the device that the user has chosen is paired, only while the connection
//! that was made for it stands, and only one at a time. Whatever else asks for a
//! key gets none, and that includes a device that is known already and says that it
//! has lost its key: otherwise it would be enough to use its address.

use alloc::format;
use alloc::string::String;

use duffos_hid::Role;

use crate::address::Address;
use crate::bond::{Bond, KeyKind, LinkKey};
use crate::class::Class;
use crate::hci::{Command, Paging};
use crate::hidp;
use crate::sdp::Record;

use super::link::{MAX_KNOWN, Stage, Why};
use super::{Host, News};

/// Numbers that are compared or typed have six digits.
const NUMBERS: u32 = 1_000_000;
/// The code of everything that has no keys.
const USUAL_CODE: &str = "0000";
/// The number of an adapter for a key that a paired device and this computer
/// have changed between them.
const CHANGED_KEY: u8 = 6;

/// The device that is being paired.
#[derive(Debug)]
pub(super) struct Pairing {
    address: Address,
    class: Class,
    name: Option<String>,
    /// The code, should the device be of the old kind.
    code: String,
    /// It has neither a display nor keys.
    is_plain: bool,
    /// The user was asked whether the number is the same.
    is_asked: bool,
    /// The user has compared a number, and said that it is the same.
    is_compared: bool,
    key: Option<(LinkKey, KeyKind)>,
    /// What the device has said of itself after that.
    record: Option<Record>,
}

/// What becomes of a device that has a key and has said what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Verdict {
    Use,
    /// The user has to be asked.
    Ask,
    Useless,
}

impl Host {
    pub(super) fn is_pairing(&self, address: Address) -> bool {
        self.pairing.as_ref().is_some_and(|pairing| pairing.address == address)
    }

    /// The device that is being paired, if it is this one and the time for
    /// exchanging keys is now.
    fn pairing_now(&mut self, address: Address) -> Option<&mut Pairing> {
        let index = self.link_to(address)?;
        let is_now = matches!(self.links[index].stage, Stage::Proving(_));
        self.pairing.as_mut().filter(|pairing| is_now && pairing.address == address)
    }

    /// The same for a device of the old kind. It can want a code before the
    /// connection is announced: some show who they are first of all.
    fn pairing_with_code(&mut self, address: Address) -> Option<&mut Pairing> {
        let index = self.link_to(address)?;
        let is_now = matches!(self.links[index].stage, Stage::Calling | Stage::Proving(_));
        self.pairing.as_mut().filter(|pairing| is_now && pairing.address == address)
    }

    pub(super) fn has_new_key(&self) -> bool {
        self.pairing.as_ref().is_some_and(|pairing| pairing.key.is_some())
    }

    /// The user wants this device. `chance` is a number nobody can guess.
    pub(super) fn pair(&mut self, address: Address, chance: u32) {
        let refusal = if !self.is_on() {
            Some(Why::AdapterOff)
        } else if self.known(address).is_some() {
            Some(Why::AlreadyPaired)
        } else if self.pairing.is_some() || self.link_to(address).is_some() {
            Some(Why::Busy)
        } else if self.sighting(address).is_some_and(|sighting| sighting.neighbour.is_low_energy) {
            Some(Why::LowEnergy)
        } else if self.known.len() >= MAX_KNOWN || !self.has_room() {
            Some(Why::TooMany)
        } else {
            None
        };
        if let Some(why) = refusal {
            return self.news.push_back(News::NotPaired { address, why });
        }
        // The radio does one thing at a time. A device that was being called can
        // wait.
        self.break_off_scan();
        let called = (0..self.links.len()).find(|&index| self.links[index].stage == Stage::Calling);
        if let Some(index) = called {
            self.leave(index, Why::ByUser);
        }
        let (neighbour, paging) = match self.sighting(address) {
            Some(sighting) => (Some(&sighting.neighbour), sighting.paging),
            None => (None, Paging::default()),
        };
        let class = neighbour.map(|neighbour| neighbour.class).unwrap_or_default();
        self.pairing = Some(Pairing {
            address,
            class,
            name: neighbour.and_then(|neighbour| neighbour.name.clone()),
            code: if class.kind().has_keys() { format!("{:06}", chance % NUMBERS) } else { USUAL_CODE.into() },
            is_plain: false,
            is_asked: false,
            is_compared: false,
            key: None,
            record: None,
        });
        self.call(address, paging);
    }

    /// The user says that the number is the same, or that a device about which nobody
    /// can say anything is to be used.
    pub(super) fn confirm(&mut self, address: Address) {
        if let Some(pairing) = self.pairing_now(address)
            && core::mem::take(&mut pairing.is_asked)
        {
            pairing.is_compared = true;
            self.tell(Command::Same(address));
        } else if self.is_pairing(address)
            && let Some(index) = self.link_to(address).filter(|&index| self.links[index].stage == Stage::Doubted)
        {
            self.keep_new(index);
        }
    }

    /// The user does not want the device any more, or the number is another one.
    pub(super) fn refuse(&mut self, address: Address) {
        if !self.is_pairing(address) {
            return;
        }
        if self.pairing.as_ref().is_some_and(|pairing| pairing.is_asked) {
            self.tell(Command::NotSame(address));
        }
        if let Some(index) = self.link_to(address) {
            self.leave(index, Why::ByUser);
        }
    }

    /// The adapter needs the key of a device. It gets it only for one that is
    /// connected, so that what goes wrong in the adapter does not spread keys.
    pub(super) fn on_key_wanted(&mut self, address: Address) {
        let is_connected = self.link_to(address).is_some_and(|index| !self.links[index].is_leaving());
        let known = self.known(address).map(|known| &known.bond.key);
        // A key that was made just now has to be shown as well.
        let new = || self.pairing.as_ref().filter(|pairing| pairing.address == address)?.key.as_ref().map(|(key, _)| key);
        let answer = match known.or_else(new).filter(|_| is_connected) {
            Some(key) => Command::Key {
                address,
                key: key.clone(),
            },
            None => Command::NoKey(address),
        };
        self.tell(answer);
    }

    /// A device of the old kind is to be paired with a code.
    pub(super) fn on_code_wanted(&mut self, address: Address) {
        let Some(pairing) = self.pairing_with_code(address) else {
            return self.tell(Command::NoCode(address));
        };
        let digits = pairing.code.clone();
        if pairing.class.kind().has_keys() {
            let digits = digits.clone();
            self.news.push_back(News::Type { address, digits });
        }
        self.tell(Command::Code { address, digits });
        self.give_time_to_type(address);
    }

    pub(super) fn on_abilities_wanted(&mut self, address: Address) {
        let answer = match self.pairing_now(address) {
            Some(_) => Command::CanShowAndConfirm(address),
            None => Command::MayNotPair(address),
        };
        self.tell(answer);
    }

    /// The device has said what it has to pair with.
    pub(super) fn on_abilities(&mut self, address: Address, input_and_output: u8) {
        const NOTHING: u8 = 3;
        if let Some(pairing) = self.pairing_now(address) {
            pairing.is_plain = input_and_output == NOTHING;
        }
    }

    pub(super) fn on_confirmation_wanted(&mut self, address: Address, number: u32) {
        let Some(pairing) = self.pairing_now(address).filter(|pairing| number < NUMBERS && !pairing.is_asked) else {
            // Nobody has asked for it, or it is asked twice.
            self.tell(Command::NotSame(address));
            if self.is_pairing(address)
                && let Some(index) = self.link_to(address)
            {
                self.leave(index, Why::WrongCode);
            }
            return;
        };
        if pairing.is_plain {
            // It shows no number that could be compared.
            return self.tell(Command::Same(address));
        }
        pairing.is_asked = true;
        self.news.push_back(News::Confirm { address, number });
    }

    pub(super) fn on_number_to_type(&mut self, address: Address, number: u32) {
        if self.pairing_now(address).is_some() && number < NUMBERS {
            let digits = format!("{number:06}");
            self.news.push_back(News::Type { address, digits });
        }
    }

    pub(super) fn on_new_key(&mut self, address: Address, key: LinkKey, kind: u8) {
        let kind_of_key = KeyKind::from_number(kind);
        let pairing = if kind_of_key == Some(KeyKind::Code) { self.pairing_with_code(address) } else { self.pairing_now(address) };
        if let Some(pairing) = pairing {
            match kind_of_key {
                Some(kind) => pairing.key = Some((key, kind)),
                None => {
                    if let Some(index) = self.link_to(address) {
                        self.leave(index, Why::NotEncrypted);
                    }
                }
            }
        } else if kind == CHANGED_KEY && self.has_proven(address) {
            // A device that has shown its key may agree on another one, which
            // counts from the next time on.
            self.change_bond(address, |bond| bond.key = key);
        }
    }

    /// Asks for the name of the device if it was not said before.
    pub(super) fn ask_for_missing_name(&mut self) {
        if let Some(Pairing { address, name: None, .. }) = self.pairing {
            let paging = self.sighting(address).map(|sighting| sighting.paging).unwrap_or_default();
            self.tell(Command::AskName { address, paging });
        }
    }

    /// The name of a device that is being paired or has just been.
    pub(super) fn take_name(&mut self, address: Address, name: &str) {
        if let Some(pairing) = self.pairing.as_mut().filter(|pairing| pairing.address == address) {
            pairing.name = Some(name.into());
        } else if self.known(address).is_some_and(|known| known.bond.name.is_none()) {
            self.change_bond(address, |bond| bond.name = Some(name.into()));
        }
    }

    /// Looks at what the device that is being paired has said of itself, and keeps
    /// it for the end of the pairing.
    pub(super) fn look_at(&mut self, record: Record) -> Verdict {
        let Some(pairing) = &mut self.pairing else { return Verdict::Useless };
        let kind = pairing.class.kind();
        let Some((_, roles)) = hidp::choose(&record, kind) else { return Verdict::Useless };
        // On an old device with keys the code was typed, and on others it is the
        // same for all.
        let is_proven = match pairing.key {
            Some((_, KeyKind::Confirmed)) => true,
            Some((_, KeyKind::Code)) => kind.has_keys(),
            Some((_, KeyKind::Unconfirmed)) => pairing.is_compared,
            None => return Verdict::Useless,
        };
        pairing.record = Some(record);
        let can_type = roles.iter().any(|role| matches!(role, Role::Keyboard(_)));
        if can_type && !is_proven { Verdict::Ask } else { Verdict::Use }
    }

    /// Ends the pairing with what will be remembered. `None` if there is no key, or
    /// if nothing is known of the device; then it is still being paired.
    pub(super) fn finish_pairing(&mut self) -> Option<Bond> {
        let pairing = self.pairing.take_if(|pairing| pairing.key.is_some() && pairing.record.is_some())?;
        let (key, kind) = pairing.key?;
        Some(Bond {
            address: pairing.address,
            name: pairing.name,
            class: pairing.class,
            key,
            kind,
            record: pairing.record?,
        })
    }
}
