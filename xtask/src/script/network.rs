//! The network of the machine, and the lab at the other end of its cable
//! (see `lab.rs`):
//!
//! ```text
//! option network <kind>         what the machine has for a network: none (default: no
//!                               adapter at all), lab (the runner's own network, see
//!                               `lab.rs`), silent (an adapter with a cable in it and
//!                               nobody on the other end) or user (QEMU's own network,
//!                               closed: it gives an address and its gateway answers
//!                               a ping, and it reaches neither this computer nor the
//!                               internet)
//! option adapter <model>        the network adapter, by QEMU's name: e1000 (default),
//!                               e1000e, e1000-82545em, igb, rtl8139, or pcnet and
//!                               virtio-net-pci, which DuffOS has no driver for
//! option lab <words>            tell the lab something before the machine starts: the
//!                               words of a step `lab` below (not `connect`)
//!
//! cable out | cable in          pull the network cable, put it back
//! lab dhcp off | on             the lab's DHCP server stops answering, answers again
//! lab lease <seconds>           the length of the leases it gives from now on
//! lab name <name> <address>     a name its name server knows from now on; 203.0.113.7 and
//!                               203.0.113.8 are two servers on the Internet of the lab
//! lab names off | on            the name server stops answering, answers again
//! lab file <path> "<text>"      a file of its web server
//! lab bytes <path> <count>      a file of that many bytes, whose content the runner
//!                               knows (see `host-bytes`)
//! lab chunks <path> "<text>"    a file the web server sends in pieces
//! lab page <path> redirect <to> whoever asks for that is sent on to the address <to>,
//!                               which may be a whole one or begin with /
//! lab page <path> cut <count>   the connection ends after so many bytes of the file,
//!                               each time that it is asked for, until the file is
//!                               given anew; the web server sends the rest of a file
//!                               to whoever has the beginning of it
//! lab page <path> stall <count> the same, but the connection stays: nothing more comes
//! lab page <path> endless       what is there goes on for ever, and does not say so
//! lab page <path> spoil         a byte in the middle of the file is another one from now
//!                               on; it is as long as before
//! lab catalogue <folder> <date> [<time>] [<makers>] [wrong-signature] [without <file>]...
//!                               the catalogue of the packages and the updates that the
//!                               web server has in that folder, of that date, and its
//!                               signature: that of the test-maker, or of these makers
//!                               (`script/packages.rs` has the names, and puts packages
//!                               there), or none with nobody. With wrong-signature a bit
//!                               of it is another one. A file that is named after
//!                               `without` is left out
//! lab https <name> [1.2]        the web server encrypts on port 443 from now on, and
//!                               shows the certificate of that name (`lab_tls.rs` has
//!                               the names: good, expired, notyet, othername, unknown
//!                               and more); with 1.2 it knows no newer TLS than that.
//!                               The certificate of who signed them is
//!                               `tests/certificates/root.der`: `option add-file` puts
//!                               it into /System/Certificates
//! lab https off                 nobody listens there any more, as at the start
//! lab time <date> <time>        what its time server says the time (UTC) is from now
//!                               on, as 2026-07-01 08:30:00; without this it says the
//!                               time of this computer
//! lab time off | on             the time server stops answering, answers again
//! lab printer paper out | in    the printers of the lab have no paper any more, have some again
//!                               (`lab_printer.rs` says which printers there are)
//! lab printer thinks <ms>       they take so long for every answer from now on
//! lab connect <port> "<text>"   the lab connects to a port of the machine, sends the
//!                               text as a line, and says what came back; without a text
//!                               ("") it says nothing and waits
//! lab connect <port> "<text>" last  the same, and with the line the lab closes its side of the
//!                               connection: it says nothing more, but hears what comes back
//! lab connect <port> "<text>" [last | stay] [from <address>]
//!                               with stay the lab says when the connection stands, and keeps it until
//!                               the guest ends it. It connects from this one of its addresses: 10.77.0.1
//!                               (default) or 10.77.0.9 in the network of the machine, 203.0.113.7 or
//!                               203.0.113.8 on the Internet; with `lab router6` also from 2001:db8:77::1,
//!                               fe80::1 and 2001:db8:99::7, to the address of IPv6 of the machine
//! lab knock tcp <port> | udp <port> | ping [again] [from <address>]
//!                               a single frame goes to the machine, and the lab says what came back:
//!                               open, closed, unreachable, answered, or no answer (`lab_knocks.rs`).
//!                               With again it comes from the same port as the last one
//! lab heard                     the lab says how many frames the machine has sent since this was asked
//!                               last, but for ARP and DHCP
//! lab flood <count>             so many frames of all kinds go to the machine, sense and nonsense, to
//!                               all ports and from everywhere
//! lab echo "<text>"             the echo on port 7 sends this to whoever has spoken to it last over UDP
//! lab router other | own        the gateway has another adapter from now on, or its own one again
//! lab router6 on [<network>] | off | dhcp  the gateway is a router for IPv6 too, and says that the addresses
//!                               of the network begin like this (2001:db8:77:: by itself), it is one no more,
//!                               or it wants addresses to be asked for
//! lab router6 taken <count> | many | rubbish  somebody has the next so many addresses that the machine wants;
//!                               another router announces hundreds of networks; what is announced
//!                               is wrong in many ways (`lab_six.rs`)
//! wait-lab "<text>" [secs]      wait until what the lab says after the text of the
//!                               previous wait-lab contains <text>
//! expect-lab "<text>"           fail unless the lab has said <text>
//! reject-lab "<text>"           fail if the lab has said <text>
//! lab-pages <number> ["<text>" ...]  read the document that came as the so-manyth to a printer of
//!                               the lab, and fail unless each <text> is in what is said about
//!                               it: its language and "3 pages", and a line for each page, as
//!                               `host-pages` says it
//! lab-printed <number> <file>   fail unless that document is this file of the repository, to
//!                               the last byte
//! host-bytes "<path>" <count>   fail unless the guest file is the <count> bytes of a
//!                               file of `lab bytes` (after exit)
//! ```

