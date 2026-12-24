//! The commands for the network, run against a network that is made up.

use std::collections::{BTreeMap, VecDeque};

use duffos_fs::{FsError, Metadata, WriteMode};
use duffos_net::peers::{Neighbour, Pong, SocketInfo, SocketKind, SocketState};
use duffos_net::status::{Clock, Counters, Link};
use duffos_net::{Ipv4, Mac, Source, State, Status};
use duffos_shell::net::NetError;
use duffos_shell::{Env, Outcome, ProgramEnd, ProgramRead, Shell};

const OWN: Ipv4 = Ipv4::new(10, 77, 0, 50);
const GATEWAY: Ipv4 = Ipv4::new(10, 77, 0, 1);
const SERVER: Ipv4 = Ipv4::new(10, 77, 0, 80);

/// A computer that has its address from a DHCP server.
fn connected() -> Status {
    Status {
        state: State::Connected,
        adapter: "Intel 82540EM Gigabit Ethernet".into(),
        place: "00:02.0".into(),
        mac: Mac([0x52, 0x54, 0x00, 0x12, 0x34, 0x56]),
        link: Link {
            up: true,
            speed: 1000,
            full_duplex: true,
        },
        source: Source::Dhcp,
        address: Some(OWN),
        prefix: 24,
        gateway: Some(GATEWAY),
        dns: vec![GATEWAY],
        dhcp_server: Some(GATEWAY),
        lease: 3600,
        lease_left: 3540,
        computer_name: "duffos".into(),
        counters: Counters {
            sent_frames: 12,
            sent_bytes: 1200,
            received_frames: 1,
            received_bytes: 3 * 1024 * 1024,
            dropped: 0,
        },
        clock: Clock::Set {
            server: GATEWAY,
            seconds_ago: 300,
            zone_minutes: 60,
        },
        automatic: true,
        released: false,
        wifi_unused: false,
        safe_mode: false,
    }
}

/// The system the commands run on in these tests.
struct Lab {
    screen: String,
    status: Status,
    /// What the status is after a renewal that worked.
    renewed: Option<Status>,
    renew: Result<(), NetError>,
    release: Result<(), NetError>,
    names: BTreeMap<&'static str, Result<Vec<Ipv4>, NetError>>,
    /// What the echo requests are answered with, in their order; when
    /// these are used up, every request is answered at once.
    pongs: VecDeque<Result<u32, NetError>>,
    /// Every echo request: where it went, and its number.
    pinged: Vec<(Ipv4, u16)>,
    neighbours: Vec<Neighbour>,
    sockets: Vec<SocketInfo>,
    /// What connecting comes to.
    connect: Result<(), NetError>,
    connected_to: Vec<(Ipv4, u16)>,
    /// What the server sends, piece by piece; after the last piece it
    /// closes the connection.
    pieces: VecDeque<Result<Vec<u8>, NetError>>,
    /// What was sent to the server.
    sent: Vec<u8>,
    closed: Vec<u32>,
    files: BTreeMap<String, Vec<u8>>,
    /// The programs that were started, with their words.
    started: Vec<String>,
    /// Whether writing to a file fails.
    disk_full: bool,
    waited_ms: u64,
    now_ms: u64,
    /// How many more times `interrupted` answers "no" before it answers
    /// "yes" from then on. `None`: Ctrl+C is never pressed.
    interrupt_after: Option<usize>,
}

impl Lab {
    fn new(status: Status) -> Self {
        Self {
            screen: String::new(),
            status,
            renewed: None,
            renew: Ok(()),
            release: Ok(()),
            names: BTreeMap::new(),
            pongs: VecDeque::new(),
            pinged: Vec::new(),
            neighbours: Vec::new(),
            sockets: Vec::new(),
            connect: Ok(()),
            connected_to: Vec::new(),
            pieces: VecDeque::new(),
            sent: Vec::new(),
            closed: Vec::new(),
            files: BTreeMap::new(),
            started: Vec::new(),
            disk_full: false,
            waited_ms: 0,
            now_ms: 0,
            interrupt_after: None,
        }
    }

    /// Runs a command line and returns what it showed in the terminal.
    fn run(&mut self, line: &str) -> String {
        let mut shell = Shell::new();
        assert_eq!(shell.execute(line, self), Outcome::Continue, "outcome of {line:?}");
        let shown = std::mem::take(&mut self.screen);
        assert!(shown.is_empty() || shown.ends_with('\n'), "{line:?} left the terminal in the middle of a line");
        shown
    }

