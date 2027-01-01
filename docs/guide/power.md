# Switching off, battery and saving power

**Code:** `kernel/src/power.rs`, `kernel/src/economy.rs`, `kernel/src/acpi/`, `crates/power/`, `crates/shell/src/commands/power.rs`, `DuffOS-Apps/settings/src/pages/power.rs`

How to shut the computer down, what DuffOS does when the battery runs out or the computer gets too hot, and how to set the
brightness and the speed of the processor.

**No real computer has run any of this yet.** Battery, brightness and heat were tried only with firmware tables written for the
tests.

## Switching off and restarting

Use *Shut down* or *Restart* in the Menu, `shutdown` or `reboot` at the prompt, or the power button of the computer. A
program with work that is not saved asks first, and *Cancel* leaves the computer on.

Holding the power button for some seconds switches the computer off without the system: nothing is saved.

To restart into safe mode, for example, use `reboot safe` or the page *Start* of [Settings](settings.md); see
[Starting](starting.md).

You choose what the power button and closing the lid do on the page *Power* of Settings:

| | If you choose nothing | Registry value (`shut down` or `nothing`) |
|---|---|---|
| power button | shuts the computer down | `system/power/power button` |
| closing the lid | does nothing | `system/power/lid` |

**DuffOS cannot put a computer to sleep.** Closing the lid does not save power, and a sleep button does nothing but write a
line to the log.

On a computer with [users](users.md), *Lock* and *Sign out* are in the Menu too, and Windows key+L locks the screen.

## The battery

The taskbar shows the battery and the page *Power* the details. At the prompt, `power` lists what the computer has:

```
/> power
Runs from         the battery
Battery           87 %, 2 h 55 min left
BAT0              TESTBAT by DUFFOS: 51.3 Wh of 57.0 Wh when new, 123 charges
Brightness        80 %
Lid               open
Temperature       40 degrees, too hot from 100 on
```

The values are up to half a minute old. The time left is missing in the first minute after you plug in or pull the plug.

| Battery at | What happens without the plug |
|----|---------|
| 10 % | a notification: plug the computer in |
| 5 % | another one |
| 3 % | the computer shuts down; programs ask about work that is not saved, and *Cancel* leaves it on |
| 1 % | the computer shuts down without asking: **what is not saved is lost** |

## Brightness

Use the brightness keys, the page *Power*, or `power /brightness 60`. The screen takes the nearest step that the firmware
offers, and the choice is kept for the next start.

You can set it only on computers with a battery or a lid whose firmware offers it. If the screen fails to follow twice,
DuffOS stops offering it until the next start. The darkest step can be black on some screens: the key for more light or the
command brings the picture back.

## Saving power

Idle processors rest as deep as the computer allows; you do not have to switch that on. On processors whose speed can be
set (Intel, since about 2015) the page *Power* also has the row *Processor*:

| Choice | Effect |
|---|---|
| *Saving* | less power and less heat |
| *Balanced* | the default |
| *Fast* | full speed at once |

Below 20 % on the battery, and when the computer gets too hot, it is *Saving* whatever you chose, and the page says so. The
registry value is `system/power/processor`. The log line `Started processor power management (...)` says what the computer can
do. **How much power it saves has not been measured.**

## Too much heat

If the temperature reaches what the firmware calls critical, DuffOS shuts the computer down, and programs can ask about work
that is not saved. If it is still too hot a minute later, it does not wait for an answer. DuffOS switches only those fans that
the firmware leaves to the system.

## If the firmware reports nonsense

If a faulty sensor always says "too hot", start in [safe mode](safe-mode-and-recovery.md) or with `acpi=off`. DuffOS
then does not run the programs in the firmware, so there is no battery sign, no brightness, no heat check and no control of the
processor.
