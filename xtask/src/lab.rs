//! The lab: the other end of the network cable in a scripted session.
//!
//! A scenario must not need the internet, and QEMU's own network cannot
//! show what has to be shown: its DHCP server always answers and gives a
//! lease of a day, its name server is the host's, and nothing beyond its
//! gateway answers without the internet. So the runner plays the network
//! itself. QEMU is started with `-netdev socket,connect=127.0.0.1:<port>`:
//! it connects to a port the lab listens on, hands every frame the adapter
//! sends over that connection, four bytes of length in front of each, and
//! takes frames back the same way.
//!
//! The lab is one machine, 10.77.0.1 in the network 10.77.0.0/24, built on
//! `smoltcp` like the network of DuffOS itself. It is the gateway, and it
//! runs:
//!
//! - a DHCP server that gives addresses from 10.77.0.50, with the mask, the
//!   gateway, the name server and the time server, all of them itself;
//! - a name server for a table of names (`gateway.lab`, `files.lab`,
//!   `time.lab`, and `silent.lab` for 10.77.0.99, an address nobody has);
//!   it knows no other name, and a scenario can have it answer nobody;
//! - a time server (SNTP), which says the time of the host unless a
//!   scenario sets another;
//! - a web server on port 80 for the files a scenario gives it. It sends the
//!   rest of a file to whoever has the beginning of it, and as a scenario
//!   wishes it sends on to another address, cuts a file off, stops in the middle
//!   of it, never comes to its end, or has another byte in it. Of the packages in a
//!   folder it makes a catalogue (`catalogue.rs`);
//! - the same web server with encryption (HTTPS) on port 443, once a scenario
//!   has said which certificate it shows (`lab_tls.rs`);
//! - echo on port 7, over TCP and over UDP; and it answers a ping;
//! - printers on port 631 (`lab_printer.rs`), which are also what is behind the
//!   address 10.77.0.9.
//!
//! It is also a small Internet: behind the gateway there are two servers,
//! 203.0.113.7 and 203.0.113.8, which run the same as the machine itself. Nobody has
//! them in the real one. They are for what is not the same for a server as for a
//! device in the own network. They have no names before a scenario gives them some.
//!
//! Whoever knocks at the guest, to find out what it lets in, is in `lab_knocks.rs`. A scenario can have it be a router for
//! IPv6 as well (`lab_six.rs`): then all of this is there for these addresses too.
//!
//! What happens there, the lab says in lines that begin with what said it
//! (`DHCP:`, `DNS:`, `time:`, `web:`, `https:`, `echo:`, `print:`, `connect`). A scenario waits
//! for them with `wait-lab` and changes the lab with `lab ...`; the steps
//! are described in `script/network.rs`.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use duffos_net::time::Date;
use duffos_net::{Mac, sntp, words};
use duffos_pack::Sha256;
use duffos_registry::updates::{CATALOGUE, SIGNATURES};
use rustls::ServerConfig;
use rustls::version::{TLS12, TLS13};
use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{self, Device, DeviceCapabilities, Medium};
use smoltcp::socket::{tcp, udp};
use smoltcp::time::{Duration as Span, Instant as Moment};
use smoltcp::wire::{
    DHCP_CLIENT_PORT, DHCP_SERVER_PORT, DhcpMessageType, DhcpOption, DhcpPacket, DhcpRepr, EthernetAddress,
    HardwareAddress, IpAddress, IpCidr, IpEndpoint,
};

use crate::lab_knocks::{Ends, Knocks, Wish};
use crate::lab_printer::{self, Printers, Stock};
use crate::lab_six::{self, Six};
use crate::lab_tls::{self, Shown};
use crate::{Output, Result, catalogue, signing};

/// The address of the lab's machine: the gateway and every server.
pub const GATEWAY: Ipv4Addr = Ipv4Addr::new(10, 77, 0, 1);
/// The mask of its network.
const MASK: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 0);
const PREFIX: u8 = 24;
/// The servers on its Internet, from the addresses that are kept free for examples.
const ELSEWHERE: [Ipv4Addr; 2] = [Ipv4Addr::new(203, 0, 113, 7), Ipv4Addr::new(203, 0, 113, 8)];
/// The last part of the first address its DHCP server gives.
const FIRST_LEASE: u8 = 50;
/// An address of the network that nobody has.
pub const NOBODY: Ipv4Addr = Ipv4Addr::new(10, 77, 0, 99);
/// The address of its adapter: one that no maker has ("LAB").
const MAC: EthernetAddress = EthernetAddress([0x02, 0x4C, 0x41, 0x42, 0x00, 0x01]);
/// The one of the other adapter that a scenario can give it: for the guest that is another router.
const OTHER_MAC: EthernetAddress = EthernetAddress([0x02, 0x4C, 0x41, 0x42, 0x00, 0x02]);
/// How long its leases are unless a scenario says otherwise, in seconds.
const LEASE_SECONDS: u32 = 7200;

const DNS_PORT: u16 = 53;
const ECHO_PORT: u16 = 7;
const WEB_PORT: u16 = 80;
const HTTPS_PORT: u16 = 443;
/// The DHCP options with the name of the client and with the time servers.
const OPTION_HOST_NAME: u8 = 12;
const OPTION_TIME_SERVERS: u8 = 42;
/// The largest frame, with its Ethernet header.
const FRAME: usize = 1514;
/// How many connections its echo and each of its web servers take at once.
const TALKERS: usize = 4;
const SERVERS: usize = 4;
/// How long a file of the web server is sent in pieces of.
const CHUNK: usize = 7;
/// How long `lab connect` waits for the guest, in milliseconds, and how long one that stays does.
const CALL_MS: u64 = 5000;
const STAY_MS: u64 = 300_000;
/// How long the web server waits for the other side to close after it has
/// sent everything, before it closes itself.
const LINGER_MS: u64 = 1000;

/// What the web server has at a path.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Page {
    File {
        body: Vec<u8>,
        /// Sent in pieces, each with its length in front, and without a
        /// length of the whole.
        chunked: bool,
        /// Every answer ends after that many bytes of the body, whatever its
        /// head says.
        cut: Option<usize>,
        /// It stops there, and the connection stays.
        stalls: bool,
    },
    /// It is at another address, which is sent as it stands here.
    Elsewhere(String),
    /// It goes on for ever, and does not say so.
    Endless,
}

/// The catalogue that is made of what is in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The path of the folder, without a `/` at its end.
    pub folder: String,
    pub date: Date,
    /// The secret keys it is signed with. With none it has no signature.
    pub secrets: Vec<[u8; 32]>,
    /// A bit of the signature is another one.
    pub is_wrong: bool,
    /// Files that are not in it, by the ends of their paths.
    pub without: Vec<String>,
}

/// What a scenario tells the lab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    /// The DHCP server answers, or stays silent.
    Dhcp(bool),
    /// The length of the leases from now on, in seconds.
    Lease(u32),
    /// A name the name server knows. It can have one address of each kind.
    Name(String, IpAddr),
    /// A file of the web server.
    File(String, Vec<u8>),
    /// A file of that many bytes, whose content is [`known_bytes`].
    Bytes(String, usize),
    /// A file that is sent in pieces.
    Chunks(String, Vec<u8>),
    /// What was at the path is at this address.
    Redirect(String, String),
    /// The connection ends after so many bytes of the file, each time that it
    /// is asked for.
    Cut(String, usize),
    /// Nothing more comes after so many bytes of the file, and the connection stays.
    Stall(String, usize),
    /// What is at the path has no end.
    Endless(String),
    /// A byte in the middle of the file is another one.
    Spoil(String),
    /// The catalogue of the packages in a folder is made, and put there.
    Catalogue(Offer),
    /// The web server encrypts on a port of its own, and shows this; `None`: it
    /// does not any more.
    Https(Option<Encrypts>),
    /// What the time server says the time is: seconds since 1970, UTC.
    /// It goes on from there.
    Time(i64),
    /// The time server answers, or stays silent.
    TimeServer(bool),
    /// The name server answers, or stays silent.
    NameServer(bool),
    /// The printers have paper, or have not.
    Paper(bool),
    /// The printers take so many milliseconds for every answer.
    Thinks(u64),
    /// Connect to a port of the guest, send a line, say what came back.
    Connect(Hello),
    /// Knock at the guest.
    Knock(Wish),
    /// The echo sends this to whoever has spoken to it last over UDP.
    Echo(String),
    /// The machine has its other adapter from now on, or its own one again.
    Router(bool),
    /// The router for IPv6 does something.
    Router6(lab_six::Wish),
}

/// What the lab says to a port of the guest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    port: u16,
    /// Nothing, if this is empty.
    text: String,
    /// Nothing comes after it: the lab closes its side of the connection at once, and still hears
    /// what the guest says.
    is_last: bool,
    /// The lab says when the connection stands, and stays until the guest ends it.
    stays: bool,
    /// Which of its addresses the lab connects from.
    from: IpAddr,
}

impl Hello {
    /// Reads what is behind `connect`.
    fn parse(words: &[String]) -> Result<Hello> {
        let [port, text, how @ ..] = words else {
            return Err("lab: a word is missing".into());
        };
        let how: Vec<&str> = how.iter().map(String::as_str).collect();
        let (how, from) = match how[..] {
            [ref how @ .., "from", address] => (how, address.parse().map_err(|_| format!("lab: {address:?} is not an address"))?),
            ref how => (how, GATEWAY.into()),
        };
        let (is_last, stays) = match how {
            [] => (false, false),
            ["last"] => (true, false),
            ["stay"] => (false, true),
            other => return Err(format!("lab: a text can be the last one, or the lab can stay, not {other:?}").into()),
        };
        Ok(Hello { port: port.parse()?, text: text.clone(), is_last, stays, from })
    }
}

/// How the web server encrypts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encrypts {
    /// The certificate it shows, good or bad.
    shown: &'static Shown,
    /// It knows TLS 1.2 and nothing newer.
    only_older: bool,
}

impl Encrypts {
    /// Reads the name of a certificate, and `1.2` behind it.
    fn parse(name: &str, version: Option<&str>) -> Result<Self> {
        let shown = Shown::named(name).ok_or_else(|| {
            let names: Vec<_> = lab_tls::ALL.iter().map(|shown| shown.name).collect();
            format!("lab: there is no certificate {name:?} (there are {})", names.join(", "))
        })?;
        match version {
            None => Ok(Self { shown, only_older: false }),
            Some("1.2") => Ok(Self { shown, only_older: true }),
            Some(other) => Err(format!("lab: https can be told 1.2, not {other:?}").into()),
        }
    }

    fn config(self) -> Arc<ServerConfig> {
        let versions = if self.only_older { &[&TLS12][..] } else { &[&TLS13, &TLS12] };
        Arc::new(lab_tls::config(self.shown, versions).expect("a certificate and a key that rustls can read"))
    }
}

impl Order {
    /// Reads the words of a step `lab ...`.
    pub fn parse(words: &[String]) -> Result<Order> {
        let word = |index: usize| -> Result<&str> {
            words.get(index).map(String::as_str).ok_or_else(|| "lab: a word is missing".into())
        };
        let switch = |index: usize| -> Result<bool> {
            match word(index)? {
                "on" => Ok(true),
                "off" => Ok(false),
                other => Err(format!("lab: {other:?} is neither on nor off").into()),
            }
        };
        let path = |index: usize| -> Result<String> {
            let path = word(index)?;
            if path.starts_with('/') { Ok(path.to_string()) } else { Err(format!("lab: the path {path:?} does not begin with /").into()) }
        };
        Ok(match word(0)? {
            "dhcp" => Order::Dhcp(switch(1)?),
            "lease" => match word(1)?.parse()? {
                0 => return Err("lab: a lease is at least a second long".into()),
                seconds => Order::Lease(seconds),
            },
            "name" => Order::Name(
                word(1)?.trim_end_matches('.').to_ascii_lowercase(),
                word(2)?.parse().map_err(|_| format!("lab: {:?} is not an address", words[2]))?,
            ),
            "file" => Order::File(path(1)?, word(2)?.as_bytes().to_vec()),
            "bytes" => Order::Bytes(path(1)?, word(2)?.parse()?),
            "chunks" => Order::Chunks(path(1)?, word(2)?.as_bytes().to_vec()),
            "page" => match word(2)? {
                "redirect" => Order::Redirect(path(1)?, word(3)?.to_string()),
                "cut" => Order::Cut(path(1)?, word(3)?.parse()?),
                "stall" => Order::Stall(path(1)?, word(3)?.parse()?),
                "endless" => Order::Endless(path(1)?),
                "spoil" => Order::Spoil(path(1)?),
                other => {
                    return Err(format!("lab: a page can redirect, cut, stall, endless or spoil, not {other:?}").into());
                }
            },
            "https" => match word(1)? {
                "off" => Order::Https(None),
                name => Order::Https(Some(Encrypts::parse(name, words.get(2).map(String::as_str))?)),
            },
            "time" => match word(1)? {
                "on" => Order::TimeServer(true),
                "off" => Order::TimeServer(false),
                date => {
                    let date = date_of(date, word(2)?).map_err(|error| format!("lab: {error}"))?;
                    Order::Time(date.to_seconds().ok_or("lab: there is no such date")?)
                }
            },
            "names" => Order::NameServer(switch(1)?),
            "printer" => match (word(1)?, word(2)?) {
                ("paper", "in") => Order::Paper(true),
                ("paper", "out") => Order::Paper(false),
                ("thinks", ms) => Order::Thinks(ms.parse()?),
                _ => return Err("lab: the paper of a printer is in or out, or it thinks for some milliseconds".into()),
            },
            "connect" => Order::Connect(Hello::parse(&words[1..])?),
            "knock" | "heard" | "flood" => Order::Knock(Wish::parse(words, GATEWAY.into())?),
            "echo" => Order::Echo(word(1)?.to_string()),
            "router6" => Order::Router6(lab_six::Wish::parse(&words[1..])?),
            "router" => match word(1)? {
                "other" => Order::Router(true),
                "own" => Order::Router(false),
                other => return Err(format!("lab: the router can be the other or its own one, not {other:?}").into()),
            },
            other => return Err(format!("lab: unknown step {other:?}").into()),
        })
    }
}