    /// The server answers with these pieces, then closes.
    fn serves(&mut self, pieces: &[&str]) {
        self.pieces = pieces.iter().map(|piece| Ok(piece.as_bytes().to_vec())).collect();
    }
}

impl Env for Lab {
    fn print(&mut self, text: &str) {
        self.screen.push_str(text);
    }

    fn clear_screen(&mut self) {
        self.screen.clear();
    }

    fn interrupted(&mut self) -> bool {
        match self.interrupt_after {
            Some(0) => true,
            Some(left) => {
                self.interrupt_after = Some(left - 1);
                false
            }
            None => false,
        }
    }

    fn kernel_log(&mut self) -> String {
        String::new()
    }

    fn list(&mut self, _: &str) -> Result<Vec<Metadata>, FsError> {
        Ok(Vec::new())
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        let data = self.files.get(path).ok_or(FsError::NotFound)?;
        Ok(Metadata {
            name: path.rsplit('/').next().unwrap_or(path).into(),
            is_dir: false,
            size: data.len() as u64,
            modified: None,
        })
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        let rest = &self.files.get(path).ok_or(FsError::NotFound)?[offset as usize..];
        let count = rest.len().min(buffer.len());
        buffer[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        if self.disk_full && !data.is_empty() {
            return Err(FsError::NoSpace);
        }
        let file = self.files.entry(path.into()).or_default();
        if mode == WriteMode::Replace {
            file.clear();
        }
        file.extend_from_slice(data);
        Ok(())
    }

    fn create_dir(&mut self, _: &str) -> Result<(), FsError> {
        Err(FsError::NoSpace)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        self.files.remove(path).map(drop).ok_or(FsError::NotFound)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let data = self.files.remove(from).ok_or(FsError::NotFound)?;
        self.files.insert(to.into(), data);
        Ok(())
    }

    fn replace(&mut self, _: &str, _: &str) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }

    fn rename(&mut self, _: &str, _: &str) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }

    fn sync(&mut self) -> Result<(), FsError> {
        Ok(())
    }

    fn open_notepad(&mut self, _: Option<&str>) -> Result<(), String> {
        Ok(())
    }

    fn start_program(&mut self, path: &str, arguments: &[String], folder: &str) -> Result<(), String> {
        self.started.push(format!("{path} {arguments:?} in {folder}"));
        Ok(())
    }

    fn read_program(&mut self, _: &mut [u8]) -> ProgramRead {
        ProgramRead::Ended(ProgramEnd::Exited(1))
    }

    fn end_program(&mut self) {}

    fn registry_list(&mut self, _: &str) -> Result<Vec<(String, String)>, String> {
        Ok(Vec::new())
    }

    fn registry_set(&mut self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }

    fn registry_remove(&mut self, _: &str) -> Result<bool, String> {
        Ok(false)
    }

    fn net_status(&mut self) -> Status {
        self.status.clone()
    }

    fn net_renew(&mut self) -> Result<(), NetError> {
        self.renew.clone()?;
        if let Some(renewed) = self.renewed.take() {
            self.status = renewed;
        }
        Ok(())
    }

    fn net_release(&mut self) -> Result<(), NetError> {
        self.release.clone()
    }

    fn net_resolve(&mut self, name: &str, _: u64) -> Result<Vec<Ipv4>, NetError> {
        self.names.get(name).cloned().unwrap_or(Err(NetError::NameNotKnown))
    }

    fn net_ping(&mut self, address: Ipv4, number: u16, timeout_ms: u64) -> Result<Pong, NetError> {
        self.pinged.push((address, number));
        match self.pongs.pop_front().unwrap_or(Ok(400)) {
            Ok(micros) => Ok(Pong {
                from: address,
                micros,
                ttl: 64,
                bytes: 32,
            }),
            Err(error) => {
                if error == NetError::TimedOut {
                    self.waited_ms += timeout_ms;
                }
                Err(error)
            }
        }
    }

    fn net_neighbours(&mut self) -> Vec<Neighbour> {
        self.neighbours.clone()
    }

    fn net_sockets(&mut self) -> Result<Vec<SocketInfo>, NetError> {
        Ok(self.sockets.clone())
    }

    fn net_connect(&mut self, address: Ipv4, port: u16, _: u64) -> Result<u32, NetError> {
        self.connect.clone()?;
        self.connected_to.push((address, port));
        Ok(7)
    }

    fn net_send(&mut self, connection: u32, bytes: &[u8], _: u64) -> Result<usize, NetError> {
        assert_eq!(connection, 7);
        // Takes a part, as a connection may.
        let taken = bytes.len().min(16);
        self.sent.extend_from_slice(&bytes[..taken]);
        Ok(taken)
    }

    fn net_receive(&mut self, connection: u32, buffer: &mut [u8], timeout_ms: u64) -> Result<usize, NetError> {
        assert_eq!(connection, 7);
        match self.pieces.pop_front() {
            None => Ok(0),
            Some(Err(error)) => {
                if error == NetError::TimedOut {
                    self.waited_ms += timeout_ms;
                    self.now_ms += timeout_ms;
                    // Silent from here on.
                    self.pieces.push_front(Err(NetError::TimedOut));
                }
                Err(error)
            }
            Some(Ok(piece)) => {
                self.now_ms += 125;
                let taken = piece.len().min(buffer.len());
                buffer[..taken].copy_from_slice(&piece[..taken]);
                if taken < piece.len() {
                    self.pieces.push_front(Ok(piece[taken..].to_vec()));
                }
                Ok(taken)
            }
        }
    }

    fn net_close(&mut self, connection: u32) {
        self.closed.push(connection);
    }

    fn wait_ms(&mut self, milliseconds: u64) {
        self.waited_ms += milliseconds;
        self.now_ms += milliseconds;
    }

    fn now_ms(&mut self) -> u64 {
        self.now_ms
    }
}

