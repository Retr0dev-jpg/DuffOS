//! Bluetooth, for the Settings program: whether there is an adapter that works, which devices are paired
//! and which are near, and pairing one.
//!
//! Every call here is for the programs of the system only, any other gets [`Error::NotAllowed`]: which devices
//! are near says something about who is. A pairing holds for the whole computer, so [`pair`], [`confirm`] and
//! [`forget`] need an administrator where there are users ([`crate::rights::with_administrator`]).
//!
//! The calls that want something answer at once. What comes of it [`status`] and [`devices`]
//! say, which are to be asked now and then: twice a second is enough.
//!
//! What is typed on a keyboard comes as from any other, and nobody can ask for it here.
//!
//! Whether Bluetooth is on is a value of the registry, `system/bluetooth/on`.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::bluetooth as abi;
use duffos_abi::{BluetoothInfo, BluetoothRecord, Error, call, from_bytes};

use crate::sys;

/// How it stands with the adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adapter {
    /// There is none that DuffOS knows.
    None,
    /// Bluetooth is switched off.
    Off,
    /// It is being started.
    Starting,
    On,
    /// It waits for a file of its maker, which DuffOS does not have.
    NeedsFile,
    /// It only knows Bluetooth Low Energy.
    LowEnergy,
    /// It does not answer, or not as it should.
    Failed,
    /// The system was started in safe mode.
    SafeMode,
}

/// How far a pairing is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The device is being talked to.
    Begun,
    /// The user is to say whether the device shows this number, with [`confirm`] or [`refuse`].
    Compare(u32),
    /// The user is to type this number on the device, and Enter.
    Type(u32),
    /// Nobody can say whether it is the device that the user means. He is to say whether he wants
    /// it all the same, with [`confirm`] or [`refuse`].
    Unproven,
    Done,
    Failed(Why),
}

/// The pairing that was begun last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pairing {
    /// The address of the device.
    pub address: u64,
    pub step: Step,
}

/// How it stands with Bluetooth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub adapter: Adapter,
    /// What the adapter calls itself. Empty if it does not say.
    pub name: String,
    /// The port of the adapter, and those of the hubs on the way there: `5-2`.
    pub place: String,
    /// Devices are being looked for.
    pub is_scanning: bool,
    /// `None` if none was begun yet.
    pub pairing: Option<Pairing>,
}

/// Why something about a device has come to nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    NoAnswer,
    Lost,
    /// The device has ended the connection.
    Ended,
    /// The device does not want to be paired.
    Declined,
    WrongCode,
    /// The device does not know this computer any more.
    ForgotUs,
    /// It uses the address of a paired device and cannot prove that it is that one.
    Impostor,
    /// What it sends would not be protected from being listened to, or badly.
    NotEncrypted,
    NoInputDevice,
    /// DuffOS does not understand what it sends.
    NotUsable,
    ByUser,
    AdapterOff,
    Busy,
    PairedAlready,
    TooMany,
    LowEnergy,
    Other,
}

impl Why {
    fn of(number: u8) -> Option<Self> {
        Some(match number {
            abi::WHY_NOTHING => return None,
            abi::WHY_NO_ANSWER => Why::NoAnswer,
            abi::WHY_LOST => Why::Lost,
            abi::WHY_ENDED => Why::Ended,
            abi::WHY_DECLINED => Why::Declined,
            abi::WHY_WRONG_CODE => Why::WrongCode,
            abi::WHY_FORGOT_US => Why::ForgotUs,
            abi::WHY_IMPOSTOR => Why::Impostor,
            abi::WHY_NOT_ENCRYPTED => Why::NotEncrypted,
            abi::WHY_NO_INPUT_DEVICE => Why::NoInputDevice,
            abi::WHY_NOT_USABLE => Why::NotUsable,
            abi::WHY_BY_USER => Why::ByUser,
            abi::WHY_ADAPTER_OFF => Why::AdapterOff,
            abi::WHY_BUSY => Why::Busy,
            abi::WHY_PAIRED_ALREADY => Why::PairedAlready,
            abi::WHY_TOO_MANY => Why::TooMany,
            abi::WHY_LOW_ENERGY => Why::LowEnergy,
            _ => Why::Other,
        })
    }
}

