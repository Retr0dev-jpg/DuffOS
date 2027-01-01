# The network

**Code:** `kernel/src/net/`, `crates/net/`, `kernel/src/drivers/`, `crates/tls/`, `DuffOS-Apps/settings/src/pages/network.rs`

DuffOS reaches a network over a cable, through an Ethernet adapter of Intel or Realtek. **There is no Wi-Fi.** Plug the cable in:
address and time come by themselves. Which program may go where is the matter of the [firewall](firewall.md).

![The page "Network" of Settings](../pictures/network-settings.png)

## Is it connected?

Rest the pointer on the sign beside the clock in the taskbar: it says how the network stands. A click opens the page *Network* of Settings.
At the prompt, `ipconfig` shows the same, and `ping`, `nslookup`, `arp`, `netstat` and `curl` help you to look further (see [Command
Prompt](command-prompt.md#network)).

If it does not work:

1. Look whether the sign says that the cable is out. Without a cable the address is given up; with the cable back it is asked for again.
2. Look whether your adapter is in the [table below](#which-adapters-work). If it is named and not used, Settings, `ipconfig` and the log
   say why. Without any adapter the log says `No network adapter found; the network is not used`; everything else works as usual.
3. Press **Renew** on the page *Network*, or type `ipconfig /renew`.
4. Read [the log](log.md) with `dmesg`. A good start looks like this:

```
[  OK  ] Found network adapter at 00:02.0 (Intel 82574L Gigabit Ethernet [8086:10d3], MAC 52:54:00:12:34:56)
[  OK  ] Started network adapter (64 receive and 64 transmit descriptors, interrupts by MSI)
[ INFO ] Network link is up (1000 Mb/s, full duplex)
[  OK  ] Got an address from DHCP (10.77.0.50/24 from 10.77.0.1, lease 2 h; gateway 10.77.0.1; DNS 10.77.0.1)
[  OK  ] Set the clock from the network (10.77.0.1: 2026-12-10 20:41:07 UTC; zone +01:00 by the clock of the computer)
```

## Settings

To set an address by hand, switch off *Address from a DHCP server* on the page *Network*, fill in the fields and press **Apply**. It is used
at once. The keys in the [registry](registry.md), which count at once as well:

| Key | What it holds | If nothing is set |
|-----|---------------|---------------------|
| `system/network/address` | `automatic`, or the address of the computer | `automatic` |
| `system/network/mask` | the mask of an address set by hand | `255.255.255.0` |
| `system/network/gateway` | its gateway, or `none` | `none` |
| `system/network/dns` | its name server, or `none` | `none` |
| `system/network/computer name` | the name the DHCP server is told: letters, digits and `-`, 63 at most | `duffos` |
| `system/network/ipv6` | `yes` or `no` | `yes` |
| `system/network/time from the network` | `yes` or `no` | `yes` |
| `system/network/time server` | a name or an address, or `automatic` | `automatic` |
| `system/network/time zone` | `automatic`, a place such as `Rome`, or a fixed distance from UTC such as `+01:00` | `automatic` |

## The time

The time comes from the time server that you set, else from the one the DHCP server names, else from `pool.ntp.org`. It is asked for again
every six hours, or every five minutes as long as nobody answers.

Choose your time zone by a place on the page *Date and time* (see [Settings](settings.md#date-time-and-summer-time)).

* **With a place**, summer time comes and goes by itself. The rules are part of DuffOS: if a country changes its own, you need a newer
  version.
* ***Automatic*** takes the clock of the computer to show the time of your place, and knows no summer time. Use it in a virtual machine that
  has no network and takes its clock from the computer around it.
* **Windows on the same computer** changes the clock of the computer twice a year. *Install DuffOS* notes that down when it finds Windows
  (`system/clock/hardware = local`), and DuffOS then takes the clock as it is.

## IPv6

If your router offers it, the computer has an address of IPv6 beside the other one. There is nothing to set: programs try the
new address of a server first and the old one after two seconds.

* In front of a port, and in a web address, write such an address in square brackets: `curl http://[2001:db8::7]/`.
* **Nobody on the Internet gets to the computer by it**: the [firewall](firewall.md) answers nobody there.
* The address does not contain the number of your adapter, and is another one in every other network. In the same network it stays the same.
* If `ping` says "this network has no way to an address of that kind", the router offers none.
* A router that gives out addresses only by DHCPv6 is named in the log, and the old addresses are used.
* `reg set system/network/ipv6 = no` switches it off at once.

**It was never tried in a real network with IPv6.**

## Secure addresses (HTTPS)

`https://` addresses work with TLS 1.3 and 1.2. If the certificate of a server is wrong, the connection is refused, and the program says why;
there is no way around that. The clock has to be right to the day.

DuffOS trusts about 120 authorities, those of the browser Firefox. To trust a server of your own or of a company as well, put its
certificate into `/System/Certificates`, as a file with the ending `.der`; `readme.txt` there says how.

* **Most of the cryptography was never audited by anybody.**
* A certificate that was taken back before its time is not noticed.
* The list of the authorities gets newer only with a newer DuffOS.

## Which adapters work

**No real adapter was ever tried**, only those that QEMU and VMware imitate. The log says so when it finds an untried one.

| Driver | Tried, in an emulator | Written for, never tried |
|--------|-------------------------|-----------------------------------------------|
| `e1000` | Intel 82540EM, 82545EM, 82574L | Intel 82571, 82572, 82573, 82574LA, 82583V; 82577, 82578, 82579, I217, I218, I219 in the chipset of a PC |
| `igb` | Intel 82576 | Intel 82576NS, 82580, I350, I210, I211; I225 and I226 (2.5 Gb/s) |
| `realtek` | Realtek RTL8139C+ | Realtek RTL810xE, RTL8111, RTL8168, Killer E2500B and E2600; RTL8125 and Killer E3000 (2.5 Gb/s) |

With several adapters, the first one with a cable in it is used. Not supported are Wi-Fi, adapters on the USB, those of other makers,
virtio, VMware's own (`vmxnet3`), and an RTL8139 older than the C+.

## What it does not do

There is no proxy, no shared folders and no browser. Only one adapter is used at a time.

For programs of your own see [The network in the SDK](../sdk/network.md); how it works inside is in [Network](../internals/network.md).
`/docs/network.txt` in DuffOS has much of this page.
