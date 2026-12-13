//! Finding Cast devices on the network: they advertise `_googlecast._tcp` over mDNS, with their
//! name in the `fn` TXT record and the model in `md`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use mdns_sd::{ServiceDaemon, ServiceEvent};

use crate::Device;

const SERVICE: &str = "_googlecast._tcp.local.";

pub(crate) struct Discovery {
    daemon: ServiceDaemon,
    found: Arc<Mutex<HashMap<String, Device>>>,
}

impl std::fmt::Debug for Discovery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Discovery").finish_non_exhaustive()
    }
}

impl Discovery {
    /// Starts browsing; `changed` is called whenever the list changes.
    pub(crate) fn start(changed: impl Fn() + Send + 'static) -> Result<Self, String> {
        let daemon = ServiceDaemon::new().map_err(|e| e.to_string())?;
        let events = daemon.browse(SERVICE).map_err(|e| e.to_string())?;
        let found: Arc<Mutex<HashMap<String, Device>>> = Arc::default();
        let into = Arc::clone(&found);
        std::thread::Builder::new()
            .name("cadenza-cast-mdns".into())
            .spawn(move || {
                while let Ok(event) = events.recv() {
                    let did_change = {
                        let Ok(mut found) = into.lock() else { return };
                        match event {
                            ServiceEvent::ServiceResolved(s) => {
                                let prop = |k: &str| {
                                    s.txt_properties
                                        .get_property_val_str(k)
                                        .unwrap_or("")
                                        .to_owned()
                                };
                                let mut addrs: Vec<SocketAddr> = s
                                    .addresses
                                    .iter()
                                    .map(|a| SocketAddr::new(a.to_ip_addr(), s.port))
                                    .filter(|a| !a.ip().is_loopback())
                                    .collect();
                                addrs.sort_by_key(|a| (a.is_ipv6(), *a));
                                match addrs.first() {
                                    Some(&addr) => {
                                        let id = Some(prop("id"))
                                            .filter(|i| !i.is_empty())
                                            .unwrap_or_else(|| s.fullname.clone());
                                        let name = Some(prop("fn"))
                                            .filter(|n| !n.is_empty())
                                            .unwrap_or_else(|| {
                                                s.fullname
                                                    .split('.')
                                                    .next()
                                                    .unwrap_or("Cast device")
                                                    .to_owned()
                                            });
                                        let device = Device {
                                            id,
                                            name,
                                            model: prop("md"),
                                            addr,
                                        };
                                        let changed = found.get(&s.fullname) != Some(&device);
                                        found.insert(s.fullname.clone(), device);
                                        changed
                                    }
                                    None => false,
                                }
                            }
                            ServiceEvent::ServiceRemoved(_, fullname) => {
                                found.remove(&fullname).is_some()
                            }
                            _ => false,
                        }
                    };
                    if did_change {
                        changed();
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { daemon, found })
    }

    /// Devices seen, by name.
    pub(crate) fn devices(&self) -> Vec<Device> {
        let mut v: Vec<Device> = self
            .found
            .lock()
            .map(|f| f.values().cloned().collect())
            .unwrap_or_default();
        v.sort_by_key(|d| d.name.to_lowercase());
        let mut seen = std::collections::HashSet::new();
        v.retain(|d| seen.insert(d.id.clone()));
        v
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}
