# Power

**Switching the computer off**

*Shut down* and *Restart* are in the Menu, and `shutdown` and `reboot` do the
same at the prompt. **The power button of the computer does what *Shut down*
does**: a program with work that is not saved asks about it first, and *Cancel*
leaves the computer on. While a shutdown is on its way another press changes
nothing about it, and a press before the desktop is there is forgotten: it can
be the one that has switched the computer on. If no desktop comes, the button
is still there to shut the computer down with. Whoever holds it down for some
seconds switches the computer off without the system, and nothing is saved.

What the computer does when it comes back can be said beforehand, for one
start: with a word behind the command, `reboot safe` for example, or on the
page *Start* of Settings (see [The next start](starting.md#the-next-start)).

What the button does can be chosen on the page *Power* of Settings, and so can
what closing the lid of a laptop does; the registry has both, in
`system/power/power button` and `system/power/lid`. *Shut down* and *Nothing*
are what there is. If nothing was chosen, the button shuts the computer down and
the lid does nothing: DuffOS cannot put a computer to sleep, and whoever
closes a laptop for a moment does not want everything gone. Either way the log
says that the button was pressed or the lid was closed. A button that is there
to put the computer to sleep only has its line in the log.

On a computer with [users](users.md) *Lock* and *Sign out* are above the two in
the Menu. The Windows key with L locks the screen. If the Menu has more rows
than the screen has room for, they are closer together; if that is not enough the
programs move, and these four always show.

Two things shut the computer down by themselves, a battery that is nearly empty
and too much heat: see the next section.

**Saving power**

While there is little to do the processors rest as deep as the computer allows, and
while nobody works the clock does not tick: on a quiet desktop something happens some
11 to 15 times in a second, where it was a hundred times for each processor. Nothing
has to be switched on for that. On processors that can be told how fast they should be
(those of Intel since about 2015), the page *Power* has a row *Processor*:

| Choice | What it does |
|---|---|
| *Saving* | the processor is in no hurry: less power, less heat |
| *Balanced* | what holds if nothing was chosen |
| *Fast* | the full speed is there at once |

Below 20 % on the battery, and when the computer is getting too hot, it is *Saving*
whatever was chosen, and the page says so. Where the processor cannot be told, the row
is not there. The log says what the computer can do, in the line `Started processor
power management (...)`, and at the shutdown how long the processors have rested. In
safe mode and with `acpi=off` all of it is left alone. **How much power it saves has
not been measured, and no real computer has run it yet**: the emulator has none of the
deeper ways to rest and no speed to choose.

**The battery, the brightness and the heat**

On a laptop the taskbar has the sign of the battery, the page *Power* of
Settings says all there is to know about it, and so does the command `power`:

```
/> power
Runs from         the battery
Battery           87 %, 2 h 55 min left
BAT0              TESTBAT by DUFFOS: 51.3 Wh of 57.0 Wh when new, 123 charges
Brightness        80 %
Lid               open
Temperature       40 degrees, too hot from 100 on
```

A line is there for what the computer has, and one for each battery. How long it
lasts is not said in the first minute after the plug was moved, because the
computers say anything until then. What is shown is half a minute old at most.

| At | What happens while the computer runs on its battery |
|----|-----------------------------------------------------|
| 10 % | a notice, to plug the computer in |
| 5 % | another one |
| 3 % | the computer is shut down as *Shut down* does it, with the question about work that is not saved. *Cancel* leaves it on |
| 1 % | the computer is shut down and nobody is asked any more: what is not saved is lost, and the volume is in order |

**A computer that is too hot**, by what its own firmware calls critical, is shut
down in the same way, and if it is still too hot a minute later it waits for no
answer. Fans that are the system's to switch are switched on and off; most
computers do that by themselves, and those are left alone.

**The brightness of the screen** goes with the keys for it, on the page *Power*,
and with `power /brightness 60`, and is the same after the next start. It goes
in the steps the firmware offers. It is offered on computers that have a battery
or a lid, and only if the firmware has a program for it; if the screen does not
follow twice, it is not offered any more until the next start. The darkest step
can be black on some screens: the key for more light, or the command, brings the
picture back.

All of it hangs on the programs that the firmware brings in its tables. In safe
mode and with `acpi=off` they are not run, and there is neither a battery nor a
brightness; a computer whose sensor is wrong and always says that it is too hot
can be started that way. **No laptop has run any of this yet**, only tables that
were written for the tests.
