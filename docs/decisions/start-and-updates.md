# Decisions: Starting, installing, updates and recovery

* **The live system is a disk image in memory.** An ISO image was asked
  for as a release file. Reading it from the kernel would have taken a
  driver for optical drives (ATAPI) and an ISO 9660 reader, for a medium
  that cannot be written to, and it still would not have worked from a USB
  stick. Instead the firmware, which has to read the medium anyway to start
  the kernel, also reads one file from it into memory, and a RAM disk of
  about a hundred lines stands in for the disk. The partition table code,
  the FAT32 driver and the programs run unchanged, the kernel file is the
  same for the disk and for the ISO, and the files can be changed. The
  price is memory, 44 MiB of it, and that changes do not last.
* **The ISO image is written by the build tool.** ISO 9660 with an El
  Torito boot entry for UEFI is a few hundred lines when there are three
  files and no directories; writing it here keeps the build free of an
  external program that Windows does not have.
* **The root only at start-up.** The volume of the system is chosen once, in
  the boot sequence, and a disk that comes later is never it. Up to 0.6 a stick
  that was plugged in later was named in the log and left alone; now it is
  opened as a volume beside that one (see "A slow stick makes nobody wait"
  below). Keyboards and mice are taken into use whenever they are plugged in,
  since that is what one does when the keyboard turns out to be in a socket
  that does not work.
* **Which disk is the root.** The one the system was started from. Up to 0.6
  it was the first disk with a partition named `DuffOS`, in the order RAM
  disk, SATA, USB; so somebody who chose the stick in the boot menu of a
  computer with DuffOS on its disk got the kernel of the stick and the files
  of the disk. The firmware knows which partition it loaded the kernel from,
  and the kernel asks it. In this order: the image of a live medium; the
  partition that the options of this start name (`root=`); the partition
  named `DuffOS` on the disk that has the partition the kernel came from; if
  several disks have that very partition, because one is a copy of another,
  the one at the port the firmware names; and if all that says nothing, the
  first one, as before. The log says which was taken and why, and warns
  where there is a doubt.
* **The options of a start are words in a text**, in the load options of the
  firmware or in a file that can be written with any editor on another
  computer: somebody whose computer does not start has the stick and no
  DuffOS.
* **Repairs take what is there twice, and nothing else.** A second copy that
  the rest of the volume agrees with can be put in the place of the first
  without a guess. Damage to the folders has no second source; what a repair
  makes of it can be worse than what was there, so it is left alone and
  said. And a disk that fails to read is not written to: it needs its
  contents copied, not one write more. (Damage to the folders is repaired too
  since the sixth wave, with a report of what became of everything; see below.)
* **The log on the disk must do no harm.** It is for the case that something
  has gone wrong, which is when writing is most dangerous. So the task that
  writes it holds no lock and is waited for by nobody; a disk that has just
  failed is left alone for a minute, and the first write of the log that
  fails is the last; the last megabyte of the volume belongs to others. A
  panic does not write it: the kernel does not know then what of itself is
  still whole. The files are in `/System`, which programs can read and not
  change.
* **The firmware is asked for nothing at the start.** Its services are code
  that nobody here has seen, and there are computers in which it fails. So
  only a program that needs a variable gets it asked, a file on the disk says
  so before, and the start after a crash leaves it alone.
* **Safe mode leaves out what can be the reason, and nothing that repairs.**
  The network, the other processors, the look, and programs of others in the
  Menu can be why a start fails; disks, their repair, the log and the
  notifications are what is needed then. The settings are not changed by it:
  what is wrong with them is to be put right by the user, not by a start.
* **The kernel looks for F8 for an eighth of a second.** It was to look once
  and go on. That missed the key in more than half of the starts, because
  firmware fetches keys now and then and not while it reads from a disk. To
  catch every key that was just pressed it would take half a second, at every
  start.
* **The choices are shown by the firmware's own text screen.** Every computer
  has one, it needs no driver, and where a computer has a serial port it is
  there as well. It is a poor one, and is seen by whoever has a problem.
* **The boot manager shows nothing unless there is a reason.** Somebody asks, or
  two starts have failed, or there is another system to choose. Whoever has none
  of that waits half a second longer.
* **What has begun is written down before it begins.** A new kernel is marked as
  tried before the firmware has even read it, since a firmware can stand still
  over a damaged file. So a first start that ends in the dark needs nobody to
  report it.
* **A start is good when the desktop has been there for ten seconds.** Not when
  the kernel is up: a version whose desktop falls over is no better than one
  that does not start.