/// What a device is, as it says itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Keyboard,
    Mouse,
    KeyboardAndMouse,
    /// Something else that is worked with the hands.
    OtherInput,
    Other,
}

/// How it stands with a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// It was found.
    Nearby,
    /// It was found, and cannot be paired: it only speaks Bluetooth Low Energy.
    LowEnergy,
    /// It is paired and not here. If it was not used the last time, this says why.
    Away(Option<Why>),
    /// It is paired and being called.
    Connecting,
    Connected,
}

/// A device that is paired or near.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Its address, which the calls know it by: `34:88:5D:00:00:01` is `0x34885D000001`.
    pub address: u64,
    pub kind: Kind,
    pub state: State,
    /// How strongly it was heard, in dBm.
    pub strength: Option<i8>,
    /// What it calls itself. Empty as long as it has not said it. Anybody can give a device any
    /// name.
    pub name: String,
}

impl Device {
    /// Whether it is paired.
    pub fn is_paired(&self) -> bool {
        matches!(self.state, State::Away(_) | State::Connecting | State::Connected)
    }
}

impl From<BluetoothInfo> for Status {
    fn from(info: BluetoothInfo) -> Self {
        let step = match info.step {
            abi::PAIRING_NONE => None,
            abi::PAIRING_COMPARE => Some(Step::Compare(info.number)),
            abi::PAIRING_TYPE => Some(Step::Type(info.number)),
            abi::PAIRING_UNPROVEN => Some(Step::Unproven),
            abi::PAIRING_DONE => Some(Step::Done),
            abi::PAIRING_FAILED => Some(Step::Failed(Why::of(info.why).unwrap_or(Why::Other))),
            _ => Some(Step::Begun),
        };
        Self {
            adapter: match info.state {
                abi::ADAPTER_NONE => Adapter::None,
                abi::ADAPTER_OFF => Adapter::Off,
                abi::ADAPTER_STARTING => Adapter::Starting,
                abi::ADAPTER_ON => Adapter::On,
                abi::ADAPTER_NEEDS_FILE => Adapter::NeedsFile,
                abi::ADAPTER_LOW_ENERGY => Adapter::LowEnergy,
                abi::ADAPTER_SAFE_MODE => Adapter::SafeMode,
                _ => Adapter::Failed,
            },
            name: info.name().into(),
            place: info.place().into(),
            is_scanning: info.is_scanning != 0,
            pairing: step.map(|step| Pairing { address: info.pairing, step }),
        }
    }
}

impl From<BluetoothRecord> for Device {
    fn from(record: BluetoothRecord) -> Self {
        Self {
            address: record.address,
            kind: match record.kind {
                abi::KIND_KEYBOARD => Kind::Keyboard,
                abi::KIND_MOUSE => Kind::Mouse,
                abi::KIND_BOTH => Kind::KeyboardAndMouse,
                abi::KIND_INPUT => Kind::OtherInput,
                _ => Kind::Other,
            },
            state: match record.state {
                abi::DEVICE_NEARBY => State::Nearby,
                abi::DEVICE_LOW_ENERGY => State::LowEnergy,
                abi::DEVICE_CONNECTING => State::Connecting,
                abi::DEVICE_CONNECTED => State::Connected,
                _ => State::Away(Why::of(record.why)),
            },
            strength: (record.strength != 0).then_some(record.strength as i8),
            name: record.name().into(),
        }
    }
}

/// How it stands with Bluetooth.
pub fn status() -> Result<Status, Error> {
    let mut info = BluetoothInfo::empty();
    // SAFETY: the kernel writes a record of this kind to the address, and that is this
    // function's.
    unsafe { sys::ask(call::BLUETOOTH_INFO, [&raw mut info as u64, 0, 0, 0, 0, 0]) }?;
    Ok(info.into())
}

/// The paired devices, and behind them those that were found.
pub fn devices() -> Result<Vec<Device>, Error> {
    const RECORD: usize = core::mem::size_of::<BluetoothRecord>();
    let mut buffer = alloc::vec![0u8; 16 * RECORD];
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer, which is
        // this function's.
        let needed = unsafe { sys::ask(call::BLUETOOTH_LIST, [buffer_at, buffer_len, 0, 0, 0, 0]) }? as usize;
        if needed <= buffer.len() {
            let records = buffer[..needed].as_chunks::<RECORD>().0;
            return Ok(records.iter().filter_map(|record| from_bytes::<BluetoothRecord>(record)).map(Device::from).collect());
        }
        buffer.resize(needed, 0);
    }
}

