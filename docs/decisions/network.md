# Decisions: network and HTTPS

**Code:** `kernel/src/net/`, `kernel/src/drivers/e1000.rs`, `kernel/src/drivers/igb.rs`, `kernel/src/drivers/realtek.rs`, `crates/tls/`, `crates/fetch/`, `DuffOS-Apps/tls/`, `DuffOS-Apps/curl/`

The choices about the network, each with its question and what follows from it. How it works is in
[Network](../internals/network.md); the choices about the firewall are in [Users, permissions, keys, encryption and
the firewall](security.md#the-firewall).

## The stack

### TCP/IP is not written here

**Question:** Should DuffOS have a network stack of its own?

**Choice:** No, it uses `smoltcp`. A stack is a large body of rules that others have tested against the networks of
the world, and a second one would make nothing better.

**What follows:** The kernel has this dependency, pinned to one version and with only the features it needs.

### The stack is in the kernel, run by one task

**Question:** How do programs get to the network?

**Choice:** A system call puts a request into the table of sockets and waits. One task runs the stack, behind one
lock, and wakes the program.

**What follows:** A program can be ended at any moment: the kernel knows its sockets and closes them.

### Interrupts, with the clock as the way back

**Question:** What if an adapter's interrupts do not arrive?

**Choice:** The system tick looks a hundred times a second, which was the only way up to 0.6.

**What follows:** The network still works then, up to ten milliseconds slower for each answer.

## Settings and time

### An address counts where it is set

**Question:** How does a new address take effect?

**Choice:** Settings and `reg set` write the registry, and the task of the network follows once the values have stood
still for 150 ms. An address by hand is four values, written one after another.

**What follows:** There is no command that restarts the network.

### The network does not set the clock of the computer

**Question:** What is done with the time from a server?

**Choice:** It corrects what the system shows, as a difference in memory. The clock of the computer keeps what another
system on it expects.

**What follows:** Only the user sets that clock, in Settings. Summer time is not written either; see
[Time](desktop.md#time).

## HTTPS

### HTTPS is in the programs

**Question:** Where is an encrypted connection read?

**Choice:** In the program that wants it, because a program can be ended when a stranger sends something bad. The code
is a library of the system, opened with the first `https://` address.

**What follows:** The kernel has no TLS, and a program that fetches nothing does not carry a megabyte for it.

### `curl` is a program

**Question:** Why is `curl` not a command inside the prompt?

**Choice:** It reads what strangers send, and the kernel carries a copy of the prompt. The prompt only starts
`curl.app`; an earlier small copy without encryption was taken out.

**What follows:** If `curl.app` cannot be read, the prompt cannot fetch anything.

### The cryptography is by others, and not audited

**Question:** Which cryptography can be built for DuffOS?

**Choice:** `rustls` with the work of RustCrypto, joined by a piece of our own that is stricter than the ready-made
one. The library that `rustls` usually works with is C and assembly and cannot be built for DuffOS.

**What follows:** **Nobody from outside has audited most of it**, and that is said wherever HTTPS is described. RSA
keys under 2048 bits are refused.

### No way around a bad certificate

**Question:** Can the user go on all the same?

**Choice:** No. A question that can be answered with *go on* is answered with *go on*.

**What follows:** Whoever has a server of their own puts its certificate into `/System/Certificates`, once.
