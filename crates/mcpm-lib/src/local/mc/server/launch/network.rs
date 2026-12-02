//! Point-in-time OS observations of local TCP listeners and their reported owners.

use std::net::{IpAddr, SocketAddr};

use anyhow::{Context, Result};
use netstat2::{AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState};
use thiserror::Error;

/// IPv4 and IPv6 TCP listeners from one OS enumeration. Queries do not rescan the host.
pub struct TcpListeners {
    listeners: Vec<(SocketAddr, Option<u32>)>,
}

impl TcpListeners {
    /// Takes a blocking snapshot. An enumeration error invalidates the entire snapshot.
    pub fn read() -> Result<Self> {
        let sockets = netstat2::iterate_sockets_info(
            AddressFamilyFlags::IPV4 | AddressFamilyFlags::IPV6,
            ProtocolFlags::TCP,
        )
        .context("cannot enumerate TCP listeners")?;
        let mut listeners = Vec::new();
        for socket in sockets {
            let socket = socket.context("cannot inspect TCP listener ownership")?;
            if let ProtocolSocketInfo::Tcp(tcp) = socket.protocol_socket_info
                && tcp.state == TcpState::Listen
            {
                listeners.push((
                    SocketAddr::new(tcp.local_addr, tcp.local_port),
                    exclusive_owner(&socket.associated_pids),
                ));
            }
        }
        listeners.sort_unstable();
        listeners.dedup();
        Ok(Self { listeners })
    }

    /// Returns the local endpoints of sockets exclusively attributed to `pid`, sorted and deduplicated.
    pub fn owned_by(&self, pid: u32) -> impl Iterator<Item = SocketAddr> + '_ {
        self.listeners
            .iter()
            .filter_map(move |&(address, owner)| (owner == Some(pid)).then_some(address))
    }

    /// Filters those owned listeners by local port.
    pub fn owned_on_port(&self, pid: u32, port: u16) -> impl Iterator<Item = SocketAddr> + '_ {
        self.owned_by(pid)
            .filter(move |address| address.port() == port)
    }

    /// Filters those owned listeners by any target, including matching wildcard bindings.
    pub fn owned_matching<'a>(
        &'a self,
        pid: u32,
        targets: &'a [SocketAddr],
    ) -> impl Iterator<Item = SocketAddr> + 'a {
        self.owned_by(pid)
            .filter(move |&local| targets.iter().any(|&target| matches_target(local, target)))
    }

    /// Requires at least one match and rejects any matching listener not exclusively owned by `pid`.
    /// Unlike [`Self::owned_matching`], this fails closed on conflicting or missing ownership.
    pub fn verify_owner(&self, target: SocketAddr, pid: u32) -> Result<(), ListenerOwnershipError> {
        let mut found = false;
        for &(local, owner) in &self.listeners {
            if matches_target(local, target) {
                if owner != Some(pid) {
                    return Err(ListenerOwnershipError::NotExclusive);
                }
                found = true;
            }
        }
        if !found {
            return Err(ListenerOwnershipError::NotListening);
        }
        Ok(())
    }
}

/// Reasons a target address cannot be attributed exclusively to a process.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ListenerOwnershipError {
    #[error("matching TCP listener is not exclusively owned by this process")]
    NotExclusive,
    #[error("this process does not yet own a matching TCP listener")]
    NotListening,
}

fn exclusive_owner(pids: &[u32]) -> Option<u32> {
    let (&first, rest) = pids.split_first()?;
    rest.iter().all(|&pid| pid == first).then_some(first)
}

fn matches_target(local: SocketAddr, target: SocketAddr) -> bool {
    let (local_ip, target_ip) = (local.ip(), target.ip());
    let (local_canonical, target_canonical) = (local_ip.to_canonical(), target_ip.to_canonical());
    local.port() == target.port()
        && (local_canonical == target_canonical
            || matches!(local_canonical, IpAddr::V6(ip) if ip.is_unspecified())
            || (matches!(local_canonical, IpAddr::V4(ip) if ip.is_unspecified())
                && target_canonical.is_ipv4())
            // Darwin reports IPv4 sockets on dual-stack Java listeners as ::127.0.0.1.
            || matches!((local_ip, target_canonical),
                (IpAddr::V6(local), IpAddr::V4(target)) if local.to_ipv4() == Some(target)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_ownership_checks_every_matching_listener_including_wildcards() -> Result<()> {
        let target = "127.0.0.1:25575".parse()?;
        let dual_stack = "[::127.0.0.1]:25575".parse()?;
        let mut snapshot = TcpListeners {
            listeners: vec![(dual_stack, exclusive_owner(&[42, 42]))],
        };
        assert_eq!(snapshot.verify_owner(target, 42), Ok(()));
        let unrelated = "127.0.0.2:25575".parse()?;
        assert_eq!(
            snapshot.verify_owner(unrelated, 42),
            Err(ListenerOwnershipError::NotListening)
        );

        let wildcard = "0.0.0.0:25575".parse()?;
        for pids in [&[][..], &[42, 43], &[43]] {
            snapshot.listeners.insert(0, (wildcard, exclusive_owner(pids)));
            assert_eq!(
                snapshot.verify_owner(target, 42),
                Err(ListenerOwnershipError::NotExclusive)
            );
            assert!(snapshot.owned_matching(42, &[target]).eq([dual_stack]));
            snapshot.listeners.remove(0);
        }

        let target_v6 = "[::1]:25575".parse()?;
        let wildcard_v6 = "[::]:25575".parse()?;
        let v4_only = TcpListeners {
            listeners: vec![(wildcard, Some(42))],
        };
        assert_eq!(v4_only.verify_owner(target, 42), Ok(()));
        assert_eq!(
            v4_only.verify_owner(target_v6, 42),
            Err(ListenerOwnershipError::NotListening)
        );
        assert!(v4_only.owned_matching(42, &[target_v6]).next().is_none());

        let v6_any = TcpListeners {
            listeners: vec![(wildcard_v6, Some(42))],
        };
        assert_eq!(v6_any.verify_owner(target, 42), Ok(()));
        assert_eq!(v6_any.verify_owner(target_v6, 42), Ok(()));
        Ok(())
    }
}
