# Programs and Updates

The last program of the Menu looks after new versions of DuffOS, on the page
*Updates*, and after programs that one adds to it, on the page *Programs*. Ctrl+Tab
goes from one to the other.

**There is no address to ask yet, and no key**: a DuffOS of today asks for
nothing, and says so. What is described here from the network was seen in the
tests, with a key and a server that are made for them (see [A catalogue on the
network](../building/keys.md#a-catalogue-on-the-network)).

* **Updates** names the version that runs and the one before. A file with a new
  version (`DuffOS-<version>.dsu`) is opened with *From a file...*, dropped on the
  window or opened in the File Explorer; the window says what it is, when it was
  made and by whom, and what it costs if the version before has to make room. On a
  computer with Secure Boot it also says whether the new version may be refused at the
  next start: most likely, if nobody has signed its kernel for that, and perhaps, if
  it is signed with another key than the one that runs. The keyboard is on *Cancel*
  then.
  *Install* writes it beside the one that runs. *Cancel* stops that at once, also while no server answers, and nothing of
  it stays, until the next start is being prepared. Then there are *Restart now*
  and *Later*. What the next start does with it is in [Starting an installed
  system](starting.md).
* **Go back...** has the version before used again from the next start on, for
  good. The one that runs stays in its place, so the same way leads back; until the
  restart *Keep this version* takes it back.
* **With a catalogue** the page says whether there is a later DuffOS, and *Install*
  fetches it, holds it against its sum and takes it.
* **Programs** is a list with a box to search in: every program of the catalogue
  with its version, what it is about, and how it stands, which is the size of what
  would be fetched, *installed*, or a newer version. *Install* and *Update now* are
  for the marked one, *Update all* for all that have a newer version. If a program
  needs others, the question names them, and they come with it. Everything is
  fetched first and installed then. What a program wants to be allowed is not said
  here, as the Installer says it of a package: the system asks when the program
  needs it (see [Permissions of programs](permissions.md)).
* **Look for new versions once a day** is a box, and it is not ticked. The computer
  looks while somebody uses it, says once for each version that it is there, and
  installs nothing by itself.

A catalogue is used only if whoever makes DuffOS has signed it, and never one that
is older than one that was there before. Every file is held against the length and
the sum that stand there. A program in it need not be signed itself, for the
catalogue answers for it; but a version of another maker does not take the place of
one that is installed. A network that shows a page of its own first, as in a
hotel, is told from a catalogue, and nothing is installed then.

On a computer with [users](users.md) an administrator is asked before anything is
installed and before the box is ticked. A system that runs from an image cannot
be updated here, but programs can be installed on it. At the prompt the same is
`/System/Apps/update.app <file>`, and `update.app --check`, which says what is new.
`/docs/update.txt` has all of it.
