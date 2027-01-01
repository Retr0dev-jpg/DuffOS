# Decisions: Network and HTTPS

* **The network: one family of adapters, and a stack that is not
  written here.** The e1000 is the adapter both virtual machines offer,
  its registers are public, and three of its models differ in little
  more than how the EEPROM is read. The TCP/IP stack is `smoltcp`, the
  one dependency the kernel took on since the font: a stack is a large
  body of rules that others have tested against the networks of the
  world, and nothing about DuffOS would be better for a second one. It
  is used without its default features, with a fixed list of what DuffOS
  needs, and pinned to one version.
* **The stack stays in the kernel, behind one lock, run by one task.**
  A program never touches it: a system call puts a request into the
  table of sockets and waits, and the task of the network wakes the
  program when the stack has what it waits for. So a program that is
  ended in the middle of anything leaves a socket the kernel knows and
  closes, and nothing of the stack's.
* **No interrupt for the adapter**, up to 0.6. The timer already runs a
  hundred times a second; it looks at one byte the adapter writes and wakes
  the task. That costs up to ten milliseconds on the way in, which `ping`
  shows, and saves an interrupt line, its routing on every kind of machine,
  and a handler that would do nothing but the same wake-up. It is still the
  way for an adapter whose interrupts do not arrive.
* **The address is applied where it is set.** Settings and `reg set`
  write the registry; the task of the network sees the change and acts
  on it once the values have stood still for 150 ms, because an address
  by hand is four values written one after another. There is no command
  that "restarts the network".
* **The clock of the computer is not written** by the network. The time of a
  server corrects what the system shows and stamps, as a difference kept in
  memory. The real-time clock goes on showing what it showed, which is
  what tells the zone at the next start, and what another system on the
  same computer expects to find. Only the user sets it, in Settings, and
  only while the time does not come from the network. (Since the seventh wave of
  phase 7 there is summer time, and that does not write it either: see below.)
* **HTTP without encryption**, up to 0.6. TLS is a second body of rules as
  large as the stack, with certificates and their dates on top. `curl` said in
  one sentence that it could not do `https://`, instead of trying. Phase 7
  brought it, for the programs; see below.
* **HTTPS is in the programs and not in the kernel**, and only in those that
  ask for it. What strangers send is read outside of the kernel, by a program
  that can be ended; and one that never fetches anything should not carry a
  megabyte for it. (Since phase 7 no program does: it is a
  [library](../internals/user-space.md) that is opened with the first such address.)
* **The cryptography is written by others, and most of it was never audited.**
  Of the ways there are, one is C and assembly and cannot be built for DuffOS,
  and one says of itself that it is not for use. What was taken is the work of
  RustCrypto, joined with rustls by a piece of our own, which refuses what the
  ready-made one had let through (RSA keys under 2048 bits, a record that is
  too short, half of a key that says nothing). What that is worth is said
  wherever HTTPS is described.
* **No way around a bad certificate.** A question that can be answered with
  *go on* is answered with *go on*. Whoever has a server of their own puts its
  certificate into `/System/Certificates`, once.
* **`curl` is a program**, because it reads what strangers send and because the
  kernel carries a copy of the prompt with it. Where the program cannot be read,
  the prompt still fetches, without encryption: it is what somebody has who is
  repairing a system.