* **A version is everything that belongs to it, and what users have made belongs
  to none.** The kernel of one version with the programs of another is a system
  nobody has tried. So programs, texts and fonts change places with the kernel,
  and certificates, the registry and what was installed do not.
* **The kernel that runs decides whose programs are used**, before it reads any
  of them, and not who puts a version on the disk. Whichever version starts
  after a power cut, or because somebody chose it from the list, finds its own
  ones.
* **A new boot manager has to prove itself too.** The entry of the firmware
  leads to the new one, and the copy that every firmware falls back to stays the
  old one until the new one has started a system on this computer.
* **What is written is what was read out.** *Install DuffOS* makes a plan
  first, shows it as a picture of the disk and as sentences, and then does that
  and nothing else. It claims from the kernel just the sectors that are in the
  plan, so that a mistake of its own cannot reach further. If the disk is not
  any more what the plan was made for, it stops before the first write.
* **Nothing that takes something away is chosen beforehand**, and with Enter
  alone nobody gets further than the plan. Whoever erases a disk ticks a box,
  presses a button and answers a question that names the disk.
* **What it does not know for sure, it leaves alone.** Beside BitLocker, beside
  a damaged partition table and on a disk that Windows uses together with
  others nothing is installed, though it might go well. The price of being
  wrong is somebody's files, and nobody can be asked afterwards.
* **It moves no partition and makes none smaller.** The other system can do
  that with its own volume, and knows what it is doing.
* **The other system is there first.** Beside one, what starts DuffOS comes
  last: the files on the EFI partition, then the partition table, then the entry
  in the firmware. So a power cut on the way leaves a computer that starts as
  before.
* **The boot manager is replaced last, and never by one that would not start.**
  If the firmware asks for signatures, a new one that does not have that of the
  running kernel stays where it is.
* **What the start has to know is on the partition it starts from.** The
  firmware reads FAT32 and nothing else, so the size of the screen was lost
  with the first volume of another kind. The registry keeps the word: the small
  file is a copy that is put right whenever the two differ.
* **What is asked of the next start holds for one start.** Somebody who asks
  for safe mode wants to put something right and have his computer back
  afterwards. So it is no setting and not in the registry, the page asks the
  system at the click and has no *Apply*, and who does it strikes it out before
  he begins: a power cut or a panic in that start makes the next one a usual
  one.
* **What cannot be struck out is not done.** On a disk that takes no writes
  every start would be one in safe mode from then on, and nobody could end that
  from within. A usual start and a notice are the smaller harm.
* **Nobody restarts for something else than he asked for.** If the next start
  cannot do it, `reboot safe` says why and leaves the computer on.
* **Recovery is safe mode with another first window**, and not a system of its own:
  one way through the kernel less that nobody tries before he needs it.
* **Recovery opens for whoever can sign in, and for nobody else.** It could get
  around a lost list of users, and then the users would protect from nobody who can
  damage a file. What a computer does whose list is gone is still to be decided.
* **A repair of the start writes what can be started, in an order in which
  everything that started before starts after every step.** A file that cannot be
  read is one that is missing, and what belongs to another system is not touched.
* **The version that runs is the one to be used where the record is lost**, for it
  has just shown that it starts.
* **The keyboard stands on what does no harm.** When a new version is ready that is
  *Later*: a key that comes a moment too late is not to restart the computer.
* **An update can be stopped until the kernel goes to the partition the computer
  starts from**, and after that the window has no *Cancel*. One moment decides
  which of the two it is, so that nobody is promised a stop that does not come.
* **An old catalogue is refused, and not taken for less.** Somebody who stands
  between the computer and the server can keep every newer one away and nothing
  else; so the window shows the date of the one it has.
* **Nothing is installed by itself**, and the daily look is off until somebody wants
  it. Each version is told of once.
* **No address is built in, because there is none.** An empty one asks nobody, and
  the window says what to do instead.
* **An installation leaves a wish, and the guide takes it away.** So an image, a
  stick, an update and a system that has been in use for long ask nothing, without
  anybody having to find out whether they are new. The word of the wish is another
  one than the one that was written before there was a guide.
* **The guide can be put off, and nothing can go wrong with it.** *Later*, the button
  that closes the window, a crash and a power cut are the same thing: the desktop
  comes, or the next start asks again. A window that cannot be closed would be a
  prison, and one that is closed by mistake would be gone for good.
* **What the guide asks is what Settings offers**, from the same lists, in the
  library `choices/` that both have. A new language or a new place needs no thought
  about the guide.
