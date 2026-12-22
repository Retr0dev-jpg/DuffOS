//! The network adapter of a virtual machine and what its cable leads to.

use crate::Result;

/// The network part of a machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Networking {
    /// What the adapter is connected to, if the machine has one.
    pub network: Network,
    /// The model of the adapter, by a name of [`ADAPTERS`].
    pub adapter: String,
}

impl Default for Networking {
    fn default() -> Self {
        Self {
            network: Network::None,
            adapter: ADAPTERS[0].into(),
        }
    }
}

/// The network of a virtual machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// The machine has no network adapter.
    None,
    /// QEMU's own network: a DHCP server gives 10.0.2.15, the gateway is
    /// 10.0.2.2 and answers a ping. `closed` keeps the machine from the
    /// host and from the internet; otherwise it reaches both through the
    /// host's network.
    User { closed: bool },
    /// The other end of the cable is a program that listens on this port
    /// of the host and takes the frames: the lab of the scenarios.
    Lab { port: u16 },
}

/// The network adapters a machine can have, by the name QEMU has for
/// them. DuffOS has a driver for the first five.
pub const ADAPTERS: &[&str] = &["e1000", "e1000e", "e1000-82545em", "igb", "rtl8139", "pcnet", "virtio-net-pci"];
/// The names QEMU knows the adapter and its network by: `set_link` takes
/// the first.
pub const ADAPTER_ID: &str = "nic0";
const NETWORK_ID: &str = "net0";
/// The address of the adapter: the one QEMU gives its first adapter, said
/// here so that the logs of every run name the same.
pub const ADAPTER_MAC: &str = "52:54:00:12:34:56";

impl Networking {
    /// QEMU's options for the network of a machine.
    pub(super) fn arguments(&self) -> Result<Vec<String>> {
        let backend = match self.network {
            Network::None => return Ok(vec!["-net".into(), "none".into()]),
            Network::User { closed } => format!("user,id={NETWORK_ID}{}", if closed { ",restrict=on" } else { "" }),
            Network::Lab { port } => format!("socket,id={NETWORK_ID},connect=127.0.0.1:{port}"),
        };
        let adapter = self.adapter.as_str();
        if !ADAPTERS.contains(&adapter) {
            return Err(format!("unknown network adapter {adapter:?} (use one of: {})", ADAPTERS.join(", ")).into());
        }
        // "romfile=": the firmware gets no driver for the adapter. It has
        // nothing to start from there, and QEMU then needs no file with such
        // a driver, which not every package of QEMU brings along.
        Ok(vec![
            "-netdev".into(),
            backend,
            "-device".into(),
            format!("{adapter},netdev={NETWORK_ID},id={ADAPTER_ID},mac={ADAPTER_MAC},romfile="),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_network_of_a_machine_as_qemu_is_told() {
        let arguments = |network: Network, adapter: &str| {
            Networking { network, adapter: adapter.into() }.arguments()
        };
        assert_eq!(arguments(Network::None, "e1000").unwrap(), ["-net", "none"]);
        assert_eq!(
            arguments(Network::Lab { port: 40123 }, "e1000").unwrap(),
            [
                "-netdev",
                "socket,id=net0,connect=127.0.0.1:40123",
                "-device",
                "e1000,netdev=net0,id=nic0,mac=52:54:00:12:34:56,romfile="
            ]
        );
        assert_eq!(
            arguments(Network::User { closed: true }, "e1000e").unwrap(),
            [
                "-netdev",
                "user,id=net0,restrict=on",
                "-device",
                "e1000e,netdev=net0,id=nic0,mac=52:54:00:12:34:56,romfile="
            ]
        );
        assert_eq!(arguments(Network::User { closed: false }, "e1000e").unwrap()[1], "user,id=net0");
        assert!(arguments(Network::User { closed: true }, "ne2000").is_err());
    }
}
