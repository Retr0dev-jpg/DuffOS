# The network

Since DuffOS 0.6 a program reaches the network through the module `net`
of the SDK. It needs no feature and no window, but a permission: `network` to
ask for a name and to connect, `network-listen` to have others connect ([What a
program may do](permissions.md)). `knock/` is the example:

```rust
use duffos_sdk::net::Tcp;
use duffos_sdk::println;

fn knock(machine: &str, port: u16, words: &str) -> Result<(), duffos_sdk::Error> {
    // Ten seconds for the name servers, and ten for all addresses of the machine together.
    let mut connection = Tcp::connect_by_name(machine, port, 10_000)?;
    connection.send_all(words.as_bytes(), 5000)?;
    let mut answer = [0u8; 512];
    let read = connection.receive(&mut answer, 5000)?;
    println!("{machine} answered {read} bytes");
    Ok(())
    // The connection is closed here, where it goes out of scope.
}
```

* `net::status()` says how the network stands: whether there is an
  adapter DuffOS knows, whether the cable is in, the address with its
  mask, gateway and name servers and who gave it, the time from the
  network, and what was sent and received. `net::resolve_for` asks the name
  servers (an address in writing is answered without asking), and
  `net::resolve` does so for whoever does not say which port he wants to go to;
  the firewall asks the user before, and can name the port with the first one.
  A server that he has refused answers `Error::Blocked`.
  `net::ping` sends one echo request, `net::neighbours` and
  `net::sockets` are the lists `arp` and `netstat` show. `net::renew` and
  `net::release`, which `ipconfig` and Settings use, are for the
  programs of the system.
* `Tcp`: `connect`, or `open`, `listen` and `accept`; then `send`,
  `send_all` and `receive`, which gives 0 when the other side has closed.
  A listening socket takes one connection and becomes that connection;
  to take the next, the program listens again with a new one.
* `Udp`: `open`, `bind` (port 0 lets the system choose one), `send_to`
  and `receive_from`. A datagram carries `net::MAX_DATAGRAM` (1472)
  bytes at most, and `net::MAX_DATAGRAM_SIX` (1232) to an address of IPv6.
* **Two kinds of addresses.** The system speaks IPv4 and, where a router offers it, IPv6. `Tcp::connect_by_name`
  tries whatever addresses a name has, and one that does not answer costs two seconds at most if another one follows. A
  program that names the other computer needs no more than that, and the modules `web` and `tls` do it for you. If your
  program shows or keeps addresses, use `net::IpAddress`: `net::resolve_all` gives all addresses of a name in the
  order to try them, `Tcp::connect_first` connects to the first one that answers and says which one it was,
  `Tcp::connect_any` to the one you give. `IpAddress::parse` reads both kinds. `Tcp::connect`, `net::resolve`,
  `Udp::send_to` and the others with an `Ipv4` stay, and know that kind only: a program that uses them has no way to a
  server that has IPv6 alone.
* **To be reached over IPv6** open the socket with `Tcp::open_for_both()` or `Udp::open_for_both()`, and ask who
  has come with `accept_any` and `receive_any`. (`accept` and `receive_from` answer `BadArgument` on such a socket, for they
  could not say who it is.) With `Tcp::open` and `Udp::open` your program hears IPv4 only. The user is asked the same question in
  both cases, once. `knock.app listen <port> both` is the example.
* `net::status()` says `Connected` with an address of either kind; `address` is empty if there is IPv6 only, and
  `net::status6()` has those addresses. `Error::NoNetwork` from a connection means that there is no way to an address of
  that kind now.
* Everything that waits takes the longest it may wait, in milliseconds,
  and fails with `Error::TimedOut` after that. A wait also ends, with
  `Error::Interrupted`, when the program is being ended, and in a
  program with a window when the user presses Ctrl+C or closes the
  window. `net::describe(error)` gives the sentence the system has for
  an error ("the other computer refused the connection").
* A program has `net::MAX_SOCKETS` (8) sockets at most. What it has open
  is closed when it ends, however it ends: by returning, by a panic, or
  ended by the system. A `Tcp` or a `Udp` that goes out of scope is
  closed at once.
* What a `Tcp` carries is not encrypted; for the web
  there is the module of the next section. Without an adapter, a cable or an
  address every call fails at once with the error that says which of them is
  missing.
* `net::words` has amounts of bytes and spans of time in the words the
  system uses ("2.4 MB", "1 h 59 min"), and `net::Manual` checks an
  address that a user typed against its mask and its gateway, with a
  sentence for what is wrong. Settings uses both.

# Pipes, other programs, and waiting for several things

`process::Command` starts a program with what it reads, where it writes, its folder and its variables;
`stream::pipe()` makes a pipe whose ends can be given to it; `io::stdin()` reads what somebody types at the
prompt, or what comes out of a `|`. `poll::wait` waits for pipes, connections, programs, windows and
sounds in one call, and says which of them has something. `knock.app all` is the example: it waits for
machines that connect, for datagrams and for lines that are typed, all at once. `fs::File` is a file that
stays open: `Options` says for what, `Keep` keeps a part of it from others.

# From the web

With the feature `web` a program fetches what an address on the web names,
into memory or into a file. Its note asks for `network`:

```toml
duffos-sdk = { workspace = true, features = ["web"] }    # beside "gui" and "float", if it has them
```

```rust
use duffos_sdk::lang::shown;
use duffos_sdk::web::{self, Options};

let options = Options::up_to(64 * 1024);
match web::to_memory("https://example.org/news.txt", &options, &mut |_| true) {
    Ok((_, news)) => show(&news),
    Err(error) => println!("{}", shown(&error)),
}
```

* The program says how long the thing may be. It follows a server that points
  elsewhere, five times at most, and never from an encrypted address to one
  that is not.
* `web::to_file` writes to `<file>.part` and gives the file its name when all
  of it is there. What was cut off is gone on with the next time, if the server
  can do that and still has the same.
* The function that is handed over is asked at least ten times a second whether
  to go on, but for the time in which the server is looked for and connected
  to, twenty seconds at most. A program with a window handles there what waits
  for it, and stands still for about a tenth of a second when an encrypted
  connection begins. One that fetches in a thread of its own, while another one
  looks after the window, says so with `Options::beside`: then closing the
  window or Ctrl+C does not end the fetching by itself, and the program can ask
  first (`update/src/fetch.rs`).
* **An `https://` address is read from a server that shows who it is, or not at
  all.** Trusted is whom Mozilla trusts, and whoever has a certificate in
  `/System/Certificates`, where only the user and the programs of the system can
  put one. The error is a sentence that says what is wrong, and there is no
  option to go on anyway. A certificate that was taken back by whoever signed it
  is not noticed. The clock of the computer has to be right to the day.
* **Most of the cryptography was never audited.** It is that of the project
  RustCrypto, under `rustls`, and right in its tests and in ours; the README of
  the system says of each crate what is known about it.
* A program with the feature is less than 100 KB larger. `curl`, `knock.app`,
  Print, Programs and Updates and the Desktop have it. What encrypts is the library `tls` of the system, which is
  opened with the first `https://` and is in memory once for all who use it. If
  it is missing or too old, only addresses without encryption can be fetched,
  and the error says so.

To add a program by hand instead of with `cargo xtask new`: a new folder
with a `Cargo.toml` like the one of `hello` (note the `[[bin]]` section)
and a `src/main.rs`, its name in `members` of the workspace's
`Cargo.toml`, and a line in `programs.txt`.
