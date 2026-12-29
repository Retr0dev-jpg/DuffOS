use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use super::*;

fn rule(text: &str) -> Rule {
    Rule::read(text).unwrap_or_else(|| panic!("{text:?} is a rule"))
}

fn rules(texts: &[&str]) -> Rules {
    Rules(texts.iter().map(|text| rule(text)).collect())
}

fn at(text: &str) -> IpAddress {
    IpAddress::parse(text).unwrap_or_else(|| panic!("{text}"))
}

fn name(text: &str) -> Name {
    Name::read(text).unwrap_or_else(|| panic!("{text}"))
}

/// The computer of these tests is in a usual network at home.
fn networks() -> Vec<Subnet> {
    [("192.168.1.10", 24), ("2001:db8:77::5", 64)].map(|(address, prefix)| Subnet { address: at(address), prefix }).into()
}

/// What the rules say about a place that is written like this: `name`, `name = address`, `address`, each
/// with a port behind it, or `?`.
fn asked(own: &[&str], common: &[&str], place: &str) -> Said {
    let (place, port) = place.rsplit_once(' ').unwrap();
    let port = (port != "?").then(|| port.parse().unwrap());
    let (names, address) = match place.split_once(" = ") {
        Some((names, address)) => (names.split(", ").map(name).collect(), Some(at(address))),
        None => match IpAddress::parse(place) {
            Some(address) => (Vec::new(), Some(address)),
            None => (Vec::from([name(place)]), None),
        },
    };
    let goal = match address {
        Some(address) => Goal::Address { address, names: &names },
        None => Goal::Name(&names[0]),
    };
    let protocol = address.is_some().then_some(Protocol::Tcp);
    judge(&rules(own), &rules(common), Wish { goal, port, protocol }, &networks())
}

/// Every order of the list says the same.
fn says(texts: &[&str], place: &str) -> Said {
    let said = asked(texts, &[], place);
    let backwards: Vec<&str> = texts.iter().rev().copied().collect();
    assert_eq!(asked(&backwards, &[], place), said, "{texts:?} {place}");
    said
}

#[test]
fn a_rule_is_written_as_it_was_read() {
    for text in [
        "allow api.chat.com:443", "allow *.chat.com:web", "allow 203.0.113.7:25", "block tracker.example", "allow internet",
        "block internet", "allow local", "allow 192.168.1.20:80", "allow printer.example:631 local", "allow in 5000 from local",
        "allow in 5000-5010/udp from anywhere", "allow [2001:db8::1]:443", "allow [2001:db8::1]", "allow [::1]:web/tcp",
        "block in from anywhere", "allow in web from local", "allow internet:443/udp", "block *.co.uk local", "allow local:53",
        "allow in 1-65535/udp from local", "allow a_b.example", "allow xn--bcher-kva.example", "allow host", "block x.example:1-1024/tcp",
    ] {
        assert_eq!(rule(text).to_string(), text);
    }
    // What people type is brought into that form.
    for (text, written) in [
        ("  allow   API.Chat.Com.:443  ", "allow api.chat.com:443"),
        ("allow 2001:DB8::1", "allow [2001:db8::1]"),
        ("allow ::ffff:192.168.1.1", "allow 192.168.1.1"),
        ("allow [::ffff:192.168.1.1]:80", "allow 192.168.1.1:80"),
        ("allow x.example:1-65535", "allow x.example"),
        ("allow x.example:80-80", "allow x.example:80"),
        ("allow localhost:80", "allow 127.0.0.1:80"),
        ("allow in 1-65535 from local", "allow in from local"),
    ] {
        assert_eq!(rule(text).to_string(), written, "{text:?}");
    }
}

#[test]
fn what_is_no_rule_is_none() {
    for text in [
        "", "allow", "block", "ALLOW x.example", "permit x.example", "x.example", "allow x.example y.example", "allow x.example local local",
        "allow *", "allow *.com", "allow *.com:443", "allow **.chat.com", "allow a.*.com", "allow *chat.com", "allow *.*.chat.com", "allow .com",
        "allow *.internet", "allow *.1.2.3.4", "allow *.192.168.1.1",
        "allow x.example:", "allow x.example:0", "allow x.example:65536", "allow x.example:-1", "allow x.example:80-", "allow x.example:-80",
        "allow x.example:90-80", "allow x.example:0-80", "allow x.example:080", "allow x.example:+80", "allow x.example:80,443",
        "allow x.example:WEB", "allow x.example:80/icmp", "allow x.example:80/TCP", "allow x.example:80/tcp/udp", "allow x.example/",
        "allow https://x.example", "allow x..example", "allow x example:80", "allow x\u{e9}.example", "allow x.example,", "allow \"x.example\"",
        "allow 1.2.3.4.", "allow 127.1", "allow 0x7f.1", "allow 0x7f000001", "allow 2130706433", "allow 1.2.3.256", "allow 010.0.0.1", "allow 1.2.3.4.5",
        "allow 192.168.1.0/24", "allow [192.168.1.1]:80", "allow [x.example]:80", "allow [2001:db8::1", "allow [2001:db8::1]443", "allow 2001:db8::1:x",
        "allow internet local", "allow local local", "allow 192.168.1.20 local", "allow in", "allow in local", "allow in from", "allow in from home",
        "allow in 5000", "allow in 5000 from", "allow in from local 5000", "allow in 5000 to local", "allow in 0 from local", "allow in x.example from local",
        "allow in 5000 from local anywhere", "allow in from from local", "allow in /udp from local",
    ] {
        assert_eq!(Rule::read(text), None, "{text:?}");
    }
    let mut bad = Vec::new();
    let read = Rules::read(["allow x.example", "alow y.example", "block z.example"], |line| bad.push(line.to_string()));
    assert_eq!((read.lines(), bad), (Vec::from(["allow x.example".to_string(), "block z.example".into()]), Vec::from(["alow y.example".to_string()])));
}

/// What a program can call a server, and what each of these comes to.
#[test]
fn a_name_is_one_or_it_is_refused() {
    let name = |text: &str| Some(Host::Name(Name(text.into())));
    let address = |text: &str| Some(Host::Address(at(text)));
    for (text, expected) in [
        ("api.chat.com", name("api.chat.com")),
        ("API.Chat.COM", name("api.chat.com")),
        ("api.chat.com.", name("api.chat.com")),
        ("api.chat.com..", None),
        (".chat.com", None),
        (" api.chat.com", None),
        ("api.chat.com ", None),
        ("api chat.com", None),
        ("api.chat.com\0.evil.example", None),
        ("api.chat.com\n", None),
        ("api.chat.com:443", None),
        ("*.chat.com", None),
        ("", None),
        (".", None),
        ("b\u{fc}cher.example", None),
        ("xn--bcher-kva.example", name("xn--bcher-kva.example")),
        // An address is one, whoever writes it as one of sixteen bytes.
        ("192.168.1.1", address("192.168.1.1")),
        ("::ffff:192.168.1.1", address("192.168.1.1")),
        ("2001:db8::1", address("2001:db8::1")),
        ("0.0.0.0", address("0.0.0.0")),
        // What other systems take for an address, and what looks like one.
        ("1.2.3.4.", None),
        ("127.1", None),
        ("0x7f.1", None),
        ("0x7f000001", None),
        ("2130706433", None),
        ("017700000001", None),
        ("1.2.3.0x4", None),
        ("a.0x", None),
        ("1.2.3.256", None),
        ("example.1", None),
        // Not a number, however it looks.
        ("1.2.3.4a", name("1.2.3.4a")),
        ("1.2.3.4.example", name("1.2.3.4.example")),
        ("0x7f.example", name("0x7f.example")),
        ("192-168-1-1.example", name("192-168-1-1.example")),
        // This computer, whatever a name server says.
        ("localhost", address("127.0.0.1")),
        ("LocalHost.", address("127.0.0.1")),
        ("api.localhost", address("127.0.0.1")),
        ("localhost.example", name("localhost.example")),
        // The words of the rules.
        ("internet", None),
        ("Internet.", None),
        ("local", None),
        ("in", None),
        ("printer.local", name("printer.local")),
        ("from", name("from")),
    ] {
        assert_eq!(Host::read(text), expected, "{text:?}");
    }
    let longest = format!("{}.example", "a.".repeat(122) + "b");
    assert_eq!(longest.len(), 253);
    assert!(Host::read(&longest).is_some() && Host::read(&format!("a{longest}")).is_none());
}

