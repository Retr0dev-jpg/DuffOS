# Network

* **Network adapter**: three drivers, for two families of Intel's
  (`drivers/e1000.rs`, `drivers/igb.rs`) and for Realtek
  (`drivers/realtek.rs`); [The network](../guide/network.md) lists what each knows.
  An adapter is found by its numbers on the PCI bus. The driver resets it,
  reads its address from the registers the adapter keeps it in, or else from
  its EEPROM (the older ones of Intel's) or as the firmware had left it, and
  gives it a ring of 64 descriptors for receiving and one for sending, each
  with a buffer of 2048 bytes in DMA memory (`net/rings.rs`, which all three
  share). The interrupt of the adapter wakes the task of the network
  (`net/interrupt.rs`, for all three drivers). If none arrives from it,
  the timer looks, a hundred times a second, at one byte of the receive ring
  that the adapter writes when a frame has come in. An adapter that was left
  asleep is woken, and on PCI Express it is kept from saving power on the
  way to it where the chip is known to lose frames by that. The stack sees
  the adapter through a trait of twelve functions (`net/adapter.rs`), and
  the list of the drivers there is where another one would stand beside
  these. What a driver writes into which register, and when, is code without
  a computer (`crates/kcore`: `e1000`, `igb`, `realtek`) and has tests on
  the build machine; for the adapters that no emulator has, these tests are
  all there is.
* **Network**: the crate `smoltcp` with one interface, and a task that runs it.
  The task sleeps until the stack wants to be looked at again, a frame has come
  in, or a program has asked for something, and at most a quarter of a second,
  after which it also asks the adapter about the cable. Around the stack,
  written here: the address (the DHCP client is `smoltcp`'s; its answers are
  read for the length of the lease and the time servers, which it does not pass
  on), the release of an address, the settings from the registry, the SNTP
  client and the corrected clock, the table of the sockets of the programs with
  who owns which, and the echo requests of `ping`. Everything the rest of the
  system wants to know about the network it reads from one snapshot that the
  task publishes when something changed (`net::info()`), without touching the
  stack. A connection on which the other side says nothing is given up after 30
  seconds while it is made and after 130 once it stands: a printer without
  paper has no room for more, and the stack asks it less and less often whether
  it has some again, in the end once a minute.
* **Firewall**: two places, and one judge for each, both in crates and tested there. *Which program may go where*
  (`crates/permits/src/reach.rs`) is asked in the system calls, before anything is locked or sent: `resolve` with the
  name, before a name server hears of it, then `connect`, `send` to an address and `ping` with the address and the
  names under which this program knows it (`kernel/src/rights/reach.rs`). Judged is the program and everybody who has started
  it. *Which frame gets in or out* (`crates/net/src/firewall.rs`) is asked for every frame between the adapter and the
  stack (`kernel/src/net/port.rs`): it knows the ports that are open and for whom, whom something was sent to and when, and
  whether the network is a public one. Its table has parts, so that no program can push out the answers another one, or the
  system, waits for. When a rule, the mode or the network changes, everything that is open is judged again, before the
  change is on the disk. A program that waits behind a closed port has its socket and is told nothing; the stack does not
  hear of the port. The network is known by the hardware address of the router, which the system asks for itself every
  half minute. In the mode that blocks everything the adapter says there is no cable, and the rest follows from
  that.