/// The moment that a date `2026-07-01` and a time `08:30:00` name, as a
/// script writes them.
pub fn date_of(date: &str, time: &str) -> Result<Date> {
    let numbers = |text: &str, between: char| -> Option<[u16; 3]> {
        let mut parts = text.split(between).map(|part| part.parse::<u16>().ok());
        let numbers = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(numbers)
    };
    let read = || -> Option<Date> {
        let [year, month, day] = numbers(date, '-')?;
        let [hour, minute, second] = numbers(time, ':')?;
        let small = |number: u16| u8::try_from(number).ok();
        let date = Date {
            year,
            month: small(month)?,
            day: small(day)?,
            hour: small(hour)?,
            minute: small(minute)?,
            second: small(second)?,
        };
        date.is_valid().then_some(date)
    };
    read().ok_or_else(|| format!("{date} {time} is not a date and a time (2026-07-01 08:30:00)").into())
}

/// The content of a file of `lab bytes`: lines of text that say where in
/// the file they are, so that any piece of it can be told from any other.
pub fn known_bytes(count: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(count + 64);
    let mut line = 0u64;
    while bytes.len() < count {
        bytes.extend_from_slice(format!("{line:08} DuffOS lab: the quick brown fox jumps over the lazy dog\n").as_bytes());
        line += 1;
    }
    bytes.truncate(count);
    bytes
}

/// What the lab and the scenario both look at.
struct Shared {
    /// Nothing is answered and nothing is said: a cable with nobody on the
    /// other end.
    mute: bool,
    dhcp: bool,
    lease: u32,
    names: Vec<(String, IpAddr)>,
    pages: Vec<(String, Page)>,
    /// How the web server encrypts, if it does.
    https: Option<Arc<ServerConfig>>,
    /// The time the time server was told to say, in milliseconds since
    /// 1970, and when it was told.
    clock: Option<(i64, Instant)>,
    time_server: bool,
    name_server: bool,
    print: Stock,
    /// The connections `lab connect` asks for, in their order.
    calls: VecDeque<Hello>,
    knocks: VecDeque<Wish>,
    /// What the echo says of its own accord.
    echoes: VecDeque<String>,
    /// The machine has its other adapter.
    is_other: bool,
    routers: VecDeque<lab_six::Wish>,
    /// What the lab has said, a line each.
    said: Vec<String>,
    /// Where what it says is shown: with the lines of its scenario.
    output: Output,
}

impl Shared {
    fn new(mute: bool) -> Self {
        Self {
            output: Output::live(),
            mute,
            dhcp: true,
            lease: LEASE_SECONDS,
            names: [
                ("gateway.lab", GATEWAY),
                ("files.lab", GATEWAY),
                ("time.lab", GATEWAY),
                ("silent.lab", NOBODY),
                ("printer.lab", GATEWAY),
                ("old-printer.lab", lab_printer::LISTENER),
            ]
            .map(|(name, address)| (name.into(), address.into()))
            .into(),
            pages: Vec::new(),
            https: None,
            clock: None,
            time_server: true,
            name_server: true,
            print: Stock::new(),
            calls: VecDeque::new(),
            knocks: VecDeque::new(),
            echoes: VecDeque::new(),
            is_other: false,
            routers: VecDeque::new(),
            said: Vec::new(),
        }
    }

    /// Does what the scenario wants. Only a catalogue can fail, and a file that is not there.
    fn take(&mut self, order: Order) -> Result<()> {
        let page = |pages: &mut Vec<(String, Page)>, path: String, page: Page| {
            pages.retain(|(known, _)| *known != path);
            pages.push((path, page));
        };
        let file = |body: Vec<u8>, chunked: bool| Page::File { body, chunked, cut: None, stalls: false };
        match order {
            Order::Dhcp(on) => self.dhcp = on,
            Order::Lease(seconds) => self.lease = seconds,
            Order::Name(name, address) => {
                self.names.retain(|(known, other)| *known != name || other.is_ipv4() != address.is_ipv4());
                self.names.push((name, address));
            }
            Order::File(path, body) => page(&mut self.pages, path, file(body, false)),
            Order::Bytes(path, count) => page(&mut self.pages, path, file(known_bytes(count), false)),
            Order::Chunks(path, body) => page(&mut self.pages, path, file(body, true)),
            Order::Redirect(path, to) => page(&mut self.pages, path, Page::Elsewhere(to)),
            Order::Cut(path, after) => match self.file_at(&path) {
                Ok((_, cut, stalls)) => (*cut, *stalls) = (Some(after), false),
                Err(_) => self.say(format!("web: there is no file {path} to cut off")),
            },
            Order::Stall(path, after) => {
                let (_, cut, stalls) = self.file_at(&path)?;
                (*cut, *stalls) = (Some(after), true);
            }
            Order::Endless(path) => page(&mut self.pages, path, Page::Endless),
            Order::Spoil(path) => {
                let (body, ..) = self.file_at(&path)?;
                let middle = body.len() / 2;
                *body.get_mut(middle).ok_or("lab: an empty file has no byte to spoil")? ^= 1;
            }
            Order::Catalogue(offer) => {
                for (name, body) in self.catalogue(&offer)? {
                    page(&mut self.pages, format!("{}/{name}", offer.folder), file(body, false));
                }
            }
            Order::Https(encrypts) => self.https = encrypts.map(Encrypts::config),
            Order::Time(seconds) => self.clock = Some((seconds * 1000, Instant::now())),
            Order::TimeServer(on) => self.time_server = on,
            Order::NameServer(on) => self.name_server = on,
            Order::Paper(is_in) => self.print.paper(is_in),
            Order::Thinks(ms) => self.print.think(ms),
            Order::Connect(hello) => self.calls.push_back(hello),
            Order::Knock(wish) => self.knocks.push_back(wish),
            Order::Echo(text) => self.echoes.push_back(text),
            Order::Router(is_other) => self.is_other = is_other,
            Order::Router6(wish) => self.routers.push_back(wish),
        }
        Ok(())
    }

    /// The file at a path of the web server: what is in it, where it ends too early, and
    /// whether it stops there.
    fn file_at(&mut self, path: &str) -> Result<(&mut Vec<u8>, &mut Option<usize>, &mut bool)> {
        self.pages
            .iter_mut()
            .find_map(|(known, page)| match page {
                Page::File { body, cut, stalls, .. } if known == path => Some((body, cut, stalls)),
                _ => None,
            })
            .ok_or_else(|| format!("lab: the web server has no file {path}").into())
    }

    /// Makes the catalogue of a folder, and its signature unless nobody has signed it.
    fn catalogue(&mut self, offer: &Offer) -> Result<Vec<(&'static str, Vec<u8>)>> {
        let inside = format!("{}/", offer.folder);
        let mut files: Vec<catalogue::Offered> = Vec::new();
        for (path, page) in &self.pages {
            if let (Some(path), Page::File { body, .. }) = (path.strip_prefix(&inside), page)
                && !offer.without.iter().any(|name| path.ends_with(name.as_str()))
            {
                files.push((path.into(), body.clone()));
            }
        }
        let text = catalogue::text_of(&files, &offer.date).map_err(|why| format!("lab: no catalogue of {inside}: {why}"))?;
        let mut signatures = Vec::new();
        for secret in &offer.secrets {
            signatures = signing::sign_catalogue(text.as_bytes(), &signatures, secret).map_err(|why| why.to_string())?;
        }
        if offer.is_wrong && let Some(last) = signatures.last_mut() {
            *last ^= 1;
        }
        // One that is there from before would be the signature of another text.
        self.pages.retain(|(path, _)| *path != format!("{inside}{SIGNATURES}"));
        let signed = (!signatures.is_empty()).then_some((SIGNATURES, signatures));
        Ok([(CATALOGUE, text.into_bytes())].into_iter().chain(signed).collect())
    }

    /// The time the time server says it is, in milliseconds since 1970.
    fn now_ms(&self) -> i64 {
        match self.clock {
            Some((at, since)) => at + since.elapsed().as_millis() as i64,
            None => SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |passed| passed.as_millis() as i64),
        }
    }

    fn say(&mut self, line: String) {
        self.output.line(&format!("            lab: {line}"));
        self.said.push(line);
    }
}

fn locked(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn say(shared: &Mutex<Shared>, line: String) {
    locked(shared).say(line);
}

/// Bytes as a line of the lab's log shows them: without the end of the
/// line, and with a point for what cannot be printed.
fn shown(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .trim_end_matches(['\r', '\n'])
        .chars()
        .map(|c| if c.is_control() { '.' } else { c })
        .collect()
}

// --- The cable -----------------------------------------------------------------

/// The frames on their way in and out.
#[derive(Default)]
struct Cable {
    incoming: VecDeque<Vec<u8>>,
    outgoing: VecDeque<Vec<u8>>,
}

struct Incoming(Vec<u8>);

impl phy::RxToken for Incoming {
    fn consume<R, F>(self, f: F) -> R
    where
        F: FnOnce(&[u8]) -> R,
    {
        f(&self.0)
    }
}

struct Outgoing<'a>(&'a mut VecDeque<Vec<u8>>);

impl phy::TxToken for Outgoing<'_> {
    fn consume<R, F>(self, len: usize, f: F) -> R
    where
        F: FnOnce(&mut [u8]) -> R,
    {
        let mut frame = vec![0u8; len];
        let result = f(&mut frame);
        self.0.push_back(frame);
        result
    }
}

impl Device for Cable {
    type RxToken<'a>
        = Incoming
    where
        Self: 'a;
    type TxToken<'a>
        = Outgoing<'a>
    where
        Self: 'a;

    fn receive(&mut self, _timestamp: Moment) -> Option<(Self::RxToken<'_>, Self::TxToken<'_>)> {
        let frame = self.incoming.pop_front()?;
        Some((Incoming(frame), Outgoing(&mut self.outgoing)))
    }

    fn transmit(&mut self, _timestamp: Moment) -> Option<Self::TxToken<'_>> {
        Some(Outgoing(&mut self.outgoing))
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut capabilities = DeviceCapabilities::default();
        capabilities.medium = Medium::Ethernet;
        capabilities.max_transmission_unit = FRAME;
        capabilities
    }
}

/// Takes the whole frames off the front of what came from QEMU: each has
/// its length in front, four bytes, the highest first. `None` if a length
/// is one no frame has, which means the two ends are out of step.
fn split_frames(pending: &mut Vec<u8>) -> Option<Vec<Vec<u8>>> {
    let mut frames = Vec::new();
    let mut at = 0;
    while pending.len() - at >= 4 {
        let length = u32::from_be_bytes([pending[at], pending[at + 1], pending[at + 2], pending[at + 3]]) as usize;
        if length == 0 || length > 65536 {
            return None;
        }
        if pending.len() - at - 4 < length {
            break;
        }
        frames.push(pending[at + 4..at + 4 + length].to_vec());
        at += 4 + length;
    }
    pending.drain(..at);
    Some(frames)
}

// --- The machine ---------------------------------------------------------------

/// A connection to the echo on port 7.
struct Talker {
    handle: SocketHandle,
    /// Who is connected, once somebody is.
    peer: Option<IpAddress>,
    /// What still has to be sent back.
    pending: Vec<u8>,
}

/// A connection to the web server.
struct Server {
    handle: SocketHandle,
    /// It is on the port where everything is encrypted.
    secure: bool,
    talk: Talk,
}

/// What was said on a connection to the web server.
#[derive(Default)]
struct Talk {
    /// The end of the encrypted connection, once somebody has connected to
    /// where there is one.
    tls: Option<lab_tls::Server>,
    /// The two have agreed on a key, and the lab has said so.
    agreed: bool,
    request: Vec<u8>,
    /// The request was answered, or there is no going on.
    is_over: bool,
    /// What comes when all that is outgoing has gone.
    end: End,
    /// What goes to the other side, and how much of it the connection has
    /// taken.
    outgoing: Vec<u8>,
    sent: usize,
    /// When all of it had gone out.
    done_ms: Option<u64>,
}

/// A connection the lab makes to the guest.
struct Call {
    handle: SocketHandle,
    hello: Hello,
    since_ms: u64,
    sent: bool,
    /// The connection has stood.
    stands: bool,
    got: Vec<u8>,
    /// Since when what there was to say has been said, and the connection
    /// is closing.
    over_ms: Option<u64>,
}