/// The order in which the rules count, two and two: each line wins against all below it, whichever of them allows.
#[test]
fn the_more_precise_rule_holds() {
    let place = "a.b.chat.com = 203.0.113.7 443";
    let order: [&[&str]; 8] = [
        &["a.b.chat.com:443", "a.b.chat.com:web", "a.b.chat.com:1-500/tcp", "203.0.113.7:443"],
        &["a.b.chat.com", "203.0.113.7", "a.b.chat.com/tcp"],
        &["*.b.chat.com:443", "*.b.chat.com:400-500"],
        &["*.b.chat.com"],
        &["*.chat.com:web"],
        &["*.chat.com"],
        &["internet:443"],
        &["internet"],
    ];
    for (index, stronger) in order.iter().enumerate() {
        for strong in *stronger {
            // Alone each of them says what it says.
            assert_eq!(says(&[&format!("allow {strong}")], place), Said::Yes, "{strong}");
            assert_eq!(says(&[&format!("block {strong}")], place), Said::No, "{strong}");
            for weak in order[index + 1..].iter().copied().flatten() {
                assert_eq!(says(&[&format!("allow {strong}"), &format!("block {weak}")], place), Said::Yes, "{strong} before {weak}");
                assert_eq!(says(&[&format!("block {strong}"), &format!("allow {weak}")], place), Said::No, "{strong} before {weak}");
            }
            // Of two that are equally precise the one that blocks.
            for equal in *stronger {
                assert_eq!(says(&[&format!("allow {strong}"), &format!("block {equal}")], place), Said::No, "{strong} like {equal}");
            }
        }
    }
    // What is about something else says nothing, however precise it is.
    for other in [
        "a.b.chat.com:80", "a.b.chat.com:443/udp", "b.chat.com", "x.a.b.chat.com", "203.0.113.8", "*.a.b.chat.com", "*.b.chat.com:80", "*.hat.com",
        "local", "internet:80", "a.b.chat.com local", "in from anywhere", "in 443 from anywhere",
    ] {
        assert_eq!(says(&[&format!("block {other}")], place), Said::Nothing, "{other}");
        assert_eq!(says(&[&format!("block {other}"), "allow internet"], place), Said::Yes, "{other}");
    }
}

#[test]
fn all_below_a_name_is_not_the_name_itself() {
    for (place, expected) in [
        ("api.chat.com 443", Said::Yes),
        ("a.b.c.chat.com 443", Said::Yes),
        ("chat.com 443", Said::Nothing),
        ("evilchat.com 443", Said::Nothing),
        ("api.chat.com.evil.example 443", Said::Nothing),
        ("chat.com.example 443", Said::Nothing),
    ] {
        assert_eq!(says(&["allow *.chat.com"], place), expected, "{place}");
    }
}

/// Whoever owns a name can have it lead anywhere, also into the home of the user.
#[test]
fn a_name_that_leads_home_is_not_what_was_allowed() {
    for (texts, place, expected) in [
        (&["allow evil.example"][..], "evil.example = 203.0.113.7 80", Said::Yes),
        (&["allow evil.example"], "evil.example = 192.168.1.1 80", Said::Nothing),
        (&["allow evil.example"], "evil.example = 127.0.0.1 80", Said::Nothing),
        (&["allow evil.example"], "evil.example = 169.254.169.254 80", Said::Nothing),
        (&["allow evil.example"], "evil.example = fe80::1 80", Said::Nothing),
        (&["allow evil.example"], "evil.example = ::1 80", Said::Nothing),
        (&["allow evil.example"], "evil.example = ::ffff:192.168.1.1 80", Said::Nothing),
        (&["allow evil.example"], "evil.example = 64:ff9b::192.168.1.1 80", Said::Nothing),
        (&["allow evil.example"], "evil.example = 2001:db8:77::1 80", Said::Nothing),
        (&["allow *.evil.example", "allow internet"], "a.evil.example = 192.168.1.1 80", Said::Nothing),
        // Who was allowed the home gets there by a name as well.
        (&["allow evil.example", "allow local"], "evil.example = 192.168.1.1 80", Said::Yes),
        (&["allow evil.example", "allow 192.168.1.1:80"], "evil.example = 192.168.1.1 80", Said::Yes),
        // A device at home, and nothing but that: should the name lead elsewhere, that is something else.
        (&["allow printer.example:631 local"], "printer.example = 192.168.1.20 631", Said::Yes),
        (&["allow printer.example:631 local"], "printer.example = 192.168.1.20 80", Said::Nothing),
        (&["allow printer.example:631 local"], "printer.example = 203.0.113.7 631", Said::Nothing),
        (&["allow *.my.example local"], "nas.my.example = 192.168.1.20 80", Said::Yes),
        // It can be looked up, or nobody would know where it leads.
        (&["allow printer.example:631 local"], "printer.example 631", Said::Yes),
        (&["allow printer.example:631 local", "block internet"], "printer.example 631", Said::Yes),
        // What is blocked is blocked wherever it leads, and what is blocked at home only there.
        (&["block evil.example", "allow local"], "evil.example = 192.168.1.1 80", Said::No),
        (&["block evil.example local", "allow local"], "evil.example = 192.168.1.1 80", Said::No),
        (&["block evil.example local", "allow evil.example"], "evil.example = 203.0.113.7 80", Said::Yes),
        (&["block evil.example local", "allow evil.example"], "evil.example 80", Said::Yes),
        (&["block evil.example local"], "evil.example 80", Said::Nothing),
    ] {
        assert_eq!(says(texts, place), expected, "{texts:?} {place}");
    }
}