use std::fs;

use duffos_catalogue::read_date;

use crate::lab::{self, Lab, Offer, Order};
use crate::qemu::network::{ADAPTER_ID, ADAPTERS, Network};
use crate::{Output, Result, disks, lab_printer};

use super::disk::{looked_at, says_all};
use super::expect::Expected;
use super::{Area, Runner, ScriptOptions, Words, packages};

pub(super) const AREA: Area = Area {
    options: &[("network", network), ("adapter", adapter), ("lab", lab_order)],
    steps: &[
        ("cable", cable),
        ("lab", lab_step),
        ("wait-lab", wait_lab),
        ("expect-lab", expect_lab),
        ("reject-lab", reject_lab),
        ("lab-pages", lab_pages),
        ("lab-printed", lab_printed),
        ("host-bytes", host_bytes),
    ],
    check_options,
    check_step,
};

/// What a script says about the network of its machine, beside the adapter.
#[derive(Debug, Default)]
pub struct NetworkOptions {
    kind: NetworkKind,
    /// What the lab is told before the machine starts.
    lab_orders: Vec<Order>,
}

impl NetworkOptions {
    /// Whether the machine is in the lab, which answers.
    pub(super) fn is_lab(&self) -> bool {
        self.kind == NetworkKind::Lab
    }

    /// Gives the web server of the lab these files, before anything else that it is told.
    pub(super) fn serve(&mut self, files: Vec<(String, Vec<u8>)>) {
        self.lab_orders.splice(..0, files.into_iter().map(|(path, bytes)| Order::File(path, bytes)));
    }
}

/// The network of a scenario's machine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum NetworkKind {
    /// No adapter.
    #[default]
    None,
    /// The runner's own network.
    Lab,
    /// The lab, which answers nothing: a cable with nobody at its end.
    Silent,
    /// QEMU's own network, closed.
    User,
}

impl NetworkKind {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "none" => Some(NetworkKind::None),
            "lab" => Some(NetworkKind::Lab),
            "silent" => Some(NetworkKind::Silent),
            "user" => Some(NetworkKind::User),
            _ => None,
        }
    }
}

fn network(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let name = words.text(0)?;
    options.network.kind = NetworkKind::parse(name).ok_or_else(|| format!("unknown network {name:?}"))?;
    Ok(())
}

fn adapter(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let model = words.text(0)?;
    if !ADAPTERS.contains(&model) {
        return Err(format!("unknown network adapter {model:?}").into());
    }
    options.config.network.adapter = model.into();
    Ok(())
}

