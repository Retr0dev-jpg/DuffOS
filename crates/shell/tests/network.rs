//! The commands for the network, run against a network that is made up.

use std::collections::{BTreeMap, VecDeque};

use duffos_fs::{FsError, Metadata, WriteMode};
use duffos_net::peers::{Neighbour, Pong, SocketInfo, SocketKind, SocketState};
use duffos_net::status::{Address6, Clock, Counters, Link, State6, Status6};
use duffos_net::time::Date;
use duffos_net::firewall::Open;
use duffos_net::network::Place as Whereabouts;
use duffos_net::traffic::{Connection, Here, KeptOut, Place, Traffic};
use duffos_net::{IpAddress, Ipv4, Ipv6, Mac, Source, State, Status, Unused};
use duffos_shell::net::NetError;
use duffos_shell::{Env, Outcome, ProgramEnd, Shell, Start, Started};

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
        unused: None,
        safe_mode: false,
        blocked: false,
    }
}

/// The system the commands run on in these tests.
struct Lab {
    screen: String,
    status: Status,
    six: Status6,
    /// What the status is after a renewal that worked.
    renewed: Option<Status>,
    renew: Result<(), NetError>,
    release: Result<(), NetError>,
    names: BTreeMap<&'static str, Result<Vec<IpAddress>, NetError>>,
    /// What the echo requests are answered with, in their order; when
    /// these are used up, every request is answered at once.
    pongs: VecDeque<Result<u32, NetError>>,
    /// Every echo request: where it went, and its number.
    pinged: Vec<(IpAddress, u16)>,
    neighbours: Vec<Neighbour>,
    sockets: Vec<SocketInfo>,
    traffic: Vec<Traffic>,
    connections: Vec<Connection>,
    kept_out: Vec<KeptOut>,
    networks: Vec<Here>,
    /// What the registry has, and whether an administrator lets it be changed.
    registry: BTreeMap<String, String>,
    is_administrator: bool,
    files: BTreeMap<String, Vec<u8>>,
    /// The programs that were started, with their words.
    started: Vec<String>,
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
            six: Status6::default(),
            renewed: None,
            renew: Ok(()),
            release: Ok(()),
            names: BTreeMap::new(),
            pongs: VecDeque::new(),
            pinged: Vec::new(),
            neighbours: Vec::new(),
            sockets: Vec::new(),
            traffic: Vec::new(),
            connections: Vec::new(),
            kept_out: Vec::new(),
            networks: Vec::new(),
            registry: BTreeMap::new(),
            is_administrator: true,
            files: BTreeMap::new(),
            started: Vec::new(),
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