/// Over a gateway a server of four bytes has other addresses beside its own. What is forbidden at one of them is so at all, and
/// what is allowed only at the one that was named: about the others the user is asked.
#[test]
fn what_is_forbidden_has_no_other_way_in() {
    for (texts, place, expected) in [
        (&["block 203.0.113.7", "allow internet"][..], "203.0.113.7 80", Said::No),
        (&["block 203.0.113.7", "allow internet"], "::ffff:203.0.113.7 80", Said::No),
        (&["block 203.0.113.7", "allow internet"], "64:ff9b::203.0.113.7 80", Said::No),
        (&["block 203.0.113.7", "allow internet"], "2002:cb00:7107::1 80", Said::No),
        (&["block 203.0.113.7:80", "allow internet"], "64:ff9b::203.0.113.7 443", Said::Yes),
        (&["block 203.0.113.7", "allow internet"], "64:ff9b::203.0.113.8 80", Said::Yes),
        (&["block 203.0.113.7", "allow a.example"], "a.example = 64:ff9b::203.0.113.7 80", Said::No),
        (&["block 192.168.1.1", "allow local"], "64:ff9b::192.168.1.1 80", Said::No),
        (&["block 192.168.1.1", "allow local"], "2002:c0a8:101::1 80", Said::No),
        (&["block [64:ff9b::203.0.113.7]", "allow internet"], "203.0.113.7 80", Said::No),
        // One machine behind such a gateway is not the gateway.
        (&["block [2002:cb00:7107::1]", "allow internet"], "203.0.113.7 80", Said::Yes),
        (&["allow 203.0.113.7"], "::ffff:203.0.113.7 80", Said::Yes),
        (&["allow 203.0.113.7"], "64:ff9b::203.0.113.7 80", Said::Nothing),
        (&["allow 192.168.1.1"], "2002:c0a8:101::1 80", Said::Nothing),
        // A yes for the same address is as precise, and the no holds.
        (&["block 203.0.113.7", "allow [64:ff9b::203.0.113.7]"], "64:ff9b::203.0.113.7 80", Said::No),
    ] {
        assert_eq!(says(texts, place), expected, "{texts:?} {place}");
    }
}

#[test]
fn the_internet_is_not_the_home() {
    for (place, internet) in [
        ("203.0.113.7 80", true),
        ("2606:4700::1111 80", true),
        ("::ffff:203.0.113.7 80", true),
        ("192.168.1.1 80", false),
        ("::ffff:192.168.1.1 80", false),
        ("10.0.0.1 80", false),
        ("127.0.0.1 80", false),
        ("255.255.255.255 80", false),
        ("192.168.1.255 80", false),
        ("224.0.0.251 5353", false),
        ("239.255.255.250 1900", false),
        ("ff02::fb 5353", false),
        ("240.0.0.1 80", false),
    ] {
        let (yes, no) = if internet { ("allow internet", "allow local") } else { ("allow local", "allow internet") };
        assert_eq!(says(&[yes], place), Said::Yes, "{place}");
        assert_eq!(says(&[no], place), Said::Nothing, "{place}");
        assert_eq!(says(&[yes, &format!("block {}", no.strip_prefix("allow ").unwrap())], place), Said::Yes, "{place}");
    }
    // An address that stands for none is no place to go to, whatever the rules say.
    for place in ["0.0.0.0 80", ":: 80", "::ffff:0.0.0.0 80", "evil.example = 0.0.0.0 80"] {
        assert_eq!(says(&["allow local", "allow internet", "allow 0.0.0.0", "allow evil.example"], place), Said::No, "{place}");
    }
}

#[test]
fn the_first_and_the_last_port() {
    let all = ["allow x.example", "allow internet"];
    assert_eq!(says(&all, "x.example = 203.0.113.7 0"), Said::No);
    assert_eq!(says(&all, "x.example 0"), Said::No);
    assert_eq!(says(&["block x.example:65535"], "x.example = 203.0.113.7 65535"), Said::No);
    assert_eq!(says(&["block x.example:65535"], "x.example = 203.0.113.7 65534"), Said::Nothing);
    assert_eq!(says(&["allow x.example:2-65535"], "x.example = 203.0.113.7 1"), Said::Nothing);
    assert_eq!(says(&["allow x.example:1-2"], "x.example = 203.0.113.7 1"), Said::Yes);
}

/// `web` is the two ports, and no row from one to the other.
#[test]
fn web_is_two_ports() {
    for (port, expected) in [(79, false), (80, true), (81, false), (442, false), (443, true), (444, false), (8080, false)] {
        let expected = if expected { Said::Yes } else { Said::Nothing };
        assert_eq!(says(&["allow *.chat.com:web"], &format!("a.chat.com = 203.0.113.7 {port}")), expected, "{port}");
    }
}

/// A question for a name says that name to somebody. So it is judged like the connection behind it, as far as that is
/// known.
#[test]
fn a_name_is_judged_before_anybody_is_asked_for_it() {
    for (texts, place, expected) in [
        (&["allow api.chat.com:443"][..], "api.chat.com 443", Said::Yes),
        (&["allow api.chat.com:443"], "api.chat.com 80", Said::Nothing),
        (&["allow api.chat.com:443"], "secret.of.somebody.example 443", Said::Nothing),
        (&["block internet"], "secret.of.somebody.example ?", Said::No),
        (&["allow internet"], "secret.of.somebody.example ?", Said::Yes),
        (&["allow local"], "secret.of.somebody.example ?", Said::Nothing),
        (&["block local"], "secret.of.somebody.example ?", Said::Nothing),
        // Without a port: is there one that it may?
        (&["allow api.chat.com:443"], "api.chat.com ?", Said::Yes),
        (&["block api.chat.com:443"], "api.chat.com ?", Said::Nothing),
        (&["block api.chat.com"], "api.chat.com ?", Said::No),
        (&["block api.chat.com", "allow api.chat.com:443"], "api.chat.com ?", Said::Yes),
        (&["block api.chat.com", "allow *.chat.com:443"], "api.chat.com ?", Said::No),
        (&["allow api.chat.com:443", "block api.chat.com:1-1000"], "api.chat.com ?", Said::Nothing),
        (&["allow api.chat.com:443", "block api.chat.com:1-65534"], "api.chat.com ?", Said::Nothing),
        (&["block api.chat.com:1-65534", "block api.chat.com:65535"], "api.chat.com ?", Said::No),
        (&["block api.chat.com/tcp"], "api.chat.com ?", Said::Nothing),
        (&["block api.chat.com/tcp", "block api.chat.com/udp"], "api.chat.com ?", Said::No),
        (&["block api.chat.com/tcp", "allow api.chat.com/udp"], "api.chat.com 443", Said::Yes),
        (&["allow 203.0.113.7"], "api.chat.com ?", Said::Nothing),
    ] {
        assert_eq!(says(texts, place), expected, "{texts:?} {place}");
    }
}

/// Many names can lie on one address, and the program was given it for each of them.
#[test]
fn a_no_to_one_name_of_an_address_is_a_no() {
    let place = "api.chat.com, tracker.example = 203.0.113.7 443";
    for (texts, expected) in [
        (&["allow api.chat.com:443"][..], Said::Yes),
        (&["block tracker.example"], Said::No),
        (&["allow api.chat.com:443", "block tracker.example"], Said::No),
        (&["allow other.example"], Said::Nothing),
        (&["allow internet"], Said::Yes),
        (&["block 203.0.113.7", "allow api.chat.com"], Said::No),
        (&["block 203.0.113.7", "allow api.chat.com:443"], Said::No),
        (&["block 203.0.113.7", "allow api.chat.com:443", "allow tracker.example:443"], Said::Yes),
    ] {
        assert_eq!(says(texts, place), expected, "{texts:?}");
    }
}

