//! A device that is not as it should be. What a device says about itself comes
//! from its maker, or from somebody who wants to break into the computer with
//! it, and none of it may stop the system or bring it out of step.
//!
//! `usb-lab plug <lie>` plugs in a new one, which lies in one of these ways:
//!
//! | Name | What is wrong with it |
//! |---|---|
//! | `length-zero` | a descriptor in its configuration has the length zero |
//! | `length-beyond` | a descriptor goes on behind the end of the configuration |
//! | `total-too-large` | it says 4000 bytes and sends 34 |
//! | `total-too-small` | it says that the whole configuration has 3 bytes |
//! | `header-cut` | the configuration itself says that it has 4 bytes |
//! | `five-bytes` | it sends the first 5 bytes of the configuration and no more |
//! | `more-interfaces` | it says that it has one interface, and has three |
//! | `interface-twice` | two interfaces have the same number |
//! | `two-hundred-interfaces` | two hundred keyboards share one endpoint |
//! | `control-endpoint` | the reports are to come from the control endpoint |
//! | `packet-zero` | the packets of its reports have no bytes |
//! | `packet-huge` | they have 2047 bytes, where 64 are the most |
//! | `association` | 255 interfaces belong together, and one of them is there |
//! | `no-configuration` | it has nothing that could be selected |
//! | `many-configurations` | it has 255, with nothing in any that is of use |
//! | `lights-ignored` | a keyboard that says nothing, not even no, when it is told its lights |
//! | `second-configuration` | the keyboard is in the second one (no lie, but rare) |
//! | `report-cut` | its report descriptor ends in the middle |
//! | `report-beyond` | it says that the report descriptor has 4000 bytes, and sends all it has |
//! | `report-none` | its report descriptor has no bytes |
//! | `report-refused` | it says that it has a report descriptor, and refuses it |
//! | `report-nonsense` | its report descriptor is a row of the byte FF |
//! | `report-huge` | a report has 65535 numbers of 32 bits |
//! | `pad-endless` | a touchpad that says it is 43 kilometres long, and as wide |
//! | `mouse-report-refused` | a mouse with the boot protocol that refuses its report descriptor |
//! | `mouse-protocol-refused` | a mouse that refuses every protocol, the one for the boot too |
//! | `mouse-keeps-its-reports` | a mouse that refuses every protocol as well, and sends the reports that it describes (no lie) |
//! | `keyboard-keeps-its-reports` | the same for a keyboard, which types a letter |
//! | `mouse-without-numbers` | such a mouse, whose reports have no number in front although it describes one |
//! | `odd-reports` | a keyboard whose reports are too short, too long, or have every key in them; the last one is good, and turns the volume up |
//!
//! Most of them play the keyboard of [`super::keyboard`], or the one with the
//! boot protocol, which every system knows. Those with reports send them as soon
//! as the machine wants to have them.

use std::time::Instant;

use crate::Result;

use super::descriptors::{Answer, CLASS_HID, Descriptors, INTERRUPT, REPORTS, Setup, configuration, device, endpoint, hid, interface};
use super::{Device, Timetable, keyboard};

pub const NAME: &str = "liar";
const PRODUCT: u16 = 3;
/// Between two reports.
const REPORT_MS: u64 = 50;

/// What a liar tells.
struct Story {
    configurations: Vec<Vec<u8>>,
    /// How many it says it has.
    count: u8,
    report: Option<Vec<u8>>,
    /// Whether it takes the request for a protocol.
    has_protocols: bool,
    /// Whether it leaves the request that sets its lights without an answer.
    ignores_lights: bool,
    reports: Vec<Vec<u8>>,
}

impl Story {
    /// A device with these configurations that refuses its report descriptor.
    fn of(configurations: Vec<Vec<u8>>) -> Self {
        Self {
            count: configurations.len() as u8,
            configurations,
            report: None,
            has_protocols: true,
            ignores_lights: false,
            reports: Vec::new(),
        }
    }

    /// A device with one configuration, with these descriptors in it.
    fn with(body: &[u8]) -> Self {
        Self::of(vec![configuration(1, 1, body)])
    }