fn control(what: u64, address: u64) -> Result<(), Error> {
    sys::ask_plain(call::BLUETOOTH_CONTROL, [what, address, 0, 0, 0, 0]).map(drop)
}

/// Looks for devices for the next quarter of a minute. Whoever wants to look longer says it again.
pub fn scan() -> Result<(), Error> {
    control(abi::SCAN, 0)
}

pub fn stop_scan() -> Result<(), Error> {
    control(abi::STOP_SCAN, 0)
}

/// Begins to pair a device that was found. What comes of it stands in [`Status::pairing`].
pub fn pair(address: u64) -> Result<(), Error> {
    control(abi::PAIR, address)
}

/// What the user was asked about the device is as it should be.
pub fn confirm(address: u64) -> Result<(), Error> {
    control(abi::CONFIRM, address)
}

/// It is not, or the device is not to be paired any more.
pub fn refuse(address: u64) -> Result<(), Error> {
    control(abi::REFUSE, address)
}

/// Calls a paired device.
pub fn connect(address: u64) -> Result<(), Error> {
    control(abi::CONNECT, address)
}

/// Ends the connection to a paired device. It is not called any more, but let in if it calls itself.
pub fn disconnect(address: u64) -> Result<(), Error> {
    control(abi::DISCONNECT, address)
}

/// Ends the pairing with a device and throws its key away.
pub fn forget(address: u64) -> Result<(), Error> {
    control(abi::FORGET, address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_kernel_writes_is_read() {
        let mut info = BluetoothInfo { state: abi::ADAPTER_ON, is_scanning: 1, ..BluetoothInfo::empty() };
        info.set_texts("5-2", "Lab Bluetooth");
        let status = Status::from(info);
        assert_eq!((status.adapter, status.is_scanning, status.pairing), (Adapter::On, true, None));
        assert_eq!((status.place.as_str(), status.name.as_str()), ("5-2", "Lab Bluetooth"));

        let step = |step, why| {
            let info = BluetoothInfo { pairing: 7, number: 4_213, step, why, ..BluetoothInfo::empty() };
            Status::from(info).pairing.map(|pairing| pairing.step)
        };
        for (number, expected) in [
            (abi::PAIRING_BEGUN, Step::Begun),
            (abi::PAIRING_COMPARE, Step::Compare(4_213)),
            (abi::PAIRING_TYPE, Step::Type(4_213)),
            (abi::PAIRING_UNPROVEN, Step::Unproven),
            (abi::PAIRING_DONE, Step::Done),
        ] {
            assert_eq!(step(number, 0), Some(expected));
        }
        assert_eq!(step(abi::PAIRING_FAILED, abi::WHY_WRONG_CODE), Some(Step::Failed(Why::WrongCode)));
        // A later system may know more reasons.
        assert_eq!(step(abi::PAIRING_FAILED, 200), Some(Step::Failed(Why::Other)));
    }

    #[test]
    fn devices_are_read() {
        let mut record = BluetoothRecord { address: 0x3488_5D00_0001, kind: abi::KIND_KEYBOARD, strength: -50i8 as u8, ..BluetoothRecord::empty() };
        record.set_name("K480");
        let device = Device::from(record);
        assert_eq!((device.kind, device.state, device.strength), (Kind::Keyboard, State::Nearby, Some(-50)));
        assert!(!device.is_paired() && device.name == "K480");
        let away = Device::from(BluetoothRecord { state: abi::DEVICE_AWAY, why: abi::WHY_IMPOSTOR, ..record });
        assert_eq!((away.state, away.is_paired()), (State::Away(Some(Why::Impostor)), true));
        let away = Device::from(BluetoothRecord { state: abi::DEVICE_AWAY, strength: 0, ..record });
        assert_eq!((away.state, away.strength), (State::Away(None), None));
        assert!(Device::from(BluetoothRecord { state: abi::DEVICE_CONNECTED, ..record }).is_paired());
    }
}