#[test]
fn the_user_and_the_administrator_judge_by_themselves() {
    let place = "api.chat.com = 203.0.113.7 443";
    let (yes, no, nothing) = (Said::Yes, Said::No, Said::Nothing);
    for (own, common, expected) in [
        (&[][..], &[][..], nothing),
        (&["allow internet"], &[], yes),
        (&[], &["allow internet"], yes),
        (&["block internet"], &["allow api.chat.com:443"], no),
        (&["allow api.chat.com:443"], &["block internet"], no),
        (&["allow internet"], &["allow internet"], yes),
        // The more precise rule of the one is nothing to the other.
        (&["allow api.chat.com:443", "block internet"], &["allow internet"], yes),
        (&["allow api.chat.com:443"], &["block *.chat.com"], no),
        (&["block api.chat.com:80"], &["allow api.chat.com:443"], yes),
    ] {
        assert_eq!(asked(own, common, place), expected, "{own:?} {common:?}");
        assert_eq!(asked(common, own, place), expected, "{own:?} {common:?}");
    }
    // A port that both allow is one that it may, and not one that each of them allows another of.
    assert_eq!(asked(&["allow x.example:443"], &["block x.example:443"], "x.example ?"), nothing);
    assert_eq!(asked(&["allow x.example:443"], &["block x.example"], "x.example ?"), no);
    assert_eq!(asked(&["allow x.example:443"], &["block x.example:80"], "x.example ?"), yes);
    // Whoever is started by somebody may what both may.
    for (own, starter, expected) in [(yes, yes, yes), (yes, nothing, nothing), (nothing, yes, nothing), (yes, no, no), (nothing, no, no), (nothing, nothing, nothing)] {
        assert_eq!(own.and(starter), expected);
    }
}

#[test]
fn who_may_come_in() {
    let (yes, no, nothing) = (Said::Yes, Said::No, Said::Nothing);
    for (texts, local, internet) in [
        (&[][..], nothing, nothing),
        (&["allow in 5000 from local"], yes, nothing),
        (&["allow in 5000 from anywhere"], yes, yes),
        (&["block in 5000 from anywhere"], no, no),
        (&["block in 5000 from local"], no, nothing),
        (&["allow in from local"], yes, nothing),
        (&["allow in 4000-6000 from anywhere"], yes, yes),
        (&["allow in 5000/udp from anywhere"], nothing, nothing),
        (&["allow in 5001 from anywhere"], nothing, nothing),
        // The way out is something else.
        (&["allow local", "allow internet", "allow 192.168.1.20:5000"], nothing, nothing),
        // A port is more precise than none, and then the own network than anybody.
        (&["allow in 5000 from local", "block in from anywhere"], yes, no),
        (&["allow in 5000 from anywhere", "block in from local"], yes, yes),
        (&["allow in 5000 from local", "block in 5000 from anywhere"], yes, no),
        (&["block in 5000 from local", "allow in 5000 from anywhere"], no, yes),
        (&["allow in 5000 from anywhere", "block in 5000-5001 from anywhere"], no, no),
        (&["allow in from local", "block in from anywhere"], yes, no),
    ] {
        let expected = Entrance { local, internet };
        let of = |texts: &[&str]| judge_entrance(&rules(texts), &Rules::default(), 5000, Protocol::Tcp);
        assert_eq!(of(texts), expected, "{texts:?}");
        assert_eq!(of(&texts.iter().rev().copied().collect::<Vec<_>>()), expected, "{texts:?}");
        assert_eq!(judge_entrance(&Rules::default(), &rules(texts), 5000, Protocol::Tcp), expected, "{texts:?}");
    }
    // The user opens nothing that an administrator has closed.
    let of = |own: &str, common: &str| judge_entrance(&rules(&[own]), &rules(&[common]), 5000, Protocol::Tcp);
    assert_eq!(of("allow in 5000 from anywhere", "block in from anywhere"), Entrance { local: no, internet: no });
    assert_eq!(of("allow in 5000 from anywhere", "allow in from local"), Entrance { local: yes, internet: yes });
    // Asked is who has not had an answer yet. "Only from my home network" is one, and so is a no.
    for (local, internet, is_unsaid) in
        [(nothing, nothing, true), (yes, nothing, false), (yes, yes, false), (no, no, false), (no, nothing, false), (nothing, no, true), (nothing, yes, false)]
    {
        assert_eq!(Entrance { local, internet }.is_unsaid(), is_unsaid, "{local:?} {internet:?}");
    }
    assert_eq!(Entrance { local: yes, internet: nothing }.open(), Open { local: true, internet: false });
    let (own, starter) = (Entrance { local: yes, internet: yes }, Entrance { local: yes, internet: nothing });
    assert_eq!(own.and(starter), starter);
    let refused = Entrance { local: nothing, internet: no };
    assert_eq!(starter.or(refused), Entrance { local: yes, internet: no });
}

/// With the answer the question is answered: whoever was asked is not asked the same again.
#[test]
fn an_answer_is_the_end_of_the_question() {
    let home = |text: &str| Some(at(text));
    for (host, address, port, is_local, this, all, no) in [
        ("api.chat.com", None, Some(443), false, "allow api.chat.com:443", "allow internet", "block api.chat.com:443"),
        ("api.chat.com", None, None, false, "allow api.chat.com", "allow internet", "block api.chat.com"),
        ("api.chat.com", home("192.168.1.1"), Some(80), true, "allow api.chat.com:80 local", "allow local", "block api.chat.com:80 local"),
        ("203.0.113.7", None, Some(25), false, "allow 203.0.113.7:25", "allow internet", "block 203.0.113.7:25"),
        ("::ffff:192.168.1.20", None, Some(80), true, "allow 192.168.1.20:80", "allow local", "block 192.168.1.20:80"),
        ("2001:db8::1", None, Some(443), false, "allow [2001:db8::1]:443", "allow internet", "block [2001:db8::1]:443"),
        ("localhost", None, Some(80), true, "allow 127.0.0.1:80", "allow local", "block 127.0.0.1:80"),
    ] {
        let asked = Asked::new(Host::read(host).unwrap(), address, port, &networks());
        assert_eq!((asked.is_local, asked.is_for_many), (is_local, false), "{host}");
        for (choice, expected, said) in [(Choice::This, this, Said::Yes), (Choice::All, all, Said::Yes), (Choice::No, no, Said::No)] {
            let rule = asked.rule(choice);
            assert_eq!(rule.to_string(), expected);
            assert_eq!(Rule::read(expected), Some(rule.clone()));
            let mut rules = Rules::default();
            rules.say(rule).unwrap();
            let names: Vec<Name> = match &asked.host {
                Host::Name(name) => Vec::from([name.clone()]),
                Host::Address(_) => Vec::new(),
            };
            let goal = match (&asked.host, address) {
                (Host::Address(address), _) => Goal::Address { address: *address, names: &names },
                (Host::Name(_), Some(address)) => Goal::Address { address, names: &names },
                (Host::Name(name), None) => Goal::Name(name),
            };
            for (own, common) in [(&rules, &Rules::default()), (&Rules::default(), &rules)] {
                assert_eq!(judge(own, common, Wish { goal, port, protocol: None }, &networks()), said, "{host} {choice:?}");
            }
        }
    }
    for (choice, text, local, internet) in [
        (Choice::This, "allow in 5000/tcp from local", Said::Yes, Said::Nothing),
        (Choice::All, "allow in 5000/tcp from anywhere", Said::Yes, Said::Yes),
        (Choice::No, "block in 5000/tcp from anywhere", Said::No, Said::No),
    ] {
        let rule = for_entrance(5000, Protocol::Tcp, choice);
        assert_eq!(rule.to_string(), text);
        let entrance = judge_entrance(&Rules(Vec::from([rule])), &Rules::default(), 5000, Protocol::Tcp);
        assert_eq!(entrance, Entrance { local, internet });
        assert!(!entrance.is_unsaid());
    }
}

