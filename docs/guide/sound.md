# Sound

**Code:** `kernel/src/audio/`, `kernel/src/drivers/hda/`, `kernel/src/drivers/usb/`, `crates/audio/`, `DuffOS-Apps/beep/`

DuffOS plays sound through Intel HD Audio, which nearly every PC since 2004 has whoever made it, and through headsets, headphones and
loudspeakers on a USB cable. **No real sound device was ever heard**, only those of QEMU and a headset that the build tool plays.

## Volume and output

Use the loudspeaker in the taskbar (see [Volume](desktop.md#volume)), the volume keys of the keyboard, or the page *Sound* of
Settings, where **Test** plays something.

* **The volume** goes from 0 to 100 and is 60 until you change it. Headphones have a volume of their own.
* **What you plugged in last is what you hear**: USB first, then headphones, then what is built in. The sound moves while it plays.
  If you choose an output yourself, it is used whenever something can be heard on it.
* **Several programs** are heard at once.

At the prompt, or in the [registry](registry.md):

| Key | What it holds |
|---|---|
| `system/sound/volume`, `system/sound/volume headphones` | 0 to 100 |
| `system/sound/muted` | `yes` or `no` |
| `system/sound/output` | `automatic`, or the name that Settings shows |

`reg set system/sound/volume = 35` counts at once.

## If you hear nothing

1. Look whether the sign in the taskbar shows silence, and which output is chosen.
2. Look into [the log](log.md): `dmesg` has `Started sound (...)`, or `No sound device found`.
3. Try a tone at the prompt. The numbers are the pitch in hertz, the length in milliseconds and, if you want, the loudness from 0 to 100:

```
/> /samples/beep.app 440 1000
Playing 440 Hz
Played 1000 ms.
/> /samples/beep.app list
Plays: Line output of Intel HD Audio (in use)
```

`/samples/beep.app long 440` plays until Ctrl+C.

Without a sound device everything else works as usual, and a program that plays takes as long as it would otherwise.

To play music, use [Player](small-programs.md#player). How a program of your own plays sound is in
[the SDK](../sdk/services.md#sound).

## What does not work

* Recording: the microphone of a headset is not used.
* More than two channels, and sound over a cable to a screen (HDMI, DisplayPort) or by a digital output.
* A volume for each program, and sounds for notifications.
* The second pair of loudspeakers, for the low tones, that some laptops have.
* A sound chip that stays silent until it gets a command that only its maker knows.
* On USB: devices that speak neither USB audio 1.0 nor 2.0, and MIDI. Some devices that want to set the speed themselves click now and
  then.
