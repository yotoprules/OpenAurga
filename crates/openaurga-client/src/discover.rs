use crate::link::Link;
use openaurga_proto::discovery::request;
pub use openaurga_proto::discovery::Reply;
use openaurga_proto::DISCOVERY_PORT;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone)]
pub struct Device {
    pub ip: IpAddr,
    pub reply: Reply,
}

impl Device {
    pub fn name(&self) -> &str {
        self.reply.get("mds").unwrap_or("AURGA")
    }
}

/// This computer's addresses on local networks.
fn own_addresses() -> Vec<Ipv4Addr> {
    // That is what iOS calls the mobile network, where no AURGA is.
    let local = |i: &&if_addrs::Interface| !i.name.starts_with("pdp_ip");
    let mut own: Vec<IpAddr> = if_addrs::get_if_addrs().unwrap_or_default().iter().filter(local).map(|i| i.ip()).collect();
    // If the list is unavailable, ask which address would be used to go out. Nothing is sent.
    if let Ok(a) = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("203.0.113.1:9").and_then(|()| s.local_addr())) {
        own.push(a.ip());
    }
    own.into_iter()
        .filter_map(|ip| match ip {
            IpAddr::V4(a) if !a.is_loopback() && !a.is_link_local() && !a.is_unspecified() => Some(a),
            _ => None,
        })
        .collect()
}

/// Reads an address, or a network such as `192.168.2.*`. Checks nothing else, so any /24 is fine.
pub fn parse_place(text: &str) -> Option<Vec<IpAddr>> {
    let text = text.trim();
    if let Some(net) = text.strip_suffix(".*") {
        let first: Ipv4Addr = format!("{net}.0").parse().ok()?;
        let [a, b, c, _] = first.octets();
        return Some((1..255).map(|h| Ipv4Addr::new(a, b, c, h).into()).collect());
    }
    Some(vec![IpAddr::V4(text.parse().ok()?)])
}

/// Every address on the connected /24 networks.
pub fn nearby() -> Vec<IpAddr> {
    let own = own_addresses();
    let mut nets: Vec<[u8; 3]> = own.iter().map(|a| [a.octets()[0], a.octets()[1], a.octets()[2]]).collect();
    nets.sort();
    nets.dedup();
    nets.iter()
        .flat_map(|n| (1..255).map(|h| Ipv4Addr::new(n[0], n[1], n[2], h)))
        .filter(|a| !own.contains(a))
        .map(IpAddr::V4)
        .collect()
}

/// Asks each of these addresses whether it is a device.
pub fn discover<T: Send + 'static>(link: &Link<T>, targets: &[IpAddr]) -> Vec<Device> {
    let mut found: Vec<Device> = Vec::new();
    for round in 0..3 {
        for (i, ip) in targets.iter().enumerate() {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
            link.send(request(link.port, now.as_millis()).as_bytes(), SocketAddr::new(*ip, DISCOVERY_PORT));
            if i % 8 == 7 {
                collect(link, Duration::from_millis(5), &mut found);
            }
        }
        collect(link, Duration::from_millis(1000), &mut found);
        // The second round finds devices whose first packet got lost.
        if round > 0 && !found.is_empty() {
            break;
        }
    }
    found
}

fn collect<T: Send + 'static>(link: &Link<T>, wait: Duration, found: &mut Vec<Device>) {
    let end = Instant::now() + wait;
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        let Some(d) = link.receive(left) else { return };
        if d.from.port() != DISCOVERY_PORT || found.iter().any(|f| f.ip == d.from.ip()) {
            continue;
        }
        if let Some(reply) = Reply::parse(&d.data) {
            found.push(Device { ip: d.from.ip(), reply });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_places() {
        assert_eq!(parse_place(" 10.0.0.7 "), Some(vec!["10.0.0.7".parse().unwrap()]));
        let net = parse_place("192.168.2.*").unwrap();
        assert_eq!((net.len(), net[0].to_string()), (254, "192.168.2.1".into()));
        for bad in ["", "192.168.2", "192.168.*", "*.1.2.3", "1.2.3.*.*", "name"] {
            assert_eq!(parse_place(bad), None, "{bad}");
        }
    }
}