/// Whoever is asked is told when it is more than one machine that hears the program.
#[test]
fn an_address_can_be_that_of_many() {
    for (host, address, is_local, is_for_many) in [
        ("255.255.255.255", None, true, true),
        ("192.168.1.255", None, true, true),
        ("::ffff:192.168.1.255", None, true, true),
        ("224.0.0.251", None, true, true),
        ("ff02::fb", None, true, true),
        ("all.example", Some("192.168.1.255"), true, true),
        ("all.example", None, false, false),
        // The same number in a network that this computer is not in, and one on the Internet.
        ("192.168.2.255", None, true, false),
        ("203.0.113.255", None, false, false),
        ("192.168.1.20", None, true, false),
    ] {
        let asked = Asked::new(Host::read(host).unwrap(), address.map(at), Some(137), &networks());
        assert_eq!((asked.is_local, asked.is_for_many), (is_local, is_for_many), "{host} {address:?}");
    }
}

/// The same for the way in, whatever the user and an administrator have said before: who was asked is not asked again, and
/// what he has said holds.
#[test]
fn an_answer_about_the_way_in_is_the_end_of_that_question() {
    let mut all = Vec::from([String::new()]);
    for verb in ["allow", "block"] {
        for ports in ["", " 5000", " 5000/tcp", " 5000/udp", " 1-6000"] {
            all.extend(["local", "anywhere"].map(|from| format!("{verb} in{ports} from {from}")));
        }
    }
    let of = |texts: [&String; 2]| rules(&texts.map(String::as_str).into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>());
    let mut open = 0;
    for (one, two) in all.iter().flat_map(|one| all.iter().map(move |two| (one, two))) {
        for common in &all {
            let (own, common) = (of([one, two]), of([common, &all[0]]));
            if !judge_entrance(&own, &common, 5000, Protocol::Tcp).is_unsaid() {
                continue;
            }
            open += 1;
            for choice in [Choice::This, Choice::All, Choice::No] {
                let mut own = own.clone();
                own.say(for_entrance(5000, Protocol::Tcp, choice)).unwrap();
                let after = judge_entrance(&own, &common, 5000, Protocol::Tcp);
                let what = format!("{:?} and {:?}", own.lines(), common.lines());
                assert!(!after.is_unsaid(), "{what}: {after:?}");
                assert_eq!(after.open().local, choice != Choice::No, "{what}");
                assert!(choice == Choice::All || !after.open().internet, "{what}");
            }
        }
    }
    assert!(open > 100, "{open}");
}

/// Rules, places and answers of chance: what holds does not depend on the order, what is written is read again, and an
/// answer to a question that is still open is one.
#[test]
fn whatever_the_rules_are_an_answer_holds() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut chance = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 20) as usize % below
    };
    let servers = [
        "a.b.example", "b.example", "c.b.example", "*.b.example", "*.a.b.example", "203.0.113.7", "192.168.1.1", "[2001:db8::1]", "internet", "local", "in",
    ];
    let behind = ["", "", ":80", ":443", ":web", ":70-90", ":1-79", ":81-65535", "/tcp", ":80/udp"];
    let names = [name("a.b.example"), name("c.b.example")];
    let addresses = ["203.0.113.7", "192.168.1.1", "2001:db8::1", "8.8.8.8"].map(at);
    let mut open = 0;
    for _ in 0..30_000 {
        let mut some = || {
            let count = chance(5);
            let texts = (0..count).map(|_| {
                let verb = ["allow", "block"][chance(2)];
                let server = servers[chance(servers.len())];
                let behind = behind[chance(behind.len())];
                let word = [" local", ""][chance(2)];
                match server {
                    "in" => format!("{verb} in 80 from anywhere"),
                    _ if server.ends_with("b.example") => format!("{verb} {server}{behind}{word}"),
                    _ => format!("{verb} {server}{behind}"),
                }
            });
            let rules = Rules(texts.map(|text| rule(&text)).collect());
            let lines = rules.lines();
            assert_eq!(Rules::read(lines.iter().map(String::as_str), |line| panic!("{line}")), rules);
            rules
        };
        let (own, common) = (some(), some());
        let address = (chance(3) > 0).then(|| addresses[chance(addresses.len())]);
        let known = &names[..if address.is_some() { chance(3) } else { 1 }];
        let port = (chance(4) > 0 || address.is_some()).then(|| [80, 443, 22][chance(3)]);
        let protocol = address.map(|_| [Protocol::Tcp, Protocol::Udp][chance(2)]);
        let goal = match address {
            Some(address) => Goal::Address { address, names: known },
            None => Goal::Name(&names[0]),
        };
        let wish = Wish { goal, port, protocol };
        let said = judge(&own, &common, wish, &networks());
        let backwards = Rules(own.0.iter().rev().cloned().collect());
        assert_eq!(judge(&backwards, &common, wish, &networks()), said);
        assert_eq!(judge(&common, &own, wish, &networks()), said);
        if said != Said::Nothing {
            continue;
        }
        open += 1;
        let host = known.first().map_or_else(|| Host::Address(address.unwrap()), |name| Host::Name(name.clone()));
        let asked = Asked::new(host, address, port, &networks());
        for (choice, expected) in [(Choice::This, Said::Yes), (Choice::All, Said::Yes), (Choice::No, Said::No)] {
            let mut own = own.clone();
            own.say(asked.rule(choice)).unwrap();
            let after = judge(&own, &common, wish, &networks());
            // Of two names for one address a no to the first is one to the address, and a yes one as well.
            assert_eq!(after, expected, "{:?} and {:?} with {} for {wish:?}", own.lines(), common.lines(), asked.rule(choice));
        }
    }
    assert!(open > 5000, "{open}");
}

#[test]
fn something_is_said_about_the_same_only_once() {
    let mut all = Rules::default();
    for text in ["allow x.example:443", "allow internet", "block x.example:443", "block x.example:443", "allow x.example"] {
        all.say(rule(text)).unwrap();
    }
    // It stands where it stood, for whoever has the list before him.
    assert_eq!(all.lines(), ["block x.example:443", "allow internet", "allow x.example"]);
    assert_eq!(all.about(&rule("allow x.example:443").about), Some(false));
    assert_eq!(all.about(&rule("allow x.example:80").about), None);
    all.forget(&rule("allow x.example:443").about);
    assert_eq!(all.lines(), ["allow internet", "allow x.example"]);
    // Two lines that somebody has typed in: the one that blocks counts, as it does for the judge.
    assert_eq!(rules(&["allow x.example", "block x.example"]).about(&rule("allow x.example").about), Some(false));
}

