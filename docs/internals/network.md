# Network

**Code:** `kernel/src/net/`, `kernel/src/drivers/e1000.rs`, `kernel/src/drivers/igb.rs`, `kernel/src/drivers/realtek.rs`, `kernel/src/rights/reach.rs`, `crates/net/`, `crates/permits/src/reach.rs`, `crates/kcore/src/e1000.rs`, `crates/kcore/src/igb.rs`, `crates/kcore/src/realtek.rs`

From the cable to the sockets of a program: one adapter, the TCP/IP stack `smoltcp`, and the task `network` that runs
both. What is encrypted or HTTP is not here but in the programs (`crates/fetch/`, `crates/tls/`). For users there are
[The network](../guide/network.md) and [Firewall](../guide/firewall.md).

## Adapters

There are three drivers, two for Intel and one for Realtek. [The network](../guide/network.md) lists which adapters they
know.

* The stack sees an adapter through the trait `Adapter` in `kernel/src/net/adapter.rs`. `DRIVERS` in the same file is where
  another driver is entered.
* What a driver writes into which register is code without a computer in `crates/kcore/`. **For adapters that no emulator
  has, its tests are all there is.**
* All three share the rings: 64 descriptors each way, each with a buffer of 2048 bytes (`kernel/src/net/rings.rs`).
* If no interrupt arrives, the system tick looks a hundred times a second at the next place in the receive ring.

## The task and the stack

The task holds the lock on the stack while it works, and sleeps until a frame comes in, a program wants something or the
stack has something due. It looks at the cable every quarter of a second.

| File in `kernel/src/net/` | What it adds to `smoltcp` |
|---|---|
| `address.rs`, `six.rs` | the address: DHCP or by hand, and IPv6 |
| `names.rs` | asking name servers |
| `clock.rs`, `zone.rs` | the time from a server, and summer time |
| `sockets.rs` | the sockets of programs, and who owns which |
| `port.rs` | every frame between adapter and stack: here the firewall looks |
| `firewall.rs`, `whereabouts.rs` | what follows from the rules, and which network this is |

* **To ask how the network stands, use `net::info()`.** It reads a copy that the task publishes, and waits for no lock.
* A program has up to 8 sockets, all together 24.
* A connection is given up after 30 seconds of silence while it is made, and after 130 once it stands.

## The firewall

Two questions, each answered in a crate and tested there:

| Question | Judge | Asked |
|---|---|---|
| Which program may go where? | `crates/permits/src/reach.rs` | in the system calls, before anything is sent: for a name before a name server hears of it, then for the address. Who started the program is judged too |
| Which frame gets in or out? | `crates/net/src/firewall.rs` | for every frame, in `port.rs` |

* The second judge knows the open ports, to whom something was sent lately, and whether the network is a public one. Each
  program has its own part of the table, so none can push out the answers that another one waits for.
* When a rule, the mode or the network changes, all that is open is judged again before the change is on the disk.
* A program that listens on a closed port is not told.
* A network is known by the hardware address of its router, which is asked for every half minute.
* In the mode that blocks everything the adapter says that there is no cable.
