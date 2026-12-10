# DuffOS phase 6 plan: the network over Ethernet

Written on 2026-12-10, after phase 5 (version 0.5.0; commit `bb14bd3` on
`main`, the programs commit `ff0021b` of `DuffOS-Apps`). While this file
was written another session was still finishing the release of 0.5.0, so
nothing but this file was touched: no source, no `cargo`, no download.
**The user has approved what the phase holds** (see "What was asked"); this
file says how it is built, in which order, and how it is tested at the
end. `PLAN.md` and `PLAN-PHASE-5.md` stay as the records of the phases
before; `PROGRESS.md` is the working log and gets a section for this phase
when the work begins. Where a decision here turns out to be wrong, change
it here, say why in `PROGRESS.md`, and note it in the README.

**After the work** (2026-12-10): where this file and what was built
differed, the file was changed to say what was built; those places are
marked "(as built)". The reasons are in `PROGRESS.md`, under "Decisions
that depart from the plan (phase 6)".

The version becomes 0.6.0 at the end.

## What was asked

Request of 2026-12-10, in Italian: phase 6 is the network over Ethernet.
The user was shown a list of what the phase holds and four choices, and
approved all of it: "Accetti il piano, puoi usare smtcp come richiesto,
tutto il resto è approvato" (the crate is `smoltcp`). On where the network
must show: "aggiungi i comandi di network al terminale, nella barra,
settings, explorer (se c'è n'è bisogno), sopratutto nei log, come scritto
da regola principale". On testing: "i test devono essere eseguiti SOLO
quando ha finito di scrivere tutto il codice".

What he approved, in short:

- in the kernel: a driver for the Intel e1000 family, the stack `smoltcp`,
  an address by DHCP or by hand, names (DNS), the time from the network
  (SNTP) with a switch, and the network for programs (system calls, SDK);
- where it shows: the logs above all, the Command Prompt (`ipconfig`,
  `ping`, `nslookup`, `arp`, `netstat`, and a command that fetches a file
  over HTTP), a sign in the taskbar, a page "Network" in Settings, sent and
  received in the Task Manager; nothing in the File Explorer;
- around it: QEMU and VMware machines with an adapter, scenarios that need
  no internet, the release files, the documents, version 0.6.0.

## Rules that still hold

Everything under "Rules that still hold" in `PLAN.md`: Rust only, x86_64,
English everywhere, every new part in the boot and shutdown logs,
`PROGRESS.md` kept up, integer arithmetic, one calm look, the simplest
option where something is open, with a note in the README. And about the
machine: no commit, push or tag unless the user says so; never two `cargo`
commands at once; no edits to sources or `rootfs/` while scenarios run.

New for this phase:

- **Tests only when all the code is written.** This replaces "test each
  step before moving on" for this phase. While the code is written it is
  only compiled (`cargo check`, `cargo xtask build`). No `cargo test`, no
  Clippy, no scenario and no start of the system in QEMU or VMware before
  the kernel, the SDK, the programs, the runner and the new scenarios are
  all there. "The order of the work" below says what runs then.
- **One download is allowed: `smoltcp` and what it depends on**, through
  `cargo`. Anything else is asked for first.
- **Scenarios must not need the internet.** What can only be tried with
  the internet is tried by hand, and the documents say so.
- **A machine without an adapter starts as it does today**, and its log
  has no `[ WARN ]` and no `[FAILED]` because of that: 83 of the 126
  scenarios reject both, and all of them run without an adapter.

## Starting point (read in the code on 2026-12-10)

- **There is no network at all.** `xtask/src/qemu.rs` passes `-net none`
  in two places (the machine, and the check of an accelerator),
  `xtask/src/vmware.rs` writes `ethernet0.present = "FALSE"`, the scripts
  of the QEMU package pass `-net none`, and the README's hardware table
  says the network adapter is "not used".
- **PCI devices are found and named.** `kernel/src/drivers/pci.rs` lists
  them (`pci::devices()`), decodes their BARs and changes the command
  register; `crates/kcore/src/pci.rs` names class 02/00 "Ethernet
  controller". The boot log has a line for every device already. The
  interrupt line of a device is not read anywhere.
- **Interrupts: sixteen ISA lines and nothing else.** `arch/ioapic.rs`
  routes the ISA lines. Which input of the I/O APIC a PCI device's pin
  ends at is told by the ACPI method `_PRT`, which needs an interpreter
  of AML that the kernel does not have; there is no MSI either. The USB
  controllers and the disks are polled: `time::on_tick` calls
  `usb::on_tick`, 100 times a second, and a task does the rest.
- **Memory for devices is there.** `mm::dma::DmaBuffer` (below 4 GiB,
  mapped where it lies, zeroed) and `mm::mmio::MmioRegion`.
- **Tasks.** 24 at most; the kernel, the idle task, `usb` where there is
  a controller, `desktop`, and one for each program (16 at most). `Mutex`
  waits by giving way and is not for interrupt code; `SpinLock` masks
  interrupts. `task::wait_timeout`, `task::wake`, `task::join`.
- **The clock** is the real-time clock of the machine, read and never
  written (`drivers/rtc.rs`). `fs::clock()` stamps files with it, the
  call `CLOCK` hands it to programs, and the taskbar reads it once a
  second.
- **The registry** holds the settings under `system/...`;
  `registry::changed` tells the kernel after every change, and
  `duffos_registry::system` reads six values into one `Copy` structure
  that three tests list field by field.
