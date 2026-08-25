use services::common::{Error, Result};
use std::collections::BTreeMap;

use ipnetwork::Ipv4Network;
use std::net::Ipv4Addr;
use std::str::FromStr;

pub struct CidrAlloc {
    network: Ipv4Network,
    allocated: BTreeMap<u32, String>,
}

impl CidrAlloc {
    pub fn New(cidr: &str) -> Result<Self> {
        let network = Ipv4Network::from_str(cidr)
            .map_err(|e| Error::CommonError(format!("invalid cidr {}: {}", cidr, e)))?;
        Ok(Self {
            network,
            allocated: BTreeMap::new(),
        })
    }

    pub fn network(&self) -> Ipv4Network {
        self.network
    }

    fn is_usable(&self, ip: u32) -> bool {
        let addr = Ipv4Addr::from(ip);
        if !self.network.contains(addr) {
            return false;
        }
        if addr == self.network.network() || addr == self.network.broadcast() {
            return false;
        }
        !self.allocated.contains_key(&ip)
    }

    pub fn Allocate(&mut self, key: &str) -> Result<u32> {
        let range_start = u32::from(self.network.ip());
        let range_end = u32::from(self.network.broadcast());
        let mut candidate = range_start;
        let mut checked: u64 = 0;
        let total = range_end.saturating_sub(range_start);

        while checked <= total as u64 {
            if self.is_usable(candidate) {
                self.allocated.insert(candidate, key.to_owned());
                return Ok(candidate);
            }
            candidate = if candidate == range_end {
                range_start
            } else {
                candidate.wrapping_add(1)
            };
            checked += 1;
        }

        Err(Error::CommonError(format!(
            "no free ip in cidr {}",
            self.network
        )))
    }

    pub fn Release(&mut self, ip: u32) {
        self.allocated.remove(&ip);
    }

    /// Reserve a specific IP for `key`, failing if it is outside the cidr,
    /// is the network/broadcast address, or is already allocated. Used to
    /// re-mark an existing pod's label IP as allocated during startup
    /// reconciliation so the allocator and the pods map stay in sync.
    pub fn Reserve(&mut self, ip: u32, key: &str) -> Result<u32> {
        if !self.is_usable(ip) {
            return Err(Error::CommonError(format!(
                "ip {} not reservable (outside cidr {} or already allocated)",
                ip, self.network
            )));
        }
        self.allocated.insert(ip, key.to_owned());
        Ok(ip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_allocate_within_cidr() {
        let mut alloc = CidrAlloc::New("10.1.3.0/24").unwrap();
        let ip1 = alloc.Allocate("pod1").unwrap();
        let ip2 = alloc.Allocate("pod2").unwrap();
        // Both must be within the /24 network and distinct
        assert!(alloc.network().contains(Ipv4Addr::from(ip1)));
        assert!(alloc.network().contains(Ipv4Addr::from(ip2)));
        assert_ne!(ip1, ip2);
        // First allocation starts just above the configured ip
        assert_eq!(ip1, u32::from(Ipv4Addr::from_str("10.1.3.1").unwrap()));
    }

    #[test]
    fn test_release_reuses_ip() {
        let mut alloc = CidrAlloc::New("10.1.3.0/24").unwrap();
        let ip1 = alloc.Allocate("pod1").unwrap();
        alloc.Release(ip1);
        let ip2 = alloc.Allocate("pod1").unwrap();
        assert_eq!(ip1, ip2);
    }

    #[test]
    fn test_skips_network_and_broadcast() {
        // /30 only has 2 usable host addresses
        let mut alloc = CidrAlloc::New("10.1.3.0/30").unwrap();
        let ip1 = alloc.Allocate("a").unwrap();
        let ip2 = alloc.Allocate("b").unwrap();
        let network = u32::from(alloc.network().network());
        let broadcast = u32::from(alloc.network().broadcast());
        assert_ne!(ip1, network);
        assert_ne!(ip1, broadcast);
        assert_ne!(ip2, network);
        assert_ne!(ip2, broadcast);
    }

    #[test]
    fn test_no_free_ip() {
        // /30 has exactly 2 usable host addresses
        let mut alloc = CidrAlloc::New("10.1.3.0/30").unwrap();
        let _ = alloc.Allocate("a").unwrap();
        let _ = alloc.Allocate("b").unwrap();
        assert!(alloc.Allocate("c").is_err());
    }

    #[test]
    fn test_reserve_specific_ip() {
        let mut alloc = CidrAlloc::New("10.1.3.0/24").unwrap();
        let ip = u32::from(Ipv4Addr::from_str("10.1.3.77").unwrap());
        let reserved = alloc.Reserve(ip, "pod1").unwrap();
        assert_eq!(reserved, ip);
        // The same ip can't be reserved again while held.
        assert!(alloc.Reserve(ip, "pod2").is_err());
        // A different allocation still succeeds with a different ip.
        let other = alloc.Allocate("pod2").unwrap();
        assert_ne!(other, ip);
        // Release frees it for reuse.
        alloc.Release(ip);
        assert!(alloc.Reserve(ip, "pod2").is_ok());
    }

    #[test]
    fn test_reserve_rejects_network_and_broadcast() {
        let mut alloc = CidrAlloc::New("10.1.3.0/24").unwrap();
        let network = u32::from(alloc.network().network());
        let broadcast = u32::from(alloc.network().broadcast());
        assert!(alloc.Reserve(network, "a").is_err());
        assert!(alloc.Reserve(broadcast, "b").is_err());
        assert!(alloc.Reserve(0x0A0B0C0D, "c").is_err()); // outside cidr
    }
}