#[test]
fn every_command_says_when_there_is_no_adapter() {
    let mut lab = Lab::new(Status::default());
    assert_eq!(lab.run("ipconfig"), "This computer has no network adapter that DuffOS knows.\n");
    assert_eq!(lab.run("ipconfig /all"), "This computer has no network adapter that DuffOS knows.\n");
    let none = "This computer has no network adapter that DuffOS knows\n";
    assert_eq!(lab.run("ipconfig /renew"), format!("ipconfig: {none}"));
    assert_eq!(lab.run("ping 10.77.0.1"), format!("ping: {none}"));
    assert_eq!(lab.run("nslookup files.lab"), format!("nslookup: {none}"));
    assert_eq!(lab.run("arp"), format!("arp: {none}"));
    assert_eq!(lab.run("netstat"), format!("netstat: {none}"));
    assert_eq!(lab.run("curl http://files.lab/"), format!("curl: {none}"));
    assert!(lab.pinged.is_empty() && lab.connected_to.is_empty());
}

#[test]
fn in_safe_mode_the_commands_say_why_there_is_no_network() {
    let mut lab = Lab::new(Status { safe_mode: true, ..Status::default() });
    assert_eq!(lab.run("ipconfig /all"), "The network is not started in safe mode.\n");
    for command in ["ipconfig /renew", "ping 10.77.0.1", "nslookup files.lab", "arp", "netstat", "curl http://files.lab/"] {
        let name = command.split(' ').next().unwrap();
        assert_eq!(lab.run(command), format!("{name}: The network is not started in safe mode\n"));
    }
}

#[test]
fn ipconfig_says_that_an_adapter_for_wifi_is_not_used() {
    let mut status = Status { wifi_unused: true, ..Status::default() };
    assert_eq!(
        Lab::new(status.clone()).run("ipconfig"),
        "This computer has no network adapter that DuffOS knows.\n\
         DuffOS has no driver for Wi-Fi; it reaches a network over a cable only.\n"
    );
    // Beside an adapter that is used it is of no interest.
    status = Status { wifi_unused: true, ..connected() };
    assert!(!Lab::new(status).run("ipconfig /all").contains("Wi-Fi"));
}