/// What the words of a step or an option `lab` want. The keys of a catalogue are those that
/// packages are signed with.
fn order_of(words: &Words) -> Result<Order> {
    if words.words.first().is_none_or(|word| word != "catalogue") {
        return Order::parse(&words.words);
    }
    let (folder, date) = (words.text(1)?, words.text(2)?);
    if !folder.starts_with('/') || folder.ends_with('/') {
        return Err(format!("the folder {folder:?} begins with / and does not end with one").into());
    }
    let (mut time, mut makers, mut is_wrong, mut without) = (None, "test-maker", false, Vec::new());
    let mut more = words.words[3..].iter().map(String::as_str);
    while let Some(word) = more.next() {
        match word {
            "wrong-signature" => is_wrong = true,
            "without" => without.push(more.next().ok_or("without which file?")?.to_string()),
            word if word.contains(':') => time = Some(word),
            word => makers = word,
        }
    }
    let text = time.map_or(date.to_string(), |time| format!("{date} {time}"));
    let date = read_date(&text).ok_or_else(|| format!("{text} is no date of a catalogue (2027-01-15 14:30)"))?;
    Ok(Order::Catalogue(Offer { folder: folder.into(), date, secrets: packages::secrets_of(makers)?, is_wrong, without }))
}

fn lab_order(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    match order_of(words)? {
        Order::Connect(..) => Err("there is nothing to connect to before the start".into()),
        order => {
            options.network.lab_orders.push(order);
            Ok(())
        }
    }
}

fn check_options(options: &ScriptOptions) -> Result<()> {
    if !options.network.lab_orders.is_empty() && options.network.kind != NetworkKind::Lab {
        return Err("option lab needs option network lab".into());
    }
    Ok(())
}

fn check_step(options: &ScriptOptions, words: &Words) -> Result<()> {
    match (words.name.as_str(), options.network.kind) {
        ("cable", NetworkKind::None) => Err("cable needs a network (option network)".into()),
        ("cable", _) => Ok(()),
        ("lab", NetworkKind::Lab) => order_of(words).map(drop),
        (_, NetworkKind::Lab) => Ok(()),
        (name, _) => Err(format!("{name} needs option network lab").into()),
    }
}

/// Connects the machine to what the script asks for, and starts the lab if
/// that is it.
pub(super) fn prepare(options: &mut ScriptOptions, output: &Output) -> Result<Option<Lab>> {
    let kind = options.network.kind;
    let mut lab = None;
    options.config.network.network = match kind {
        NetworkKind::None => Network::None,
        NetworkKind::User => Network::User { closed: true },
        NetworkKind::Lab | NetworkKind::Silent => {
            let orders = std::mem::take(&mut options.network.lab_orders);
            let started = lab.insert(Lab::start(orders, kind == NetworkKind::Silent, output.clone())?);
            Network::Lab { port: started.port() }
        }
    };
    Ok(lab)
}

/// The lab this machine is in.
fn lab_of(runner: &mut Runner) -> Result<&mut Lab> {
    runner.lab.as_mut().ok_or_else(|| "this machine is not in the lab (option network lab)".into())
}

fn cable(runner: &mut Runner, words: &Words) -> Result<()> {
    let state = match words.text(0)? {
        "out" => "off",
        "in" => "on",
        other => return Err(format!("the cable is out or in, not {other:?}").into()),
    };
    runner.monitor_quietly(&format!("set_link {ADAPTER_ID} {state}"))
}

fn lab_step(runner: &mut Runner, words: &Words) -> Result<()> {
    let order = order_of(words)?;
    lab_of(runner)?.order(order)
}

fn wait_lab(runner: &mut Runner, words: &Words) -> Result<()> {
    let (text, timeout) = (words.text(0)?, runner.time_to_wait(words, 1, 30)?);
    let expected = Expected::new(text);
    let known = runner.numbers.clone();
    let mut numbers = None;
    let found = lab_of(runner)?.wait(timeout, |said| {
        let found = expected.find(said, &known)?;
        numbers = Some(found.numbers);
        Some(found.place.end)
    });
    runner.numbers.extend(numbers.into_iter().flatten());
    match found {
        true => Ok(()),
        false if runner.vm.has_exited() => {
            Err(format!("timed out waiting for the lab to say {text:?} (QEMU has exited)").into())
        }
        false => Err(format!("timed out waiting for the lab to say {text:?}").into()),
    }
}

fn expect_lab(runner: &mut Runner, words: &Words) -> Result<()> {
    let text = words.text(0)?;
    let said = lab_of(runner)?.said();
    let found = Expected::new(text).find(&said, &runner.numbers);
    runner.numbers.extend(found.ok_or_else(|| format!("the lab has not said {text:?}"))?.numbers);
    Ok(())
}

fn reject_lab(runner: &mut Runner, words: &Words) -> Result<()> {
    let text = words.text(0)?;
    let said = lab_of(runner)?.said();
    if Expected::new(text).is_in(&said, &runner.numbers) {
        Err(format!("the lab has said {text:?}").into())
    } else {
        Ok(())
    }
}

/// The document with this number, of all that the printers of the lab have got.
fn document(runner: &mut Runner, number: usize) -> Result<Vec<u8>> {
    Ok(lab_of(runner)?.printed(number).ok_or_else(|| format!("no printer has got a document {number}"))?)
}

