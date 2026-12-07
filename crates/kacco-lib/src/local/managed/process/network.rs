//! Point-in-time OS observations of local TCP listeners and their reported owners.

use std::{
    collections::HashSet,
    net::{IpAddr, SocketAddr},
};

use anyhow::{Context, Result};
use netstat2::{AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState};
use thiserror::Error;

/// IPv4 and IPv6 TCP listeners from one OS enumeration. Queries do not rescan the host.
pub struct TcpListeners {
    listeners: Vec<(SocketAddr, Vec<u32>)>,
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
                let mut pids = socket.associated_pids;
                pids.sort_unstable();
                pids.dedup();
                listeners.push((SocketAddr::new(tcp.local_addr, tcp.local_port), pids));
            }
        }
        listeners.sort_unstable();
        listeners.dedup();
        Ok(Self { listeners })
    }

    /// Returns every local TCP port observed in `LISTEN` state, regardless of process ownership.
    pub fn listening_ports(&self) -> HashSet<u16> {
        self.listeners
            .iter()
            .map(|(address, _)| address.port())
            .collect()
    }

    /// Returns the local endpoints of sockets exclusively attributed to PIDs accepted by `is_owned`,
    /// sorted and deduplicated.
    pub fn owned_by<'a, F>(&'a self, is_owned: F) -> impl Iterator<Item = SocketAddr> + 'a
    where
        F: Fn(u32) -> bool + 'a,
    {
        let mut last = None;
        self.listeners.iter().filter_map(move |(address, pids)| {
            if is_exclusively_owned(pids, &is_owned) && last != Some(*address) {
                last = Some(*address);
                Some(*address)
            } else {
                None
            }
        })
    }

    /// Filters those owned listeners by local port.
    pub fn owned_on_port<'a, F>(
        &'a self,
        port: u16,
        is_owned: F,
    ) -> impl Iterator<Item = SocketAddr> + 'a
    where
        F: Fn(u32) -> bool + 'a,
    {
        self.owned_by(is_owned)
            .filter(move |address| address.port() == port)
    }

    /// Filters those owned listeners by any target, including matching wildcard bindings.
    pub fn owned_matching<'a, F>(
        &'a self,
        targets: &'a [SocketAddr],
        is_owned: F,
    ) -> impl Iterator<Item = SocketAddr> + 'a
    where
        F: Fn(u32) -> bool + 'a,
    {
        self.owned_by(is_owned)
            .filter(move |&local| targets.iter().any(|&target| matches_target(local, target)))
    }

    /// Requires at least one match and rejects any matching listener not exclusively owned by
    /// PIDs accepted by `is_owned`. Unlike [`Self::owned_matching`], this fails closed on
    /// conflicting or missing ownership.
    pub fn verify_owner(
        &self,
        target: SocketAddr,
        is_owned: impl Fn(u32) -> bool,
    ) -> Result<(), ListenerOwnershipError> {
        let mut found = false;
        for (local, pids) in &self.listeners {
            if matches_target(*local, target) {
                if !is_exclusively_owned(pids, &is_owned) {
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

/// Reasons a target address cannot be attributed exclusively to an owned process tree.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ListenerOwnershipError {
    #[error("matching TCP listener is not exclusively owned by this process tree")]
    NotExclusive,
    #[error("this process tree does not yet own a matching TCP listener")]
    NotListening,
}

fn is_exclusively_owned(pids: &[u32], is_owned: &impl Fn(u32) -> bool) -> bool {
    !pids.is_empty() && pids.iter().all(|&pid| is_owned(pid))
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
        let owned = |pid| matches!(pid, 42 | 43);
        let mut snapshot = TcpListeners {
            listeners: vec![(dual_stack, vec![42, 43])],
        };
        assert_eq!(snapshot.verify_owner(target, owned), Ok(()));
        let unrelated = "127.0.0.2:25575".parse()?;
        assert_eq!(
            snapshot.verify_owner(unrelated, owned),
            Err(ListenerOwnershipError::NotListening)
        );

        // Two sockets owned by different PIDs in the same process tree deduplicate cleanly.
        snapshot.listeners.push((dual_stack, vec![43]));
        assert_eq!(snapshot.verify_owner(target, owned), Ok(()));
        assert!(snapshot.owned_by(owned).eq([dual_stack]));
        snapshot.listeners.pop();

        let wildcard = "0.0.0.0:25575".parse()?;
        for pids in [vec![], vec![42, 44], vec![44]] {
            snapshot.listeners.insert(0, (wildcard, pids));
            assert_eq!(
                snapshot.verify_owner(target, owned),
                Err(ListenerOwnershipError::NotExclusive)
            );
            assert!(snapshot.owned_matching(&[target], owned).eq([dual_stack]));
            snapshot.listeners.remove(0);
        }

        let target_v6 = "[::1]:25575".parse()?;
        let wildcard_v6 = "[::]:25575".parse()?;
        let v4_only = TcpListeners {
            listeners: vec![(wildcard, vec![43])],
        };
        assert_eq!(v4_only.verify_owner(target, owned), Ok(()));
        assert_eq!(
            v4_only.verify_owner(target_v6, owned),
            Err(ListenerOwnershipError::NotListening)
        );
        assert!(v4_only.owned_matching(&[target_v6], owned).next().is_none());

        let v6_any = TcpListeners {
            listeners: vec![(wildcard_v6, vec![43])],
        };
        assert_eq!(v6_any.verify_owner(target, owned), Ok(()));
        assert_eq!(v6_any.verify_owner(target_v6, owned), Ok(()));
        Ok(())
    }
}
