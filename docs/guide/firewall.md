# Firewall

**Code:** `crates/permits/src/reach.rs`, `crates/net/src/firewall.rs`, `kernel/src/rights/`, `crates/guard/`, `DuffOS-Apps/settings/src/pages/firewall.rs`

No program that you brought to the computer uses the network before you say so, and nobody gets in from outside. This page says what you are
asked, and how you change an answer.

## When a program wants to reach a server

The program waits, and DuffOS asks you: "Chat wants to connect to `api.chat.com`, port 443 (web, encrypted)".

| Answer | What it allows |
|---|---|
| *Only this server* | this one, at this port. About the next one you are asked |
| *All of the Internet* | every server there, but not the devices in your own network |
| *No*, which is what Enter and Escape do | nothing. After three times *No* you are not asked any more until you start the program again |

The answer is remembered. Tick *Only until it ends* if it is to be forgotten with the program.

* **The devices in your own network**, such as the router or a printer, are asked about by themselves, also when a name on the Internet leads
  to one of them. The question says so; say *No* if you did not expect it.
* **If a program has another one do it**, such as `curl`, both have to be allowed.
* **A program can name its servers.** The Installer shows them, and you allow them with the program.
* **What belongs to DuffOS, and its samples**, is not asked about. You can block it like any other program.

## When somebody wants to get in

If a program wants others to connect to it, such as a game with somebody in the same house, DuffOS asks: *Only from my home network*, *From
anywhere*, or *No*. After a *No* the program goes on, and nobody can reach it.

**At home or in public.** The first time it matters, DuffOS asks whether the network you are in is at home. In a public one nobody
can connect to the computer, whatever you have allowed at home, and it answers no ping. Until somebody has said that a network is at
home, it counts as public. With several users an administrator says it.

## Changing your mind

The page *Firewall* of Settings has three lists. What you change there holds at once.

* *Programs*: who uses the network, how much each has sent and received since the start, and its rules, each with a switch. You can type in a
  server as well, such as `api.example.com`, or `*.example.com` for all that belongs to it.
* *Connections*: who is connected with whom now. *End* cuts one off.
* *Kept out*: what was not let through lately. *Allow* lets it through from then on.

![The page "Firewall" of Settings: where a program may go, each server with a switch](../pictures/firewall-rules.png)

![What the firewall has kept out, with a button that allows it](../pictures/firewall-kept-out.png)

Above the lists is what happens where you have said nothing:

| Mode | At the prompt | What it does |
|---|---|---|
| *You are asked about new servers* | `firewall mode ask` | the usual one |
| *Only what was allowed gets out* | `firewall mode allowed` | asks nothing and refuses the rest |
| *Nothing gets out or in* | `firewall mode blocked` | as if the cable were pulled out; the sign in the taskbar shows it |

*Answer pings at home*, on the page *Network*, says whether other devices at home can ping the computer.

With [users](users.md) everybody has their own rules. An administrator can write some for everybody, which nobody else can loosen,
and only an administrator can change the mode.

At the prompt, `firewall` shows how things stand, and `firewall programs`, `connections` and `kept` show the lists. `firewall end <number>`
ends a connection; `firewall network home` or `public` says what the network is.

## The rules as text

They lie in the [registry](registry.md) with the permissions of a program, in the value `reaches`. A program can have 64. The more precise rule counts, and
between equally precise ones the one that blocks.

| Rule | What it says |
|---|---|
| `allow api.chat.com:443` | this server, at this port |
| `allow *.chat.com:web` | all below `chat.com`, at the ports 80 and 443 |
| `block tracker.example` | not this one, at no port, wherever its name leads |
| `allow internet`, `allow local` | everything on the Internet; all devices at home |
| `allow printer.example:631 local` | this name although it leads to a device at home |
| `allow in 5000 from local` | others at home may connect at this port |
| `allow in 5000-5010/udp from anywhere` | anybody may send datagrams to these ports |

A rule about a name holds for its addresses of IPv4 and [IPv6](network.md#ipv6).

## What it cannot do

* **It sees where a program goes, not what it says there.** Whoever is allowed a server can send it everything that the program may read.
* "Web, encrypted" is what a port is commonly for. Nothing keeps a program to it.
* A program that looks up its servers in a way of its own shows a number in place of a name. Several names can share one address; if you
  block one of them, the address is blocked.
* DuffOS knows a network by the hardware address of its router. Whoever imitates that of yours passes for your home.
* A program with the permission `usb` could drive a network adapter by itself, past all of this.
* The log says that a program was refused or allowed something, but not which server, because every program can read the log.
