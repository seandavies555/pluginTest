use if_addrs::IfAddr;
use std::net::Ipv4Addr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkInterface {
    pub name: String,
    pub ip: Ipv4Addr,
}

impl NetworkInterface {
    pub fn display_label(&self) -> String {
        format!("{} ({})", self.name, self.ip)
    }
}

pub fn list_ipv4_interfaces() -> Vec<NetworkInterface> {
    let Ok(addrs) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };

    let mut non_loopback = Vec::new();
    let mut loopback = Vec::new();

    for iface in addrs {
        if let IfAddr::V4(v4) = iface.addr {
            let entry = NetworkInterface { name: iface.name, ip: v4.ip };
            if v4.ip.is_loopback() {
                loopback.push(entry);
            } else {
                non_loopback.push(entry);
            }
        }
    }

    non_loopback.sort_by(|a, b| a.name.cmp(&b.name).then(a.ip.cmp(&b.ip)));
    if non_loopback.is_empty() { loopback } else { non_loopback }
}