#[test]
fn without_a_cable_or_an_address_nothing_is_sent() {
    let mut status = connected();
    status.state = State::NoCable;
    status.address = None;
    status.link.up = false;
    let mut lab = Lab::new(status.clone());
    assert_eq!(lab.run("ping 10.77.0.1"), "ping: The network cable is not connected\n");
    assert_eq!(lab.run("ipconfig /release"), "ipconfig: The network cable is not connected\n");
    let shown = lab.run("ipconfig");
    assert!(shown.contains("State             no cable\n"), "{shown}");
    assert!(!shown.contains("Address"), "{shown}");

    status.state = State::NoAddress;
    status.link.up = true;
    let mut lab = Lab::new(status);
    assert_eq!(lab.run("curl http://10.77.0.80/"), "curl: The computer has no address on the network yet\n");
    let shown = lab.run("ipconfig");
    assert!(shown.contains("State             no address yet: a DHCP server is being asked\n"), "{shown}");
    lab.status.released = true;
    let shown = lab.run("ipconfig");
    assert!(shown.contains("State             no address: it was given back (\"ipconfig /renew\" asks for one)\n"));
}

#[test]
fn ipconfig_shows_the_network() {
    let mut lab = Lab::new(connected());
    assert_eq!(
        lab.run("ipconfig"),
        "Computer name     duffos\n\
         Adapter           Intel 82540EM Gigabit Ethernet (PCI 00:02.0)\n\
         State             connected\n\
         Address           10.77.0.50\n\
         Mask              255.255.255.0\n\
         Gateway           10.77.0.1\n\
         DNS               10.77.0.1\n"
    );
    assert_eq!(
        lab.run("ipconfig /all"),
        "Computer name     duffos\n\
         Adapter           Intel 82540EM Gigabit Ethernet (PCI 00:02.0)\n\
         MAC address       52:54:00:12:34:56\n\
         Link              1000 Mb/s, full duplex\n\
         State             connected\n\
         Address           10.77.0.50\n\
         Mask              255.255.255.0\n\
         Gateway           10.77.0.1\n\
         DNS               10.77.0.1\n\
         Address from      DHCP server 10.77.0.1\n\
         Lease             1 h, 59 min left\n\
         Time              from 10.77.0.1, set 5 min ago, zone +01:00\n\
         Sent              12 frames, 1 KB\n\
         Received          1 frame, 3.0 MB\n\
         Dropped           0 frames\n"
    );
    // The words Windows users type work too, in any case.
    assert_eq!(lab.run("IPCONFIG -ALL"), lab.run("ipconfig /all"));
    assert_eq!(
        lab.run("ipconfig /flushdns"),
        "ipconfig: unexpected argument \"/flushdns\" (usage: ipconfig [/all | /renew | /release])\n"
    );
    assert!(lab.run("ipconfig /all /renew").starts_with("ipconfig: too many arguments"));
}

#[test]
fn ipconfig_shows_an_address_set_by_hand() {
    let mut status = connected();
    status.source = Source::Manual;
    status.automatic = false;
    status.dhcp_server = None;
    status.gateway = None;
    status.dns.clear();
    status.lease = 0;
    status.clock = Clock::Off;
    let mut lab = Lab::new(status);
    lab.renew = Err(NetError::NotAllowed);
    lab.release = Err(NetError::NotAllowed);
    let shown = lab.run("ipconfig /all");
    assert!(shown.contains("Gateway           none\nDNS               none\n"), "{shown}");
    assert!(shown.contains("Address from      the settings (set by hand)\n"), "{shown}");
    assert!(!shown.contains("Lease"), "{shown}");
    assert!(shown.contains("Time              from the clock of the computer (the time from the network is off)\n"));
    let by_hand = "the address is set by hand; there is no DHCP server to ask (Settings, page Network)\n";
    assert_eq!(lab.run("ipconfig /renew"), format!("ipconfig: {by_hand}"));
    assert_eq!(lab.run("ipconfig /release"), format!("ipconfig: {by_hand}"));
    // The system says the same if it is asked all the same.
    lab.status.automatic = true;
    assert_eq!(lab.run("ipconfig /release"), format!("ipconfig: {by_hand}"));
}

#[test]
fn ipconfig_renews_and_gives_back() {
    let mut lab = Lab::new(connected());
    let mut renewed = connected();
    renewed.address = Some(Ipv4::new(10, 77, 0, 51));
    lab.renewed = Some(renewed);
    let shown = lab.run("ipconfig /renew");
    assert!(shown.starts_with("Asking a DHCP server for an address...\nComputer name     duffos\n"), "{shown}");
    assert!(shown.contains("Address           10.77.0.51\n"), "{shown}");
    assert_eq!(
        lab.run("ipconfig release"),
        "The address was given back. \"ipconfig /renew\" asks for one again.\n"
    );
    lab.renew = Err(NetError::TimedOut);
    assert_eq!(
        lab.run("ipconfig /renew"),
        "Asking a DHCP server for an address...\nipconfig: no DHCP server answered; the network goes on asking\n"
    );
}