- **System calls.** Interrupt 0x80, numbers 0 to 97 in use with gaps,
  structures that are `Plain` and tested for gaps, `ABI_VERSION = 1`
  (phase 5 added calls and kept it). A call that waits does so in slices
  of 20 ms and ends with `Interrupted` when its program is being ended.
  `user::finish` runs on the program's own task when it ends, also for a
  fault: the place where what a program holds is given back.
- **The Command Prompt** is a program; what its commands do is in
  `crates/shell`, behind the trait `Env`, and is tested on the build
  machine with a volume in memory. The program implements `Env` with the
  SDK. Commands that take long ask `interrupted()` now and then.
- **Settings** lays its six pages out by hand; the SDK has a text field
  (`widgets::TextField`). It is `single`: asked for again, the kernel
  brings its window to the front and drops what it was asked to open.
  Four scenarios reach the pages "Apps" and "About" by their place in
  the list.
- **The taskbar** has the Menu, the buttons of the windows, and the clock
  at the right end; `Hit` says what the pointer is over. A button that
  stands for several windows shows them after the pointer has rested on
  it for 0.4 s.
- **The Task Manager** has three boxes at the top: Processor, Memory,
  Tasks.
- **The runner** (`xtask/src/script.rs`) starts QEMU, talks QMP on a fixed
  port, and has steps such as `usb-plug` that send monitor commands. The
  CI runs every scenario on Windows with QEMU 11.1, and on Linux a few
  named ones, the QEMU package with its own `run.sh`, and the ISO with a
  command line of its own (`-net none`, which rejects WARN and FAILED).
- **QEMU 11.1 on this machine** offers the adapters `e1000` (82540EM),
  `e1000-82545em`, `e1000e` (82574L), and others DuffOS will not know
  (`rtl8139`, `virtio-net-pci`); and the backends `user` (its own small
  network with DHCP, which reaches the host and through it the internet)
  and `socket` (frames over a TCP connection, each with its length in
  front).
- **`smoltcp`**, read on crates.io and docs.rs on 2026-12-10: the newest
  release is 0.14.0 (2026-08-17), licence 0BSD, Rust 1.91 or later (the
  CI and this machine have 1.98.1). It depends on `managed`, `byteorder`,
  `bitflags`, `cfg-if` and `heapless`; `log`, `defmt` and `libc` are
  optional and not taken. Its default features include `std`: they are
  switched off. Only the TCP congestion control "cubic" uses floating
  point, and it is a feature of its own that is not taken. The neighbour
  cache (ARP) cannot be read from outside; the DHCP socket says
  "configured" and "deconfigured" but neither the length of the lease nor
  a renewal; the DNS socket asks port 53. The source is read again once
  it is on the machine, before it is used.

## Decisions

The user approved the list; the choices inside it were left to the work
("where something is ambiguous, choose the simplest option that fits").
They are written down here so that he can overrule any of them.