/// The lab's machine: frames in, frames out.
struct Machine {
    shared: Arc<Mutex<Shared>>,
    /// The frames that have come and that the stack has not been given.
    waiting: VecDeque<Vec<u8>>,
    cable: Cable,
    iface: Interface,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    dns: SocketHandle,
    time: SocketHandle,
    echo: SocketHandle,
    talkers: Vec<Talker>,
    servers: Vec<Server>,
    printers: Printers,
    call: Option<Call>,
    knocks: Knocks,
    six: Six,
    /// Who has spoken to the echo over UDP last.
    spoke: Option<udp::UdpMetadata>,
    /// Who has which address.
    leases: Vec<(EthernetAddress, Ipv4Addr)>,
    /// The address last given: where `lab connect` connects to.
    guest: Option<Ipv4Addr>,
    /// The port the last connection to the guest was made from.
    last_port: u16,
}

/// Whether a frame is not too long for the way it goes.
fn gets_through(shared: &Mutex<Shared>, frame: &[u8]) -> bool {
    let lost = lab_six::lost_in_the_tunnel(frame);
    if let Some(bytes) = lost {
        say(shared, format!("router6: a packet of {bytes} bytes is lost in the tunnel"));
    }
    lost.is_none()
}

fn udp_socket(port: u16) -> udp::Socket<'static> {
    let buffer = || udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 16], vec![0u8; 16 * 1024]);
    let mut socket = udp::Socket::new(buffer(), buffer());
    socket.bind(port).expect("a port that is not zero");
    socket
}

fn tcp_socket() -> tcp::Socket<'static> {
    let buffer = || tcp::SocketBuffer::new(vec![0u8; 65535]);
    let mut socket = tcp::Socket::new(buffer(), buffer());
    // A guest that is gone without a word is noticed after a while, and
    // its connection is free again.
    socket.set_keep_alive(Some(Span::from_secs(5)));
    socket.set_timeout(Some(Span::from_secs(20)));
    socket
}

/// Gives the lab's machine its addresses: those it always has, and those of the router for IPv6.
fn set_addresses(iface: &mut Interface, six: &Six) {
    let own = [GATEWAY, lab_printer::LISTENER].map(|address| (address, PREFIX));
    let four = own.into_iter().chain(ELSEWHERE.map(|address| (address, 32)));
    let four = four.map(|(address, prefix)| IpCidr::new(IpAddress::Ipv4(address), prefix));
    let six = six.addresses().into_iter().map(|(address, prefix)| IpCidr::new(IpAddress::Ipv6(address), prefix));
    iface.update_ip_addrs(|addresses| {
        addresses.clear();
        four.chain(six).for_each(|address| addresses.push(address).expect("room for eight addresses"));
    });
}

impl Machine {
    fn new(shared: Arc<Mutex<Shared>>) -> Self {
        let mut cable = Cable::default();
        let mut config = Config::new(HardwareAddress::Ethernet(MAC));
        config.random_seed = 0x4C41_4221_D0FF_0506;
        let mut iface = Interface::new(config, &mut cable, Moment::from_millis(0));
        let six = Six::new();
        set_addresses(&mut iface, &six);
        let mut sockets = SocketSet::new(Vec::new());
        let dhcp = sockets.add(udp_socket(DHCP_SERVER_PORT));
        let dns = sockets.add(udp_socket(DNS_PORT));
        let time = sockets.add(udp_socket(sntp::PORT));
        let echo = sockets.add(udp_socket(ECHO_PORT));
        let talkers = (0..TALKERS)
            .map(|_| Talker {
                handle: sockets.add(tcp_socket()),
                peer: None,
                pending: Vec::new(),
            })
            .collect();
        let servers = (0..2 * SERVERS)
            .map(|at| Server {
                handle: sockets.add(tcp_socket()),
                secure: at >= SERVERS,
                talk: Talk::default(),
            })
            .collect();
        let printers = Printers::new(&mut sockets, tcp_socket);
        Self {
            shared,
            waiting: VecDeque::new(),
            cable,
            iface,
            sockets,
            dhcp,
            dns,
            time,
            echo,
            talkers,
            servers,
            printers,
            call: None,
            knocks: Knocks::new(),
            six,
            spoke: None,
            leases: Vec::new(),
            guest: None,
            last_port: 40000,
        }
    }

    /// A frame from the guest.
    fn frame_in(&mut self, frame: Vec<u8>) {
        if let Some(line) = self.knocks.look(&frame) {
            say(&self.shared, line);
        }
        if !locked(&self.shared).mute {
            let done = self.six.look(&frame, self.mac());
            self.six_has_done(done);
        }
        if gets_through(&self.shared, &frame) {
            self.waiting.push_back(frame);
        }
    }

    /// The address of its adapter.
    fn mac(&self) -> EthernetAddress {
        if locked(&self.shared).is_other { OTHER_MAC } else { MAC }
    }

    fn six_has_done(&mut self, done: lab_six::Done) {
        done.said.into_iter().for_each(|line| say(&self.shared, line));
        self.cable.outgoing.extend(done.frames);
    }

    /// Does what the scenario wants of the router for IPv6.
    fn serve_router(&mut self, own: EthernetAddress) {
        let wishes = std::mem::take(&mut locked(&self.shared).routers);
        for wish in wishes {
            let done = self.six.take(wish, own);
            set_addresses(&mut self.iface, &self.six);
            self.six_has_done(done);
        }
    }

    /// The frames for the guest.
    fn frames_out(&mut self) -> impl Iterator<Item = Vec<u8>> + '_ {
        self.cable.outgoing.drain(..).filter(|frame| gets_through(&self.shared, frame))
    }

    /// One look: takes what came in, serves, and leaves what goes out.
    /// Says whether anything came in or goes out.
    fn poll(&mut self, now_ms: u64) -> bool {
        if locked(&self.shared).mute {
            let heard = !self.waiting.is_empty();
            self.waiting.clear();
            return heard;
        }
        let mut busy = !self.waiting.is_empty();
        let now = Moment::from_millis(now_ms as i64);
        let mac = self.mac();
        if self.iface.hardware_addr() != HardwareAddress::Ethernet(mac) {
            self.iface.set_hardware_addr(HardwareAddress::Ethernet(mac));
        }
        self.serve_router(mac);
        self.serve_knocks(mac, now_ms);
        // One frame at a time, with a look at every socket after each: a
        // connection that comes with one frame and is cut off with the
        // next is seen in between, and so the lab can say that it was.
        loop {
            if let Some(frame) = self.waiting.pop_front() {
                self.cable.incoming.push_back(frame);
            }
            self.iface.poll(now, &mut self.cable, &mut self.sockets);
            self.serve_dhcp();
            self.serve_names();
            self.serve_time();
            self.serve_echo();
            for talker in &mut self.talkers {
                serve_talker(&mut self.sockets, &self.shared, talker);
            }
            for server in &mut self.servers {
                serve_page(&mut self.sockets, &self.shared, server, now_ms);
            }
            self.serve_printers(now_ms);
            self.serve_call(now_ms);
            // What was served is sent at once.
            self.iface.poll(now, &mut self.cable, &mut self.sockets);
            if self.waiting.is_empty() {
                break;
            }
        }
        busy |= !self.cable.outgoing.is_empty();
        busy
    }

    fn serve_knocks(&mut self, own: EthernetAddress, now_ms: u64) {
        // Without an address nobody can be knocked at. The scenario waits for that itself.
        let (six, adapter) = self.six.guest();
        let leased = self.leases.iter().find(|(_, address)| Some(*address) == self.guest).map(|(guest, _)| *guest);
        let Some(guest) = leased.or(adapter.filter(|_| six.is_some())) else {
            return;
        };
        let ends = Ends { own, guest, four: self.guest, six };
        let outgoing = &mut self.cable.outgoing;
        let said = self.knocks.poll(ends, now_ms, |frame| outgoing.push_back(frame));
        said.into_iter().for_each(|line| say(&self.shared, line));
        if !self.knocks.is_free() {
            return;
        }
        let Some(wish) = locked(&self.shared).knocks.pop_front() else {
            return;
        };
        let (said, frames) = self.knocks.take(wish, ends, now_ms);
        said.into_iter().for_each(|line| say(&self.shared, line));
        self.cable.outgoing.extend(frames);
    }

    fn serve_printers(&mut self, now_ms: u64) {
        let mut shared = locked(&self.shared);
        let https = shared.https.clone();
        self.printers.serve(&mut self.sockets, &mut shared.print, GATEWAY, https.as_ref(), now_ms);
        for line in std::mem::take(&mut shared.print.said) {
            shared.say(line);
        }
    }

    // --- DHCP ---------------------------------------------------------------

    /// The address of a client: the one it had, or the next free one.
    fn lease_of(&mut self, mac: EthernetAddress) -> Ipv4Addr {
        if let Some((_, address)) = self.leases.iter().find(|(known, _)| *known == mac) {
            return *address;
        }
        let address = Ipv4Addr::new(10, 77, 0, FIRST_LEASE.saturating_add(self.leases.len() as u8));
        self.leases.push((mac, address));
        address
    }

    /// What the DHCP server answers to a message, as the bytes of a
    /// datagram; `None` if it answers nothing.
    fn dhcp_answer(&mut self, message: &[u8]) -> Option<Vec<u8>> {
        let packet = DhcpPacket::new_checked(message).ok()?;
        let asked = DhcpRepr::parse(&packet).ok()?;
        let mac = asked.client_hardware_address;
        let who = Mac(mac.0);
        let name = packet
            .options()
            .find(|option| option.kind == OPTION_HOST_NAME)
            .map(|option| shown(option.data));
        let (on, lease) = {
            let shared = locked(&self.shared);
            (shared.dhcp, shared.lease)
        };
        if asked.message_type == DhcpMessageType::Release {
            say(&self.shared, format!("DHCP: {who} gave {} back", asked.client_ip));
            return None;
        }
        if !matches!(asked.message_type, DhcpMessageType::Discover | DhcpMessageType::Request) {
            return None;
        }
        if !on {
            say(&self.shared, format!("DHCP: did not answer {who} (switched off)"));
            return None;
        }
        let (kind, address) = if asked.message_type == DhcpMessageType::Discover {
            let address = self.lease_of(mac);
            say(&self.shared, format!("DHCP: offered {address} to {who}"));
            (DhcpMessageType::Offer, address)
        } else {
            // A request for what another server offered is not for this one.
            if asked.server_identifier.is_some_and(|server| server != GATEWAY) {
                return None;
            }
            let again = !asked.client_ip.is_unspecified();
            let wanted = asked.requested_ip.or(again.then_some(asked.client_ip))?;
            let address = self.lease_of(mac);
            if wanted == address {
                self.guest = Some(address);
                let name = name.map_or(String::from("no computer name"), |name| format!("computer name {name}"));
                let verb = if again { format!("renewed {address} for") } else { format!("gave {address} to") };
                say(&self.shared, format!("DHCP: {verb} {who} ({}; {name})", words::span(lease)));
                (DhcpMessageType::Ack, address)
            } else {
                say(&self.shared, format!("DHCP: refused {who} the address {wanted}"));
                (DhcpMessageType::Nak, wanted)
            }
        };
        let given = kind != DhcpMessageType::Nak;
        let time_servers = GATEWAY.octets();
        let more = [DhcpOption {
            kind: OPTION_TIME_SERVERS,
            data: &time_servers,
        }];
        let answer = DhcpRepr {
            message_type: kind,
            transaction_id: asked.transaction_id,
            secs: 0,
            client_hardware_address: mac,
            client_ip: Ipv4Addr::UNSPECIFIED,
            your_ip: if given { address } else { Ipv4Addr::UNSPECIFIED },
            server_ip: GATEWAY,
            router: given.then_some(GATEWAY),
            subnet_mask: given.then_some(MASK),
            relay_agent_ip: Ipv4Addr::UNSPECIFIED,
            broadcast: true,
            requested_ip: None,
            client_identifier: None,
            server_identifier: Some(GATEWAY),
            parameter_request_list: None,
            dns_servers: given.then(|| [GATEWAY].into_iter().collect()),
            max_size: None,
            lease_duration: given.then_some(lease),
            renew_duration: None,
            rebind_duration: None,
            additional_options: if given { &more } else { &[] },
        };
        let mut bytes = vec![0u8; answer.buffer_len()];
        answer.emit(&mut DhcpPacket::new_unchecked(&mut bytes[..])).ok()?;
        Some(bytes)
    }

    fn serve_dhcp(&mut self) {
        while let Ok((message, _)) = self.sockets.get_mut::<udp::Socket>(self.dhcp).recv() {
            let message = message.to_vec();
            if let Some(answer) = self.dhcp_answer(&message) {
                // To everybody: a client that has no address yet cannot be
                // sent to, and one that has hears this as well.
                let everybody = (IpAddress::Ipv4(Ipv4Addr::BROADCAST), DHCP_CLIENT_PORT);
                let _ = self.sockets.get_mut::<udp::Socket>(self.dhcp).send_slice(&answer, everybody);
            }
        }
    }

    // --- Names, the time, echo ------------------------------------------------

    fn serve_names(&mut self) {
        while let Ok((question, from)) = self.sockets.get_mut::<udp::Socket>(self.dns).recv() {
            let (question, from) = (question.to_vec(), from.endpoint);
            if !locked(&self.shared).name_server {
                say(&self.shared, format!("DNS: did not answer {} (switched off)", from.addr));
                continue;
            }
            if let Some(answer) = name_answer(&self.shared, &question, from.addr) {
                let _ = self.sockets.get_mut::<udp::Socket>(self.dns).send_slice(&answer, from);
            }
        }
    }

    fn serve_time(&mut self) {
        while let Ok((question, from)) = self.sockets.get_mut::<udp::Socket>(self.time).recv() {
            let (question, from) = (question.to_vec(), from.endpoint);
            let (on, now_ms) = {
                let shared = locked(&self.shared);
                (shared.time_server, shared.now_ms())
            };
            if !on {
                say(&self.shared, format!("time: did not answer {} (switched off)", from.addr));
                continue;
            }
            let (seconds, millis) = (now_ms.div_euclid(1000), now_ms.rem_euclid(1000) as u16);
            if let Some(answer) = sntp::answer(&question, seconds, millis) {
                let date = Date::from_seconds(seconds).map_or(String::from("a date out of range"), |date| date.to_string());
                say(&self.shared, format!("time: told {} that it is {date} UTC", from.addr));
                let _ = self.sockets.get_mut::<udp::Socket>(self.time).send_slice(&answer, from);
            }
        }
    }

    fn serve_echo(&mut self) {
        while let Ok((said, from)) = self.sockets.get_mut::<udp::Socket>(self.echo).recv() {
            let said = said.to_vec();
            say(&self.shared, format!("echo: {} said \"{}\" over UDP", from.endpoint.addr, shown(&said)));
            // Whom it was sent to answers: `from` has that address as well.
            let _ = self.sockets.get_mut::<udp::Socket>(self.echo).send_slice(&said, from);
            self.spoke = Some(from);
        }
        if let Some(to) = self.spoke
            && let Some(text) = locked(&self.shared).echoes.pop_front()
        {
            let _ = self.sockets.get_mut::<udp::Socket>(self.echo).send_slice(text.as_bytes(), to);
        }
    }

    // --- A connection to the guest ----------------------------------------------

    /// Without a text the lab connects and says nothing.
    fn serve_call(&mut self, now_ms: u64) {
        let Some(call) = &mut self.call else {
            let Some(hello) = locked(&self.shared).calls.pop_front() else {
                return;
            };
            let port = hello.port;
            let (six, _) = self.six.guest();
            let guest = if hello.from.is_ipv4() { self.guest.map(IpAddr::from) } else { six.map(IpAddr::from) };
            let Some(guest) = guest else {
                say(&self.shared, format!("connect {port}: the guest has no address from here"));
                return;
            };
            self.last_port += 1;
            let mut socket = tcp_socket();
            let to = IpEndpoint::new(guest.into(), port);
            let own = IpEndpoint::new(hello.from.into(), self.last_port);
            if socket.connect(self.iface.context(), to, own).is_err() {
                say(&self.shared, format!("connect {port}: {guest} cannot be connected to"));
                return;
            }
            self.call = Some(Call {
                handle: self.sockets.add(socket),
                hello,
                since_ms: now_ms,
                sent: false,
                stands: false,
                got: Vec::new(),
                over_ms: None,
            });
            return;
        };
        let socket = self.sockets.get_mut::<tcp::Socket>(call.handle);
        let port = call.hello.port;
        if let Some(over_ms) = call.over_ms {
            if socket.state() == tcp::State::Closed {
                self.sockets.remove(call.handle);
                self.call = None;
            } else if now_ms >= over_ms + LINGER_MS {
                // A guest that keeps its side open, or the wait `smoltcp`
                // has after both sides have closed: the next call is not
                // kept waiting for either.
                socket.abort();
            }
            return;
        }
        match socket.state() {
            tcp::State::Closed => {
                let how = if call.sent || call.hello.stays && call.stands { "the guest ended the connection" } else { "refused" };
                say(&self.shared, format!("connect {port}: {how}"));
                call.over_ms = Some(now_ms);
            }
            tcp::State::Listen | tcp::State::SynSent | tcp::State::SynReceived => {}
            state => {
                if !std::mem::replace(&mut call.stands, true) && call.hello.stays {
                    // It is the guest that ends it. With `lab router` nothing that the guest says gets to the lab until it
                    // has found the other adapter, and the lab is not to lose its patience meanwhile.
                    socket.set_keep_alive(None);
                    socket.set_timeout(None);
                    say(&self.shared, format!("connect {port}: connected"));
                }
                let text = &call.hello.text;
                if !call.sent && !text.is_empty() && socket.send_slice(format!("{text}\n").as_bytes()).is_ok() {
                    call.sent = true;
                    if call.hello.is_last {
                        socket.close();
                    }
                }
                let mut buffer = [0u8; 2048];
                while let Ok(length) = socket.recv_slice(&mut buffer)
                    && length > 0
                {
                    call.got.extend_from_slice(&buffer[..length]);
                }
                if let Some(end) = call.got.iter().position(|&byte| byte == b'\n')
                    && !call.hello.stays
                {
                    say(&self.shared, format!("connect {port}: the guest answered \"{}\"", shown(&call.got[..end])));
                    socket.close();
                    call.over_ms = Some(now_ms);
                } else if !matches!(state, tcp::State::Established | tcp::State::FinWait1 | tcp::State::FinWait2) {
                    say(&self.shared, format!("connect {port}: the guest closed the connection without an answer"));
                    socket.close();
                    call.over_ms = Some(now_ms);
                }
            }
        }
        let patience_ms = if call.hello.stays && call.stands { STAY_MS } else { CALL_MS };
        if call.over_ms.is_none() && now_ms >= call.since_ms + patience_ms {
            say(&self.shared, format!("connect {port}: no answer"));
            socket.abort();
            call.over_ms = Some(now_ms);
        }
    }
}