#[test]
fn ping_sends_four_requests_and_sums_up() {
    let mut lab = Lab::new(connected());
    lab.pongs = VecDeque::from([Ok(400), Ok(1_200), Err(NetError::TimedOut), Ok(12_900)]);
    assert_eq!(
        lab.run("ping 10.77.0.1"),
        "Pinging 10.77.0.1 with 32 bytes:\n\
         Reply from 10.77.0.1: bytes=32 time=<1 ms TTL=64\n\
         Reply from 10.77.0.1: bytes=32 time=1 ms TTL=64\n\
         No answer in 2 s\n\
         Reply from 10.77.0.1: bytes=32 time=12 ms TTL=64\n\
         \n\
         Sent 4, answered 3, lost 1 (25%).\n\
         Fastest <1 ms, slowest 12 ms, average 4 ms.\n"
    );
    assert_eq!(lab.pinged, [(GATEWAY, 0), (GATEWAY, 1), (GATEWAY, 2), (GATEWAY, 3)]);
    // A second between two requests, and the two seconds of the one that
    // was not answered.
    assert_eq!(lab.waited_ms, 3 * 1000 + 2000);
}

#[test]
fn ping_takes_a_name_and_a_count() {
    let mut lab = Lab::new(connected());
    lab.names.insert("files.lab", Ok(vec![SERVER, Ipv4::new(10, 77, 0, 81)]));
    let shown = lab.run("ping -n 2 files.lab");
    assert!(shown.starts_with("Pinging files.lab [10.77.0.80] with 32 bytes:\n"), "{shown}");
    assert!(shown.ends_with("\nSent 2, answered 2, lost 0 (0%).\nFastest <1 ms, slowest <1 ms, average <1 ms.\n"));
    assert_eq!(lab.pinged, [(SERVER, 0), (SERVER, 1)]);
    // The count may come behind the name as well.
    assert!(lab.run("ping files.lab -n 1").contains("Sent 1, answered 1, lost 0 (0%).\n"));

    assert_eq!(lab.run("ping nowhere.lab"), "ping: nowhere.lab: no computer of that name is known\n");
    lab.names.insert("slow.lab", Err(NetError::TimedOut));
    assert_eq!(lab.run("ping slow.lab"), "ping: slow.lab: no name server answered\n");
    lab.names.insert("alone.lab", Err(NetError::NoNameServer));
    assert_eq!(lab.run("ping alone.lab"), "ping: alone.lab: the computer knows no name server to ask\n");

    let usage = "(usage: ping [-n <count>] [-t] <name or address>)\n";
    assert_eq!(lab.run("ping"), format!("ping: missing name or address {usage}"));
    assert_eq!(lab.run("ping -n 0 10.77.0.1"), format!("ping: -n takes a number from 1 to 10000 {usage}"));
    assert_eq!(lab.run("ping -n many 10.77.0.1"), format!("ping: -n takes a number from 1 to 10000 {usage}"));
    assert_eq!(lab.run("ping 10.77.0.1 10.77.0.2"), format!("ping: unexpected argument \"10.77.0.2\" {usage}"));
    assert_eq!(lab.run("ping -x 10.77.0.1"), format!("ping: unexpected argument \"-x\" {usage}"));
}

#[test]
fn ping_goes_on_until_ctrl_c_and_still_sums_up() {
    let mut lab = Lab::new(connected());
    // Ctrl+C is asked for several times between two requests; this is
    // long enough for the third request to be sent.
    lab.interrupt_after = Some(16);
    let shown = lab.run("ping -t 10.77.0.1");
    let replies = shown.lines().filter(|line| line.starts_with("Reply from")).count();
    assert!(replies >= 2, "{shown}");
    assert!(shown.contains(&format!("\nSent {replies}, answered {replies}, lost 0 (0%).\n")), "{shown}");
    assert!(shown.ends_with("^C\n"), "{shown}");
}

#[test]
fn ping_stops_when_the_network_goes() {
    let mut lab = Lab::new(connected());
    lab.pongs = VecDeque::from([Ok(700), Err(NetError::NoNetwork)]);
    let shown = lab.run("ping 10.77.0.1");
    assert!(shown.contains("ping: the network is not connected\n"), "{shown}");
    assert!(shown.ends_with("\nSent 1, answered 1, lost 0 (0%).\nFastest <1 ms, slowest <1 ms, average <1 ms.\n"));
}