    /// A device without the boot protocol that has this report descriptor, and
    /// says that it has so many bytes.
    fn described(report: Vec<u8>, bytes: usize) -> Self {
        let body = [interface(0, 0, 0, 1), hid(bytes as u16), endpoint(REPORTS, INTERRUPT, 64, 4)].concat();
        Self { report: Some(report), ..Self::with(&body) }
    }
}

/// The keyboard with the boot protocol, as an interface with this number and this
/// endpoint.
fn boot_keyboard(number: u8, address: u8) -> Vec<u8> {
    [interface(number, 1, 1, 1), hid(63), endpoint(address, INTERRUPT, 8, 10)].concat()
}

/// The same with packets of another length, on which Enter is pressed.
fn boot_keyboard_with_packets(packet: u16) -> Story {
    let body = [interface(0, 1, 1, 1), hid(63), endpoint(REPORTS, INTERRUPT, packet, 10)].concat();
    Story { reports: vec![vec![0, 0, 0x28, 0, 0, 0, 0, 0], vec![0; 8]], ..Story::with(&body) }
}

/// The same for a mouse.
fn boot_mouse(number: u8, address: u8) -> Vec<u8> {
    [interface(number, 1, 2, 1), hid(52), endpoint(address, INTERRUPT, 4, 10)].concat()
}

/// An interface that only its maker knows.
fn of_the_maker() -> Vec<u8> {
    let mut interface = interface(0, 0, 0, 1);
    interface[5] = 0xFF;
    [interface, endpoint(REPORTS, INTERRUPT, 8, 10)].concat()
}

/// A device in the mouse's place: a click of the left button in the boot
/// protocol, without a movement.
fn mouse() -> Story {
    Story { reports: vec![vec![1, 0, 0], vec![0, 0, 0]], ..Story::with(&boot_mouse(0, REPORTS)) }
}

/// A device with one interface for the boot protocol, a keyboard (1) or a mouse (2), that refuses to be told
/// of any protocol and has this report descriptor.
fn without_protocols(protocol: u8, report: &[u8], reports: Vec<Vec<u8>>) -> Story {
    let body = [interface(0, 1, protocol, 1), hid(report.len() as u16), endpoint(REPORTS, INTERRUPT, 32, 10)].concat();
    Story { report: Some(report.to_vec()), has_protocols: false, reports, ..Story::with(&body) }
}

/// A mouse of two buttons whose reports have the number 1.
#[rustfmt::skip]
const NUMBERED_MOUSE: &[u8] = &[
    0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x85, 0x01, 0x09, 0x01, 0xA1, 0x00,
    0x05, 0x09, 0x19, 0x01, 0x29, 0x02, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x02, 0x81, 0x02,
    0x75, 0x06, 0x95, 0x01, 0x81, 0x03,
    0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x15, 0x81, 0x25, 0x7F, 0x75, 0x08, 0x95, 0x02, 0x81, 0x06,
    0xC0, 0xC0,
];