/// What the name server answers to a question; `None` if it is none.
fn name_answer(shared: &Mutex<Shared>, question: &[u8], from: IpAddress) -> Option<Vec<u8>> {
    const HEADER: usize = 12;
    const A: u16 = 1;
    const AAAA: u16 = 28;
    const INTERNET: u16 = 1;
    const NO_SUCH_NAME: u8 = 3;
    // An answer, or more or fewer questions than one.
    if question.len() < HEADER || question[2] & 0x80 != 0 || question[4..6] != [0, 1] {
        return None;
    }
    let mut at = HEADER;
    let mut name = String::new();
    loop {
        let length = *question.get(at)? as usize;
        at += 1;
        if length == 0 {
            break;
        }
        // The two highest bits mark a pointer, which no question has.
        if length > 63 {
            return None;
        }
        if !name.is_empty() {
            name.push('.');
        }
        name.push_str(&String::from_utf8_lossy(question.get(at..at + length)?));
        at += length;
    }
    let kind = u16::from_be_bytes([*question.get(at)?, *question.get(at + 1)?]);
    let class = u16::from_be_bytes([*question.get(at + 2)?, *question.get(at + 3)?]);
    at += 4;
    let known: Vec<IpAddr> = {
        let shared = locked(shared);
        shared.names.iter().filter(|(known, _)| known.eq_ignore_ascii_case(&name)).map(|(_, address)| *address).collect()
    };
    let is_wanted = |address: &IpAddr| class == INTERNET && kind == if address.is_ipv4() { A } else { AAAA };
    let address = known.iter().copied().find(is_wanted);

    let mut answer = Vec::with_capacity(at + 16);
    answer.extend_from_slice(&question[..2]);
    // An answer, from the server that keeps the names; "recursion desired"
    // as the question had it, and available.
    answer.push(0x84 | (question[2] & 0x01));
    answer.push(0x80 | if known.is_empty() { NO_SUCH_NAME } else { 0 });
    answer.extend_from_slice(&1u16.to_be_bytes());
    answer.extend_from_slice(&(address.is_some() as u16).to_be_bytes());
    answer.extend_from_slice(&[0; 4]);
    answer.extend_from_slice(&question[HEADER..at]);
    if let Some(address) = address {
        // The name: a pointer to the one in the question.
        answer.extend_from_slice(&[0xC0, HEADER as u8]);
        answer.extend_from_slice(&kind.to_be_bytes());
        answer.extend_from_slice(&INTERNET.to_be_bytes());
        answer.extend_from_slice(&60u32.to_be_bytes());
        let bytes = match address {
            IpAddr::V4(address) => address.octets().to_vec(),
            IpAddr::V6(address) => address.octets().to_vec(),
        };
        answer.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        answer.extend_from_slice(&bytes);
    }
    let what = match address {
        _ if known.is_empty() => String::from("no such name"),
        None => String::from("nothing of the kind that was asked for"),
        Some(address) => address.to_string(),
    };
    say(shared, format!("DNS: {from} asked for {name}: {what}"));
    Some(answer)
}

/// Serves a connection to the echo: what comes is said and sent back.
fn serve_talker(sockets: &mut SocketSet<'static>, shared: &Mutex<Shared>, talker: &mut Talker) {
    let socket = sockets.get_mut::<tcp::Socket>(talker.handle);
    let Some(peer) = talker.peer else {
        match socket.state() {
            tcp::State::Closed => {
                let _ = socket.listen(ECHO_PORT);
            }
            tcp::State::Established | tcp::State::CloseWait => {
                if let Some(IpEndpoint { addr: peer, .. }) = socket.remote_endpoint() {
                    talker.peer = Some(peer);
                    say(shared, format!("echo: {peer} connected"));
                }
            }
            _ => {}
        }
        return;
    };
    let mut buffer = [0u8; 2048];
    while let Ok(length) = socket.recv_slice(&mut buffer)
        && length > 0
    {
        say(shared, format!("echo: {peer} said \"{}\" over TCP", shown(&buffer[..length])));
        talker.pending.extend_from_slice(&buffer[..length]);
    }
    if !talker.pending.is_empty()
        && let Ok(sent) = socket.send_slice(&talker.pending)
    {
        talker.pending.drain(..sent);
    }
    let how = match socket.state() {
        // The other side has closed; what is still to send back goes first.
        tcp::State::CloseWait if talker.pending.is_empty() => {
            socket.close();
            "it closed the connection"
        }
        tcp::State::Closed | tcp::State::Listen => "the connection was reset",
        _ => return,
    };
    say(shared, format!("echo: {peer} is gone ({how})"));
    talker.peer = None;
    talker.pending.clear();
}

/// What a file is known by as long as it does not change.
fn tag_of(body: &[u8]) -> String {
    let digest = Sha256::of(body);
    let digits: String = digest.iter().take(8).map(|byte| format!("{byte:02x}")).collect();
    format!("\"{digits}\"")
}

/// The value of a header of a request.
fn header<'a>(request: &'a str, name: &str) -> Option<&'a str> {
    request.lines().skip(1).find_map(|line| {
        let (known, value) = line.split_once(':')?;
        known.eq_ignore_ascii_case(name).then_some(value.trim())
    })
}

/// An answer of the web server.
struct Answer {
    bytes: Vec<u8>,
    end: End,
}

/// What comes behind the bytes of an answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum End {
    /// The connection ends, for that was all.
    #[default]
    Whole,
    /// It ends too early, as if somebody had cut the cable.
    Cut,
    /// Nothing, and the connection stays until the other side has enough of it.
    Silence,
    /// The same bytes over and over, until the other side has enough of them.
    More,
}

/// So many bytes at a time are sent of what has no end.
const ENDLESS_BYTES: usize = 64 * 1024;

/// Who is at the other end of a connection.
fn name_of(end: Option<IpEndpoint>) -> String {
    end.map_or(String::from("somebody"), |end| end.addr.to_string())
}

/// The answer of the web server to a request.
fn page_answer(shared: &Mutex<Shared>, request: &[u8], from: Option<IpEndpoint>) -> Answer {
    let from = name_of(from);
    let request = String::from_utf8_lossy(request);
    let first = request.split('\r').next().unwrap_or_default();
    let mut parts = first.split(' ');
    let (method, path) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let head = |status: &str, more: &str| {
        format!("HTTP/1.1 {status}\r\nServer: DuffOS lab\r\nContent-Type: text/plain\r\n{more}Connection: close\r\n\r\n").into_bytes()
    };
    let whole = |status: &str, more: &str, body: &[u8]| {
        let mut answer = head(status, &format!("{more}Content-Length: {}\r\n", body.len()));
        answer.extend_from_slice(body);
        answer
    };
    let only_head = method == "HEAD";
    // Whoever asks for the head alone gets what else is sent in front of the
    // thing.
    let all = |mut bytes: Vec<u8>| {
        if only_head {
            bytes.truncate(head_length(&bytes));
        }
        Answer { bytes, end: End::Whole }
    };
    if !(method == "GET" || only_head) || !path.starts_with('/') {
        say(shared, format!("web: {from} sent what is no request for a file: {}", shown(first.as_bytes())));
        return all(whole("400 Bad Request", "", b"The lab only knows GET and HEAD.\n"));
    }
    let page = locked(shared).pages.iter().find(|(known, _)| known == path).map(|(_, page)| page.clone());
    let asked = format!("web: {from} asked for {}{path}", if only_head { "the head of " } else { "" });
    let (body, chunked, cut, stalls) = match page {
        None => {
            say(shared, format!("{asked}: 404"));
            return all(whole("404 Not Found", "", b"The lab has no such file.\n"));
        }
        Some(Page::Elsewhere(to)) => {
            say(shared, format!("{asked}: 302, it is at {to}"));
            return all(whole("302 Found", &format!("Location: {to}\r\n"), b"It is somewhere else.\n"));
        }
        Some(Page::Endless) => {
            say(shared, format!("{asked}: 200, and there is no end of it"));
            return Answer { bytes: head("200 OK", ""), end: if only_head { End::Whole } else { End::More } };
        }
        Some(Page::File { body, chunked, cut, stalls }) => (body, chunked, cut, stalls),
    };
    let (mut answer, words) = if chunked {
        let mut answer = head("200 OK", "Transfer-Encoding: chunked\r\n");
        for piece in body.chunks(CHUNK) {
            answer.extend_from_slice(format!("{:x}\r\n", piece.len()).as_bytes());
            answer.extend_from_slice(piece);
            answer.extend_from_slice(b"\r\n");
        }
        answer.extend_from_slice(b"0\r\n\r\n");
        (answer, format!("200, {} bytes in pieces", body.len()))
    } else {
        let (length, tag) = (body.len(), tag_of(&body));
        let known = format!("ETag: {tag}\r\nAccept-Ranges: bytes\r\n");
        // The rest of a file goes to whoever has the beginning of this one.
        let rest = header(&request, "Range")
            .filter(|_| header(&request, "If-Range").is_none_or(|theirs| theirs == tag))
            .and_then(|range| range.strip_prefix("bytes=")?.strip_suffix('-')?.parse::<usize>().ok());
        match rest {
            None => (whole("200 OK", &known, &body), format!("200, {length} bytes")),
            Some(start) if start < length => {
                let range = format!("{known}Content-Range: bytes {start}-{}/{length}\r\n", length - 1);
                (whole("206 Partial Content", &range, &body[start..]), format!("206, {} bytes from {start} on", length - start))
            }
            Some(start) => {
                let range = format!("{known}Content-Range: bytes */{length}\r\n");
                (whole("416 Range Not Satisfiable", &range, b""), format!("416, {length} bytes and none from {start} on"))
            }
        }
    };
    let cut = cut.filter(|_| !only_head).map(|after| (after, head_length(&answer) + after));
    match cut {
        Some((after, end)) if end < answer.len() => {
            answer.truncate(end);
            let (how, end) = if stalls { ("and silence", End::Silence) } else { ("cut off", End::Cut) };
            say(shared, format!("{asked}: {words}, {how} after {after}"));
            Answer { bytes: answer, end }
        }
        _ => {
            say(shared, format!("{asked}: {words}"));
            all(answer)
        }
    }
}