#[test]
fn nslookup_asks_the_name_servers() {
    let mut lab = Lab::new(connected());
    lab.names.insert("files.lab", Ok(vec![SERVER, Ipv4::new(10, 77, 0, 81)]));
    assert_eq!(
        lab.run("nslookup files.lab"),
        "Server    10.77.0.1\nName      files.lab\nAddress   10.77.0.80\nAddress   10.77.0.81\n"
    );
    assert_eq!(lab.run("nslookup nowhere.lab"), "nslookup: nowhere.lab: no computer of that name is known\n");
    lab.names.insert("slow.lab", Err(NetError::TimedOut));
    assert_eq!(lab.run("nslookup slow.lab"), "nslookup: slow.lab: no name server answered\n");
    assert_eq!(
        lab.run("nslookup 10.77.0.1"),
        "nslookup: 10.77.0.1: is an address already; DuffOS looks up names, not addresses\n"
    );
    assert_eq!(lab.run("nslookup"), "nslookup: missing name (usage: nslookup <name>)\n");
    assert_eq!(lab.run("nslookup a b"), "nslookup: too many arguments (usage: nslookup <name>)\n");
}

#[test]
fn arp_lists_the_neighbours() {
    let mut lab = Lab::new(connected());
    assert_eq!(lab.run("arp"), "No machine on the cable has been heard from yet.\n");
    lab.neighbours = vec![
        Neighbour {
            address: GATEWAY,
            mac: Mac([0x52, 0x55, 0x0a, 0x4d, 0x00, 0x01]),
            age_seconds: 3,
        },
        Neighbour {
            address: Ipv4::new(192, 168, 100, 200),
            mac: Mac([0x00, 0x0c, 0x29, 0xaa, 0xbb, 0xcc]),
            age_seconds: 125,
        },
    ];
    let listed = "Address          MAC address        Heard\n\
                  10.77.0.1        52:55:0a:4d:00:01  3 s ago\n\
                  192.168.100.200  00:0c:29:aa:bb:cc  2 min 5 s ago\n";
    assert_eq!(lab.run("arp"), listed);
    assert_eq!(lab.run("arp -a"), listed);
    assert_eq!(lab.run("arp -d"), "arp: unexpected argument \"-d\" (usage: arp [-a])\n");
}

#[test]
fn netstat_lists_the_sockets() {
    let mut lab = Lab::new(connected());
    assert_eq!(lab.run("netstat"), "No program has a socket open.\n");
    lab.sockets = vec![
        SocketInfo {
            program: 3,
            name: "Command Prompt".into(),
            kind: SocketKind::Tcp,
            state: SocketState::Connected,
            local: (OWN, 49153),
            remote: Some((SERVER, 80)),
        },
        SocketInfo {
            program: 7,
            name: "knock".into(),
            kind: SocketKind::Udp,
            state: SocketState::Bound,
            local: (OWN, 5000),
            remote: None,
        },
        SocketInfo {
            program: 7,
            name: "knock".into(),
            kind: SocketKind::Tcp,
            state: SocketState::Idle,
            local: (OWN, 0),
            remote: None,
        },
    ];
    assert_eq!(
        lab.run("netstat"),
        "Kind  Local                  Remote                 State       Program\n\
         TCP   10.77.0.50:49153       10.77.0.80:80          connected   Command Prompt (3)\n\
         UDP   10.77.0.50:5000        -                      bound       knock (7)\n\
         TCP   10.77.0.50:*           -                      idle        knock (7)\n"
    );
    assert_eq!(lab.run("netstat -a"), "netstat: unexpected argument \"-a\" (usage: netstat)\n");
}

