# The network

DuffOS reaches a network over a cable, through one Ethernet adapter. It
has three drivers:

| Driver | Adapters it was run with, all of them emulated | Adapters it was written for and never run with |
|--------|-------------------------|-----------------------------------------------|
| `e1000` | Intel 82540EM (the `e1000` of QEMU), 82545EM (the `e1000` of VMware, `e1000-82545em` in QEMU), 82574L (the `e1000e` of both) | Intel 82571, 82572, 82573, 82574LA and 82583V, on boards and cards; 82577, 82578, 82579, I217, I218 and I219, in the chipset of a PC |
| `igb` | Intel 82576 (the `igb` of QEMU) | Intel 82576NS, 82580, I350, I210 and I211; I225 and I226, for 2.5 Gb/s |
| `realtek` | Realtek RTL8139C+ (the `rtl8139` of QEMU) | Realtek RTL810xE, RTL8111 and RTL8168, and as Killer E2500B and E2600; RTL8125, for 2.5 Gb/s, and as Killer E3000 |

The log says so of an adapter that has never been tried, after the line that
it was found: `The driver for the Intel I219-V Gigabit Ethernet has not been
tried on a real machine yet; if it does not work, this log says how far it
came`. With several adapters all are started, and the first on the bus that
has a cable in it is used; the log names the others. An RTL8139 from before
the C+ mode (with a revision below 0x20) is not driven, and the log says why.

