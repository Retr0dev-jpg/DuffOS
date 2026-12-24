//! What a virtual machine plays its sound on. Nobody hears it: QEMU writes it into
//! a file in the folder of the machine, which [`crate::sound`] listens to.

use crate::Result;
use crate::sound::RATE;

/// The sound part of a machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sound {
    /// Whether what the machine plays is written down. It is if the script says
    /// anything about sound.
    pub recorded: bool,
    /// Its sound controllers, by the names of [`CONTROLLERS`].
    pub controllers: Vec<String>,
}

/// The file with what the machine has played, in its folder.
pub const RECORDING: &str = "sound.wav";
/// The name QEMU knows that file by. A device that plays says it: `audiodev=<name>`.
pub(super) const RECORDER: &str = "sound";

/// A sound controller and the codec behind it, which is what plays.
struct Controller {
    /// The name a script uses. QEMU knows the controller by it as well.
    name: &'static str,
    device: &'static str,
    codec: Option<&'static str>,
}

/// The sound controllers a machine can have. All are Intel HD Audio.
const CONTROLLERS: &[Controller] = &[
    // That of an ICH6, with a codec that plays and records. It interrupts by a message.
    Controller { name: "hda", device: "intel-hda", codec: Some("hda-duplex") },
    // The same with nothing but the line of the old PCI bus.
    Controller { name: "hda-line", device: "intel-hda,msi=off", codec: Some("hda-duplex") },
    // That of an ICH9, with a codec that only plays.
    Controller { name: "hda-ich9", device: "ich9-intel-hda", codec: Some("hda-output") },
    // A codec with a loudspeaker and a microphone in place of the line sockets.
    Controller { name: "hda-micro", device: "intel-hda", codec: Some("hda-micro") },
    // One that nothing is connected to.
    Controller { name: "hda-empty", device: "intel-hda", codec: None },
];

/// Whether there is such a controller.
pub fn is_controller(name: &str) -> bool {
    CONTROLLERS.iter().any(|controller| controller.name == name)
}

/// The names of the controllers, for whoever has written another one.
pub fn controllers() -> String {
    CONTROLLERS.iter().map(|controller| controller.name).collect::<Vec<_>>().join(", ")
}

impl Sound {
    /// QEMU's options for the controllers and for the file.
    pub(super) fn arguments(&self) -> Result<Vec<String>> {
        let mut arguments = Vec::new();
        if self.recorded {
            arguments.extend(["-audiodev".into(), format!("wav,id={RECORDER},path={RECORDING},out.frequency={RATE}")]);
        }
        for name in &self.controllers {
            let known = CONTROLLERS.iter().find(|controller| controller.name == name);
            let Controller { device, codec, .. } =
                known.ok_or_else(|| format!("unknown sound controller {name:?} (use one of: {})", controllers()))?;
            arguments.extend(["-device".into(), format!("{device},id={name}")]);
            if let Some(codec) = codec {
                arguments.extend(["-device".into(), format!("{codec},audiodev={RECORDER},bus={name}.0")]);
            }
        }
        Ok(arguments)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_of_a_machine_as_qemu_is_told() {
        let arguments = |controllers: &[&str]| {
            let controllers = controllers.iter().map(|name| name.to_string()).collect();
            Sound { recorded: true, controllers }.arguments().map(|arguments| arguments.join(" "))
        };
        assert!(Sound::default().arguments().unwrap().is_empty());
        let file = "-audiodev wav,id=sound,path=sound.wav,out.frequency=48000";
        assert_eq!(arguments(&[]).unwrap(), file);
        assert_eq!(
            arguments(&["hda"]).unwrap(),
            format!("{file} -device intel-hda,id=hda -device hda-duplex,audiodev=sound,bus=hda.0")
        );
        assert_eq!(
            arguments(&["hda-empty", "hda-line"]).unwrap(),
            format!(
                "{file} -device intel-hda,id=hda-empty -device intel-hda,msi=off,id=hda-line \
                 -device hda-duplex,audiodev=sound,bus=hda-line.0"
            )
        );
        let loudspeaker = super::super::usb::device(super::super::usb::LOUDSPEAKER).unwrap();
        assert!(loudspeaker.contains(&format!(",audiodev={RECORDER},")), "{loudspeaker}");
        assert!(arguments(&["trumpet"]).unwrap_err().to_string().contains("hda, hda-line, hda-ich9"));
    }
}
