# Decisions: Users, permissions, keys, encryption and the firewall

* **The system asks for a password where no program is.** The desktop shows the
  panel itself, over everything, and while it is there no key, no click and no
  movement gets to a program. It darkens the whole screen, which no program
  can. It was built before the users, who found it ready.
* **What was typed is nowhere afterwards.** The queue of the keys used to keep
  the last 256 of them, whoever had taken them out; now it forgets each at
  once. A scenario looks through the whole memory of the machine for the
  password.
* **A computer has no users until somebody wants them.** Most computers at home
  have one person at them, who should not be made to think of a name and a
  password before the first look. Without users every rule is as it was, and
  nothing has moved on the disk.
* **`/Home` is always one's own.** A program that saves to `/Home/Documents`
  does it in the folder of whoever is signed in, without knowing. That is one
  place in the kernel, where a path comes from a program, and not a rule for
  whoever writes one.
* **What is allowed is asked in one place, by the rules of a library.** A
  program can forget to ask, and so can one of two calls that lead to the same
  file. The library knows the zones of the disk and has a test for each; the
  kernel finds out first what a name really leads to.
* **An administrator is a user whose password can say yes**, not a program that
  runs with more rights from the start. A program of the system gets the yes
  for itself, until it ends. It asks when it was refused something for want of
  one, and not before.
* **Whoever types wrongly waits, and nobody is ever locked out.** Three are
  free; then it takes longer each time, up to a minute. To close an account
  after ten would be a way to lock somebody else out.
* **A program asks after it was refused.** It tries what the user wants, and
  only if an administrator is what is missing it has him asked. So the rules
  stand in one place, a computer without users is no case of its own, and what
  is refused for another reason asks nobody.
* **A yes is for a window, and for the users only once.** With no end but that
  of the program everybody can see how long it holds. But a change to the users
  stays when the window is closed, so somebody who is no administrator gets
  leave for each of them.
* **Whoever opens what comes from strangers gets no rights.** Notepad, Archive
  and Pictures do not ask for an administrator, for a mistake in how they read
  a file would then be one with his rights.
* **A signature may be missing, and may not be wrong.** A program can be
  written and given away without asking anybody, so a package without one is
  installed, and the user is told. One that is wrong says that somebody has
  changed something, and refuses the package whoever else has signed it.
* **The first maker stays the maker.** A program that was signed is replaced
  only by the one whose key is recorded, and one key is recorded, not all that
  a package has: the block with the signatures can be added to by anybody, and
  who has added his own could take the program over with the next version.
* **A user can trust a maker of programs, and nobody can make him trust a maker
  of DuffOS.** What replaces the system has to be signed by a key that came
  with it. The list in the source is short, has a spare in it, and an update
  can take a key out of use.
* **No key where everybody builds.** The CI builds what is published and signs
  nothing. Whoever can change a workflow could read a key there; so a release
  is signed by its owner at home.
* **Secure Boot belongs to whoever owns the computer.** DuffOS asks for no
  signature by Microsoft and hides nothing about that. Who wants Secure Boot
  makes a key, and then nobody else's DuffOS starts there either.
* **Whose a file is and which program wants it are two questions**, and both have
  to be answered with yes. The zones of the disk stay as they are; the rights come
  behind them, in the file system, where nothing can change between the look and
  the deed.
* **Rights are four yes or no**, for the owner and for all others, to read and to
  change. There are no groups and no right to run, and the command is `rights` and
  not `chmod`, which would promise them. In his home everything counts as the
  user's own.
* **What cannot be kept is not made up.** FAT32 has no place for an owner, so a
  program that asks is told that, and not what might be. On a stick the owners do
  not count, because number 2 there is somebody else on every computer.
* **A program asks the system and not the user.** The system puts the question, in
  a place no program can paint, with the file and the maker beside the name, and
  the program only waits. What it is good for the user can see at that moment,
  because it is in the middle of it. One that is installed is asked about before,
  all at once, because there he decides anyway.
* **A no is remembered like a yes.** Otherwise the program that asks most often
  would get everything in the end.
* **Who a program is, its maker says or its bytes do.** The name in the file is
  what it calls itself. So an answer is for the key and the id where a signed
  package has brought it, and otherwise for that very file and no other.
* **Whoever is started may not do more than who has started him.** Else a program
  without the network would have `curl` fetch for it.
* **To point at a file is to give it.** Whoever drops a file on a window or chooses
  it has said that this program is to have it, and a question after that would
  only teach him to press *Allow*. It is that file and nothing beside it, until the
  program ends. The panel that chooses is of the system, because a program that
  draws its own could show one file and take another.
* **The volume is encrypted, and not each file.** Then the names, the sizes and the
  journal are hidden as well, and no file can be forgotten. Of what the computer has
  to read before anybody can be asked, on the EFI partition, nothing is about a
  user: a language, a layout, the size of the screen.
* **It is decided when the volume is made.** To encrypt one that is in use, block by
  block, would be a long time in which a power cut must do no harm; whoever
  wants it installs anew and takes his files along.
* **It hides and does not vouch.** A sum for each piece would take room and a second
  write for each one, and a place for them that a power cut cannot tear. What that
  means is said wherever the encryption is offered.
* **The password does not encrypt anything itself.** It opens the key, which is
  random; so it can be changed in a moment, and there can be two ways in. The price
  is that an older copy of the disk keeps opening with the older password.
* **The recovery key has to be typed back** before anything is written. What nobody has
  written down is noticed then, and not on the day it is needed.
* **No program is told a password**, the installer and Settings neither. They say
  what they want, and the system asks.
* **The password of the disk signs somebody in only if it is his as well.** The two
  are looked at one after the other: that somebody can open the disk is no reason to
  open an account.
* **A guess at a disk costs more than one at a user.** Whoever sits before the computer
  is made to wait; whoever has the disk is not, so the work is all there is against him.
* **Signing out closes what the user has opened.** Otherwise a stick that Anna has
  unlocked would be open to Bruno.
* **A sector that cannot be read hides no volume.** The second copy counts for that too;
  before, one bad sector at the beginning would have been the loss of everything.

The firewall is what the user has asked for, who did not want programs to be let out blindly. He has agreed to
it point by point before it was built:
* **It asks on the way out.** Most systems do not, because whoever is asked too often says yes to everything. So a
  program can name its servers beforehand, one answer can be about all of the Internet, and three times no is the end of it.
* **By the name, before anybody hears the name.** Whoever asks later has already let a question out, and a question for
  `the-password-is-1234.example.com` arrives.
* **All of the Internet does not contain the home.** A program that shows web pages needs the one and has no business with
  the router.
* **What the user takes back ends at once.** A rule that holds from the next connection on would be no answer to somebody who
  sees one that he does not want.
* **Whether a network is at home is asked when it matters** and not when the cable is plugged in. Until then it is public,
  which nobody notices who has not opened anything.
* **A program is not told that nobody can reach it.** It could do nothing with that but ask the user to switch the
  firewall off.
* **The log names no server.** It is for every program to read.