#[test]
fn curl_prints_what_a_server_sends() {
    let mut lab = Lab::new(connected());
    lab.names.insert("files.lab", Ok(vec![SERVER]));
    // The head comes in two pieces, and the body begins in the second.
    lab.serves(&["HTTP/1.1 200 OK\r\nContent-Le", "ngth: 12\r\n\r\nhello ", "world\n", "what follows is not the body"]);
    assert_eq!(lab.run("curl http://files.lab/hello.txt"), "hello world\n");
    assert_eq!(lab.connected_to, [(SERVER, 80)]);
    let request = String::from_utf8(std::mem::take(&mut lab.sent)).unwrap();
    assert!(request.starts_with("GET /hello.txt HTTP/1.1\r\nHost: files.lab\r\n"), "{request}");
    assert!(request.contains("\r\nUser-Agent: curl (DuffOS "), "{request}");
    assert!(request.ends_with("\r\nConnection: close\r\n\r\n"), "{request}");
    assert_eq!(lab.closed, [7]);

    // By its numbers and with a port; "http://" may be left out; a body
    // that does not end with a line gets one in the terminal.
    lab.serves(&["HTTP/1.0 200 OK\r\n\r\nuntil the server closes"]);
    assert_eq!(lab.run("curl 10.77.0.80:8080/"), "until the server closes\n");
    assert_eq!(lab.connected_to.last(), Some(&(SERVER, 8080)));

    lab.serves(&["HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nin ch\r\n5\r\nunks\n\r\n0\r\n\r\n"]);
    assert_eq!(lab.run("curl http://files.lab/"), "in chunks\n");
}

#[test]
fn curl_says_what_a_server_answers_that_is_not_the_page() {
    let mut lab = Lab::new(connected());
    lab.names.insert("files.lab", Ok(vec![SERVER]));
    lab.serves(&["HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nnot here\n"]);
    assert_eq!(lab.run("curl http://files.lab/none"), "curl: files.lab: the server answered 404 Not Found\n");
    lab.serves(&["HTTP/1.1 301 Moved Permanently\r\nLocation: https://files.lab/new\r\nContent-Length: 0\r\n\r\n"]);
    assert_eq!(
        lab.run("curl http://files.lab/old"),
        "curl: https://files.lab/new: an encrypted connection needs the program curl.app, which is not in \
         /System/Apps\n"
    );
    lab.serves(&["SSH-2.0-OpenSSH\r\n"]);
    assert_eq!(
        lab.run("curl http://files.lab:22/"),
        "curl: files.lab:22: what the server sent is not the answer of a web server\n"
    );
    lab.serves(&[]);
    assert_eq!(
        lab.run("curl http://files.lab/"),
        "curl: files.lab: the server closed the connection before the answer was whole\n"
    );
    lab.serves(&["HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nonly this"]);
    assert_eq!(
        lab.run("curl http://files.lab/"),
        "only this\ncurl: files.lab: the server closed the connection before the answer was whole\n"
    );
    assert_eq!(lab.closed.len(), 5);
}

#[test]
fn curl_does_no_https_without_its_program_and_says_so() {
    let mut lab = Lab::new(connected());
    assert_eq!(
        lab.run("curl https://files.lab/"),
        "curl: https://files.lab/: an encrypted connection needs the program curl.app, which is not in /System/Apps\n"
    );
    assert_eq!(
        lab.run("curl ftp://files.lab/"),
        "curl: ftp://files.lab/: only addresses that begin with http:// or https:// can be fetched\n"
    );
    assert!(lab.connected_to.is_empty());
    assert_eq!(lab.run("curl"), "curl: missing address (usage: curl [-I] [-C] [-o <file>] <address>)\n");
    assert_eq!(
        lab.run("curl -o"),
        "curl: -o takes the name of a file, once (usage: curl [-I] [-C] [-o <file>] <address>)\n"
    );
    assert!(lab.run("curl http://a.lab/ http://b.lab/").starts_with("curl: unexpected argument \"http://b.lab/\""));
}

#[test]
fn curl_says_why_it_reached_no_server() {
    let mut lab = Lab::new(connected());
    assert_eq!(lab.run("curl http://nowhere.lab/"), "curl: nowhere.lab: no computer of that name is known\n");
    lab.connect = Err(NetError::Refused);
    assert_eq!(
        lab.run("curl http://10.77.0.80:81/"),
        "curl: 10.77.0.80:81: the other computer refused the connection\n"
    );
    lab.connect = Err(NetError::TimedOut);
    assert_eq!(lab.run("curl http://10.77.0.80/"), "curl: 10.77.0.80: the server does not answer\n");
    assert!(lab.closed.is_empty());
}