    fn rename(&mut self, _: &str, _: &str) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }

    fn sync(&mut self, _path: &str) -> Result<(), FsError> {
        Ok(())
    }

    fn open_notepad(&mut self, _: Option<&str>) -> Result<(), String> {
        Ok(())
    }

    fn start(&mut self, start: &Start<'_>) -> Result<Started, String> {
        self.started.push(format!("{} {:?} in {}", start.path, start.arguments, start.folder));
        Ok(Started { program: 1, shown: None })
    }

    fn how_it_ended(&mut self, _: u32) -> Option<ProgramEnd> {
        Some(ProgramEnd::Exited(1))
    }

    fn registry_list(&mut self, key: &str) -> Result<Vec<(String, String)>, String> {
        Ok(self.registry.get_key_value(key).map(|(key, value)| (key.clone(), value.clone())).into_iter().collect())
    }

    fn registry_set(&mut self, key: &str, value: &str) -> Result<(), String> {
        self.registry.insert(key.into(), value.into());
        Ok(())
    }

    fn as_administrator(&mut self) -> Result<(), String> {
        if self.is_administrator { Ok(()) } else { Err("cancelled".into()) }
    }

    fn firewall_programs(&mut self) -> Result<Vec<Traffic>, NetError> {
        Ok(self.traffic.clone())
    }

    fn firewall_connections(&mut self) -> Result<Vec<Connection>, NetError> {
        Ok(self.connections.clone())
    }

    fn firewall_kept_out(&mut self) -> Result<Vec<KeptOut>, NetError> {
        Ok(self.kept_out.clone())
    }

    fn firewall_networks(&mut self) -> Result<Vec<Here>, NetError> {
        Ok(self.networks.clone())
    }

    fn firewall_forget(&mut self) -> Result<(), NetError> {
        self.kept_out.clear();
        Ok(())
    }

    fn firewall_end(&mut self, connection: u64) -> Result<bool, NetError> {
        let before = self.connections.len();
        self.connections.retain(|known| known.number != connection);
        Ok(self.connections.len() < before)
    }

    fn registry_remove(&mut self, _: &str) -> Result<bool, String> {
        Ok(false)
    }

    fn net_status(&mut self) -> Status {
        self.status.clone()
    }

    fn net_status6(&mut self) -> Status6 {
        self.six.clone()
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

    fn net_resolve(&mut self, name: &str, _: u64) -> Result<Vec<IpAddress>, NetError> {
        self.names.get(name).cloned().unwrap_or(Err(NetError::NameNotKnown))
    }

    fn net_ping(&mut self, address: IpAddress, number: u16, timeout_ms: u64) -> Result<Pong, NetError> {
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
    assert!(lab.pinged.is_empty());
}

#[test]
fn in_safe_mode_the_commands_say_why_there_is_no_network() {
    let mut lab = Lab::new(Status { safe_mode: true, ..Status::default() });
    assert_eq!(lab.run("ipconfig /all"), "The network is not started in safe mode.\n");
    for command in ["ipconfig /renew", "ping 10.77.0.1", "nslookup files.lab", "arp", "netstat"] {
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
fn an_adapter_that_could_not_be_started_is_named() {
    let status = |unused| Status {
        adapter: "Intel 82540EM Gigabit Ethernet".into(),
        place: "00:02.0".into(),
        unused: Some(unused),
        ..Status::default()
    };
    let mut lab = Lab::new(status(Unused::ResetTimeout));
    for command in ["ipconfig", "ipconfig /all"] {
        assert_eq!(
            lab.run(command),
            "The network adapter of this computer could not be started.\n\
             Intel 82540EM Gigabit Ethernet (PCI 00:02.0): it did not come out of its reset.\n"
        );
    }
    assert_eq!(lab.run("ping 10.77.0.1"), "ping: The network adapter of this computer could not be started\n");
    assert_eq!(
        Lab::new(status(Unused::NoDriver)).run("ipconfig"),
        "This computer has no network adapter that DuffOS knows.\n\
         DuffOS has no driver for Intel 82540EM Gigabit Ethernet (PCI 00:02.0).\n"
    );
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
    assert_eq!(lab.run("ping 10.77.0.80"), "ping: The computer has no address on the network yet\n");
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
fn ipconfig_shows_ipv6_only_where_a_router_offers_it() {
    let at = |text| Ipv6::parse(text).unwrap();
    let own = |address, prefix, state, valid_left| Address6 { address: at(address), prefix, state, valid_left };
    let mut lab = Lab::new(connected());
    let (short, long) = (lab.run("ipconfig"), lab.run("ipconfig /all"));
    // The address of the cable is there in any case, and says nothing about the network.
    lab.six = Status6 { is_on: true, addresses: vec![own("fe80::5:6", 64, State6::Used, None)], ..Status6::default() };
    assert_eq!(lab.run("ipconfig"), short);
    lab.six.addresses.push(own("2001:db8:77::1:2", 64, State6::Checked, Some(90)));
    assert_eq!(lab.run("ipconfig /all"), long);
    lab.six.addresses[1].state = State6::Used;
    lab.six.addresses.push(own("fd00:77::3", 64, State6::Taken, Some(90)));
    lab.six.addresses.push(own("2001:db8:76::1:2", 64, State6::Old, Some(7200)));
    lab.six.router = Some(at("fe80::1"));
    lab.six.dns = vec![at("2001:db8:77::1"), at("fe80::1")];
    assert_eq!(
        lab.run("ipconfig").strip_prefix(&short),
        Some(
            "IPv6 address      2001:db8:77::1:2\n\
             IPv6 address      2001:db8:76::1:2\n\
             IPv6 router       fe80::1\n\
             IPv6 DNS          2001:db8:77::1, fe80::1\n"
        )
    );
    lab.six.router = None;
    lab.six.dns.clear();
    lab.six.addresses.push(own("fd00:78::3", 64, State6::Used, None));
    assert!(lab.run("ipconfig /all").contains(
        "DNS               10.77.0.1\n\
         IPv6 address      2001:db8:77::1:2\n\
         IPv6 valid for    1 min 30 s\n\
         IPv6 address      2001:db8:76::1:2\n\
         IPv6 valid for    2 h, and for nothing new\n\
         IPv6 address      fd00:78::3\n\
         IPv6 valid for    no end\n\
         IPv6 link-local   fe80::5:6\n\
         IPv6 router       none\n\
         Address from      DHCP server 10.77.0.1\n"
    ));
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
    assert_eq!(lab.pinged, [0, 1, 2, 3].map(|number| (GATEWAY.into(), number)));
    // A second between two requests, and the two seconds of the one that
    // was not answered.
    assert_eq!(lab.waited_ms, 3 * 1000 + 2000);
}

#[test]
fn ping_takes_a_name_and_a_count() {
    let mut lab = Lab::new(connected());
    lab.names.insert("files.lab", Ok(vec![SERVER.into(), Ipv4::new(10, 77, 0, 81).into()]));
    let shown = lab.run("ping -n 2 files.lab");
    assert!(shown.starts_with("Pinging files.lab [10.77.0.80] with 32 bytes:\n"), "{shown}");
    assert!(shown.ends_with("\nSent 2, answered 2, lost 0 (0%).\nFastest <1 ms, slowest <1 ms, average <1 ms.\n"));
    assert_eq!(lab.pinged, [(SERVER.into(), 0), (SERVER.into(), 1)]);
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
    lab.names.insert("files.lab", Ok(vec![SERVER.into(), Ipv4::new(10, 77, 0, 81).into()]));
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
            address: GATEWAY.into(),
            mac: Mac([0x52, 0x55, 0x0a, 0x4d, 0x00, 0x01]),
            age_seconds: 3,
        },
        Neighbour {
            address: Ipv4::new(192, 168, 100, 200).into(),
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
fn a_network_that_the_firewall_blocks_says_so() {
    let blocked = Status { blocked: true, state: State::NoCable, address: None, ..connected() };
    let mut lab = Lab::new(blocked);
    assert!(lab.run("ipconfig").contains("\nState             blocked by the firewall\n"));
    assert_eq!(lab.run("ping files.lab"), "ping: The network is blocked by the firewall\n");
}

#[test]
fn the_mode_of_the_firewall_is_shown_and_changed() {
    let mut lab = Lab::new(connected());
    let nothing = "This network      not connected\nPrograms          0\nConnections       0\nKept out          0\n";
    assert_eq!(lab.run("firewall"), format!("Mode              ask: asks before a program reaches a new server\n{nothing}"));
    assert_eq!(lab.run("firewall mode Blocked"), "");
    assert_eq!(lab.run("firewall"), format!("Mode              blocked: blocks everything\n{nothing}"));
    assert_eq!(lab.run("firewall mode"), "blocks everything\n");
    assert_eq!(lab.run("firewall mode off"), "firewall: the mode is one of these: ask, allowed, blocked\n");
    lab.is_administrator = false;
    assert_eq!(lab.run("firewall mode ask"), "firewall: cancelled\n");
    assert_eq!(lab.registry["system/firewall/mode"], "blocked");
    // What somebody has written there by hand and is no mode lets nothing through that nobody has allowed.
    lab.registry.insert("system/firewall/mode".into(), "off".into());
    assert_eq!(lab.run("firewall mode"), "asks before a program reaches a new server\n");
    assert_eq!(lab.run("firewall mode ask now"), "firewall: unexpected argument \"now\" (usage: firewall [<list>])\n");
    assert_eq!(lab.run("firewall rules"), "firewall: unexpected argument \"rules\" (usage: firewall [<list>])\n");
}

/// A network that nobody has said anything about.
fn here() -> Here {
    let own = Ipv4::new(10, 77, 0, 50);
    let place = Whereabouts::new(Mac([2, 0x4c, 0x41, 0x42, 0, 1]), own, 24);
    Here { address: IpAddress::V4(own), prefix: 24, place, is_home: false, is_said: false }
}

#[test]
fn the_firewall_is_told_what_kind_of_network_this_is() {
    let mut lab = Lab::new(connected());
    assert_eq!(lab.run("firewall network"), "The computer is in no network.\n");
    assert_eq!(lab.run("firewall network home"), "firewall: the computer is in no network\n");
    lab.networks = vec![here()];
    let head = "Addresses           Router              State\n";
    let line = "10.77.0.0/24        02:4c:41:42:00:01   ";
    assert_eq!(lab.run("firewall network"), format!("{head}{line}public (nobody has said what it is)\n"));
    assert!(lab.run("firewall").contains("\nThis network      10.77.0.0/24: public (nobody has said what it is)\n"));
    assert_eq!(lab.run("firewall network Home"), "");
    let key = "system/firewall/networks/02-4c-41-42-00-01 10.77.0.0-24";
    assert_eq!(lab.registry[key], "home");
    assert_eq!(lab.run("firewall network public"), "");
    assert_eq!(lab.registry[key], "public");
    lab.networks = vec![Here { is_said: true, ..here() }];
    assert_eq!(lab.run("firewall network"), format!("{head}{line}public\n"));
    lab.networks = vec![Here { is_said: true, is_home: true, ..here() }];
    assert_eq!(lab.run("firewall network"), format!("{head}{line}at home\n"));
    assert_eq!(lab.run("firewall network hotel"), "firewall: a network is one of these: home, public\n");
    assert!(lab.run("firewall network home now").contains("unexpected argument \"now\""));
    lab.is_administrator = false;
    assert_eq!(lab.run("firewall network home"), "firewall: cancelled\n");
    assert_eq!(lab.registry[key], "public");
    // Nobody knows which network it is as long as the router is silent.
    lab.networks = vec![Here { place: None, ..here() }];
    assert!(lab.run("firewall network").ends_with("10.77.0.50/24       -                   public (nobody knows which one it is)\n"));
    assert!(lab.run("firewall network home").contains("the router has not said which network this is"));
}

#[test]
fn the_firewall_lists_who_goes_where() {
    let mut lab = Lab::new(connected());
    for (list, none) in [
        ("programs", "No program has used the network yet.\n"),
        ("connections", "No program has a connection.\n"),
        ("kept", "Nothing was kept from any program.\n"),
    ] {
        assert_eq!(lab.run(&format!("firewall {list}")), none);
        assert!(lab.run(&format!("firewall {list} all")).contains("unexpected argument \"all\""));
    }
    let chat = Traffic {
        name: "Chat".into(),
        place: "permissions/files/00".into(),
        sent: 1200,
        received: 34 * 1024,
        connections: 1,
        runs: true,
        is_of_the_system: false,
        has_rules_for_now: true,
    };
    lab.traffic = vec![chat.clone(), Traffic { name: "curl".into(), runs: false, has_rules_for_now: false, connections: 0, ..chat }];
    assert_eq!(
        lab.run("firewall programs"),
        "Sent        Received    Open    Program\n\
         1 KB        34 KB       1       Chat (runs; something was allowed or refused until it ends)\n\
         1 KB        34 KB       0       curl (has ended)\n"
    );
    let server = Place {
        host: Some("api.chat.com".into()),
        address: Some(IpAddress::V4(Ipv4::new(203, 0, 113, 7))),
        port: 443,
        is_local: false,
    };
    let goes_out = Connection {
        number: 12,
        name: "Chat".into(),
        program: 7,
        rules: "permissions/files/00".into(),
        kind: SocketKind::Tcp,
        state: SocketState::Connected,
        to: server.clone(),
        local_port: 49153,
        open: None,
        has_come_in: false,
        sent: 1200,
        received: 34 * 1024,
        seconds: 5,
    };
    let waits = Connection { number: 13, state: SocketState::Listening, to: Place::default(), local_port: 8080, open: Some(Open::default()), ..goes_out.clone() };
    let guest = Place { host: None, address: Some(IpAddress::V4(SERVER)), port: 5000, is_local: true };
    let has_come = Connection { number: 14, to: guest, has_come_in: true, ..goes_out.clone() };
    lab.connections = vec![goes_out, waits, has_come];
    assert_eq!(
        lab.run("firewall connections"),
        "Number  Kind  State       Program               Other end\n\
         12      TCP   connected   Chat (7)              api.chat.com:443 (203.0.113.7)\n\
         13      TCP   listening   Chat (7)              waits on port 8080 (closed)\n\
         14      TCP   connected   Chat (7)              from 10.77.0.80:5000\n"
    );
    let (home, all, internet) = (Open { local: true, internet: false }, Open::EVERYBODY, Open { local: false, internet: true });
    for (open, is_home, expected) in [
        (home, true, "(open to the own network)"),
        (all, true, "(open to all)"),
        (internet, true, "(open to the Internet alone)"),
        (all, false, "(closed in a public network)"),
        (Open::default(), false, "(closed)"),
    ] {
        lab.connections[1].open = Some(open);
        lab.networks = vec![Here { is_home, ..here() }];
        let shown = lab.run("firewall connections");
        assert!(shown.contains(&format!("waits on port 8080 {expected}\n")), "{shown}");
    }
    assert_eq!(lab.run("firewall end 13"), "");
    for gone in ["13", "x"] {
        let expected = format!("firewall: {gone}: there is no connection with this number\n");
        assert_eq!(lab.run(&format!("firewall end {gone}")), expected);
    }
    assert!(lab.run("firewall end").contains("the number of a connection is missing"));
    assert_eq!(lab.connections.len(), 2);

    let last = Some(Date { year: 2026, month: 12, day: 28, hour: 14, minute: 3, second: 9 });
    let name = Place { address: None, ..server.clone() };
    lab.kept_out = vec![
        KeptOut { name: "Chat".into(), rules: String::new(), kind: None, to: name, has_come_in: false, times: 3, last },
        KeptOut { name: "Chat".into(), rules: String::new(), kind: Some(SocketKind::Udp), to: server, has_come_in: false, times: 1, last: None },
        KeptOut {
            name: "Chat".into(),
            rules: String::new(),
            kind: Some(SocketKind::Tcp),
            to: Place { host: None, address: Some(IpAddress::V4(SERVER)), port: 8080, is_local: true },
            has_come_in: true,
            times: 2,
            last: None,
        },
    ];
    assert_eq!(
        lab.run("firewall kept"),
        "Last              Times   Kind  Program               Other end\n\
         2026-12-28 14:03  3       -     Chat                  api.chat.com:443\n\
         -                 1       UDP   Chat                  api.chat.com:443 (203.0.113.7)\n\
         -                 2       TCP   Chat                  from 10.77.0.80 to port 8080\n"
    );
    assert_eq!(lab.run("firewall forget"), "");
    assert_eq!(lab.run("firewall kept"), "Nothing was kept from any program.\n");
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
            local: (OWN.into(), 49153),
            remote: Some((SERVER.into(), 80)),
        },
        SocketInfo {
            program: 7,
            name: "knock".into(),
            kind: SocketKind::Udp,
            state: SocketState::Bound,
            local: (OWN.into(), 5000),
            remote: None,
        },
        SocketInfo {
            program: 7,
            name: "knock".into(),
            kind: SocketKind::Tcp,
            state: SocketState::Idle,
            local: (OWN.into(), 0),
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

/// The address that a machine here has where a router offers IPv6, and it is as long as they get.
const LONG: &str = "2001:db8:77:1234:5054:ff:fe12:3456";

#[test]
fn a_computer_without_ipv4_is_connected_too() {
    let mut lab = Lab::new(Status { address: None, dns: Vec::new(), ..connected() });
    let own = Address6 { address: Ipv6::parse(LONG).unwrap(), prefix: 64, state: State6::Used, valid_left: None };
    let router = Ipv6::parse("fe80::1");
    lab.six = Status6 { is_on: true, addresses: vec![own], router, dns: vec![router.unwrap()], ..Status6::default() };
    assert!(lab.run("ipconfig").contains("State             connected, over IPv6 only\nIPv6 address      2001:db8:77:1234:"));
    lab.names.insert("files.lab", Ok(vec![IpAddress::parse("2001:db8:77::80").unwrap(), SERVER.into()]));
    assert_eq!(
        lab.run("nslookup files.lab"),
        "Server    fe80::1\nName      files.lab\nAddress   2001:db8:77::80\nAddress   10.77.0.80\n"
    );
    assert_eq!(
        lab.run("nslookup 2001:db8:77::80"),
        "nslookup: 2001:db8:77::80: is an address already; DuffOS looks up names, not addresses\n"
    );
    let shown = lab.run("ping -n 1 files.lab");
    assert!(shown.starts_with("Pinging files.lab [2001:db8:77::80] with 32 bytes:\nReply from 2001:db8:77::80: bytes=32 "), "{shown}");
    assert!(lab.run("ping -n 1 2001:db8:77::80").starts_with("Pinging 2001:db8:77::80 with 32 bytes:\n"));
    lab.pongs = VecDeque::from([Err(NetError::NoNetwork)]);
    assert!(lab.run("ping 10.77.0.1").contains("\nping: this network has no way to an address of that kind\n"));
    // Nor has one of the other kind a way there without a router that offers it.
    (lab.status, lab.six) = (connected(), Status6::default());
    lab.pongs = VecDeque::from([Err(NetError::NoNetwork)]);
    assert!(lab.run("ping 2001:db8:77::80").contains("\nping: this network has no way to an address of that kind\n"));
}

#[test]
fn long_addresses_have_room_in_the_lists() {
    let mut lab = Lab::new(connected());
    let long = IpAddress::parse(LONG).unwrap();
    let mac = Mac([0x00, 0x0c, 0x29, 0xaa, 0xbb, 0xcc]);
    lab.neighbours = [long, GATEWAY.into()].map(|address| Neighbour { address, mac, age_seconds: 3 }).into();
    assert_eq!(
        lab.run("arp"),
        "Address                             MAC address        Heard\n\
         2001:db8:77:1234:5054:ff:fe12:3456  00:0c:29:aa:bb:cc  3 s ago\n\
         10.77.0.1                           00:0c:29:aa:bb:cc  3 s ago\n"
    );
    let socket = |state, local, remote| SocketInfo {
        program: 7,
        name: "knock".into(),
        kind: SocketKind::Tcp,
        state,
        local: (local, 5000),
        remote,
    };
    let server = IpAddress::parse("2001:db8:77::1").unwrap();
    lab.sockets = vec![
        socket(SocketState::Connected, long, Some((server, 80))),
        socket(SocketState::Connected, server, Some((server, 80))),
        socket(SocketState::Listening, Ipv6::UNSPECIFIED.into(), None),
        socket(SocketState::Connected, OWN.into(), Some((SERVER.into(), 80))),
    ];
    assert_eq!(
        lab.run("netstat"),
        "Kind  Local                  Remote                 State       Program\n\
         TCP   [2001:db8:77:1234:5054:ff:fe12:3456]:5000\n      \
         [2001:db8:77::1]:80                           connected   knock (7)\n\
         TCP   [2001:db8:77::1]:5000  [2001:db8:77::1]:80    connected   knock (7)\n\
         TCP   [::]:5000              -                      listening   knock (7)\n\
         TCP   10.77.0.50:5000        10.77.0.80:80          connected   knock (7)\n"
    );
}

#[test]
fn curl_is_a_program() {
    let mut lab = Lab::new(connected());
    lab.files.insert("/System/Apps/curl.app".into(), Vec::new());
    // How it ended the program has said itself; whoever asks gets the number.
    assert_eq!(lab.run("curl -o \"a b\" http://10.77.0.80/; echo $?"), "1\n");
    // What is wrong with the words is for the program to say as well.
    assert_eq!(lab.run("curl"), "");
    assert_eq!(
        lab.started,
        [r#"/System/Apps/curl.app ["-o", "a b", "http://10.77.0.80/"] in /"#, "/System/Apps/curl.app [] in /"]
    );
}

#[test]
fn curl_says_when_its_program_is_not_there() {
    let mut lab = Lab::new(connected());
    assert_eq!(
        lab.run("curl http://files.lab/; echo $?"),
        "curl: /System/Apps/curl.app: the program that does this is not on this computer\n1\n"
    );
    assert!(lab.started.is_empty());
}