fn lab_printed(runner: &mut Runner, words: &Words) -> Result<()> {
    let (number, file): (usize, &str) = (words.number(0)?, words.text(1)?);
    let (document, wanted) = (document(runner, number)?, fs::read(file).map_err(|error| format!("{file}: {error}"))?);
    if document != wanted {
        let (got, there_are) = (document.len(), wanted.len());
        return Err(format!("document {number} has {got} bytes and is not {file}, which has {there_are}").into());
    }
    Ok(())
}

fn lab_pages(runner: &mut Runner, words: &Words) -> Result<()> {
    let number: usize = words.number(0)?;
    let document = document(runner, number)?;
    let said = lab_printer::read(&document).map_err(|error| format!("document {number}: {error}"))?;
    says_all(runner, "the document", &said, &words.words[1..])
}

fn host_bytes(runner: &mut Runner, words: &Words) -> Result<()> {
    let (path, count): (&str, usize) = (words.text(0)?, words.number(1)?);
    let (disk, partition) = looked_at(runner)?;
    let contents = disks::read_guest_file(disk, partition, path)?;
    let wanted = lab::known_bytes(count);
    if contents != wanted {
        let same = contents.iter().zip(&wanted).take_while(|(a, b)| a == b).count();
        return Err(format!(
            "guest file {path} has {} bytes, of which the first {same} are those of the lab's file of {count} bytes",
            contents.len()
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;

    #[test]
    fn a_machine_has_no_network_unless_the_script_asks_for_one() {
        let (options, _) = parse("sleep 5\n").unwrap();
        assert_eq!(options.network.kind, NetworkKind::None);
        assert_eq!(options.config.network.adapter, "e1000");
        assert!(options.network.lab_orders.is_empty());

        let (options, commands) = parse(
            "option network lab\noption adapter e1000e\noption lab lease 20\noption lab dhcp off\n\
             cable out\nlab dhcp on\nwait-lab \"DHCP: gave\" 20\nexpect-lab \"x\"\nhost-bytes \"/big.bin\" 4096\n",
        )
        .unwrap();
        assert_eq!(options.network.kind, NetworkKind::Lab);
        assert_eq!(options.config.network.adapter, "e1000e");
        assert_eq!(options.network.lab_orders, [Order::Lease(20), Order::Dhcp(false)]);
        assert_eq!(commands.len(), 5);
        for (kind, name) in [(NetworkKind::Silent, "silent"), (NetworkKind::User, "user"), (NetworkKind::None, "none")] {
            assert_eq!(parse(&format!("option network {name}\n")).unwrap().0.network.kind, kind);
        }

        // What is wrong is said before anything is built or started.
        for wrong in [
            "option network wifi\n",
            "option network\n",
            "option adapter ne2000\n",
            // The lab's steps on a machine that is not in the lab.
            "option lab lease 20\n",
            "option network user\noption lab lease 20\n",
            "lab dhcp off\n",
            "option network silent\nwait-lab \"x\"\n",
            "option network user\nexpect-lab \"x\"\n",
            "cable out\n",
            // Steps of the lab that are none.
            "option network lab\nlab dance\n",
            "option network lab\noption lab lease none\n",
            "option network lab\noption lab connect 80 \"hello\"\n",
        ] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
        // A catalogue: who signs it, and what is not in it.
        let line = "option network lab\noption lab catalogue /duffos 2027-01-15 14:30 eve wrong-signature without a.duff without b.duff\n\
                    lab catalogue /duffos 2027-01-16 nobody\n";
        let (options, _) = parse(line).unwrap();
        let [Order::Catalogue(offer)] = options.network.lab_orders.as_slice() else { panic!("{:?}", options.network) };
        assert_eq!((offer.folder.as_str(), offer.date.hour, offer.date.minute), ("/duffos", 14, 30));
        assert_eq!((offer.secrets.as_slice(), offer.is_wrong), (&[[9; 32]][..], true));
        assert_eq!(offer.without, ["a.duff", "b.duff"]);
        for wrong in ["duffos 2027-01-15", "/duffos/ 2027-01-15", "/duffos", "/duffos today", "/duffos 2027-01-15 bruno"] {
            assert!(parse(&format!("option network lab\nlab catalogue {wrong}\n")).is_err(), "{wrong}");
        }
        // A cable can be pulled wherever there is an adapter.
        for network in ["lab", "silent", "user"] {
            assert!(parse(&format!("option network {network}\ncable out\ncable in\n")).is_ok());
        }
    }
}
