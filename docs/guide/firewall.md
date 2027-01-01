# Firewall

**No program goes on the network behind your back.** The first time a program that you have brought to
the computer wants to reach a server, it waits, and DuffOS asks you: "Chat wants to connect to
`api.chat.com`, port 443 (web, encrypted)". It asks before any name server hears of it, because a name alone
can carry something out.

| Answer | What it allows |
|---|---|
| *Only this server* | this one, at this port. About the next one you are asked |
| *All of the Internet* | every server there is, but not the devices at home |
| *No*, which is what Enter and Escape do | nothing. After three times *No* the program is not asked about any more until you start it again |

With *Only until it ends* ticked, the answer is forgotten with the program; otherwise it is remembered.

* **The devices in your own network are not part of the Internet.** The router, a printer or another computer is
  asked about by itself. So it is when a name on the Internet leads to one of them, which is how a web address
  can try to get at a router, and the question says so.
* **If a program has another one do it**, both have to be allowed: `curl`, started by Chat, reaches what Chat may.
* **What belongs to DuffOS and its samples** is not asked about, but stands in the lists like any other
  program and can be blocked. The address of the computer, names and the time are the system's own.
* A program can say which servers it uses. The Installer and *Programs and Updates* show them, and you allow them
  with the program. About any other server you are asked.
* A program that was allowed the network by an earlier version of DuffOS is asked about its servers like any other.

**Nobody gets in before you say so.** When a program wants others to connect to it, a game with somebody in the
same house for example, DuffOS asks: *Only from my home network*, *From anywhere*, or *No*. After a *No* the
program goes on, and nobody can reach it. The home network is the one the computer is in, and the private ones behind the
same router; other customers of your provider are not in it.

**At home or in public.** The first time it matters, that is when a program waits for others, DuffOS asks whether the
network you are in is at home. In a public one, as in a hotel, nobody can connect to the computer, whatever
you have allowed at home, and it answers nobody who looks for it: no ping, and not even that a port is closed.
A network that nobody has said anything about counts as public. DuffOS knows a network by its router. On a computer with
several users an administrator says what it is.

**Settings, page *Firewall*,** has three lists. *Programs*: who uses the network, how much each has sent and received
since the start, and its rules, each with a switch; a server can be typed in as well (`api.example.com`, or
`*.example.com` for all that belongs to it). *Connections*: who is connected with whom at this moment; *End* cuts one
off. *Kept out*: what the firewall did not let through lately; *Allow* lets it through from then on. What is changed there
holds at once, for a program that runs too, and what it has open and may not have any more ends.

![The page "Firewall" of Settings: where a program may go, each server with a switch](../pictures/firewall-rules.png)

![What the firewall has kept out, with a button that allows it](../pictures/firewall-kept-out.png)

(The programs in the first picture are made up for the scenarios.)

**Three modes**, above the lists. *You are asked about new servers* is the usual one. *Only what was allowed gets out*
asks nothing and refuses the rest. *Nothing gets out or in* is as if the cable were pulled out; the sign
in the taskbar shows it, and a click on it leads back here.

On a computer with [users](users.md) everybody has rules of his own. An administrator can write some for everybody, and
what is blocked there nobody can open for himself. The mode, too, takes an administrator.

At the prompt `firewall` shows the same lists; `firewall mode ask`, `allowed` or `blocked` changes the mode, and
`firewall network home` or `public` says what the network is.

**The rules** lie in the registry beside the permissions of a program, in the value `reaches`, one text for each. Where
two of them do not agree the more precise one counts, and between equally precise ones the one that blocks.

| Rule | What it says |
|---|---|
| `allow api.chat.com:443` | this server, at this port |
| `allow *.chat.com:web` | all below `chat.com`, at the ports 80 and 443 |
| `block tracker.example` | not this one, at no port, wherever its name leads |
| `allow internet`, `allow local` | everything on the Internet; all devices at home |
| `allow printer.example:631 local` | this name although it leads to a device at home |
| `allow in 5000 from local` | others at home may connect at this port |
| `allow in 5000-5010/udp from anywhere` | anybody may send datagrams to these ports |

What to know before relying on it:

* **It sees where a program goes, and not what it says there.** Whoever is allowed a server can send it everything that
  the program may read.
* A program that finds its servers in a way of its own shows a number in place of a name. Several names can lie on one
  address; if one of them is blocked, the address is.
* "Web, encrypted" is what a port is commonly for. Nothing keeps a program to it.
* Whoever imitates the hardware address of the router at home passes for the network at home.
* A program with the permission `usb` could drive an adapter by itself, past all of this.
* The log says that a program was refused or allowed something, and never which server that was about, because every
  program can read the log. The rules, the networks and the lists are for programs of the system alone.