/// The registry takes every list there can be, and gives the same back.
#[test]
fn there_is_an_end_to_the_rules() {
    use duffos_registry::Value;
    let check = |rules: &Rules| {
        let value = Value::List(rules.lines());
        assert_eq!(value.check(), Ok(()));
        assert_eq!(Value::parse(&value.to_string()), Ok(value));
    };
    let mut all = Rules::default();
    let mut count = 0;
    while all.say(rule(&format!("allow [2001:db8::{count:x}]:443"))).is_ok() {
        count += 1;
    }
    assert_eq!(count, MOST_RULES);
    check(&all);
    // What is there already can still be said otherwise.
    all.say(rule("block [2001:db8::0]:443")).unwrap();
    assert_eq!((all.all().len(), all.say(rule("allow internet"))), (MOST_RULES, Err(NoRoom)));

    let mut all = Rules::default();
    let long = |number: u32| format!("allow a{number}.{}.example:443", "b".repeat(60));
    while all.say(rule(&long(count as u32))).is_ok() {
        count += 1;
    }
    assert!(all.all().len() < MOST_RULES && all.lines().join(", ").len() <= MOST_BYTES);
    assert!(all.lines().join(", ").len() > MOST_BYTES - 100);
    check(&all);
    // The longest name there is has no room beside its port, and the answer holds until the program ends.
    let longest = rule(&("allow ".to_string() + &"a.".repeat(122) + "b.example:50000/udp local"));
    let mut now = Rules::default();
    assert_eq!(now.say(longest.clone()), Err(NoRoom));
    now.say_for_now(longest.clone());
    assert_eq!(now.all(), [longest]);
    // There is an end to that as well. What was allowed goes first, for about that the user is only asked again.
    now.say_for_now(rule("block tracker.example"));
    for count in 0..1000 {
        now.say_for_now(rule(&format!("allow a{count}.example")));
        now.say_for_now(rule(&format!("allow a{count}.example")));
        assert!(now.all().len() <= MOST_RULES);
    }
    assert_eq!((now.all().len(), now.about(&rule("allow tracker.example").about)), (MOST_RULES, Some(false)));
    assert_eq!((now.about(&rule("allow a999.example").about), now.about(&rule("allow a0.example").about)), (Some(true), None));
}

/// Two lists are made one, as with a program whose next version has replaced two others. What was refused is what may
/// not get lost.
#[test]
fn of_two_lists_the_refusals_come_first() {
    let mut full = Rules::default();
    while full.say(rule(&format!("allow a{}.example", full.all().len()))).is_ok() {}
    let other = rules(&["allow b.example", "block tracker.example", "block a7.example"]);
    for both in [full.clone().with(&other), other.with(&full)] {
        assert_eq!(both.all().len(), MOST_RULES);
        for blocked in ["tracker.example", "a7.example"] {
            assert_eq!(both.about(&rule(&format!("allow {blocked}")).about), Some(false), "{blocked}");
        }
    }
}

#[test]
fn the_servers_of_a_note_are_read() {
    let line = "api.chat.com, *.chat.com:443,  203.0.113.7:25 , Files.Chat.Com.:web/tcp,";
    let reaches = Reaches::parse(line).unwrap();
    assert_eq!(reaches.to_string(), "api.chat.com, *.chat.com:443, 203.0.113.7:25, files.chat.com:web/tcp");
    assert_eq!(reaches.shown().collect::<Vec<_>>(), ["api.chat.com", "*.chat.com:443", "203.0.113.7:25", "files.chat.com:web/tcp"]);
    assert_eq!(Reaches::read(Some(line)), reaches);
    assert!(Reaches::parse("").unwrap().is_empty() && Reaches::read(None).is_empty());
    for (text, expected) in [
        ("*", BadReach::All("*")),
        ("*:443", BadReach::All("*:443")),
        ("*.com", BadReach::All("*.com")),
        ("*.com:443", BadReach::All("*.com:443")),
        ("internet", BadReach::All("internet")),
        ("internet:443", BadReach::All("internet:443")),
        ("local", BadReach::Local("local")),
        ("192.168.1.1", BadReach::Local("192.168.1.1")),
        ("[fe80::1]:80", BadReach::Local("[fe80::1]:80")),
        ("::ffff:10.0.0.1", BadReach::Local("::ffff:10.0.0.1")),
        ("localhost", BadReach::Local("localhost")),
        ("255.255.255.255", BadReach::Local("255.255.255.255")),
        ("printer.example local", BadReach::Unknown("printer.example local")),
        ("https://chat.com", BadReach::Unknown("https://chat.com")),
        ("chat.com:0", BadReach::Unknown("chat.com:0")),
        ("127.1", BadReach::Unknown("127.1")),
        ("in 5000 from local", BadReach::Unknown("in 5000 from local")),
    ] {
        assert_eq!(Reaches::parse(&format!("a.example, {text}")), Err(expected.clone()));
        assert!(expected.to_string().starts_with(&format!("\"{text}\" is ")), "{expected}");
        // A system that runs leaves it out, and goes on.
        assert_eq!(Reaches::read(Some(&format!("a.example, {text}, b.example"))).to_string(), "a.example, b.example");
    }
    let many = (0..20).map(|number| format!("a{number}.example")).collect::<Vec<_>>().join(", ");
    assert_eq!(Reaches::parse(&many), Err(BadReach::TooMany));
    assert_eq!(Reaches::read(Some(&many)).shown().count(), MOST_REACHES);
    assert_eq!(Reaches::read(Some(&many)).first(2).to_string(), "a0.example, a1.example");
    assert_eq!(Reaches::read(Some("a.example, a.example")).to_string(), "a.example");
}