/// How many bytes of an answer are in front of the thing itself.
fn head_length(answer: &[u8]) -> usize {
    answer.windows(4).position(|window| window == b"\r\n\r\n").map_or(answer.len(), |at| at + 4)
}

impl Talk {
    /// Takes what has come from the other side, `from`, and puts into
    /// `outgoing` what is to be said to it.
    fn take(&mut self, shared: &Mutex<Shared>, bytes: &[u8], from: Option<IpEndpoint>) {
        match &mut self.tls {
            None => self.request.extend_from_slice(bytes),
            Some(tls) => match tls.take(bytes) {
                Ok(plain) => self.request.extend_from_slice(&plain),
                Err(why) => {
                    say(shared, format!("https: {} and the lab do not agree: {why}", name_of(from)));
                    self.is_over = true;
                }
            },
        }
        if let Some(tls) = &self.tls
            && tls.agreed
            && !self.agreed
        {
            self.agreed = true;
            let agreement = tls.agreement().unwrap_or_default();
            say(shared, format!("https: {} and the lab agree on {agreement}", name_of(from)));
        }
        let asked = self.request.windows(4).any(|window| window == b"\r\n\r\n");
        if !self.is_over && (asked || self.request.len() > 16 * 1024) {
            self.is_over = true;
            let answer = page_answer(shared, &self.request, from);
            self.end = answer.end;
            self.say(shared, &answer.bytes, answer.end == End::Whole);
        }
        if let Some(tls) = &mut self.tls {
            self.outgoing.append(&mut tls.outgoing);
        }
    }

    /// Puts bytes into `outgoing`, encrypted if the connection is. With `is_all` that is said
    /// to the other side.
    fn say(&mut self, shared: &Mutex<Shared>, bytes: &[u8], is_all: bool) {
        let Some(tls) = &mut self.tls else {
            self.outgoing.extend_from_slice(bytes);
            return;
        };
        let said = tls.send(bytes).and_then(|()| if is_all { tls.end() } else { Ok(()) });
        if let Err(why) = said {
            say(shared, format!("https: the lab cannot answer: {why}"));
        }
        self.outgoing.append(&mut tls.outgoing);
    }
}

/// Serves a connection to the web server: one request, one answer.
fn serve_page(sockets: &mut SocketSet<'static>, shared: &Mutex<Shared>, server: &mut Server, now_ms: u64) {
    let socket = sockets.get_mut::<tcp::Socket>(server.handle);
    let talk = &mut server.talk;
    match socket.state() {
        tcp::State::Closed => {
            *talk = Talk::default();
            if !server.secure {
                let _ = socket.listen(WEB_PORT);
            } else if locked(shared).https.is_some() {
                let _ = socket.listen(HTTPS_PORT);
            }
            return;
        }
        tcp::State::Listen => {
            // Nobody has connected since the lab was told to encrypt no more.
            if server.secure && locked(shared).https.is_none() {
                socket.close();
            }
            return;
        }
        tcp::State::TimeWait => {
            // Both sides have closed. `smoltcp` keeps the socket for ten
            // seconds more, which a server of four connections cannot
            // spare when one file is asked for after another.
            socket.abort();
            return;
        }
        tcp::State::Established | tcp::State::CloseWait => {}
        _ => return,
    }
    if server.secure && talk.tls.is_none() {
        // With the certificate there is now, which may not be the one there
        // was when it began to listen.
        let config = locked(shared).https.clone();
        match config.map(lab_tls::Server::new) {
            Some(Ok(tls)) => talk.tls = Some(tls),
            _ => {
                socket.abort();
                return;
            }
        }
    }
    let mut buffer = [0u8; 2048];
    while !talk.is_over
        && let Ok(length) = socket.recv_slice(&mut buffer)
        && length > 0
    {
        talk.take(shared, &buffer[..length], socket.remote_endpoint());
    }
    if talk.sent < talk.outgoing.len() {
        if let Ok(sent) = socket.send_slice(&talk.outgoing[talk.sent..]) {
            talk.sent += sent;
        }
    } else if !talk.is_over {
        if socket.state() == tcp::State::CloseWait {
            // Gone without having asked.
            socket.close();
        }
    } else if socket.state() != tcp::State::CloseWait && talk.end == End::Silence {
        // The other side waits, as long as it wants to.
    } else if socket.state() != tcp::State::CloseWait && talk.end == End::More {
        (talk.outgoing, talk.sent) = (Vec::new(), 0);
        talk.say(shared, &known_bytes(ENDLESS_BYTES), false);
    } else if socket.send_queue() == 0 {
        // All of it is with the other side, which closes now if it has
        // counted; the server closes after a moment if it has not.
        let done_ms = *talk.done_ms.get_or_insert(now_ms);
        if socket.state() == tcp::State::CloseWait || now_ms >= done_ms + LINGER_MS {
            socket.close();
        }
    }
}

// --- The lab as the runner has it ------------------------------------------------

/// The lab of one scripted session. It ends when this is dropped.
pub struct Lab {
    shared: Arc<Mutex<Shared>>,
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// What the lab said up to this byte, [`Lab::wait`] has taken.
    cursor: usize,
}

