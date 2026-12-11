//! mDNS discovery for Enva peers. Only metadata is advertised.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use serde::{Deserialize, Serialize};

use super::{Identity, LanError, PROTOCOL_VERSION, SERVICE_TYPE};

const STALE_AFTER: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscoveredPeer {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub public_key: String,
    pub protocol: u8,
    pub last_seen: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fullname: Option<String>,
}

impl DiscoveredPeer {
    pub fn is_private(&self) -> bool {
        self.host
            .parse::<IpAddr>()
            .map(is_private_ip)
            .unwrap_or(false)
    }
}

/// A running mDNS browser/responder. Dropping it shuts the daemon down.
pub struct Discovery {
    state: Arc<RwLock<BTreeMap<String, DiscoveredPeer>>>,
    own_id: String,
    daemon: Option<ServiceDaemon>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Discovery {
    pub fn start(
        identity: &Identity,
        device_name: &str,
        port: u16,
        enabled: bool,
    ) -> Result<Self, LanError> {
        let state = Arc::new(RwLock::new(BTreeMap::new()));
        if !enabled {
            return Ok(Self {
                state,
                own_id: identity.id(),
                daemon: None,
                thread: None,
            });
        }

        let daemon =
            ServiceDaemon::new().map_err(|error| LanError::Discovery(error.to_string()))?;
        let instance = format!("enva-{}", identity.id());
        let host = format!("{instance}.local.");
        let props = [
            ("v", PROTOCOL_VERSION.to_string()),
            ("id", identity.id()),
            ("name", device_name.to_string()),
            ("pk", identity.fingerprint()),
        ];
        let info = ServiceInfo::new(SERVICE_TYPE, &instance, &host, "", port, &props[..])
            .map_err(|error| LanError::Discovery(error.to_string()))?
            .enable_addr_auto();
        daemon
            .register(info)
            .map_err(|error| LanError::Discovery(error.to_string()))?;
        let receiver = daemon
            .browse(SERVICE_TYPE)
            .map_err(|error| LanError::Discovery(error.to_string()))?;
        let browser_state = state.clone();
        let thread = std::thread::Builder::new()
            .name("enva-mdns".into())
            .spawn(move || {
                while let Ok(event) = receiver.recv_timeout(Duration::from_secs(1)) {
                    match event {
                        ServiceEvent::ServiceResolved(info) => {
                            let Some(id) = info.get_property_val_str("id") else {
                                continue;
                            };
                            let Some(public_key) = info.get_property_val_str("pk") else {
                                continue;
                            };
                            let protocol = info
                                .get_property_val_str("v")
                                .and_then(|value| value.parse::<u8>().ok())
                                .unwrap_or(0);
                            let name = info
                                .get_property_val_str("name")
                                .unwrap_or("enva")
                                .to_string();
                            let Some(ip) =
                                best_address(info.get_addresses().iter().map(|ip| ip.to_ip_addr()))
                                    .map(|ip| ip.to_string())
                            else {
                                continue;
                            };
                            let peer = DiscoveredPeer {
                                id: id.to_string(),
                                name,
                                host: ip,
                                port: info.get_port(),
                                public_key: public_key.to_string(),
                                protocol,
                                last_seen: now_secs(),
                                fullname: Some(info.get_fullname().to_string()),
                            };
                            if let Ok(mut peers) = browser_state.write() {
                                peers.insert(peer.id.clone(), peer);
                            }
                        }
                        ServiceEvent::ServiceRemoved(_, fullname) => {
                            if let Ok(mut peers) = browser_state.write() {
                                peers.retain(|_, peer| {
                                    peer.fullname.as_deref() != Some(fullname.as_str())
                                });
                            }
                        }
                        _ => {}
                    }
                }
            })
            .map_err(|error| LanError::Discovery(error.to_string()))?;

        Ok(Self {
            state,
            own_id: identity.id(),
            daemon: Some(daemon),
            thread: Some(thread),
        })
    }

    pub fn list(&self) -> Vec<DiscoveredPeer> {
        let now = now_secs();
        let mut peers: Vec<_> = self
            .state
            .read()
            .map(|peers| {
                peers
                    .values()
                    .filter(|peer| peer.id != self.own_id)
                    .filter(|peer| now.saturating_sub(peer.last_seen) <= STALE_AFTER.as_secs())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        peers.sort_by(|left, right| left.name.cmp(&right.name).then(left.id.cmp(&right.id)));
        peers
    }

    pub fn add_manual(
        &self,
        host: &str,
        port: u16,
        name: &str,
    ) -> Result<DiscoveredPeer, LanError> {
        let ip: IpAddr = host
            .parse()
            .map_err(|_| LanError::InvalidAddress(format!("{host}:{port}")))?;
        if !is_private_ip(ip) {
            return Err(LanError::InvalidAddress(format!(
                "{host}:{port} is not a private LAN address"
            )));
        }
        let peer = DiscoveredPeer {
            id: format!("manual-{}", ip),
            name: name.to_string(),
            host: ip.to_string(),
            port,
            public_key: String::new(),
            protocol: PROTOCOL_VERSION,
            last_seen: now_secs(),
            fullname: None,
        };
        if let Ok(mut peers) = self.state.write() {
            peers.insert(peer.id.clone(), peer.clone());
        }
        Ok(peer)
    }

    pub fn remove(&self, id: &str) {
        if let Ok(mut peers) = self.state.write() {
            peers.remove(id);
        }
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        if let Some(daemon) = self.daemon.take() {
            let _ = daemon.shutdown();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn best_address(addresses: impl Iterator<Item = IpAddr>) -> Option<IpAddr> {
    let mut candidates: Vec<IpAddr> = addresses.filter(|ip| is_private_ip(*ip)).collect();
    candidates.sort_by_key(|ip| match ip {
        IpAddr::V4(v4) if v4.is_loopback() => 0,
        IpAddr::V4(v4) if v4.is_private() => 1,
        IpAddr::V4(_) => 2,
        IpAddr::V6(v6) if v6.is_loopback() => 3,
        IpAddr::V6(v6) if v6.is_unique_local() => 4,
        IpAddr::V6(_) => 5,
    });
    candidates.into_iter().next()
}

pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
        IpAddr::V6(ip) => {
            ip.is_loopback()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                // IPv4-mapped IPv6
                || ip.to_ipv4_mapped().map(|ip| ip.is_private() || ip.is_loopback()).unwrap_or(false)
        }
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_discovery_accepts_manual_private_peers_only() {
        let dir = tempfile::tempdir().unwrap();
        let identity = Identity::load_or_create_at(dir.path().join("identity.json")).unwrap();
        let discovery = Discovery::start(&identity, "test", 9018, false).unwrap();
        assert!(discovery.list().is_empty());
        let peer = discovery.add_manual("192.168.1.20", 9018, "peer").unwrap();
        assert_eq!(peer.host, "192.168.1.20");
        assert_eq!(discovery.list().len(), 1);
        assert!(discovery.add_manual("8.8.8.8", 9018, "public").is_err());
        discovery.remove(&peer.id);
        assert!(discovery.list().is_empty());
    }

    #[test]
    fn private_address_classification_covers_v4_and_v6() {
        assert!(is_private_ip("10.0.0.1".parse().unwrap()));
        assert!(is_private_ip("172.16.0.1".parse().unwrap()));
        assert!(is_private_ip("192.168.1.1".parse().unwrap()));
        assert!(is_private_ip("169.254.1.1".parse().unwrap()));
        assert!(is_private_ip("127.0.0.1".parse().unwrap()));
        assert!(is_private_ip("::1".parse().unwrap()));
        assert!(is_private_ip("fd00::1".parse().unwrap()));
        assert!(is_private_ip("fe80::1".parse().unwrap()));
        assert!(!is_private_ip("1.1.1.1".parse().unwrap()));
        assert!(!is_private_ip("2001:4860::1".parse().unwrap()));
    }
}
