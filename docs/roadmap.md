# Roadmap

What is open, in the order in which it is meant to be done. What is done is in the history of Git and in the notes of
the [releases](https://github.com/Retr0dev-jpg/DuffOS/releases). A line goes away with the change that closes it.

## Next: 0.8.0

1. **The encrypted disk in Install DuffOS.** *Repair* asks for the password of an encrypted DuffOS, and the power button
   works while the start asks for it.
2. **Snapshots.** One click keeps the state of the whole system, one click goes back to it, or forward again, with the
   programs open as they were. Not a copy of the disk: DuffFS learns to let several states share their blocks, and a
   restart brings one of them back. The steps: the format, with its check and repair; making, listing, deleting, and a
   limit for the room; going back and forward at a start; freezing programs and putting them back; the window for it, and
   a snapshot by itself before each update.
3. **The first signed update.** No update was ever signed with the real key. It is tried with a copy of 0.7.0 first. A
   second key, in reserve, comes with it.

## Small things

None of them loses data.

* **Command Prompt:** the first key after a program with a window ended can be lost. Closing the window ends the program
  in it without a question. `ls *.txt` with two files fails. Long lines break in the middle of a word.
* **Copies** have the time of the copying and not that of the original, also what Archive unpacks and Backup brings back.
  Nothing empties `/tmp`.
* **Programs and Updates** says before the installation what the chosen program asks for, but not what the programs ask for
  that come along with it, nor for those of *update all*.
* **Starting:** the list of the choices is shown at every start once the boot record had to be made anew. Before an
  update DuffOS warns that Secure Boot may refuse the new kernel, but it does not look up which keys the firmware knows. A
  wish for the next start (safe mode, Recovery) is lost if the computer is switched off while it asks for the password of
  the disk.
* **Printers:** two USB printers of the same model with the same serial number count as one. A USB printer cannot be
  removed, also when it is no longer plugged in, and its language has to be set in the Registry Editor if it does not say
  it. No printer can be renamed.
* **File Explorer and Archive:** Alt+Right and the "forward" button of a mouse do nothing. *Extract...* of
  Archive wants the folder typed.
* **Input:** scrolling sideways does nothing. A program cannot tell a key that is held from one that is pressed again.
* **Network:** with two adapters one is chosen at the start, for good.

## Tests and documents

* On Windows `cargo test` ends in `duffos-aml`, where a test of the limits needs more stack than a thread has there. No
  scenario has run on Windows since 0.6.0.
* `s2-vol-strange` stood still once in some forty runs. Nobody knows why.
* The number of the contract between system and programs is still 1. It is raised with the release that others build
  programs for.
* The pictures of the single programs in the documentation are from before 0.7.0.

## Only with a real computer

* Any start on a PC ([a first try](testing/first-pc.md)), and 0.7.0 in VMware.
* How fast it is. All machines so far were emulated.

## Waiting

* **Sleep.** Designed, not begun: every driver has to put its device back as it was.
* **Sharp text on dense screens, and several screens.** Designed, not begun.
* **Wi-Fi.** Needs the firmware files of the makers, a driver for each family of adapters, and WPA. It cannot be tried
  without the adapter.

## Not planned

* A web browser.