#[test]
fn a_newer_version_asks_for_what_is_new() {
    let reaches = |line: &str| Reaches::parse(line).unwrap();
    for (now, had, said, new) in [
        ("a.example:443", "", &[][..], "a.example:443"),
        ("a.example:443", "a.example:443", &[], ""),
        ("a.example:443", "a.example", &[], ""),
        ("a.example", "a.example:443", &[], "a.example"),
        ("x.chat.com:443", "*.chat.com:web", &[], ""),
        ("x.chat.com:444", "*.chat.com:web", &[], "x.chat.com:444"),
        ("*.x.chat.com", "*.chat.com", &[], ""),
        ("*.chat.com", "x.chat.com", &[], "*.chat.com"),
        ("chat.com", "*.chat.com", &[], "chat.com"),
        // What an administrator has said already, either way.
        ("a.example:443, b.example", "", &["block a.example"], "b.example"),
        ("a.example:443, b.example", "", &["allow a.example:443"], "b.example"),
        ("a.example, 203.0.113.7", "", &["block internet"], ""),
        // A no to a part of it is still the more precise one.
        ("a.example", "", &["block a.example:80"], "a.example"),
        ("*.chat.com", "", &["block tracker.chat.com"], "*.chat.com"),
        ("a.example", "", &["block a.example local", "allow in from local"], "a.example"),
        // One to a part of more than that is not: this server would be more precise, and would open what was refused.
        ("x.chat.com", "", &["block *.chat.com:443"], ""),
        ("x.chat.com:80, x.chat.com:443", "", &["block *.chat.com:443"], "x.chat.com:80"),
        ("a.example, 203.0.113.7, b.example:443", "", &["block internet:80"], "b.example:443"),
        ("*.x.chat.com:web", "", &["block *.chat.com:400-500/tcp"], ""),
        ("a.example/tcp, b.example", "", &["block internet/udp"], "a.example/tcp"),
        ("a.example", "", &["block local:80", "block *.a.example:80"], "a.example"),
    ] {
        let said = rules(said);
        let found = reaches(now).beyond(&reaches(had), &said);
        assert_eq!(found.to_string(), new, "{now} after {had}, {said:?}");
        // With a yes to them nothing that was refused is allowed.
        let after = found.allowed(&said);
        assert_eq!(after.all().len(), said.all().len() + found.shown().count());
        for host in ["a.example", "b.example", "x.chat.com", "y.x.chat.com", "tracker.chat.com", "203.0.113.7"].map(|host| Host::read(host).unwrap()) {
            for (port, protocol) in [80, 443, 450, 8443].into_iter().flat_map(|port| [(port, Protocol::Tcp), (port, Protocol::Udp)]) {
                let goal = match &host {
                    Host::Name(name) => Goal::Name(name),
                    Host::Address(address) => Goal::Address { address: *address, names: &[] },
                };
                let judge = |rules| judge(rules, &Rules::default(), Wish { goal, port: Some(port), protocol: Some(protocol) }, &networks());
                assert!(judge(&said) != Said::No || judge(&after) == Said::No, "{host}:{port} after {now}, {said:?}");
            }
        }
    }
    let mut full = Rules::default();
    while full.say(rule(&format!("block a{}.example", full.all().len()))).is_ok() {}
    assert_eq!(reaches("new.example").allowed(&full), full);
}

#[test]
fn a_port_says_what_it_is_commonly_for() {
    assert_eq!(port_shown(443), "443 (web, encrypted)");
    assert_eq!(port_shown(5000), "5000");
}