| Decision | Whose |
|---|---|
| e1000 family, `smoltcp`, DHCP or by hand, DNS, SNTP with a switch, calls and SDK, the six places where it shows, nothing in the File Explorer | the user |
| IPv4 only, no Wi-Fi, no other adapter, no HTTPS, no browser, no firewall | the user |
| Tests only after all the code | the user |
| **The adapter is polled; no interrupt line is used** (why: under "The adapter") | Claude's, asked to choose |
| `smoltcp` 0.14.0, pinned to exactly that version, without default features | Claude's |
| One adapter is used: the first one the system knows. Others are named in the log | Claude's |
| A new crate, `duffos-net`, for everything about the network that can be tested on the build machine | Claude's |
| The time from the network corrects the clock in memory; the clock of the machine is not written. There are no time zones: the zone is what the machine's clock is ahead of or behind UTC, to the quarter of an hour | Claude's |
| The command that fetches a file is called `curl` (`curl <url>`, `curl -o <file> <url>`): Windows has it under that name | Claude's |
| Sockets for programs: TCP (connect, and listen for one connection at a time), UDP; a ping is a call of its own. At most 8 sockets for a program | Claude's |
| DuffOS answers a ping | Claude's |
| The name of the computer is `duffos` until it is changed | Claude's |
| The page "Network" stands between "Keyboard" and "Apps". Four scenarios that go to "Apps" and "About" by their place get one step more | Claude's |
| A scenario's machine has no adapter unless the scenario asks for one. `cargo xtask run`, the QEMU package and the VMware machine get one | Claude's (the first half is the brief's) |
| The scenarios' network is one the runner plays itself (the "lab"), and QEMU's own user network in one scenario | Claude's |
| `ABI_VERSION` stays 1: calls are added, none changes | as in phase 5 |

## The design

### The adapter

**What is known.** Three devices of vendor 8086: 100E (82540EM, QEMU's
`e1000`), 100F (82545EM, VMware's `e1000`, QEMU's `e1000-82545em`), 10D3
(82574L, `e1000e` in both). All three work with the same registers and
the old ("legacy") descriptors; they differ in how the EEPROM is read,
which is only needed where the address registers are empty after a reset.

**Polled, not interrupted.** The choice was between a line interrupt and
polling, and it is polling, for three reasons:

1. The kernel cannot find the line. A PCI device's interrupt pin ends at
   an input of the I/O APIC that only the ACPI method `_PRT` names, and
   running that method takes an AML interpreter. The "interrupt line"
   register of the device holds what the firmware wrote for the old PIC,
   which the kernel has switched off; trusting it would work in QEMU by
   luck and fail elsewhere without a word.
2. MSI would be the clean way, and the kernel has none; QEMU's 82540EM
   does not offer it anyway.
3. The system polls already, and it is enough: the USB controllers are
   looked at on every tick of the timer.

So: the tick of the timer (100 a second) looks at one byte of memory, the
"done" bit of the receive descriptor the adapter will fill next. No
register is read and no lock is taken in the interrupt. If a frame is
there, the task of the network is woken. That task also wakes when the
stack has something due (a retransmission, the lease), when a program has
given it something to send, and a few times a second to look at the link.
After it has sent something it looks again a few times without sleeping,
so that an answer that comes at once is not kept waiting for the next
tick. A frame waits 10 ms at most; a download is bounded by the receive
ring (64 frames a tick), which is several megabytes a second.

The cost is said in the README: an idle machine looks at a byte 100 times
a second, and a ping shows the time of the poll, not of the wire.

**The driver** (`kernel/src/drivers/e1000.rs`): finds the device, switches
on memory access and bus mastering, maps BAR 0, masks every interrupt of
the device, resets it, reads the MAC address (from the address registers,
else from the EEPROM), sets the link up, gives it 64 receive descriptors
with buffers of 2048 bytes and 64 transmit descriptors (all from
`DmaBuffer`), and switches receiving and sending on. It counts frames and
bytes both ways, and what was dropped. At shutdown it switches both off,
masks and resets the device. Register numbers, bits, the descriptor
layouts and the table of known devices are in `crates/kcore/src/e1000.rs`,
with tests.

**Another adapter later.** The stack sees a trait, not the e1000:
`net::Adapter` with `name`, `mac`, `link` (up, speed, duplex), `receive`,
`transmit`, `counters`, `stop`. A second driver implements the trait and
adds a line to the table that maps PCI ids to drivers.

**No adapter, or an unknown one.** The machine starts as today. One line
of `[ INFO ]` says which: "No network adapter found; the network is not
used", or "Network adapter at 00:03.0 is not one DuffOS knows (Realtek
... [10ec:8139]); the network is not used". No task is started. The
commands, the sign and the page say "no adapter".

### The stack

`smoltcp` 0.14.0, in the kernel, with the features (as built) `alloc`,
`medium-ethernet`, `proto-ipv4`, `proto-dhcpv4`, `proto-dns`,
`socket-icmp`, `socket-udp`, `socket-tcp`, `socket-dhcpv4`, `socket-dns`,
`auto-icmp-echo-reply`, `dns-max-result-count-4` and
`dns-max-server-count-2`. No `std`, no `log`, no IPv6, no congestion
control feature. `proto-ipv4-fragmentation` and `socket-raw`, which this
plan first named, are not taken: a datagram of a program is bounded to
what one frame carries (1472 bytes), and the release of an address is a
DHCP packet that the kernel builds with `smoltcp`'s packet types and
sends through a UDP socket. The README names the crate, the version, the
licence and the features.

The kernel's side of it is `kernel/src/net/`:

- `mod.rs`: the state of the network that everything else asks
  (`net::info()`), start and stop, the task;
- `stack.rs`: the interface of `smoltcp`, its sockets, and the piece that
  hands frames between it and the adapter. That piece also reads what
  `smoltcp` does not tell: who answered an ARP request (for `arp`), and
  the DHCP acknowledgements as they pass (how long the lease is, and that
  it was renewed);
- `address.rs`: DHCP and the address set by hand, the cable, the lease;
- `names.rs`: DNS;
- `clock.rs`: SNTP and the corrected clock;
- `sockets.rs`: the sockets of programs.

One `Mutex` holds the stack. The task of the network takes it to poll;
a system call takes it to put bytes into a socket or take them out, and
wakes the task. Nothing of it is touched from an interrupt.

### The address

- **Automatic** unless the registry says otherwise: DHCP. The request
  carries the name of the computer (option 12) and asks for the mask, the
  gateway, the DNS servers and the time servers (option 42). The lease is
  renewed by `smoltcp` at half its time; the log says so each time. If
  the server stops answering and the lease runs out, the address is given
  up, the log says so, and the asking starts again.
- **By hand**: address, mask, gateway, DNS, from the registry. Applied at
  once when a value changes; a set of values that makes no sense (a
  gateway outside the network of the address, a mask with holes) is not
  applied, the log says which value, and the address stays as it was.
- **The cable.** The link bit is read four times a second. Out: the
  address from DHCP is given up, open connections end, the sign and the
  log say so. In again: the asking starts again (an address by hand is
  simply used again).
- **At the start** the system waits a little so that the boot log on the
  screen can say how it went: up to 3 s for the link, then up to 5 s for
  the address, then up to 2 s for the time. Whatever is not there by then
  comes later, in the log of the system (`dmesg`), and the boot log says
  that it is still being waited for.

The settings, under `system/network/` (read by a module of their own in
`duffos_registry`, with tests; not part of the `Settings` structure):

| Key | Value | When nothing is set |
|---|---|---|
| `address` | `automatic`, or an address such as `192.168.1.50` | `automatic` |
| `mask` | `255.255.255.0` | `255.255.255.0` |
| `gateway` | an address, or `none` | `none` |
| `dns` | an address, or `none` | `none` |
| `computer name` | letters, digits and `-`, 63 at most | `duffos` |
| `time from the network` | yes or no | yes |
| `time server` | a name or an address | what DHCP names, else `pool.ntp.org` |
| `time zone` | `automatic`, or `+01:00` | `automatic` |

The last two have no control in Settings; `reg set` changes them, and the
page on the network in `rootfs/docs` says so.

### Names

One query at a time for each asker, to the DNS servers of the address
(two at most), with `smoltcp`'s DNS socket: A records, four addresses of
a name at most. The asker says how long it waits (as built: `nslookup`,
`ping` and `curl` five seconds; the clock three tries of two seconds). A text that is an address already is not asked for. No
cache in this phase: `smoltcp` keeps none, and a name is asked for again
each time.

### The time

Once there is an address and the switch is on, the kernel asks the time
server (SNTP, UDP port 123, one question, 2 s for the answer, three
tries; then again every six hours, and five minutes after a failure).
The answer is UTC. The clock of the machine says local time on most PCs
and in both VMs, and the system has no time zones. So:

- zone = the machine's clock minus UTC, rounded to the quarter of an
  hour, if that is between -12 h and +14 h; otherwise the machine's clock
  is taken as wrong and the zone as zero (the log says so);
- from then on the clock is UTC from the network plus the zone, carried
  forward by the timer; the taskbar, the stamps of files and the call
  `CLOCK` all use it;
- the clock of the machine is not written, so a restart begins with it
  again, and the switch off brings it back at once.

`system/network/time zone` set to `+01:00` replaces the guess. The
arithmetic (dates to seconds and back, the rounding) is in `duffos-net`
with tests.

### The network for programs

New calls (numbers 104 and up, which are free), each with its function in
the SDK (`sdk/src/net.rs`):

| Call | What it does |
|---|---|
| `NET_INFO` | the state: adapter, MAC, link, speed, address and who gave it, mask, gateway, DNS, lease, name of the computer, frames and bytes sent and received |
| `NET_CONTROL` | renew, release; for programs of the system |
| `NET_RESOLVE` | a name to its addresses, with a time limit |
| `NET_PING` | one echo to an address: the time it took and the TTL, or why not |
| `NET_NEIGHBOURS` | the table of `arp` |
| `NET_SOCKETS` | every socket and whose it is, for `netstat`; for programs of the system |
| `SOCKET_OPEN` | a TCP or a UDP socket |
| `SOCKET_BIND` | a UDP socket to a port |
| `SOCKET_CONNECT` | TCP: to an address and a port, with a time limit |
| `SOCKET_LISTEN`, `SOCKET_ACCEPT` | TCP: wait on a port for one connection; the socket then is that connection, and after it ends it can listen again |
| `SOCKET_SEND`, `SOCKET_RECEIVE` | bytes, with a time limit; for UDP with the address they go to or came from |
| `SOCKET_CLOSE` | ends it |

- In the SDK: `net::status()`, `net::resolve`, `net::ping`,
  `net::TcpStream` (`connect`, `read`, `write`, `close`),
  `net::TcpListener`, `net::UdpSocket`; each closes when it is dropped.
  Addresses are `duffos_net::Ipv4`.
- **Listening is in**, in the simple form `smoltcp` has: one connection
  at a time on a listening socket, no queue of waiting ones. The
  documents say so.
- A program has 8 sockets at most, the system 24 in all; a TCP socket has
  16 KiB to send from and 32 KiB to receive into.
- A call that waits ends with `Interrupted` when its program is being
  ended, like every other.
- **What a program has open is closed when it ends**: `user::finish`
  closes its sockets (a TCP connection is reset), whether the program
  returned, was ended from the Task Manager or did something it may not.
  `netstat` shows nothing of it afterwards.
- New errors, each with its number and words: no network (no adapter, no
  cable or no address), the name is not known, no answer in time, the
  other side refused, the connection was closed, the port is in use.

### The logs

Every line in the style of the rest. A start with an adapter and a cable:

```
[  OK  ] Found network adapter at 00:02.0 (Intel 82540EM Gigabit Ethernet [8086:100e], MAC 52:54:00:12:34:56)
[  OK  ] Started network adapter (64 receive and 64 transmit descriptors, polled 100 times a second; no interrupt line)
[  OK  ] Started network (smoltcp 0.14.0; computer name duffos; address from DHCP)
[ INFO ] Network link is up (1000 Mb/s, full duplex)
[  OK  ] Got an address from DHCP (10.77.0.50/24 from 10.77.0.1, lease 2 h; gateway 10.77.0.1; DNS 10.77.0.1)
[  OK  ] Set the clock from the network (10.77.0.1: 2030-01-02 03:04:05 UTC; zone +02:00 by the clock of the computer)
```

(As built: the stack is started before the cable is looked at, so its
line stands before the line of the link.)

Later, in the log of the system (as built; the words of some lines were
settled while they were written):

```
[ INFO ] Network cable is out (gave up 10.77.0.50; 1 connection ended)
[ INFO ] Network cable is in (1000 Mb/s, full duplex)
[  OK  ] Renewed the DHCP lease (10.77.0.50 from 10.77.0.1, 2 h more)
[ INFO ] No address from a DHCP server yet; the network goes on asking
[ WARN ] DHCP — no answer from a server for 10 s; the network goes on asking
[ WARN ] DHCP — lost the lease of 10.77.0.50 (it ran out, or 10.77.0.1 took it back; 0 connections ended); asking again
[  OK  ] Gave the address 10.77.0.50 back to 10.77.0.1 (0 connections ended); no address is asked for until it is renewed
[  OK  ] Set the address by hand (192.168.1.50/24, mask 255.255.255.0; gateway 192.168.1.1; DNS 192.168.1.1)
[ WARN ] Network settings — ... (a value of the registry that cannot be used, named)
[ WARN ] Clock — no name server answered for pool.ntp.org; the clock of the computer is used
[ WARN ] Clock — no answer from time.lab (10.77.0.1); the clock goes on from what it was set to before
[ INFO ] Closed the socket that Knock (program 7) had open on the network
```

At shutdown, after the programs and before the input and the disks:

```
[  OK  ] Stopped network (2 sockets of programs closed; 1 204 frames sent, 2 311 received)
[  OK  ] Stopped network adapter at 00:02.0
```

And without an adapter the one line of `[ INFO ]` above, at the start,
and nothing at shutdown.

### The Command Prompt

Six commands in `crates/shell`, which reaches the network through new
functions of `Env`, so the commands are tested on the build machine with
a network that is made up. `help` and `rootfs/docs/shell.txt` list them.
Each says in one sentence when there is no adapter, no cable or no
address.

- `ipconfig`: name of the computer, adapter, MAC, link and speed,
  address and who gave it, mask, gateway, DNS, the lease and what is left
  of it, sent and received. `ipconfig /renew` and `ipconfig /release`
  (also without the stroke); they say what came of it.
- `ping <name or address> [-n <count>] [-t]`: four echoes a second apart
  unless told otherwise, a line for each ("Reply from 10.77.0.1: bytes=32
  time=1 ms TTL=64", or "No answer in 2 s"), and the sums at the end.
  Ctrl+C ends it and still gives the sums.
- `nslookup <name>`: the server asked and the addresses, or that the name
  is not known, or that nobody answered.
- `arp` (also `arp -a`): the neighbours the system has heard from: their
  address, their MAC, how long ago.
- `netstat`: every socket: TCP or UDP, the local and the remote end, its
  state, and the program it belongs to (the system's own are "System").
- `curl <url>` prints what comes; `curl -o <file> <url>` writes it to a
  file and says how much and how fast. HTTP/1.1 with `Connection: close`,
  a body with a length, in chunks, or until the other side closes;
  redirects are named, not followed. An answer that is not 200 is said
  with its number and words. For `https://`: "DuffOS cannot do HTTPS
  yet". Ctrl+C ends it; a file half written is said to be so.

What HTTP needs that is not a system call (taking an address apart,
writing the request, reading the head and the chunks) is in `duffos-net`
with tests.

### The taskbar

A sign left of the clock, 16 pixels, in lines like the other pictures
(new entries in `crates/gfx/src/icons.rs`): two machines joined by a line
for connected; the same with a stroke through the line for no cable; the
same with a small ring for no address yet; the same greyed and crossed
for no adapter. The buttons of the windows end left of it.

- The pointer resting on it for 0.4 s shows a small panel above it:
  "Connected: 10.77.0.50", "The network cable is out", "No address yet:
  asking a DHCP server", "No network adapter".
- A click (either button) opens Settings on the page "Network". If
  Settings is open already it comes to the front and shows that page:
  a program with one window that is asked for again is now told what it
  was asked to open (an event of the window, and a call that hands the
  text over), instead of the request being dropped.
- The desktop redraws the sign when the state changes, and says so to the
  tests (as built: `desktop| network sign: Connected: 10.77.0.50` when it
  changes, `network sign says: ...` when the panel shows, and `network
  sign: opens Settings on its page Network` for a click).

### Settings

A seventh page, "Network", between "Keyboard" and "Apps":

- what is: state, adapter, MAC, speed, address, mask, gateway, DNS, lease
  (re-read while the page shows);
- a button "Renew" (greyed without DHCP), which says below it what came
  of the renewal;
- a switch "Address from a DHCP server" (as built). Off, four fields take
  its place: address, mask, gateway, DNS, filled with what the computer
  has, and a button "Apply". What cannot be an address is said in a
  sentence below the fields and not written. Applied means written to
  the registry and in use at once;
- a field "Computer name" with "Set" (as built): sent to the DHCP server
  with the next request, which is made at once;
- a switch "Time from the network".

(As built, after the user saw the page on 10 December 2026 and asked
for it in a clearer order: three groups under headings, from the top
down. "Connection": the state with the speed, the adapter, the MAC
address. "Address": the switch, the four values in two columns, which
become the four fields in the same places when the switch is off, and
the lease with "Renew" beside it, or "Apply" in its place. "This
computer": the name with "Set", and the switch for the time. Tab goes
from the top down. What the page did is said beside the button of the
address, in two lines if need be, or beside the heading "This
computer".)

Keys reach everything (Tab, Space, Enter), as on the other pages. Where
the window is too short for the page, the page scrolls. With no adapter
the page says so and shows the name and the time switch only.

### The Task Manager

A fourth box at the top, "Network": what was sent and received since the
start, and how much in the last second; "no adapter" or "no cable" where
that is so. (As built: the three boxes of before are narrower to make
room for it, and the task `network` is in the list of the system's
tasks.)

### The runner, the lab, QEMU and VMware

**Options of a scenario** (`xtask/src/script.rs`):

```
option network <kind>      none (default: no adapter at all), user (QEMU's own
                           network, closed: it gives an address and answers a
                           ping, and reaches neither the host nor the internet),
                           lab (the runner's own network, below), silent (an
                           adapter with a cable and nobody on the other end;
                           as built, the lab, mute)
option adapter <model>     e1000 (default), e1000e, e1000-82545em; rtl8139 and
                           virtio-net-pci, which DuffOS does not know
option lab <order>         (as built) an order of the steps below, given to the
                           lab before the machine starts: dhcp off, lease 20,
                           time ..., name ..., file ..., bytes ..., chunks ...
```

**Steps:**

```
cable out | cable in          pull the cable, put it back (QEMU's set_link)
lab dhcp off | on             the DHCP server stops answering, answers again
lab lease <seconds>           the length of the leases it gives from now on
lab name <name> <address>     a name its DNS server knows
lab file <path> "<text>"      a file of its web server; lab bytes <path> <count>
                              for a large one with a known content; (as built)
                              lab chunks <path> "<text>" for an answer in pieces
lab time <date> <time>        what its time server says the time (UTC) is;
                              (as built) lab time off | on, and without any of
                              them the time of the build machine
lab connect <port> "<text>"   connect to a port of the guest, send a line, and
                              say what came back
wait-lab "<text>" [secs]      wait until the lab has said <text>
expect-lab "<text>"           fail unless the lab has said <text>
reject-lab "<text>"           (as built) fail if the lab has said <text>
host-bytes "<path>" <count>   (as built) after the machine is off: the file on
                              the disk image is the one `lab bytes` served
```

(As built: every adapter is given `romfile=`, so that QEMU needs no boot
ROM file for it; the address of the adapter on the cable is fixed to
52:54:00:12:34:56; arguments of `option qemu` come before the adapter,
which moves it from 00:02.0 to 00:03.0 in the one scenario that adds a
second adapter that way.)

**The lab** (`xtask/src/lab.rs`) is the other end of the cable, played by
the runner. QEMU is started with `-netdev socket,connect=127.0.0.1:<port>`
and hands every frame of the adapter to the runner over that connection
and takes frames back. The runner answers with `smoltcp` (the same pinned
version, built for the build machine) as one machine, 10.77.0.1, that is
the gateway and runs:

- a DHCP server, written here with `smoltcp`'s packet types: leases from
  10.77.0.50, with the mask, the gateway, the DNS server and the time
  server; it says whom it gave what, and the host name that was sent;
- a DNS server for a table of names (`gateway.lab`, `files.lab`,
  `time.lab`, all 10.77.0.1 (as built), what `lab name` adds); every
  other name does not exist;
- a time server (SNTP) that says the time of the build machine, or the
  one a scenario sets, which then runs on (as built);
- a web server on port 80 (files of `lab file`, 404 for the rest, one
  answer in chunks);
- echo on TCP and UDP port 7, and it answers a ping; an address the lab
  never answers (10.77.0.99) and a name for it;
- a log of what happened, for `wait-lab`.

Why not QEMU's user network alone: its DHCP leases are a day long and
always answered, so a renewal, a lost lease and a silent server could not
be shown; it hands names to the host's resolver, which needs the internet
or a server on port 53 of the host; and a ping beyond the gateway needs
the internet. The lab needs none of that, no port of the host but one on
127.0.0.1 that the system picks, and nothing installed. One scenario
still uses the user network, because `cargo xtask run`, the QEMU package
and many people's QEMU use it: there the other end is not `smoltcp`.

**`cargo xtask run`** gives the machine an `e1000e` on the user network
(`--no-network` leaves it out), so that DuffOS started by hand has the
host's network. The accelerator check keeps `-net none`.

**VMware** (`xtask/src/vmware.rs`): `ethernet0` present, `e1000e`, NAT,
connected at power on. `cargo xtask vmware --usb` gets the same.

**The release files**: `run.ps1` and `run.sh` pass the user network and
an `e1000e` instead of `-net none`; the three `README.txt` and the release
notes say what the network needs and does. The workflows in `.github/`
are not changed: the new scenarios are files in `tests/scenarios`, which
the Windows job runs as it runs the others. One thing there can only be
seen on the CI: the Linux job starts the QEMU package with `run.sh` in
Ubuntu's QEMU, which must have the user network built in. It has: the
package `qemu-system-x86` of Ubuntu 24.04 depends on `libslirp0` (read on
packages.ubuntu.com on 2026-12-10). Should that step fail all the same,
the user is told before anything in a workflow is touched.

## Where things live

```
crates/net/                 new: addresses, masks, MACs as text; HTTP; SNTP;
                            dates and seconds; the lab's and the kernel's
                            common words. Tested on the build machine
crates/kcore/src/e1000.rs   new: registers, descriptors, known devices
crates/registry/src/network.rs   new: the keys under system/network
crates/abi/src/lib.rs       the calls, the structures, the errors
crates/gfx/src/icons.rs     the four signs, the picture of the page
crates/shell/src/           net.rs (new): the six commands; Env grows
kernel/src/drivers/e1000.rs new: the driver
kernel/src/net/             new: mod, stack, address, names, clock, sockets
kernel/src/main.rs          the start, in the boot sequence
kernel/src/power.rs         the stop, in the shutdown sequence
kernel/src/time.rs          the look at the receive ring on every tick
kernel/src/registry.rs      tells the network when its keys change
kernel/src/user/syscall.rs  the calls;  user/mod.rs: closing at the end
kernel/src/gui/desktop.rs   the sign, its panel, the click
kernel/src/fs.rs, drivers/rtc.rs   the corrected clock
sdk/src/net.rs              new: the network for programs
xtask/src/lab.rs            new: the lab
xtask/src/qemu.rs, script.rs, vmware.rs, main.rs
tests/scenarios/p6-*.txt    new
rootfs/docs/network.txt     new;  shell.txt, readme.txt
DuffOS Apps/prompt, settings, taskmgr      what shows
DuffOS Apps/knock/          new: a sample that uses the network
DuffOS Apps/xtask, README.md, programs.txt
```

## Milestone 1: the adapter and an address

**Goal.** A machine with an e1000 finds it, gets an address by DHCP or
uses the one set by hand, notices the cable, and says all of it in the
logs. A machine without one starts as before.

**How.**

- `crates/net` (addresses and their text) and `crates/kcore/src/e1000.rs`,
  with their tests written beside them.
- `smoltcp` into `kernel/Cargo.toml`, pinned; its source read first.
- The driver; `net::Adapter`; the task; the look on the tick.
- `kernel/src/net/`: `mod`, `stack`, `address`. The keys in
  `duffos_registry::network`; `registry::changed` tells the network.
- The start in `kernel_main` after the registry is loaded, with its
  bounded waits; the stop in `power::shut_down` after the programs.
- `net::info()`, which the rest of the phase reads.

**Done when** (at the end, with everything else):

- `p6-net-boot` (lab, `e1000`): the lines of the boot log in order, with
  the MAC and the address the lab gave; the lab saw the name `duffos`;
  the shutdown log has the two lines; nothing says WARN or FAILED;
- `p6-net-e1000e` and `p6-net-82545em`: the same start on the other two
  models, and a ping;
- `p6-net-unknown-adapter` (`rtl8139` and `virtio-net-pci` on one
  machine, as built): a line for each that names it; the system starts
  as before; no WARN;
- the 126 scenarios of before pass: without an adapter the log gains one
  line of INFO and nothing else changes (as built, the line of the
  taskbar also names the sign, which five of them wait for);
- `p6-net-cable`: out and in, the lines, the address given up and got
  again;
- `p6-net-dhcp`: a silent server (the WARN after 10 s, then the address
  when it answers); a lease of 20 s renewed (the line, and the lab saw
  the request); the server silent until the lease runs out (the WARN,
  and the address again once it answers);
- `p6-net-user`: QEMU's own network gives 10.0.2.15 and the gateway
  answers a ping (as built: closed, as the scenario runs it, QEMU names
  no gateway and no name server; 10.0.2.2 answers the ping all the
  same);
- in VMware, by keyboard: the start with NAT, the address in the log.

## Milestone 2: names and the time

**Goal.** A name becomes an address, and the clock is set from the
network.

**How.** `net/names.rs`; `net/clock.rs` with SNTP and the corrected
clock; `fs::clock()` and the call `CLOCK` use it; the taskbar shows it;
the dates and the SNTP packet in `duffos-net`.

**Done when:**

- `p6-net-time`: the machine's clock set by the scenario, the lab's time
  server saying another: the line of the log with the zone, the taskbar
  showing the corrected time (the desktop says what it shows), the switch
  off bringing the machine's clock back, the switch on again; a time
  server that does not answer (the WARN, and the clock as it was);
- names are shown by the commands of milestone 4.

## Milestone 3: the network for programs

**Goal.** A program outside the kernel uses the network through the SDK,
and leaves nothing behind when it ends.

**How.** The calls and structures in `duffos-abi` with their tests; the
calls in `kernel/src/user/syscall.rs`; `net/sockets.rs`; closing in
`user::finish`; `sdk/src/net.rs`; the sample `knock` in `DuffOS Apps`
(`/samples/knock.app`): `knock tcp <host> <port> <text>`, `knock udp ...`,
`knock listen <port>`, `knock hold <host> <port>` (connects and waits),
`knock crash <host> <port>` (connects and then does what a program may
not).

**Done when:**

- `p6-net-programs`: `knock` exchanges a line with the lab's echo over
  TCP and over UDP, by name and by address; `knock listen` takes a line
  from `lab connect` and answers; `knock hold` ended with Ctrl+C, and
  `knock crash` ended by the system: each time `netstat` shows nothing of
  it and the lab saw the connection end; a ninth socket is refused; a
  port nobody listens on is "refused", an address nobody has is "no
  answer".

## Milestone 4: the Command Prompt

**Goal.** The six commands.

**How.** `crates/shell/src/net.rs` and the new functions of `Env`; the
prompt implements them with the SDK; HTTP in `duffos-net`; `help`,
`rootfs/docs/shell.txt`.

**Done when:**

- the tests of `duffos-shell` run every command against a made-up
  network: every state, every error, odd input;
- `p6-net-commands`: `ipconfig` in full; `ping` by name and by address,
  to the address nobody has, `-n 2`, `-t` ended with Ctrl+C; `nslookup`
  for a name that is known and one that is not; `arp` naming the
  gateway's MAC; `netstat` while `knock hold` runs in a second prompt;
  `curl` to the screen, to a file whose content the host reads after the
  shutdown, a large file whose bytes are checked, an answer in chunks, a
  404, `https://`;
- `p6-net-renew`: `ipconfig /release` (the address gone, the lab saw the
  release), `ipconfig /renew` (an address again), both said plainly
  where the address is set by hand;
- `p6-net-commands-offline`, without an adapter: each command says so in
  one sentence.

## Milestone 5: the taskbar, Settings, the Task Manager

**Goal.** The sign, the page, the box.

**How.** The pictures; `Hit::Network` in the desktop, the panel, the
click; the event and the call for a program that is asked for again; the
page in Settings; the box in the Task Manager.

**Done when:**

- `p6-net-taskbar`: on a machine of the lab the sign for connected, no
  cable, no address; the panel with the address after the pointer rests;
  a click opens Settings on "Network"; a click while Settings shows
  another page brings that page; screenshots of each;
- `p6-net-no-adapter` (as built, a sixteenth scenario): the sign, the
  page of Settings and the box of the Task Manager on a machine without
  an adapter;
- `p6-net-settings`: the page shows what `ipconfig` says; by hand with
  the keyboard: an address that is none is refused beside its field, a
  good one is in use at once (the log, `ipconfig`, a ping); back to
  automatic; a new name of the computer reaches the lab; Renew; the time
  switch;
- `p6-net-task-manager`: the box counts while `curl` fetches a large
  file, and says "no cable" with the cable out;
- the four scenarios that go to "Apps" or "About" by their place, with
  one step more, and `p2-desktop` with the new count of pictures.

## Milestone 6: the runner, the machines, the release files

**Goal.** What the scenarios above need, and machines with a network for
people.

**How.** `xtask/src/lab.rs`; the options and steps; `qemu.rs` (`-net none`
only where no adapter is asked for); `cargo xtask run`; `vmware.rs`; the
packaging scripts and texts; the tests of `xtask` for all of it (the
parser, the frames, the DHCP and DNS answers, the `.vmx`, the texts of
the packages).

This milestone is written before the scenarios of milestones 1 to 5 can
be written down, and those are written last; none is run until
everything is there.

**Done when:** the scenarios above run; `cargo xtask dist` builds the
packages and their texts name the network; in VMware by keyboard, on the
machine `cargo xtask vmware` writes (NAT): the address in the boot log,
`ipconfig`, a ping to the gateway, `nslookup` and `curl` to a site that
still speaks plain HTTP if this machine has the internet (said either
way), the page of Settings by keys, shutdown; once with
`ethernet0.virtualDev = "e1000"`.

## Milestone 7: the documents, the version, and the tests

**Goal.** The documents say what is true, the version is 0.6.0, and
everything has run.

**How.**

- `README.md`: the quick start, QEMU and VMware with a network, the
  hardware table, "Using DuffOS" (the commands, the sign, the page), the
  log, the architecture (the driver, the stack, the task, why polling),
  the system calls, design decisions, dependencies (`smoltcp`, 0BSD, and
  what it brings), real hardware, known limitations, pictures.
- `TESTING.md`: the host tests, the table of scenarios, the lab, the
  checklist by hand (VMware with NAT, and what needs the internet).
- `rootfs/docs/network.txt` (new), `shell.txt`, `rootfs/readme.txt`.
- `DuffOS Apps`: the release words of a program no longer say "DuffOS
  has no network" (with its tests); the network in the SDK chapter of the
  README; `knock` in `programs.txt` and in the table of versions.
- 0.6.0 in both `Cargo.toml`; the table of versions follows.
- `PROGRESS.md`: what is done, how it was tested, what is open.

## The order of the work, and when the tests run

1. The release of 0.5.0 is over (the tag `peek-0.5.0` is on the programs'
   repository and both folders are clean). Until then: only this file.
2. The code, in the order of the milestones 1, 2, 3, 4, 5, then 6, then
   the scenarios, then 7. It is compiled as it grows (`cargo check`,
   `cargo xtask build`) and nothing else.
3. When all of it is written: `cargo test` in both folders and the lints
   exactly as the CI runs them (`build/scratch/check-before-commit.sh`).
4. One run of all scenarios, in the background (about 50 minutes, more
   with the new ones).
5. What failed is put right and run again; if the fixes went beyond
   scenario files, a last run of everything.
6. VMware, by keyboard.
7. The documents get their numbers (tests, scenarios, minutes) and their
   pictures; `PROGRESS.md` says what ran and what did not.

Nothing is committed: that is the user's to ask for.

## What only the last runs can tell

Written down now so that a failure there is no surprise:

- whether QEMU for Windows hands frames over `-netdev socket` as its
  documentation says. If not, the lab moves to the newer `-netdev stream`
  or `dgram`, which carry the same frames;
- whether VMware's `e1000e` and `e1000` take the same start as QEMU's;
- how long VMware's NAT takes to give an address after the link is up,
  against the 5 s the start waits;
- whether the QEMU package starts in the CI's Linux job with its new
  command line (it should: see above);
- how many of the old scenarios look at two neighbouring lines of the
  boot log between which the network's line now stands, or click a
  button of the taskbar that is a few pixels narrower: they are put
  right one by one, and counted in `PROGRESS.md`.

## Open points for the user

None stands in the way of the work. These were decided here and are his
to change:

1. the name `curl` for the command that fetches a file;
2. "Network" between "Keyboard" and "Apps" in Settings, at the price of
   one more step in four old scenarios;
3. `duffos` as the name of the computer;
4. the time zone taken from the clock of the machine, with a key of the
   registry for those whose machine keeps UTC;
5. DuffOS answers a ping.

## Not in this phase

Approved as such: Wi-Fi; any other adapter (Realtek, virtio, USB); IPv6;
HTTPS and TLS, and with them anything from GitHub, installing a package
from the internet, a store; shared folders in the File Explorer; a
browser; a firewall.

Left out by this plan, and said in the README: interrupts for the
adapter (it is polled); more than one adapter in use; a cache of names;
time zones and writing the clock of the machine; a queue of waiting
connections on a listening socket; following HTTP redirects; `tracert`
and the other commands Windows has for the network.