#[test]
fn curl_writes_a_file() {
    let mut lab = Lab::new(connected());
    lab.names.insert("files.lab", Ok(vec![SERVER]));
    lab.files.insert("/page.txt".into(), b"what was there before".to_vec());
    lab.serves(&["HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\nhello ", "world\n"]);
    assert_eq!(
        lab.run("curl -o page.txt http://files.lab/hello.txt"),
        "Wrote 12 bytes to page.txt in 250 ms (48 bytes/s).\n"
    );
    assert_eq!(lab.files["/page.txt"], b"hello world\n");

    // An answer that is not the page leaves the file as it was.
    lab.serves(&["HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"]);
    assert_eq!(
        lab.run("curl http://files.lab/none -o page.txt"),
        "curl: files.lab: the server answered 404 Not Found\n"
    );
    assert_eq!(lab.files["/page.txt"], b"hello world\n");

    // What is cut short does not take the place of what is there, and is gone
    // on with: the server says by a tag that it still has the same.
    let head = "HTTP/1.1 200 OK\r\nETag: \"1\"\r\nContent-Length: 18\r\n\r\n";
    lab.serves(&[head, "only this"]);
    assert_eq!(
        lab.run("curl -o page.txt http://files.lab/long"),
        "curl: files.lab: the server closed the connection before the answer was whole; page.txt.part holds the \
         first 9 bytes, and curl -C goes on from there\n"
    );
    assert_eq!(lab.files["/page.txt"], b"hello world\n");
    assert_eq!(lab.files["/page.txt.part"], b"only this");
    lab.sent.clear();
    lab.serves(&[
        "HTTP/1.1 206 Partial Content\r\nETag: \"1\"\r\nContent-Range: bytes 9-17/18\r\nContent-Length: 9\r\n\r\n",
        ", but all",
    ]);
    assert_eq!(
        lab.run("curl -C -o page.txt http://files.lab/long"),
        "Wrote 18 bytes to page.txt in 250 ms (36 bytes/s); the first 9 bytes were there already.\n"
    );
    let request = String::from_utf8(std::mem::take(&mut lab.sent)).unwrap();
    assert!(request.contains("\r\nRange: bytes=9-\r\nIf-Range: \"1\"\r\n"), "{request}");
    assert_eq!(lab.files["/page.txt"], b"only this, but all");
    assert_eq!(lab.files.len(), 1, "{:?}", lab.files);

    lab.disk_full = true;
    lab.serves(&["HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello"]);
    assert_eq!(
        lab.run("curl -o full.txt http://files.lab/hello.txt"),
        format!("curl: the file cannot be written ({})\n", FsError::NoSpace)
    );
    assert_eq!(lab.files.len(), 1, "{:?}", lab.files);
}

#[test]
fn curl_stops_on_ctrl_c_and_when_the_server_falls_silent() {
    let mut lab = Lab::new(connected());
    let silent = || {
        VecDeque::from([
            Ok(b"HTTP/1.1 200 OK\r\nETag: \"1\"\r\nContent-Length: 100\r\n\r\nthe first part".to_vec()),
            Err(NetError::TimedOut),
        ])
    };
    lab.pieces = silent();
    assert_eq!(
        lab.run("curl -o part.txt http://10.77.0.80/slow"),
        "curl: 10.77.0.80: the server sent nothing for 30 s; part.txt.part holds the first 14 bytes, and curl -C \
         goes on from there\n"
    );
    assert_eq!(lab.files["/part.txt.part"], b"the first part");
    assert_eq!(lab.waited_ms, 30_000);

    lab.pieces = silent();
    lab.interrupt_after = Some(4);
    assert_eq!(
        lab.run("curl -o part.txt http://10.77.0.80/slow"),
        "curl: stopped; part.txt.part holds the first 14 bytes, and curl -C goes on from there\n^C\n"
    );
    // The system itself can end a wait for Ctrl+C.
    lab.pieces = VecDeque::from([Err(NetError::Interrupted)]);
    lab.interrupt_after = Some(0);
    assert_eq!(lab.run("curl http://10.77.0.80/slow"), "^C\n");
    assert_eq!(lab.closed, [7, 7, 7]);
}

#[test]
fn curl_is_a_program_where_there_is_one() {
    let mut lab = Lab::new(connected());
    lab.files.insert("/System/Apps/curl.app".into(), Vec::new());
    assert_eq!(lab.run("curl -o \"a b\" http://10.77.0.80/"), "curl: ended with code 1\n");
    assert_eq!(lab.started, [r#"/System/Apps/curl.app ["-o", "a b", "http://10.77.0.80/"] in /"#]);
    assert!(lab.connected_to.is_empty());
}