The TCP/IP stack is the crate [`smoltcp`](https://crates.io/crates/smoltcp),
inside the kernel, and speaks IPv4 and [IPv6](#ipv6). A computer with another adapter, or with
none, starts as before, and one line of the log says which of the two it is.
An adapter for Wi-Fi is named as one: `Wi-Fi adapter at 03:00.0 (Intel
[8086:2723]) is not used: DuffOS has no driver for Wi-Fi; it reaches a
network over a cable only`. If the computer has no other, the sign in the
taskbar, Settings and `ipconfig` say the same.

**At the start**, after the registry is read and before the desktop is
there, the adapter is found and started, and the log says what came of
it. The start waits a little for each step, so that the log on the
screen tells the whole story: three seconds for the cable, five for an
address, two for the time. What has not come by then comes later, and
has its line then.

```
[  OK  ] Found network adapter at 00:02.0 (Intel 82574L Gigabit Ethernet [8086:10d3], MAC 52:54:00:12:34:56)
[  OK  ] Routed the interrupt of the network adapter at 00:02.0 (MSI, vector 0x50)
[  OK  ] Started network adapter (64 receive and 64 transmit descriptors, interrupts by MSI)
[  OK  ] Started network (smoltcp 0.14.0; computer name duffos; address from DHCP)
[ INFO ] Network link is up (1000 Mb/s, full duplex)
[  OK  ] Got an address from DHCP (10.77.0.50/24 from 10.77.0.1, lease 2 h; gateway 10.77.0.1; DNS 10.77.0.1)
[  OK  ] Set the clock from the network (10.77.0.1: 2026-12-10 20:41:07 UTC; zone +01:00 by the clock of the computer)
```

With a place chosen the last line ends with `zone +01:00 as set for Rome`.

Every adapter interrupts when a frame has come in: those on PCI Express and
inside a chipset with a message of their own (MSI or MSI-X), and the others by
a line. These are the ones for the PCI bus (82540EM, 82545EM and the 8139C+)
and the first Realtek models for PCI Express (8168B, 8101E, 8102E and 8103E),
whose messages are not to be trusted. Where such a line ends only the tables of
the firmware say, so in safe mode, and wherever an interrupt turns out not to
arrive, the adapter is looked at 100 times a second instead, and the line says
so: `polled 100 times a second; no interrupt line`. An adapter that the
firmware, or a system that ran before, has left asleep is woken first, and so is
every controller for disks, USB, sound and I2C, and a bridge that others are behind.
An adapter that could not be started is named with the reason, in the
taskbar, in Settings and by `ipconfig`.

Without an adapter the one line is `[ INFO ] No network adapter found;
the network is not used`; an adapter DuffOS has no driver for is named with
its numbers and `it is not used`. Neither is a warning: a computer without a
network is a whole computer.

**The address** comes from a DHCP server, which is also told the name of
the computer. The lease is renewed when half of it has passed, with a
line in the log. A server that does not answer gets a warning after ten
seconds and is asked again every five; a lease that runs out, or that
the server takes back, costs the address and the connections that were
open, which the log warns about, and the asking begins anew. When the
cable is pulled the address is given up at once, and asked for again
when the cable is back.

An address can be set by hand instead, in Settings or in the registry:
the address, the mask, and, if there are any, a gateway and a name
server. It is in use a moment after it is set, without a restart, and so
is the way back to the DHCP server. What the registry holds and cannot
be an address is passed over with a warning that names it.

**Names** are looked up with the name servers the DHCP server named, or
the one set by hand. **The time** is asked from a time server (SNTP):
the one the registry names, else the one the DHCP server names, else
`pool.ntp.org`. An answer sets the clock the taskbar shows and the dates
files get; the clock of the computer itself is not written. The server is asked
again every six hours. If none answers, the log warns once, the clock goes on from
what it has, and the asking is repeated every five minutes. With the switch
in Settings off, the clock of the computer is all there is, and *Set* on the
page *Date and time* writes it.

**The zone and summer time.** What the clock shows for a time of the network is
said by the place that is chosen, in the guide of [the first
start](installing.md#the-first-start) or on the page *Date and time* of Settings:

* **A place** has its zone and the rules by which the clocks are changed there. At
  the second of a change the clock of the taskbar, the dates of files, the log and
  `date` go by the new time, and the log says so: `The clocks have changed in Rome:
  they are +02:00 from universal time now, +01:00 before`. There are 54 lines of
  places, 22 of them with such changes, by ten rules: Europe, North America, Chile,
  Egypt, Lebanon, Israel, Australia, Lord Howe Island, New Zealand and the Chatham
  Islands. Until 2040 all of them were compared with the time zone database that
  other systems have, in its version 2026f. The rules are part of the system: **if
  a country makes other ones, it takes a newer DuffOS.**
* **Automatic**, which is what the images have, takes the clock of the computer to
  show the time of the place, so the zone is what lies between it and the time of
  the network, to the quarter of an hour. There are no rules then: whoever changes
  the clock of the computer has changed the time.
* **A number**, `+01:00`, holds all year. It was all there was before there were
  places, and whoever has one keeps it until he chooses a place.

*The clock of the computer is not written for a change.* With a place the system
remembers what that clock is ahead of universal time (`system/clock/ahead`) and
reckons with it, so a computer that was off in that night is right, and one that is
switched off in the middle does not do it twice. **Windows on the same computer**
does change that clock, twice a year, and keeps it on the time of the place; where
*Install DuffOS* finds one, it notes that down (`system/clock/hardware = local`),
and DuffOS takes the clock as it is. One case is left open: a virtual machine that
sets its clock at each start to the time of the computer around it is an hour off
after a change, if a place is chosen and there is no network. *Automatic* is right
for it.

**Where the network shows:**

* the log, at the start, at the shutdown and whenever something changes:
  the cable, the address, the lease, the name, the time;
* the Command Prompt: `ipconfig`, `ping`, `nslookup`, `arp`, `netstat`
  and `curl` (see **Command Prompt** above, and `/docs/network.txt` on
  the volume);
* the taskbar: the sign beside the clock;
* Settings: the page *Network*;
* the Task Manager: the box at the top, and the task `network` in the
  list.

![The Command Prompt after nslookup, arp, netstat and four fetches with curl](../pictures/network-commands.png)

![The page "Network" of Settings on a machine that has its address from a DHCP server](../pictures/network-settings.png)

![The Task Manager after a file of 2.4 MB was fetched: the fourth box counts what was sent and received](../pictures/network-task-manager.png)

The three pictures were taken in QEMU, on the network the scenarios
use: its one other machine is 10.77.0.1 and knows the names that end in
`.lab` (see TESTING.md).

**The settings** are these keys of the registry. Settings writes them;
`reg set` does as well.

| Key | What it holds | When nothing is set |
|-----|---------------|---------------------|
| `system/network/address` | `automatic`, or the address of the computer | `automatic` |
| `system/network/mask` | the mask of an address set by hand | `255.255.255.0` |
| `system/network/gateway` | the gateway of an address set by hand, or `none` | `none` |
| `system/network/dns` | the name server of an address set by hand, or `none` | `none` |
| `system/network/computer name` | the name the DHCP server is told: letters, digits and `-`, 63 at most | `duffos` |
| `system/network/ipv6` | `yes` or `no`: whether the computer has addresses of [IPv6](#ipv6) too | `yes` |
| `system/network/time from the network` | `yes` or `no` | `yes` |
| `system/network/time server` | the name or the address of a time server, or `automatic` | `automatic` |
| `system/network/time zone` | `automatic`; or a place, such as `Rome`, with its summer time (other places of the same line do as well, `Berlin` for example); or what the clock is ahead of UTC all year, as `+01:00` | `automatic` |

**For programs**, the SDK has the module `duffos_sdk::net`: how the
network stands, the addresses of a name, an echo request, and sockets
for TCP (connect, or listen for one connection at a time) and for UDP.
Every call that waits takes the longest it may wait. A program has eight
sockets at most, and all programs together twenty-four. What a program
has open is closed when it ends, however it ends; the other side is
told, and the log has a line if the system had to do the closing. The
sample `/samples/knock.app` uses all of it:
`/samples/knock.app tcp <machine> <port> <words>`.

Random numbers are in the module `duffos_sdk::random`, and `time::utc` says
what time it is in universal time, as far as the computer knows (from the
time server, or from the clock of the computer and the zone). `knock.app
random` and `knock.app time` show both.

Fetching a file is in the module `duffos_sdk::web`, which a program has with
the feature `web`: one call for what an `http://` or `https://` address
names, into memory or into a file. It goes along when the server names
another address, goes on with a file that was cut off, gives up a server that
falls silent, and takes no more than the program has allowed. `knock.app page
<address>` shows it, and the command `curl` is made of it.

**HTTPS** is spoken with TLS 1.3 and 1.2. A server has to show by a certificate
that it is the one that was asked for, and there is no way around that: no
option, and no question that can be answered with *go on*. What is wrong is
said in words: that nobody who is known has signed the certificate, that it is
for another name, that it has run out. Trusted is whom the browser Firefox
trusts, about 120 in all, from a list that is part of the system; and whoever
has a certificate in `/System/Certificates`, one in each file with the ending
`.der`, for the server of a company or of one's own (`readme.txt` there says
how). Only the user and the programs of the system can put one there. Such a
certificate counts only between the two days that stand in it. The clock
of the computer has to be right to the day.

What to know before relying on it:

* The protocol is the work of the project rustls, and the cryptography that of
  the project RustCrypto. It is right in its tests and in those of DuffOS, but
  **most of it was never audited**: the two ciphers were, in 2020, and what is
  under the curve X25519, each in an older version; what checks RSA was, and
  has changed a lot since; the curves P-256 and P-384 never were, and neither
  was the piece of DuffOS that joins the two projects. The library that rustls
  usually works with is C and assembly and cannot be built for DuffOS.
* A certificate that was taken back before its time is not noticed.
* The list of those who are trusted is as old as the system. Nothing brings a
  newer one but a newer version of it.
* What encrypts is one file for all programs, the library
  `/System/Libraries/tls.dlib`. If it is missing, or older than a program
  needs, addresses without encryption work as before, and the others are
  refused with a sentence that says so.
* The command `curl` is the program `curl.app` and nothing else: where that file
  cannot be read, the Command Prompt fetches nothing and says so.

**What the network of this version does not do:** Wi-Fi; any other adapter
(those of other makers, virtio, USB adapters, VMware's own);
a proxy on the way;
shared folders in the File Explorer; a browser. The computer
answers echo requests at home (it can be pinged there), and nobody at all in a public network; what
else gets in and out is the matter of the [firewall](firewall.md). Programs from the network are there as far as
[Programs and Updates](updates.md) says, once there is an address.

# IPv6

The addresses that the network has had so far, four numbers with points, have run out. IPv6 has more of them, and most
providers give both. DuffOS takes one by itself where the router offers it, beside the other one. There is nothing to
set.

* `ipconfig` shows it, if there is one, and `ipconfig /all` says also for how long it is good. Settings shows it on the
  page *Network*. **Programs use it by themselves**: where a server has an address of each kind, the new one is tried
  first, and the old one after two seconds if nobody answers. You need not know which one it is; `netstat` shows it.
* You can type such an address yourself. In front of a port, and in a web address, it stands in square
  brackets: `curl http://[2001:db8::7]/`. `ping`, `nslookup` and `arp` know both kinds. If `ping` says "this network has no way
  to an address of that kind", the router offers none; by its name the machine is reached with the address that works.
* **The firewall makes no difference.** You are asked about the name of a server once, and your answer holds for all of
  its addresses. If you block an address of four numbers, the two public ways to it through IPv6 (`64:ff9b::/96` and `2002::/16`) are blocked too.
  What you open to devices at home is open to those in your own network, and to nobody on the Internet.
* A program that was made for an older DuffOS goes on with the old addresses, and nobody gets to it over IPv6.
  A connection over IPv6 goes on when the other address changes, and the other way round.
* **Nobody on the Internet gets to the computer by it.** Such an address can be spoken to from everywhere, and the
  [firewall](firewall.md) answers nobody who does, not even that a port is closed. At home, others on the same router can ping
  it, unless that is switched off; in a public network nobody can.
* **It does not say who you are.** The number of the network adapter is not in it. In your network it stays the same, and in every
  other one it is another one.
* `reg set system/network/ipv6 = no` switches it off, at once.
* A router that gives out such addresses only by a server of its own (DHCPv6) is named in the log, and the old
  addresses are used. There are no addresses that change by themselves every day.

DuffOS has never been in a real network with IPv6: it was tried with the router that the build tool plays.