/// A liar, by its name in a script.
type Lie = (&'static str, fn() -> Story);

const LIES: &[Lie] = &[
    ("length-zero", || Story::with(&[boot_keyboard(0, REPORTS), vec![0, 0x24, 0], boot_mouse(1, 0x82)].concat())),
    ("length-beyond", || Story::with(&[boot_keyboard(0, REPORTS), vec![200, 0x24, 1]].concat())),
    ("total-too-large", || {
        let mut whole = configuration(1, 1, &boot_keyboard(0, REPORTS));
        whole[2..4].copy_from_slice(&4000u16.to_le_bytes());
        Story::of(vec![whole])
    }),
    ("total-too-small", || {
        let mut whole = configuration(1, 1, &boot_keyboard(0, REPORTS));
        whole[2..4].copy_from_slice(&3u16.to_le_bytes());
        Story::of(vec![whole])
    }),
    ("header-cut", || {
        let mut whole = configuration(1, 1, &boot_keyboard(0, REPORTS));
        whole[0] = 4;
        Story::of(vec![whole])
    }),
    ("five-bytes", || Story::of(vec![configuration(1, 1, &boot_keyboard(0, REPORTS))[..5].to_vec()])),
    ("more-interfaces", || {
        let mut third = interface(2, 6, 0x62, 1);
        third[5] = 8;
        Story::with(&[boot_keyboard(0, REPORTS), boot_mouse(1, 0x82), third, endpoint(0x83, 2, 64, 0)].concat())
    }),
    ("interface-twice", || Story::with(&[boot_keyboard(0, REPORTS), boot_mouse(0, 0x82)].concat())),
    ("two-hundred-interfaces", || {
        // Without the descriptors for their reports, or it would be more than
        // QEMU hands over in one request.
        let keyboard = |number| [interface(number, 1, 1, 1), endpoint(REPORTS, INTERRUPT, 8, 10)].concat();
        let body: Vec<u8> = (0..200).flat_map(keyboard).collect();
        Story::of(vec![configuration(1, 200, &body)])
    }),
    ("control-endpoint", || Story::with(&boot_keyboard(0, 0x80))),
    ("packet-zero", || boot_keyboard_with_packets(0)),
    ("packet-huge", || boot_keyboard_with_packets(2047)),
    ("association", || Story::with(&[vec![8, 0x0B, 1, 255, CLASS_HID, 1, 1, 0], boot_keyboard(0, REPORTS)].concat())),
    ("no-configuration", || Story::of(Vec::new())),
    ("many-configurations", || Story::of(vec![configuration(1, 1, &of_the_maker()); 255])),
    ("lights-ignored", || Story { ignores_lights: true, ..Story::with(&boot_keyboard(0, REPORTS)) }),
    ("second-configuration", || {
        Story::of(vec![configuration(1, 1, &of_the_maker()), configuration(7, 1, &boot_keyboard(0, REPORTS))])
    }),
    ("report-cut", || {
        let cut = keyboard::REPORTS[..keyboard::REPORTS.len() - 9].to_vec();
        Story::described(cut.clone(), cut.len())
    }),
    ("report-beyond", || Story::described(keyboard::REPORTS.to_vec(), 4000)),
    ("report-none", || Story::described(Vec::new(), 0)),
    ("report-refused", || Story { report: None, ..Story::described(Vec::new(), keyboard::REPORTS.len()) }),
    ("report-nonsense", || Story::described(vec![0xFF; 200], 200)),
    ("report-huge", || {
        // The start of a keyboard's, with a bit for every key; then the size and
        // the number are others.
        #[rustfmt::skip]
        let huge = [
            0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x05, 0x07, 0x19, 0x00, 0x29, 0xFF, 0x15, 0x00, 0x25, 0x01,
            0x75, 0x20, 0x96, 0xFF, 0xFF, 0x81, 0x02, 0xC0,
        ];
        Story::described(huge.to_vec(), huge.len())
    }),
    ("pad-endless", || {
        // One finger: whether it touches, and where. From one end of the numbers of 32 bits to
        // the other, in hundredths of a millimetre.
        #[rustfmt::skip]
        let endless = [
            0x05, 0x0D, 0x09, 0x05, 0xA1, 0x01, 0x09, 0x22, 0xA1, 0x02, 0x09, 0x42, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02,
            0x05, 0x01, 0x26, 0xFF, 0x0F, 0x37, 0x00, 0x00, 0x00, 0x80, 0x47, 0xFF, 0xFF, 0xFF, 0x7F, 0x55, 0x0D, 0x65, 0x11,
            0x75, 0x10, 0x95, 0x02, 0x09, 0x30, 0x09, 0x31, 0x81, 0x02, 0xC0, 0xC0,
        ];
        // The finger touches for a moment, in the corner and then in the middle.
        let reports = vec![vec![1, 0, 0, 0, 0], vec![1, 0xFF, 0x07, 0xFF, 0x07], vec![0; 5]];
        Story { reports, ..Story::described(endless.to_vec(), endless.len()) }
    }),
    ("mouse-report-refused", mouse),
    ("mouse-protocol-refused", || Story { has_protocols: false, ..mouse() }),
    ("mouse-keeps-its-reports", || without_protocols(2, NUMBERED_MOUSE, vec![vec![1, 0, 20, 0], vec![1, 1, 0, 0], vec![1, 0, 0, 0]])),
    ("keyboard-keeps-its-reports", || {
        // The number, the modifier keys, and a bit for each of the others: X, and then Enter.
        let nothing = [&[1][..], &[0; 21]].concat();
        let (mut x, mut enter) = (nothing.clone(), nothing.clone());
        x[2 + 0x1B / 8] = 1 << (0x1B % 8);
        enter[2 + 0x28 / 8] = 1 << (0x28 % 8);
        without_protocols(1, keyboard::REPORTS, vec![x, nothing.clone(), enter, nothing])
    }),
    ("mouse-without-numbers", || without_protocols(2, NUMBERED_MOUSE, vec![vec![1, 5, 5]; 25])),
    ("odd-reports", || {
        let nothing = [&[1][..], &[0; 21]].concat();
        Story {
            reports: vec![
                Vec::new(),
                vec![1],
                vec![1, 2],
                vec![0xFF; 22],
                [&[1][..], &[0xFF; 21]].concat(),
                vec![1; 64],
                nothing,
                vec![2],
                vec![2, 0xFF, 0xFF],
                vec![2, 0, 0],
                vec![2, 0xE9, 0],
                vec![2, 0, 0],
            ],
            ..Story::described(keyboard::REPORTS.to_vec(), keyboard::REPORTS.len())
        }
    }),
];

pub struct Liar {
    descriptors: Descriptors,
    has_protocols: bool,
    ignores_lights: bool,
    reports: Timetable<Vec<u8>>,
}

impl Liar {
    /// One that has not said anything yet.
    pub fn new() -> Self {
        Self {
            descriptors: Descriptors {
                device: device(PRODUCT, 0),
                configurations: Vec::new(),
                product: "Lab Liar",
                texts: Vec::new(),
                report: None,
            },
            has_protocols: false,
            ignores_lights: false,
            reports: Timetable::new(),
        }
    }
}

impl Device for Liar {
    fn descriptors(&self) -> &Descriptors {
        &self.descriptors
    }

    fn plug(&mut self, words: &[String]) -> Result<()> {
        let [name] = words else {
            return Err(format!("the {NAME} has to know what to lie about: one name").into());
        };
        let (_, story) = LIES.iter().find(|(known, _)| known == name).ok_or_else(|| format!("the {NAME} knows no lie {name:?}"))?;
        let story = story();
        self.descriptors.device = device(PRODUCT, story.count);
        self.descriptors.configurations = story.configurations;
        self.descriptors.report = story.report;
        self.has_protocols = story.has_protocols;
        self.ignores_lights = story.ignores_lights;
        self.reports.clear();
        story.reports.into_iter().for_each(|report| self.reports.push(REPORT_MS, report));
        Ok(())
    }

    fn reset(&mut self) {}

    fn control(&mut self, setup: Setup, _: &[u8], said: &mut Vec<String>) -> Answer {
        match setup.what() {
            (0x21, 0x09) if self.ignores_lights => {
                said.push("is told its lights, and says nothing".into());
                Answer::Nothing
            }
            // SET_REPORT and SET_IDLE.
            (0x21, 0x09 | 0x0A) => Answer::DONE,
            // SET_PROTOCOL.
            (0x21, 0x0B) if self.has_protocols => Answer::DONE,
            _ => Answer::Stall,
        }
    }

    fn order(&mut self, words: &[String]) -> Result<()> {
        Err(format!("the {NAME} does nothing it is told: {}", words.join(" ")).into())
    }

    fn report(&mut self, now: Instant) -> Option<Vec<u8>> {
        self.reports.next(now)
    }

    fn is_at_rest(&self) -> bool {
        self.reports.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::super::descriptors::Tables;
    use super::*;

    fn plugged(lie: &str) -> Liar {
        let mut liar = Liar::new();
        liar.plug(&[lie.into()]).unwrap();
        liar
    }

    #[test]
    fn every_lie_is_described_and_there_once() {
        let described: Vec<&str> = include_str!("liar.rs")
            .lines()
            .map_while(|line| line.strip_prefix("//!"))
            .filter_map(|line| line.strip_prefix(" | `")?.split_once('`'))
            .map(|(name, _)| name)
            .collect();
        let known: Vec<&str> = LIES.iter().map(|(name, _)| *name).collect();
        assert_eq!(described, known);
        for name in &known {
            assert_eq!(known.iter().filter(|other| *other == name).count(), 1, "{name}");
        }
    }

    #[test]
    fn a_lie_is_what_it_is_called() {
        let whole = |lie: &str| plugged(lie).descriptors.configurations[0].clone();
        assert_eq!((whole("total-too-large").len(), &whole("total-too-large")[2..4]), (34, &4000u16.to_le_bytes()[..]));
        assert_eq!((whole("total-too-small").len(), whole("total-too-small")[2]), (34, 3));
        assert_eq!(whole("five-bytes").len(), 5);
        assert_eq!(whole("two-hundred-interfaces").len(), 9 + 200 * 16);
        assert_eq!(plugged("no-configuration").descriptors.device[17], 0);
        let many = plugged("many-configurations").descriptors;
        assert_eq!((many.device[17], many.configurations.len()), (255, 255));
        assert_eq!(plugged("second-configuration").descriptors.configuration(7).unwrap().len(), 34);
        // QEMU hands over 4096 bytes in one request and no more, and takes no
        // endpoint for reports without an interval.
        for (name, _) in LIES {
            for configuration in &plugged(name).descriptors.configurations {
                let tables = Tables::of(configuration, &[]);
                assert!(configuration.len() <= 4096, "{name}");
                assert!(tables.endpoints.iter().all(|endpoint| matches!(endpoint.kind, 0 | 255) || endpoint.interval > 0), "{name}");
            }
        }
    }

    #[test]
    fn only_one_keyboard_says_nothing_about_its_lights() {
        let lights = Setup { request_type: 0x21, request: 0x09, value: 0x0200, index: 0, length: 1 };
        let mut said = Vec::new();
        assert_eq!(plugged("length-beyond").control(lights, &[2], &mut said), Answer::DONE);
        assert!(said.is_empty());
        assert_eq!(plugged("lights-ignored").control(lights, &[2], &mut said), Answer::Nothing);
        assert_eq!(said, ["is told its lights, and says nothing"]);
    }

    #[test]
    fn the_endless_pad_is_as_long_as_a_number_can_be() {
        let descriptor = duffos_hid::parse(&plugged("pad-endless").descriptors.report.unwrap()).unwrap();
        let [duffos_hid::Role::Touchpad(pad)] = &duffos_hid::roles(&descriptor)[..] else { panic!("it is something else") };
        assert_eq!((pad.contacts.len(), pad.size()), (1, Some((u32::MAX, u32::MAX))));
    }

    #[test]
    fn a_liar_forgets_the_lie_before() {
        let mut liar = plugged("odd-reports");
        assert!(!liar.is_at_rest());
        assert_eq!(liar.report(Instant::now()), Some(Vec::new()));
        liar.plug(&["report-refused".into()]).unwrap();
        assert!(liar.is_at_rest() && liar.descriptors.report.is_none());
        for wrong in [&[][..], &["the-truth".into()], &["odd-reports".into(), "report-cut".into()]] {
            assert!(liar.plug(wrong).is_err(), "{wrong:?}");
        }
        assert!(liar.order(&["key".into(), "a".into()]).is_err());
    }

    #[test]
    fn a_mouse_can_refuse_to_be_one() {
        let set_protocol = |lie: &str| {
            let setup = Setup { request_type: 0x21, request: 0x0B, value: 0, index: 0, length: 0 };
            plugged(lie).control(setup, &[], &mut Vec::new())
        };
        assert_eq!(set_protocol("mouse-report-refused"), Answer::DONE);
        for name in ["mouse-protocol-refused", "mouse-keeps-its-reports", "keyboard-keeps-its-reports", "mouse-without-numbers"] {
            assert_eq!(set_protocol(name), Answer::Stall);
        }
    }

    /// What DuffOS makes of the reports of those that refuse to be told which to send.
    #[test]
    fn a_device_without_protocols_shows_what_it_is() {
        let shown = |lie: &str| {
            let descriptor = duffos_hid::parse(&plugged(lie).descriptors.report.unwrap()).unwrap();
            let mut promise = duffos_hid::Promise::new(&descriptor).unwrap();
            let (_, story) = LIES.iter().find(|(name, _)| *name == lie).unwrap();
            story().reports.iter().map(|report| promise.look(report)).find_map(|shown| shown)
        };
        assert_eq!(shown("mouse-keeps-its-reports"), Some(true));
        assert_eq!(shown("keyboard-keeps-its-reports"), Some(true));
        assert_eq!(shown("mouse-without-numbers"), Some(false));
    }
}
