# The network for programs

**Code:** `sdk/src/net.rs`, `sdk/src/web.rs`, `sdk/src/poll.rs`, `sdk/src/stream.rs`, `sdk/src/process.rs`, `crates/net/`, `crates/fetch/`, `crates/tls/`, `DuffOS-Apps/knock/`, `DuffOS-Apps/tls/`

How a program fetches something from the web, speaks with other computers over TCP and UDP, and waits for several things
at once. It needs the [permission](permissions.md#asking-for-more) `network` to ask for names and to connect, and
`network-listen` to have others connect. Name the [servers you use](permissions.md#which-servers-a-program-uses) in the
note; about others the firewall asks the user.

## Fetching from the web

Switch on the feature `web` in `Cargo.toml`:

```toml
duffos-sdk = { workspace = true, features = ["web"] }    # beside "gui" and "float", if it has them
```

```rust
use duffos_sdk::lang::shown;
use duffos_sdk::web::{self, Options};

// 64 KB at most.
let options = Options::up_to(64 * 1024);
match web::to_memory("https://example.org/news.txt", &options, &mut |_| true) {
    Ok((_, news)) => show(&news),
    Err(error) => println!("{}", shown(&error)),
}
```

| Function | What it does |
|---|---|
| `web::to_memory` | Fetches into memory |
| `web::to_file` | Writes to `<file>.part`, and gives the file its name when all of it is there. After a break the next call goes on where it stopped, if the server still has the same |
| `web::fetch` | Hands you every piece as it comes |
| `web::Connection` | A connection, encrypted or not, for something else than HTTP |

* **Going on:** the closure is asked about ten times a second, and `false` stops the fetching. In a program with a window
  handle events there. Only while the firewall asks the user does it wait.
* **In a thread of its own:** set `Options::beside`. Otherwise Ctrl+C or closing the window ends the fetching by itself.
  Example: `update/src/fetch.rs`.
* **Redirects:** five at most, and never from an encrypted address to one that is not. With `secure_only` every address has
  to be encrypted.
* **HTTPS:** the server has to show who it is, and there is no option to go on without. Trusted are the authorities that
  Mozilla trusts and the certificates in `/System/Certificates`. The clock has to be right to the day. A certificate that
  was taken back is not noticed.
* **Most of the cryptography was never audited.** [Dependencies](../building/dependencies.md#https) names the crates.
* The encryption is not in your program. It is the library `tls` of the system, which is opened with the first `https://`
  address. If it is missing, only addresses without encryption work, and the error says so.

## Connections (TCP)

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

* `receive` gives 0 when the other side has closed. What a `Tcp` carries is not encrypted.
* **To have others connect:** `Tcp::open`, `listen`, `accept`. The socket then becomes that connection. To take the next one,
  listen with a new socket. If the user lets nobody in, you are not told: nobody comes.

## Datagrams (UDP)

`Udp::open`, then `bind` (port 0 lets the system choose), `send_to` and `receive_from`. A datagram carries 1472 bytes at most
(`net::MAX_DATAGRAM`), and 1232 to an IPv6 address (`net::MAX_DATAGRAM_SIX`).

## IPv4 and IPv6

`Tcp::connect_by_name` and `web` use whatever addresses a name has. You need more only if you show or keep addresses, or let
others connect:

| You want to | IPv4 only | Both |
|---|---|---|
| find the addresses of a name | `net::resolve_for` | `net::resolve_all`, in the order to try them |
| connect | `Tcp::connect` | `Tcp::connect_any`, `Tcp::connect_first` for a list |
| wait for connections | `Tcp::open`, `accept` | `Tcp::open_for_both`, `accept_any` |
| use datagrams | `Udp::open`, `send_to`, `receive_from` | `Udp::open_for_both`, `send_any`, `receive_any` |

`net::IpAddress` holds either kind, and `IpAddress::parse` reads both. `accept` and `receive_from` answer
`Error::BadArgument` on a socket for both. `net::resolve` is for when you do not know the port yet; name the port if you can,
because the question of the firewall then does too.

## Time limits, errors and limits

* Everything that waits takes the longest time in milliseconds, and fails with `Error::TimedOut` after it.
* `Error::Interrupted` ends a wait when the program is being ended, and in a program with a window also at Ctrl+C or when
  the window is closed.
* `Error::NoNetwork` from a connection means that there is no way to an address of that kind now. `Error::Blocked` means
  that the user has refused this server.
* `net::describe(error)` has the sentence for the user.
* A program has 8 sockets at most (`net::MAX_SOCKETS`). They are closed when they go out of scope, and when the program
  ends, however it ends.

## What the network is doing

`net::status()` has the adapter, the cable, the IPv4 address and who gave it, the time from the network, and what was sent
and received. `net::status6()` has the IPv6 addresses. With IPv6 alone the state is `Connected` and `address` is empty.

`net::ping`, `net::neighbours` and `net::sockets` are what `ping`, `arp` and `netstat` show. `net::words` puts amounts and
times into words ("2.4 MB"), and `net::Manual` checks an address that a user typed. `net::renew` and `net::release` are for
programs of the system.

## Pipes, other programs, and waiting for several things

```rust
let (reader, writer) = stream::pipe()?;
let sort = Command::new("/Home/sort.app").stdin(&reader).capture().start()?;
drop(reader);
writer.write_all(b"Eve\nAnna\nBruno\n")?;
// From here on nobody writes any more, and the other program comes to the end.
drop(writer);
```

* `process::Command` starts a program with its arguments, folder, variables and what it reads and writes. It needs the
  permission `programs`.
* `stream::pipe` makes a pipe. It holds 64 KiB; whoever writes more waits. **Drop the ends you gave away**, or you wait for
  yourself.
* `io::stdin` reads what is typed at the prompt, or what comes out of a `|`.
* `poll::wait` waits for pipes, connections, programs, windows and sounds in one call, and says which has something:

```rust
let mut things = [Wait::to_read(&*window), Wait::to_read(&child), Wait::to_read(&reader)];
poll::wait(&mut things, FOREVER)?;
let [has_event, has_output, has_input] = things.map(|thing| thing.can_read());
```

## Examples in knock

| Command | What it shows |
|---|---|
| `knock.app tcp <machine> <port> <words>` | A connection; `udp` the same with a datagram |
| `knock.app listen <port> both` | Waiting for a computer to connect, over IPv4 and IPv6 |
| `knock.app all <machine> <port> <own port>` | Waiting for connections, datagrams and typed lines at once |
| `knock.app page <address> [<file>]` | Fetching from the web |
