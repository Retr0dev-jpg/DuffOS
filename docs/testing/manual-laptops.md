# Checklist for laptops, power and speed

**Code:** `kernel/src/acpi/devices/`, `kernel/src/economy.rs`, `kernel/src/drivers/i2c/`, `crates/hid/src/touchpad.rs`, `kernel/src/gui/timing.rs`

What to try with a touchpad, a battery, the fans and the speed of the screen, on a computer that has gone through
[A first try on a PC](first-pc.md). **No laptop has ever run DuffOS.** Note the model and the log
(`dmesg > /Home/Documents/log.txt`) in any case.

## Touchpads

- [ ] The log has `Started ... touchpad driver` with the number of fingers and the size in millimetres. Are they right? A `[ WARN ]` with
      `I2C input device` has the reason why not. With neither, look for "basic" and "advanced" in the setup of the firmware.
- [ ] One finger, slowly to a letter and quickly across the screen. Which speed on the page *Mouse and touchpad* fits? If it is not
      5, say so.
- [ ] A tap, two taps, a tap with two and with three fingers; tap and drag; the pad pressed at the left, at the lower right, with two fingers.
- [ ] Two fingers that scroll: too fast, too slow? Does anything happen that you did not mean, for example while you type?
- [ ] On the battery, two minutes without a touch: the first movement comes a tenth of a second late at most.
- [ ] A tablet whose keyboard is on I2C: keys repeat, and Caps Lock has its light.

## Battery, brightness and lid

- [ ] `power` at the prompt: battery, brightness, lid, temperature. Can the numbers be true? Note what is missing, and every `[ WARN ]` with
      `Battery`, `Thermal zone` or `Fan`.
- [ ] The plug out and in: the sign in the taskbar follows within half a minute. Is the time left about what another system says?
- [ ] The keys for the brightness: **one level for each press, or two?** Two means that the firmware changes it as well. Then `power /brightness 60`, the
      darkest level, and a restart.
- [ ] The other keys of the top row: which do nothing?
- [ ] The lid: two lines in the log, nothing else. After `reg set system/power/lid = shut down` closing it shuts the computer down.
- [ ] The battery emptied to nothing, with all work saved but one test in Notepad: a notification at 10 and 5 %, a question at 3 %, off at
      1 %. **At how many per cent did it really go off?**

## Power, heat and the clock

- [ ] `/samples/threads.app load 900`: do the fans turn, and what does `power` say of the temperature? If DuffOS switches a cold computer off as
      too hot, `acpi=off` leaves the sensor alone.
- [ ] Ten minutes with nothing open: the fan is quiet. At the shutdown `Stopped processor power management (...)` says how long the
      processors rested.
- [ ] How long a laptop lasts with *Saving* and with *Fast*.
- [ ] **The clock after a day without network**: more than ten seconds wrong are worth a note.
- [ ] The first key and the first movement of the mouse after a quiet minute: nothing is lost, and music has no gaps.
- [ ] A time set by hand, without network, is still right after a minute without power.

## How long a picture takes

Nobody has measured how fast the desktop paints on a real screen. Use an image of `cargo xtask image --features
test-mirror,crash-test`, on the largest size of the screen.

1. Type `crash keys`, which begins anew.
2. Do **one** thing for ten seconds: type in Notepad on the whole screen, drag a large window over another, go through the Menu, or
   show a moving GIF on the whole screen.
3. `crash keys` again, then `dmesg | tail`. The line to note is `painted: P pictures, D pixels drawn in T1 us, S pixels to the screen in T2 us`.

| Work out | What it means |
|---|---|
| `4 * S / T2`, megabytes a second to the screen | over 1,000 is good. Under 200 something is wrong with the memory of the screen: note the line `Framebuffer is mapped ...` |
| `(T1 + T2) / P`, microseconds for a picture | under 8,000 is good. Over that, the larger of `T1` (painting) and `T2` (the way to the screen) is what to work on |
