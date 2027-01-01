# Sound

What programs play is heard on a computer with Intel HD Audio. In spite of its
name that is what makes the sound in nearly every PC since 2004, whoever has
made it: a controller in the chipset, and behind it one or more codecs, the
chips that the loudspeakers and the sockets hang on. DuffOS finds out from each
codec which way leads to what, so there is one driver for all of them. **No
real one was ever met.** Sound was heard in QEMU, whose codecs are the simplest
there can be; how a way is found through others was tried with some that were
made up for the tests.

**Headsets, headphones and loudspeakers on a USB cable** play as well, if they
speak USB audio 1.0 or 2.0, as nearly all do. One is used from the moment it is
plugged in, also while something plays, and when it is pulled out the sound
goes on where it was before; about 40 ms are lost each time. Of these, too,
**no real one was ever heard**: they were QEMU's loudspeaker and a headset that
the build tool plays.

* Several programs are heard at once, each as loud as it wants to be, below the
  volume for everything.
* **The volume** is a number from 0 to 100, 60 if nobody has said anything, and
  headphones have one of their own. It is changed at the loudspeaker in the
  taskbar, with the keys for it on a keyboard, and on the page *Sound* of
  Settings (see **How loud it is** in [Using DuffOS](desktop.md)); the
  registry has it in `system/sound/`, so `reg set system/sound/volume = 35`
  counts at once as well. What was changed is on the disk half a second after
  the last change.
* **What is plugged in is what is heard**, what was plugged in last on a USB
  cable first, then headphones; then what is built in. When something is
  plugged in or pulled out the sound moves in the middle of a tone. Another
  output can be chosen, in the panel of the taskbar or in Settings, and is used
  from then on whenever something can be heard on it.
* **Without such a device** nothing is heard, and everything else goes on: a
  program that plays takes as long as it would otherwise, and can ask whether
  anybody hears it. The log says which it is, `Started sound (...)` or `No sound
  device found`.
* A program that is late with its sound falls silent for a moment instead of
  crackling. One that crashes or is ended in the middle of it fades out; what
  one has finished writing before it ends is played to its end.

**What there is to play with** is Player, for music in files (see [Using
DuffOS](desktop.md)), the test on the page *Sound* of Settings, and a sample
program. Clock rings with it; the notifications are silent still.

```
/> /samples/beep.app 440 1000
Playing 440 Hz
Played 1000 ms.
/> /samples/beep.app list
Plays: Line output of Intel HD Audio (in use)
```

After its name come how high the tone is, in hertz, how long it is, in
milliseconds, and how loud, from 0 to 100. `beep.app long 440` plays until
Ctrl+C. Where nobody can hear it, it says that.

**For programs**, the SDK has the module `duffos_sdk::sound`: a program opens
an output for as many numbers a second as its sound has, writes, and waits
while there is a third of a second still to be heard. It can stop, go on, throw
away what waits, and ask how far it is. It has eight outputs at most, and all
programs together thirty-two. The keys for music (play and pause, next,
previous, stop) come to the window of the program that has opened a sound, or
gone on with one, last.

**What the sound of this version does not do:** record, so the microphone of a
headset is there and not used; more than two channels; sound over a cable to a
screen (HDMI, DisplayPort) or by a digital output; a volume for each program in
the panel of the taskbar; the second pair of loudspeakers that some laptops
have, for the low tones; a codec that stays silent until it is told something
only its maker knows; on USB, devices that want the computer to find out how
fast they are from what they record (they play, and click now and then), and
MIDI.