/// What was kept out, allowed in Settings: it gets through then, whatever the user had said about just that before.
#[test]
fn what_was_kept_out_can_be_allowed_afterwards() {
    let (server, home) = (at("203.0.113.7"), at("192.168.1.1"));
    let asked = |host: &str, address: Option<IpAddress>, port| Asked::new(Host::read(host).unwrap(), address, port, &networks());
    let judged = |own: &Rules, asked: &Asked| asked.judged(own, &Rules::default(), None, &networks());
    let is = |own: &mut Rules, asked: &Asked| {
        assert_ne!(judged(own, asked), Said::Yes, "{own:?}");
        own.allow(asked).unwrap();
        assert_eq!(judged(own, asked), Said::Yes, "{own:?}");
    };
    let to_server = asked("a.example", Some(server), Some(443));
    // Nothing was said; all of the Internet was refused; it was, by its name, by its address, by some of its ports.
    for before in [
        &[][..], &["block internet"], &["block a.example"], &["block a.example:443"], &["block 203.0.113.7:web", "block a.example:443/tcp"],
        &["block *.example.com", "block a.example:400-500"],
    ] {
        is(&mut rules(before), &to_server);
    }
    // What is less precise stays, and so does what is about something else.
    let mut own = rules(&["block internet", "block a.example", "block a.example:443", "block b.example:443", "block a.example:80"]);
    is(&mut own, &to_server);
    assert_eq!(own.lines(), ["block internet", "block a.example", "allow a.example:443", "block b.example:443", "block a.example:80"]);
    // Of a rule that is about more than that the rest goes on to hold: "allow internet" would open it otherwise.
    for (before, port, after) in [
        ("block a.example:web", 443, "allow a.example:443, block a.example:80"),
        ("block a.example:web", 80, "allow a.example:80, block a.example:443"),
        ("block a.example:400-500/tcp", 443, "allow a.example:443, block a.example:400-442/tcp, block a.example:444-500/tcp"),
        ("block 203.0.113.7:443-500", 443, "allow a.example:443, block 203.0.113.7:444-500"),
        ("block a.example:400-443", 443, "allow a.example:443, block a.example:400-442"),
        ("block a.example:65000-65535", 65535, "allow a.example:65535, block a.example:65000-65534"),
        ("block a.example:443/udp", 443, "allow a.example:443"),
    ] {
        let mut own = rules(&["allow internet", before]);
        own.allow(&asked("a.example", Some(server), Some(port))).unwrap();
        assert_eq!(own.lines().join(", "), format!("allow internet, {after}"));
        let other = asked("a.example", Some(server), Some(if port == 80 { 443 } else { 80 }));
        assert_eq!(judged(&own, &other), if before.ends_with("web") { Said::No } else { Said::Yes }, "{before}");
    }
    // Where there is no room for that, everything stays as it was.
    let lines: Vec<String> = (0..63).map(|count| format!("allow b{count}.example")).chain([String::from("block a.example:400-500")]).collect();
    let mut full = rules(&lines.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!((full.allow(&to_server), full.lines()), (Err(NoRoom), lines));
    // Before anybody knows where the name leads, and without a port.
    is(&mut rules(&["block a.example", "block a.example:25"]), &asked("a.example", None, None));
    // A name that leads home is allowed there, and only there.
    let mut own = rules(&["block a.example:80", "block 192.168.1.1:80"]);
    is(&mut own, &asked("a.example", Some(home), Some(80)));
    assert_eq!(own.lines(), ["allow a.example:80 local"]);
    is(&mut rules(&["block local"]), &asked("192.168.1.1", None, Some(80)));

    // The way in.
    let open = |own: &Rules| judge_entrance(own, &Rules::default(), 5000, Protocol::Tcp).open();
    for before in [&[][..], &["block in 5000 from local"], &["block in 5000-5010 from local", "block in from anywhere"]] {
        let mut own = rules(before);
        own.allow_entrance(5000, Protocol::Tcp, Choice::This).unwrap();
        assert_eq!(open(&own), Open { local: true, internet: false }, "{before:?}");
        own.allow_entrance(5000, Protocol::Tcp, Choice::All).unwrap();
        assert_eq!(open(&own), Open::EVERYBODY, "{before:?}");
    }
    let mut own = rules(&["block in 5000/tcp from anywhere", "block in 5000/udp from local"]);
    own.allow_entrance(5000, Protocol::Tcp, Choice::This).unwrap();
    assert_eq!(own.lines(), ["block in 5000/tcp from anywhere", "block in 5000/udp from local", "allow in 5000/tcp from local"]);
    // The other ports of the same rule stay closed, and this one to datagrams.
    let mut own = rules(&["allow in from anywhere", "block in 4999-5001 from local"]);
    own.allow_entrance(5000, Protocol::Tcp, Choice::This).unwrap();
    let left = ["allow in 5000/tcp from local", "block in 4999 from local", "block in 5001 from local", "block in 5000/udp from local"];
    assert_eq!((&own.lines()[0], &own.lines()[1..]), (&String::from("allow in from anywhere"), &left.map(String::from)[..]));
}

/// What the user writes down in Settings while a program runs that he has said something about "until it ends".
#[test]
fn what_is_allowed_later_counts_for_a_program_that_runs() {
    let to = |host: &str, port| Asked::new(Host::read(host).unwrap(), Some(at("203.0.113.7")), Some(port), &networks());
    let says = |holds: &Holds, asked: &Asked| {
        let Host::Name(name) = &asked.host else { panic!() };
        let goal = Goal::Address { address: at("203.0.113.7"), names: core::slice::from_ref(name) };
        holds.judge(Wish { goal, port: asked.port, protocol: Some(Protocol::Tcp) }, &networks())
    };
    let (chat, mail) = (to("chat.example", 443), to("mail.example", 25));
    let mut holds = Holds::default();
    holds.take(rules(&["allow b.example"]), Rules::default());
    holds.say_for_now(chat.rule(Choice::No));
    holds.say_for_now(mail.rule(Choice::This));
    assert_eq!((says(&holds, &chat), says(&holds, &mail)), (Said::No, Said::Yes));
    // Something else is written down, and then all of the Internet: the no is the more precise one, and it stays.
    holds.take(rules(&["allow b.example", "allow c.example"]), Rules::default());
    assert_eq!(says(&holds, &chat), Said::No);
    holds.take(rules(&["allow internet"]), Rules::default());
    assert_eq!((says(&holds, &chat), says(&holds, &to("d.example", 1))), (Said::No, Said::Yes));
    // Now just that. It does not come back when the yes goes again.
    let mut own = rules(&["allow internet"]);
    own.allow(&chat).unwrap();
    holds.take(own, Rules::default());
    assert_eq!(says(&holds, &chat), Said::Yes);
    holds.take(Rules::default(), Rules::default());
    assert_eq!(says(&holds, &chat), Said::Nothing);
    // What an administrator allows is no word of the user's, and a no of either is one.
    holds.say_for_now(chat.rule(Choice::No));
    holds.take(Rules::default(), rules(&["allow chat.example:443"]));
    assert_eq!(says(&holds, &chat), Said::No);
    holds.take(rules(&["block internet"]), Rules::default());
    assert_eq!(says(&holds, &mail), Said::No);
    // With a more precise yes than the no was, that one is open and the others are not.
    holds.begin_anew();
    assert!(!holds.has_some_for_now());
    holds.say_for_now(Asked { port: None, ..chat.clone() }.rule(Choice::No));
    holds.take(rules(&["allow chat.example:443"]), Rules::default());
    assert_eq!((says(&holds, &chat), says(&holds, &to("chat.example", 80))), (Said::Yes, Said::No));
    assert!(holds.has_some_for_now());

    // The way in: no to everybody, then yes to the home, then to everybody.
    let open = |holds: &Holds| holds.judge_entrance(5000, Protocol::Tcp).open();
    let mut holds = Holds::default();
    holds.say_for_now(for_entrance(5000, Protocol::Tcp, Choice::No));
    assert_eq!(open(&holds), Open::default());
    holds.take(rules(&["allow in 5000/tcp from local"]), Rules::default());
    assert_eq!(open(&holds), Open { local: true, internet: false });
    assert!(!holds.judge_entrance(5000, Protocol::Tcp).is_unsaid());
    holds.take(rules(&["allow in 5000/tcp from anywhere"]), Rules::default());
    assert_eq!(open(&holds), Open::EVERYBODY);
}

#[test]
fn a_server_is_read_as_it_is_typed() {
    let typed = |text: &str| Rule::typed(text, true).map(|rule| rule.to_string());
    for (text, says) in [
        (" API.Chat.example ", "allow api.chat.example"),
        ("https://Chat.example/page?x=a b#c", "allow chat.example"),
        ("http://chat.example:8080", "allow chat.example:8080"),
        ("*.chat.example:443", "allow *.chat.example:443"),
        ("203.0.113.7:web", "allow 203.0.113.7:web"),
        ("printer.example local", "allow printer.example local"),
        ("[2001:db8::1]:443", "allow [2001:db8::1]:443"),
    ] {
        assert_eq!(typed(text).as_deref(), Some(says), "{text:?}");
    }
    // Neither is who may come in: that is not what the user was asked for.
    for text in ["", "https://", "no server", "*", "*.com", "a.example:0", "https://user@chat.example/", "in 5000 from anywhere", "in from local"] {
        assert_eq!(typed(text), None, "{text:?}");
    }
    assert_eq!(Rule::typed("a.example", false).unwrap().to_string(), "block a.example");
}

/// Whoever closes a door has not said that the program may use the network.
#[test]
fn only_a_yes_needs_a_permission() {
    for (text, needs) in [
        ("allow a.example", Some(Word::Network)),
        ("allow local", Some(Word::Network)),
        ("allow in 5000 from local", Some(Word::NetworkListen)),
        ("block a.example", None),
        ("block internet", None),
        ("block in 5000 from local", None),
    ] {
        assert_eq!(rule(text).needs(), needs, "{text}");
    }
}

#[test]
fn a_switch_goes_back_to_the_question_where_that_is_enough() {
    let about = rule("allow internet").about;
    let turned = |own: &[&str], common: &[&str], on, unsaid| {
        let (mut own, common) = (rules(own), rules(common));
        own.turn(&common, &about, on, unsaid).unwrap();
        (own.lines().join(", "), stand_of(&own, &common, &about))
    };
    let is = |text: &str, stand| (String::from(text), stand);
    let asked = Some(false);
    assert_eq!(turned(&[], &[], true, asked), is("allow internet", Stand::Yes));
    assert_eq!(turned(&["allow internet"], &[], false, asked), is("", Stand::Open));
    assert_eq!(turned(&["block internet"], &[], true, asked), is("allow internet", Stand::Yes));
    // An administrator has allowed it, and so the user has to say no.
    assert_eq!(turned(&[], &["allow internet"], false, asked), is("block internet", Stand::No));
    assert_eq!(turned(&["block internet"], &["allow internet"], true, asked), is("", Stand::Yes));
    // One that comes with the system may as long as nobody says no.
    assert_eq!(turned(&["allow a.example"], &[], false, Some(true)), is("allow a.example, block internet", Stand::No));
    assert_eq!(turned(&["block internet"], &[], true, Some(true)), is("", Stand::Open));
    // A rule in a list stays there, on or off.
    assert_eq!(turned(&["allow internet"], &[], false, None), is("block internet", Stand::No));
    assert_eq!(turned(&["block internet"], &[], true, None), is("allow internet", Stand::Yes));
    assert_eq!(stand_of(&rules(&["allow internet"]), &rules(&["block internet"]), &about), Stand::NoForAll);
}

#[test]
fn a_maker_is_told_what_is_wrong_with_a_note() {
    let wrong = |asks, reaches| check_note(asks, reaches).err();
    assert_eq!(wrong(None, None), None);
    assert_eq!(wrong(Some("network, documents"), Some("api.chat.example, *.chat.example:443")), None);
    for (asks, reaches, says) in [
        (Some("netwrok"), None, "\"netwrok\""),
        (Some("documents"), Some("api.chat.example"), "does not ask for the network"),
        (None, Some("api.chat.example"), "does not ask for the network"),
        (Some("network"), Some("api.chat.example, *"), "\"*\" is no server but all there are"),
        (Some("network"), Some("192.168.1.1"), "is in the network of whoever uses the program"),
        (Some("network"), Some("https://api.chat.example"), "is no server"),
    ] {
        let said = wrong(asks, reaches).unwrap_or_default();
        assert!(said.contains(says), "{asks:?}, {reaches:?}: {said}");
    }
}