impl Lab {
    /// Starts the lab: it listens for QEMU from now on. `orders` are taken
    /// before anything else happens; with `mute` nothing is ever answered.
    /// What it says goes to `output`, with the lines of its scenario.
    pub fn start(orders: Vec<Order>, mute: bool, output: Output) -> Result<Lab> {
        let mut shared = Shared::new(mute);
        shared.output = output;
        for order in orders {
            shared.take(order)?;
        }
        let shared = Arc::new(Mutex::new(shared));
        // Any free port of this computer, and nobody else's business.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::Builder::new().name("lab".into()).spawn({
            let (shared, stop) = (shared.clone(), stop.clone());
            move || {
                if let Err(error) = run(&listener, &shared, &stop) {
                    say(&shared, format!("the lab has stopped: {error}"));
                }
            }
        })?;
        Ok(Lab {
            shared,
            port,
            stop,
            thread: Some(thread),
            cursor: 0,
        })
    }

    /// The port of this computer QEMU connects to.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Tells the lab something while it runs.
    pub fn order(&self, order: Order) -> Result<()> {
        locked(&self.shared).take(order)
    }

    /// A document that its printers have got, counted from 1.
    pub fn printed(&self, number: usize) -> Option<Vec<u8>> {
        locked(&self.shared).print.document(number)
    }

    /// All the lab has said, a line each.
    pub fn said(&self) -> String {
        let mut said = locked(&self.shared).said.join("\n");
        said.push('\n');
        said
    }

    /// Waits until `look` finds what it looks for in what the lab has said
    /// after what the wait before this one found: it is given that, and
    /// returns where in it its text ends. Returns whether it did in time.
    pub fn wait(&mut self, timeout: Duration, mut look: impl FnMut(&str) -> Option<usize>) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let said = self.said();
            if let Some(end) = said.get(self.cursor..).and_then(&mut look) {
                self.cursor += end;
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Writes all of `bytes` to a connection that does not wait.
pub fn send_all(stream: &mut TcpStream, mut bytes: &[u8], stop: &AtomicBool) -> std::io::Result<()> {
    while !bytes.is_empty() {
        match stream.write(bytes) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(sent) => bytes = &bytes[sent..],
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                if stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// The lab's thread: waits for QEMU, then carries frames between it and
/// the machine until it is told to stop or QEMU is gone.
fn run(listener: &TcpListener, shared: &Arc<Mutex<Shared>>, stop: &AtomicBool) -> Result<()> {
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                if stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => return Err(format!("QEMU could not be listened for ({error})").into()),
        }
    };
    stream.set_nonblocking(true)?;
    stream.set_nodelay(true)?;
    let mut machine = Machine::new(shared.clone());
    let started = Instant::now();
    let mut pending = Vec::new();
    let mut buffer = vec![0u8; 64 * 1024];
    while !stop.load(Ordering::Relaxed) {
        let mut busy = false;
        loop {
            match stream.read(&mut buffer) {
                // QEMU has ended.
                Ok(0) => return Ok(()),
                Ok(length) => {
                    pending.extend_from_slice(&buffer[..length]);
                    busy = true;
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) if matches!(error.kind(), ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted) => return Ok(()),
                Err(error) => return Err(format!("the connection to QEMU broke ({error})").into()),
            }
        }
        let frames = split_frames(&mut pending).ok_or("QEMU sent what is no frame")?;
        for frame in frames {
            machine.frame_in(frame);
        }
        busy |= machine.poll(started.elapsed().as_millis() as u64);
        let frames: Vec<Vec<u8>> = machine.frames_out().collect();
        for frame in frames {
            let mut bytes = (frame.len() as u32).to_be_bytes().to_vec();
            bytes.extend_from_slice(&frame);
            match send_all(&mut stream, &bytes, stop) {
                Ok(()) => {}
                Err(error) if matches!(error.kind(), ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted) => return Ok(()),
                Err(error) => return Err(format!("the connection to QEMU broke ({error})").into()),
            }
        }
        if !busy {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::result::Result;

    use duffos_fetch::{Wire, WireError};
    use duffos_tls::{Library, Session, TlsError, Trust};
    use smoltcp::socket::{dhcpv4, dns};
    use smoltcp::wire::DnsQueryType;

    use super::*;

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    fn connect(port: u16, text: &str, is_last: bool) -> Order {
        Order::Connect(Hello { port, text: text.into(), is_last, stays: false, from: GATEWAY.into() })
    }

    #[test]
    fn the_steps_of_a_scenario_are_read() {
        let order = |words: &[&str]| Order::parse(&strings(words));
        assert_eq!(order(&["dhcp", "off"]).unwrap(), Order::Dhcp(false));
        assert_eq!(order(&["dhcp", "on"]).unwrap(), Order::Dhcp(true));
        assert_eq!(order(&["lease", "20"]).unwrap(), Order::Lease(20));
        assert_eq!(
            order(&["name", "Printer.Lab.", "10.77.0.7"]).unwrap(),
            Order::Name("printer.lab".into(), Ipv4Addr::new(10, 77, 0, 7).into())
        );
        assert_eq!(order(&["file", "/a.txt", "hello"]).unwrap(), Order::File("/a.txt".into(), b"hello".to_vec()));
        assert_eq!(order(&["bytes", "/big", "4096"]).unwrap(), Order::Bytes("/big".into(), 4096));
        assert_eq!(order(&["chunks", "/c", "piece by piece"]).unwrap(), Order::Chunks("/c".into(), b"piece by piece".to_vec()));
        assert_eq!(order(&["page", "/a", "redirect", "../b"]).unwrap(), Order::Redirect("/a".into(), "../b".into()));
        assert_eq!(order(&["page", "/a", "cut", "100"]).unwrap(), Order::Cut("/a".into(), 100));
        // 2026-12-10 12:34:56 UTC.
        assert_eq!(order(&["time", "2026-12-10", "12:34:56"]).unwrap(), Order::Time(1_796_906_096));
        assert_eq!(order(&["time", "off"]).unwrap(), Order::TimeServer(false));
        assert_eq!(order(&["names", "off"]).unwrap(), Order::NameServer(false));
        assert_eq!(order(&["printer", "thinks", "700"]).unwrap(), Order::Thinks(700));
        let good = Shown::named("good").unwrap();
        assert_eq!(order(&["https", "good"]).unwrap(), Order::Https(Some(Encrypts { shown: good, only_older: false })));
        assert_eq!(order(&["https", "good", "1.2"]).unwrap(), Order::Https(Some(Encrypts { shown: good, only_older: true })));
        assert_eq!(order(&["https", "off"]).unwrap(), Order::Https(None));
        assert_eq!(order(&["connect", "5000", "hello there"]).unwrap(), connect(5000, "hello there", false));
        assert_eq!(order(&["connect", "5000", "that was all", "last"]).unwrap(), connect(5000, "that was all", true));
        let stays = Hello { port: 5000, text: String::new(), is_last: false, stays: true, from: ELSEWHERE[0].into() };
        assert_eq!(order(&["connect", "5000", "", "stay", "from", "203.0.113.7"]).unwrap(), Order::Connect(stays));
        assert_eq!(order(&["echo", "late"]).unwrap(), Order::Echo("late".into()));
        assert_eq!((order(&["router", "other"]).unwrap(), order(&["router", "own"]).unwrap()), (Order::Router(true), Order::Router(false)));
        assert_eq!(order(&["flood", "10"]).unwrap(), Order::Knock(Wish::Flood(10)));
        for wrong in [
            &["dhcp"][..],
            &["dhcp", "maybe"],
            &["names", "gone"],
            &["printer", "thinks", "hard"],
            &["lease", "0"],
            &["lease", "long"],
            &["name", "a.lab", "10.77.0"],
            &["file", "a.txt", "no slash"],
            &["time", "2026-13-01", "00:00:00"],
            &["time", "2026-12-10", "25:00:00"],
            &["time", "tomorrow", "noon"],
            &["https"],
            &["https", "better"],
            &["https", "good", "1.1"],
            &["connect", "port", "x"],
            &["connect", "5000", "x", "first"],
            &["connect", "5000", "x", "from", "somewhere"],
            &["router"],
            &["router", "new"],
            &["knock", "sctp", "5000"],
            &["dance"],
            &[],
        ] {
            assert!(order(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn frames_come_apart_at_their_lengths() {
        let mut pending = vec![0, 0, 0, 3, 1, 2, 3, 0, 0, 0, 2, 9, 8, 0, 0, 0, 4, 7];
        assert_eq!(split_frames(&mut pending).unwrap(), [vec![1, 2, 3], vec![9, 8]]);
        // The beginning of a third frame waits for its rest.
        assert_eq!(pending, [0, 0, 0, 4, 7]);
        pending.extend_from_slice(&[6, 5, 4, 0, 0]);
        assert_eq!(split_frames(&mut pending).unwrap(), [vec![7, 6, 5, 4]]);
        assert_eq!(pending, [0, 0]);
        // A length no frame has.
        assert_eq!(split_frames(&mut vec![0, 0, 0, 0, 1]), None);
        assert_eq!(split_frames(&mut vec![0xFF, 0, 0, 0, 1]), None);
    }

    #[test]
    fn the_bytes_of_a_large_file_say_where_they_are() {
        let bytes = known_bytes(200);
        assert_eq!(bytes.len(), 200);
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.starts_with("00000000 DuffOS lab: the quick brown fox jumps over the lazy dog\n00000001 "));
        assert_eq!(known_bytes(5), b"00000");
        assert_eq!(known_bytes(0), b"");
        // A shorter file is the beginning of a longer one.
        assert_eq!(known_bytes(100_000)[..3000], known_bytes(3000)[..]);
    }

    #[test]
    fn the_name_server_answers_what_it_knows() {
        let shared = Mutex::new(Shared::new(false));
        let from = IpAddress::Ipv4(Ipv4Addr::new(10, 77, 0, 50));
        let question = |name: &str, kind: u16| {
            let mut bytes = vec![0xAB, 0xCD, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];
            for label in name.split('.') {
                bytes.push(label.len() as u8);
                bytes.extend_from_slice(label.as_bytes());
            }
            bytes.push(0);
            bytes.extend_from_slice(&kind.to_be_bytes());
            bytes.extend_from_slice(&[0, 1]);
            bytes
        };
        let asked = question("Files.lab", 1);
        let answer = name_answer(&shared, &asked, from).unwrap();
        assert_eq!(answer[..4], [0xAB, 0xCD, 0x85, 0x80], "the number of the question, an answer, no error");
        assert_eq!(answer[4..12], [0, 1, 0, 1, 0, 0, 0, 0], "one question, one answer");
        assert_eq!(answer[12..asked.len()], asked[12..], "the question again");
        assert_eq!(answer[asked.len()..], [0xC0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 10, 77, 0, 1]);

        let answer = name_answer(&shared, &question("nowhere.lab", 1), from).unwrap();
        assert_eq!(answer[3] & 0x0F, 3, "no such name");
        assert_eq!(answer[6..8], [0, 0]);
        // A name that is known, asked for an address of the other kind.
        let answer = name_answer(&shared, &question("files.lab", 28), from).unwrap();
        assert_eq!((answer[3] & 0x0F, &answer[6..8]), (0, &[0, 0][..]));
        // What is no question.
        assert_eq!(name_answer(&shared, &asked[..11], from), None);
        let mut an_answer = asked.clone();
        an_answer[2] |= 0x80;
        assert_eq!(name_answer(&shared, &an_answer, from), None);
        assert_eq!(name_answer(&shared, &asked[..asked.len() - 3], from), None);

        let said = locked(&shared).said.join("\n");
        assert_eq!(
            said,
            "DNS: 10.77.0.50 asked for Files.lab: 10.77.0.1\n\
             DNS: 10.77.0.50 asked for nowhere.lab: no such name\n\
             DNS: 10.77.0.50 asked for files.lab: nothing of the kind that was asked for"
        );
    }

    #[test]
    fn the_web_server_answers_with_its_files() {
        let shared = Mutex::new(Shared::new(false));
        locked(&shared).take(Order::File("/hello.txt".into(), b"Hello from the lab.\n".to_vec())).unwrap();
        locked(&shared).take(Order::Chunks("/pieces".into(), b"piece by piece".to_vec())).unwrap();
        let text = |request: &str| String::from_utf8(page_answer(&shared, request.as_bytes(), None).bytes).unwrap();
        assert_eq!(
            text("GET /hello.txt HTTP/1.1\r\nHost: files.lab\r\n\r\n"),
            "HTTP/1.1 200 OK\r\nServer: DuffOS lab\r\nContent-Type: text/plain\r\nETag: \"68dbbd37e2e556aa\"\r\n\
             Accept-Ranges: bytes\r\nContent-Length: 20\r\nConnection: close\r\n\r\nHello from the lab.\n"
        );
        let pieces = text("GET /pieces HTTP/1.1\r\n\r\n");
        assert!(pieces.contains("Transfer-Encoding: chunked\r\n") && !pieces.contains("Content-Length"), "{pieces}");
        assert!(pieces.ends_with("\r\n\r\n7\r\npiece b\r\n7\r\ny piece\r\n0\r\n\r\n"), "{pieces}");
        assert!(text("GET /nothing HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404 Not Found\r\n"));
        for path in ["/hello.txt", "/pieces", "/nothing"] {
            let (whole, head) = (text(&format!("GET {path} HTTP/1.1\r\n\r\n")), text(&format!("HEAD {path} HTTP/1.1\r\n\r\n")));
            assert_eq!(head, whole.split_inclusive("\r\n\r\n").next().unwrap());
        }
        assert!(text("POST /hello.txt HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 400 Bad Request\r\n"));
        let said = locked(&shared).said.join("\n");
        assert!(said.contains("web: somebody asked for /hello.txt: 200, 20 bytes"), "{said}");
        assert!(said.contains("web: somebody asked for /pieces: 200, 14 bytes in pieces"), "{said}");
        assert!(said.contains("web: somebody asked for /nothing: 404"), "{said}");
        assert!(said.contains("web: somebody asked for the head of /hello.txt: 200, 20 bytes"), "{said}");
    }

    #[test]
    fn the_web_server_sends_the_rest_sends_on_and_cuts_off() {
        let shared = Mutex::new(Shared::new(false));
        let take = |words: &[&str]| locked(&shared).take(Order::parse(&strings(words)).unwrap()).unwrap();
        // The first line, the body, and what was said.
        let ask = |path: &str, more: &str| {
            let request = format!("GET {path} HTTP/1.1\r\nHost: files.lab\r\n{more}\r\n");
            let answer = page_answer(&shared, request.as_bytes(), None);
            let text = String::from_utf8(answer.bytes).unwrap();
            let (head, body) = text.split_once("\r\n\r\n").unwrap();
            let said = locked(&shared).said.pop().unwrap();
            assert_eq!(answer.end == End::Cut, said.contains("cut off"));
            (head.to_string(), body.to_string(), said.split_once(" asked for ").unwrap().1.to_string())
        };
        take(&["file", "/a", "0123456789"]);
        let tag = tag_of(b"0123456789");
        let (head, body, said) = ask("/a", &format!("range: bytes=4-\r\nIf-Range: {tag}\r\n"));
        assert!(head.starts_with("HTTP/1.1 206 ") && head.contains("\r\nContent-Range: bytes 4-9/10\r\nContent-Length: 6\r\n"), "{head}");
        assert_eq!((body.as_str(), said.as_str()), ("456789", "/a: 206, 6 bytes from 4 on"));
        let (head, body, said) = ask("/a", "Range: bytes=10-\r\n");
        assert!(head.starts_with("HTTP/1.1 416 ") && head.contains("\r\nContent-Range: bytes */10\r\n"), "{head}");
        assert_eq!((body.as_str(), said.as_str()), ("", "/a: 416, 10 bytes and none from 10 on"));
        // The beginning of another file is no beginning of this one, and what
        // the server does not understand it need not heed.
        for more in ["Range: bytes=4-\r\nIf-Range: \"other\"\r\n", "Range: bytes=4-6\r\n", "Range: lines=4-\r\n"] {
            let (head, body, said) = ask("/a", more);
            assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
            assert_eq!((body.as_str(), said.as_str()), ("0123456789", "/a: 200, 10 bytes"));
        }

        // The head says what there is, and the body does not hold it.
        take(&["page", "/a", "cut", "3"]);
        let (head, body, said) = ask("/a", "");
        assert!(head.contains("\r\nContent-Length: 10\r\n"), "{head}");
        assert_eq!((body.as_str(), said.as_str()), ("012", "/a: 200, 10 bytes, cut off after 3"));
        let (_, body, said) = ask("/a", "Range: bytes=4-\r\n");
        assert_eq!((body.as_str(), said.as_str()), ("456", "/a: 206, 6 bytes from 4 on, cut off after 3"));
        // What is not longer comes whole, and so does a file given anew.
        assert_eq!(ask("/a", "Range: bytes=7-\r\n").1, "789");
        take(&["file", "/a", "0123456789"]);
        assert_eq!(ask("/a", "").1, "0123456789");
        take(&["page", "/none", "cut", "3"]);
        assert_eq!(locked(&shared).said.pop().unwrap(), "web: there is no file /none to cut off");

        take(&["page", "/old", "redirect", "http://files.lab/a"]);
        let (head, _, said) = ask("/old", "");
        assert!(head.starts_with("HTTP/1.1 302 Found\r\n") && head.contains("\r\nLocation: http://files.lab/a\r\n"), "{head}");
        assert_eq!(said, "/old: 302, it is at http://files.lab/a");
    }

    #[test]
    fn a_file_stops_in_the_middle_never_ends_or_has_a_wrong_byte() {
        let shared = Mutex::new(Shared::new(false));
        let take = |words: &[&str]| locked(&shared).take(Order::parse(&strings(words)).unwrap());
        let ask = |path: &str| {
            let answer = page_answer(&shared, format!("GET {path} HTTP/1.1\r\n\r\n").as_bytes(), None);
            (answer.bytes[head_length(&answer.bytes)..].to_vec(), answer.end)
        };
        take(&["file", "/a", "0123456789"]).unwrap();
        take(&["page", "/a", "stall", "3"]).unwrap();
        assert_eq!(ask("/a"), (b"012".to_vec(), End::Silence));
        // It can be cut off after that, and given anew.
        take(&["page", "/a", "cut", "4"]).unwrap();
        assert_eq!(ask("/a"), (b"0123".to_vec(), End::Cut));
        take(&["file", "/a", "0123456789"]).unwrap();
        take(&["page", "/a", "spoil"]).unwrap();
        assert_eq!(ask("/a"), (b"0123446789".to_vec(), End::Whole));
        take(&["page", "/a", "endless"]).unwrap();
        assert_eq!(ask("/a"), (Vec::new(), End::More));
        for wrong in [&["page", "/none", "stall", "3"][..], &["page", "/none", "spoil"], &["page", "/a", "spoil"]] {
            assert!(take(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_folder_gets_a_catalogue() {
        use duffos_catalogue::{Refused, Signed, read_date};
        use duffos_pack::keys::Keyring;
        use duffos_pack::{Description, build};

        let shared = Mutex::new(Shared::new(false));
        let package = |id: &str| {
            let description = Description {
                id: id.into(),
                name: id.to_uppercase(),
                version: "1.0.0".into(),
                program: "a.app".into(),
                ..Description::default()
            };
            build(&description, &[("a.app", id.as_bytes())]).unwrap()
        };
        for id in ["words", "clock"] {
            locked(&shared).take(Order::File(format!("/duffos/{id}.duff"), package(id))).unwrap();
        }
        locked(&shared).take(Order::File("/other/eve.duff".into(), package("eve"))).unwrap();
        let key = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/keys/test-maker.key");
        let test_maker = *signing::open_key(&key).unwrap().0;
        let usual = Offer {
            folder: "/duffos".into(),
            date: read_date("2027-01-15").unwrap(),
            secrets: vec![test_maker],
            is_wrong: false,
            without: Vec::new(),
        };
        let offer = |offer: Offer| locked(&shared).take(Order::Catalogue(offer)).unwrap();
        let ask = |path: &str| {
            let answer = page_answer(&shared, format!("GET {path} HTTP/1.1\r\n\r\n").as_bytes(), None).bytes;
            (answer.starts_with(b"HTTP/1.1 200")).then(|| answer[head_length(&answer)..].to_vec())
        };
        let read = || {
            let (text, signatures) = (ask("/duffos/catalogue.txt").unwrap(), ask("/duffos/catalogue.sig"));
            let signed = Signed::check(&text, &signatures.unwrap_or_default(), &Keyring::of_the_system(true))?;
            let catalogue = duffos_catalogue::Catalogue::read(&signed, None)?;
            Ok::<Vec<String>, Refused>(catalogue.programs().map(|program| program.file.path.clone()).collect())
        };
        // What is in another folder is not in it.
        offer(usual.clone());
        assert_eq!(read().unwrap(), ["clock.duff", "words.duff"]);
        offer(Offer { without: vec!["words.duff".into()], ..usual.clone() });
        assert_eq!(read().unwrap(), ["clock.duff"]);
        // Signed by somebody else, wrongly, and not at all.
        for wrong in [
            Offer { secrets: vec![[9; 32]], ..usual.clone() },
            Offer { is_wrong: true, ..usual.clone() },
            Offer { secrets: Vec::new(), ..usual.clone() },
        ] {
            offer(wrong);
            assert_eq!(read(), Err(Refused::NotSigned));
        }
        assert!(ask("/duffos/catalogue.sig").is_none());
    }

    /// A guest for the lab's machine: another `smoltcp`, joined to it frame
    /// by frame, on a clock that the test moves.
    struct Guest {
        machine: Machine,
        cable: Cable,
        iface: Interface,
        sockets: SocketSet<'static>,
        now_ms: u64,
    }

    const GUEST_MAC: [u8; 6] = [0x52, 0x54, 0x00, 0x12, 0x34, 0x56];

    impl Guest {
        fn new(shared: &Arc<Mutex<Shared>>) -> Self {
            let mut cable = Cable::default();
            let mut config = Config::new(HardwareAddress::Ethernet(EthernetAddress(GUEST_MAC)));
            config.random_seed = 7;
            let iface = Interface::new(config, &mut cable, Moment::from_millis(0));
            Self {
                machine: Machine::new(shared.clone()),
                cable,
                iface,
                sockets: SocketSet::new(Vec::new()),
                now_ms: 0,
            }
        }

        /// Ten milliseconds pass.
        fn step(&mut self) {
            self.now_ms += 10;
            let now = Moment::from_millis(self.now_ms as i64);
            self.iface.poll(now, &mut self.cable, &mut self.sockets);
            for frame in self.cable.outgoing.drain(..) {
                self.machine.frame_in(frame);
            }
            self.machine.poll(self.now_ms);
            let frames: Vec<Vec<u8>> = self.machine.frames_out().collect();
            self.cable.incoming.extend(frames);
            self.iface.poll(now, &mut self.cable, &mut self.sockets);
        }

        /// Steps until `done` gives something, for `seconds` at the most.
        fn until<T>(&mut self, seconds: u64, mut done: impl FnMut(&mut Guest) -> Option<T>) -> Option<T> {
            for _ in 0..seconds * 100 {
                self.step();
                if let Some(found) = done(self) {
                    return Some(found);
                }
            }
            None
        }

        /// Gets an address from the lab's DHCP server and uses it.
        fn address(&mut self, client: SocketHandle, seconds: u64) -> Option<(Ipv4Addr, u32)> {
            let got = self.until(seconds, |guest| match guest.sockets.get_mut::<dhcpv4::Socket>(client).poll() {
                Some(dhcpv4::Event::Configured(config)) => {
                    let packet = config.packet.expect("the acknowledgement is kept");
                    let lease = packet.options().find(|option| option.kind == 51).map(|option| {
                        u32::from_be_bytes([option.data[0], option.data[1], option.data[2], option.data[3]])
                    });
                    let time = packet.options().find(|option| option.kind == OPTION_TIME_SERVERS).map(|option| option.data.to_vec());
                    assert_eq!(time.as_deref(), Some(&GATEWAY.octets()[..]));
                    assert_eq!(config.router, Some(GATEWAY));
                    assert_eq!(config.dns_servers.as_slice(), [GATEWAY]);
                    assert_eq!(config.server.address, GATEWAY);
                    Some((config.address, lease.unwrap_or(0)))
                }
                _ => None,
            })?;
            let (address, lease) = got;
            self.iface.update_ip_addrs(|addresses| {
                addresses.clear();
                let _ = addresses.push(IpCidr::Ipv4(address));
            });
            let _ = self.iface.routes_mut().add_default_ipv4_route(GATEWAY);
            Some((address.address(), lease))
        }

        /// Asks the web server for a file and gives all that came back.
        fn fetch(&mut self, path: &str, port: u16) -> Vec<u8> {
            let mut socket = tcp_socket();
            socket.connect(self.iface.context(), (IpAddress::Ipv4(GATEWAY), WEB_PORT), port).unwrap();
            let handle = self.sockets.add(socket);
            let request = format!("GET {path} HTTP/1.1\r\nHost: files.lab\r\nConnection: close\r\n\r\n");
            let mut asked = false;
            let mut got = Vec::new();
            self.until(30, |guest| {
                let socket = guest.sockets.get_mut::<tcp::Socket>(handle);
                if !asked && socket.may_send() {
                    socket.send_slice(request.as_bytes()).unwrap();
                    asked = true;
                }
                let mut buffer = [0u8; 4096];
                while let Ok(length) = socket.recv_slice(&mut buffer)
                    && length > 0
                {
                    got.extend_from_slice(&buffer[..length]);
                }
                (asked && !socket.may_recv()).then_some(())
            })
            .expect("the web server answers and closes");
            self.sockets.get_mut::<tcp::Socket>(handle).close();
            self.until(2, |guest| (!guest.sockets.get::<tcp::Socket>(handle).is_open()).then_some(()));
            self.sockets.remove(handle);
            got
        }
    }

    /// A connection of the guest, for the client the programs have.
    struct Joined<'a> {
        guest: &'a mut Guest,
        handle: SocketHandle,
    }

    impl Wire for Joined<'_> {
        fn open(&mut self, _: bool, _: &str, _: u16, _: u64) -> Result<(), WireError> {
            Ok(())
        }

        fn send(&mut self, bytes: &[u8]) -> Result<(), WireError> {
            let handle = self.handle;
            let mut left = bytes;
            let sent = self.guest.until(5, |guest| {
                let socket = guest.sockets.get_mut::<tcp::Socket>(handle);
                if socket.may_send() {
                    left = &left[socket.send_slice(left).unwrap()..];
                }
                left.is_empty().then_some(())
            });
            sent.ok_or(WireError::Quiet)
        }

        fn flush(&mut self, _: u64) -> Result<(), WireError> {
            Ok(())
        }

        fn receive(&mut self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
            let handle = self.handle;
            let came = self.guest.until(ms.div_ceil(1000).max(1), |guest| {
                let socket = guest.sockets.get_mut::<tcp::Socket>(handle);
                if socket.can_recv() { socket.recv_slice(buffer).ok() } else { (!socket.may_recv()).then_some(0) }
            });
            came.ok_or(WireError::Quiet)
        }

        fn close(&mut self) {}

        fn now_ms(&mut self) -> u64 {
            self.guest.now_ms
        }
    }

    struct Sevens;

    impl duffos_tls::Random for Sevens {
        fn fill(bytes: &mut [u8]) -> Result<(), duffos_tls::NoRandom> {
            bytes.fill(7);
            Ok(())
        }
    }

    impl Guest {
        /// Asks the web server for a file over an encrypted connection.
        fn fetch_secure(&mut self, path: &str, port: u16) -> Result<Vec<u8>, String> {
            // The lab does what it was told last.
            self.step();
            let mut socket = tcp_socket();
            socket.connect(self.iface.context(), (IpAddress::Ipv4(GATEWAY), HTTPS_PORT), port).unwrap();
            let handle = self.sockets.add(socket);
            self.until(2, |guest| (guest.sockets.get::<tcp::Socket>(handle).state() != tcp::State::SynSent).then_some(()));
            if !self.sockets.get::<tcp::Socket>(handle).may_send() {
                return Err("refused".into());
            }
            let mut trust = Trust::nobody(Library::built_in::<Sevens>());
            trust.add(include_bytes!("../../tests/certificates/root.der")).unwrap();
            let mut line = Joined { guest: self, handle };
            let mut talk = || {
                let mut session = Session::connect(&mut line, "files.lab", &trust, 1_797_940_800, 5000)?;
                session.send(&mut line, format!("GET {path} HTTP/1.1\r\nHost: files.lab\r\n\r\n").as_bytes())?;
                let (mut got, mut buffer) = (Vec::new(), [0; 4096]);
                loop {
                    match session.receive(&mut line, &mut buffer, 5000)? {
                        0 => break,
                        count => got.extend_from_slice(&buffer[..count]),
                    }
                }
                session.end(&mut line)?;
                Ok::<_, TlsError>(got)
            };
            let got = talk().map_err(|error| error.to_string());
            self.sockets.get_mut::<tcp::Socket>(handle).close();
            self.until(2, |guest| (!guest.sockets.get::<tcp::Socket>(handle).is_open()).then_some(()));
            self.sockets.remove(handle);
            got
        }
    }

    #[test]
    fn a_guest_fetches_over_https_and_does_not_believe_everybody() {
        let shared = Arc::new(Mutex::new(Shared::new(false)));
        let take = |words: &[&str]| locked(&shared).take(Order::parse(&strings(words)).unwrap()).unwrap();
        take(&["bytes", "/big.bin", "200000"]);
        let mut guest = Guest::new(&shared);
        let client = guest.sockets.add(client());
        guest.address(client, 5).unwrap();
        // Nobody is there before a scenario has said what is shown.
        assert_eq!(guest.fetch_secure("/big.bin", 49152), Err("refused".into()));
        for (name, agreement) in [
            (&["https", "good"][..], "TLSv1_3, TLS13_CHACHA20_POLY1305_SHA256"),
            (&["https", "good", "1.2"], "TLSv1_2, TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256"),
        ] {
            take(name);
            let got = guest.fetch_secure("/big.bin", 49153).unwrap();
            assert!(got.starts_with(b"HTTP/1.1 200 OK\r\n") && got.ends_with(&known_bytes(200_000)));
            let said = said(&shared);
            assert!(said.ends_with(&format!(
                "https: 10.77.0.50 and the lab agree on {agreement}\nweb: 10.77.0.50 asked for /big.bin: 200, 200000 bytes"
            )));
        }
        // What is cut off, is cut off without a goodbye.
        take(&["page", "/big.bin", "cut", "5000"]);
        assert_eq!(guest.fetch_secure("/big.bin", 49154), Err("the connection was cut before the end".into()));
        take(&["https", "expired"]);
        let error = guest.fetch_secure("/big.bin", 49155).unwrap_err();
        assert_eq!(error, "the certificate was good until 1 Jan 2021 (it is 22 Dec 2026)");
        let said = said(&shared);
        assert!(said.contains("https: 10.77.0.50 and the lab do not agree: received fatal alert: "), "{said}");
        take(&["https", "off"]);
        assert_eq!(guest.fetch_secure("/big.bin", 49156), Err("refused".into()));
    }

    fn said(shared: &Mutex<Shared>) -> String {
        locked(shared).said.join("\n")
    }

    /// A DHCP client that keeps the acknowledgement it got, as the
    /// kernel's does.
    fn client() -> dhcpv4::Socket<'static> {
        let mut client = dhcpv4::Socket::new();
        client.set_receive_packet_buffer(Box::leak(vec![0u8; 1500].into_boxed_slice()));
        client
    }

    #[test]
    fn a_guest_gets_an_address_names_the_time_and_files() {
        let shared = Arc::new(Mutex::new(Shared::new(false)));
        locked(&shared).take(Order::Time(1_796_906_096)).unwrap();
        locked(&shared).take(Order::File("/hello.txt".into(), b"Hello from the lab.\n".to_vec())).unwrap();
        locked(&shared).take(Order::Bytes("/big.bin".into(), 300_000)).unwrap();
        locked(&shared).take(Order::Chunks("/pieces".into(), b"piece by piece".to_vec())).unwrap();
        let mut guest = Guest::new(&shared);

        // An address, with the name of the computer sent along.
        let mut client = client();
        client.set_outgoing_options(Box::leak(Box::new([DhcpOption {
            kind: OPTION_HOST_NAME,
            data: b"duffos",
        }])));
        let client = guest.sockets.add(client);
        assert_eq!(guest.address(client, 5), Some((Ipv4Addr::new(10, 77, 0, 50), LEASE_SECONDS)));
        let mac = Mac(GUEST_MAC);
        assert_eq!(
            said(&shared),
            format!("DHCP: offered 10.77.0.50 to {mac}\nDHCP: gave 10.77.0.50 to {mac} (2 h; computer name duffos)")
        );

        // Names.
        let servers = [IpAddress::Ipv4(GATEWAY)];
        let names = guest.sockets.add(dns::Socket::new(&servers, Vec::new()));
        let ask = |guest: &mut Guest, name: &str| {
            let query = guest.sockets.get_mut::<dns::Socket>(names).start_query(guest.iface.context(), name, DnsQueryType::A).unwrap();
            guest.until(5, |guest| match guest.sockets.get_mut::<dns::Socket>(names).get_query_result(query) {
                Err(dns::GetQueryResultError::Pending) => None,
                Ok(addresses) => Some(addresses.first().copied()),
                Err(dns::GetQueryResultError::Failed) => Some(None),
            })
        };
        assert_eq!(ask(&mut guest, "files.lab"), Some(Some(IpAddress::Ipv4(GATEWAY))));
        assert_eq!(ask(&mut guest, "silent.lab"), Some(Some(IpAddress::Ipv4(NOBODY))));
        assert_eq!(ask(&mut guest, "nowhere.lab"), Some(None));
        locked(&shared).take(Order::NameServer(false)).unwrap();
        assert_eq!(ask(&mut guest, "files.lab"), None);
        locked(&shared).take(Order::NameServer(true)).unwrap();

        // The time, and an echo over UDP.
        let datagrams = guest.sockets.add(udp_socket(50_000));
        let exchange = |guest: &mut Guest, port: u16, bytes: &[u8]| {
            let to = (IpAddress::Ipv4(GATEWAY), port);
            guest.sockets.get_mut::<udp::Socket>(datagrams).send_slice(bytes, to).unwrap();
            guest.until(3, |guest| guest.sockets.get_mut::<udp::Socket>(datagrams).recv().ok().map(|(bytes, _)| bytes.to_vec()))
        };
        let answer = exchange(&mut guest, sntp::PORT, &sntp::request(42)).expect("the time server answers");
        let time = sntp::read_answer(&answer, 42).unwrap();
        assert_eq!(time.date().unwrap().to_string(), "2026-12-10 12:34:56");
        assert_eq!(exchange(&mut guest, ECHO_PORT, b"hello over UDP\n").as_deref(), Some(&b"hello over UDP\n"[..]));
        // A server on the Internet answers from there.
        for server in ELSEWHERE.map(IpAddress::Ipv4) {
            guest.sockets.get_mut::<udp::Socket>(datagrams).send_slice(b"far", (server, ECHO_PORT)).unwrap();
            let from = guest.until(3, |guest| guest.sockets.get_mut::<udp::Socket>(datagrams).recv().ok().map(|(_, from)| from.endpoint.addr));
            assert_eq!(from, Some(server));
        }
        locked(&shared).take(Order::TimeServer(false)).unwrap();
        assert_eq!(exchange(&mut guest, sntp::PORT, &sntp::request(43)), None);

        // Files.
        let page = String::from_utf8(guest.fetch("/hello.txt", 50_001)).unwrap();
        assert!(page.starts_with("HTTP/1.1 200 OK\r\n") && page.ends_with("\r\n\r\nHello from the lab.\n"), "{page}");
        let big = guest.fetch("/big.bin", 50_002);
        let body = big.windows(4).position(|window| window == b"\r\n\r\n").unwrap() + 4;
        assert!(big[body..] == known_bytes(300_000)[..], "{} bytes came", big.len() - body);
        let pieces = String::from_utf8(guest.fetch("/pieces", 50_003)).unwrap();
        assert!(pieces.ends_with("7\r\npiece b\r\n7\r\ny piece\r\n0\r\n\r\n"), "{pieces}");
        assert!(guest.fetch("/nothing", 50_004).starts_with(b"HTTP/1.1 404 Not Found\r\n"));
        // More in a row than the server has connections: they are free again.
        for port in 50_010..50_016 {
            assert!(guest.fetch("/hello.txt", port).starts_with(b"HTTP/1.1 200 OK\r\n"));
        }

        // An echo over TCP, and the lab notices the end.
        let mut socket = tcp_socket();
        socket.connect(guest.iface.context(), (IpAddress::Ipv4(GATEWAY), ECHO_PORT), 50_020).unwrap();
        let talk = guest.sockets.add(socket);
        let mut told = false;
        let mut back = Vec::new();
        guest
            .until(5, |guest| {
                let socket = guest.sockets.get_mut::<tcp::Socket>(talk);
                if !told && socket.may_send() {
                    socket.send_slice(b"hello over TCP\n").unwrap();
                    told = true;
                }
                let mut buffer = [0u8; 64];
                if let Ok(length) = socket.recv_slice(&mut buffer) {
                    back.extend_from_slice(&buffer[..length]);
                }
                (back == b"hello over TCP\n").then_some(())
            })
            .expect("the echo answers");
        guest.sockets.get_mut::<tcp::Socket>(talk).close();
        guest.until(3, |_| said(&shared).contains("is gone").then_some(())).expect("the lab sees the end");
        // One that is cut off instead.
        let mut socket = tcp_socket();
        socket.connect(guest.iface.context(), (IpAddress::Ipv4(GATEWAY), ECHO_PORT), 50_021).unwrap();
        let cut = guest.sockets.add(socket);
        guest.until(3, |guest| guest.sockets.get::<tcp::Socket>(cut).may_send().then_some(())).unwrap();
        guest.sockets.get_mut::<tcp::Socket>(cut).abort();
        guest.until(3, |_| said(&shared).contains("was reset").then_some(())).expect("the lab sees the reset");

        let said = said(&shared);
        for line in [
            "DNS: 10.77.0.50 asked for files.lab: 10.77.0.1",
            "DNS: 10.77.0.50 asked for nowhere.lab: no such name",
            "time: told 10.77.0.50 that it is 2026-12-10 12:34:56 UTC",
            "time: did not answer 10.77.0.50 (switched off)",
            "echo: 10.77.0.50 said \"hello over UDP\" over UDP",
            "web: 10.77.0.50 asked for /hello.txt: 200, 20 bytes",
            "web: 10.77.0.50 asked for /big.bin: 200, 300000 bytes",
            "web: 10.77.0.50 asked for /nothing: 404",
            "echo: 10.77.0.50 connected\necho: 10.77.0.50 said \"hello over TCP\" over TCP\necho: 10.77.0.50 is gone (it closed the connection)",
            "echo: 10.77.0.50 connected\necho: 10.77.0.50 is gone (the connection was reset)",
        ] {
            assert!(said.contains(line), "{line:?} is not in:\n{said}");
        }
    }

    #[test]
    fn a_lease_is_renewed_lost_and_given_back() {
        let shared = Arc::new(Mutex::new(Shared::new(false)));
        locked(&shared).take(Order::Lease(20)).unwrap();
        let mut guest = Guest::new(&shared);
        let client = guest.sockets.add(client());
        assert_eq!(guest.address(client, 5), Some((Ipv4Addr::new(10, 77, 0, 50), 20)));
        let mac = Mac(GUEST_MAC);

        // Half of the lease later the client asks again, and is answered.
        assert_eq!(guest.address(client, 12), Some((Ipv4Addr::new(10, 77, 0, 50), 20)));
        assert!(said(&shared).ends_with(&format!("DHCP: renewed 10.77.0.50 for {mac} (20 s; no computer name)")), "{}", said(&shared));

        // A silent server: the lease runs out, and the client begins anew.
        locked(&shared).take(Order::Dhcp(false)).unwrap();
        let lost = guest.until(25, |guest| {
            matches!(guest.sockets.get_mut::<dhcpv4::Socket>(client).poll(), Some(dhcpv4::Event::Deconfigured)).then_some(())
        });
        assert_eq!(lost, Some(()));
        assert!(said(&shared).contains(&format!("DHCP: did not answer {mac} (switched off)")));
        locked(&shared).take(Order::Dhcp(true)).unwrap();
        assert_eq!(guest.address(client, 15), Some((Ipv4Addr::new(10, 77, 0, 50), 20)));

        // A second machine gets the next address.
        let other = EthernetAddress([0x52, 0x54, 0x00, 0x00, 0x00, 0x02]);
        assert_eq!(guest.machine.lease_of(other), Ipv4Addr::new(10, 77, 0, 51));
        assert_eq!(guest.machine.lease_of(EthernetAddress(GUEST_MAC)), Ipv4Addr::new(10, 77, 0, 50));

        // The address given back.
        let release = DhcpRepr {
            message_type: DhcpMessageType::Release,
            transaction_id: 1,
            secs: 0,
            client_hardware_address: EthernetAddress(GUEST_MAC),
            client_ip: Ipv4Addr::new(10, 77, 0, 50),
            your_ip: Ipv4Addr::UNSPECIFIED,
            server_ip: Ipv4Addr::UNSPECIFIED,
            router: None,
            subnet_mask: None,
            relay_agent_ip: Ipv4Addr::UNSPECIFIED,
            broadcast: false,
            requested_ip: None,
            client_identifier: None,
            server_identifier: Some(GATEWAY),
            parameter_request_list: None,
            dns_servers: None,
            max_size: None,
            lease_duration: None,
            renew_duration: None,
            rebind_duration: None,
            additional_options: &[],
        };
        let mut bytes = vec![0u8; release.buffer_len()];
        release.emit(&mut DhcpPacket::new_unchecked(&mut bytes[..])).unwrap();
        assert_eq!(guest.machine.dhcp_answer(&bytes), None);
        assert!(said(&shared).ends_with(&format!("DHCP: {mac} gave 10.77.0.50 back")));
        // What is no DHCP message is not answered.
        assert_eq!(guest.machine.dhcp_answer(&bytes[..20]), None);
    }

    #[test]
    fn the_lab_connects_to_the_guest() {
        let shared = Arc::new(Mutex::new(Shared::new(false)));
        let mut guest = Guest::new(&shared);
        // Before the guest has an address there is nowhere to connect to.
        locked(&shared).take(connect(5000, "too early", false)).unwrap();
        guest.step();
        assert_eq!(said(&shared), "connect 5000: the guest has no address from here");
        let client = guest.sockets.add(client());
        assert!(guest.address(client, 5).is_some());

        // A port somebody listens on, who answers a line. The second time the lab has closed its side by
        // then, and the answer reaches it all the same.
        for (port, is_last) in [(5000, false), (5002, true)] {
            let mut socket = tcp_socket();
            socket.listen(port).unwrap();
            let listening = guest.sockets.add(socket);
            locked(&shared).take(connect(port, "hello guest", is_last)).unwrap();
            let mut heard = Vec::new();
            guest
                .until(5, |guest| {
                    let socket = guest.sockets.get_mut::<tcp::Socket>(listening);
                    let mut buffer = [0u8; 64];
                    if let Ok(length) = socket.recv_slice(&mut buffer) {
                        heard.extend_from_slice(&buffer[..length]);
                    }
                    let has_heard_all = !is_last || socket.state() == tcp::State::CloseWait;
                    if heard.ends_with(b"\n") && has_heard_all && socket.send_queue() == 0 {
                        socket.send_slice(b"knock heard: hello guest\n").unwrap();
                        heard.clear();
                    }
                    said(&shared).contains(&format!("connect {port}: the guest answered")).then_some(())
                })
                .expect("the lab says what came back");
            assert!(said(&shared).ends_with(&format!("connect {port}: the guest answered \"knock heard: hello guest\"")));
        }

        // A port nobody listens on.
        locked(&shared).take(connect(5001, "anybody?", false)).unwrap();
        guest.until(5, |_| said(&shared).ends_with("connect 5001: refused").then_some(())).expect("refused");
    }

    #[test]
    fn a_mute_lab_answers_nothing() {
        let shared = Arc::new(Mutex::new(Shared::new(true)));
        let mut guest = Guest::new(&shared);
        let client = guest.sockets.add(client());
        assert_eq!(guest.address(client, 12), None);
        assert_eq!(said(&shared), "");
        assert!(guest.cable.incoming.is_empty());
    }

    /// So long the other side of a connection may say nothing before the kernel takes it as gone
    /// (`TCP_PATIENCE` in `kernel/src/net/sockets.rs`).
    const PATIENCE: Span = Span::from_secs(130);

    #[test]
    fn a_document_waits_for_hours_until_the_printer_has_paper() {
        let shared = Arc::new(Mutex::new(Shared::new(false)));
        let mut guest = Guest::new(&shared);
        let client = guest.sockets.add(client());
        guest.address(client, 12).expect("an address");
        let document: Vec<u8> = (0..200_000u32).map(|at| (at / 7) as u8).collect();
        // The stack asks a silent machine less and less often whether it has room, and is not to
        // take it as gone between two questions.
        for (number, minutes) in [(1, 1), (2, 5), (3, 180)] {
            locked(&shared).take(Order::Paper(false)).unwrap();
            let mut socket = tcp_socket();
            socket.set_keep_alive(None);
            socket.set_timeout(Some(PATIENCE));
            socket.connect(guest.iface.context(), (IpAddress::Ipv4(lab_printer::LISTENER), 9100), 50_000 + number).unwrap();
            let handle = guest.sockets.add(socket);
            let mut left = &document[..];
            let mut send = |guest: &mut Guest| {
                let socket = guest.sockets.get_mut::<tcp::Socket>(handle);
                if socket.may_send() {
                    left = &left[socket.send_slice(left).unwrap()..];
                }
                (left.is_empty() && socket.send_queue() == 0).then_some(())
            };
            assert_eq!(guest.until(minutes * 60, &mut send), None);
            locked(&shared).take(Order::Paper(true)).unwrap();
            guest.until(70, &mut send).expect("the printer takes the rest");
            guest.sockets.get_mut::<tcp::Socket>(handle).close();
            guest.until(5, |_| locked(&shared).print.document(number.into()).map(|got| assert!(got == document))).expect("a document");
        }
    }
}
