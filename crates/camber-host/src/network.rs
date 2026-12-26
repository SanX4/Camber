//! Local network addresses the phone can reach, with Windows' network profile for each.
//! Read-only: Camber never changes a network's profile or firewall settings itself.

use std::net::{IpAddr, Ipv4Addr};

use serde::Serialize;
use windows::Win32::Foundation::ERROR_BUFFER_OVERFLOW;
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::NetworkListManager::{
    INetworkConnection, INetworkListManager, NLM_NETWORK_CATEGORY_DOMAIN_AUTHENTICATED, NLM_NETWORK_CATEGORY_PRIVATE, NLM_NETWORK_CATEGORY_PUBLIC,
    NetworkListManager,
};
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::GUID;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NetworkProfile {
    Private,
    Domain,
    Public,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AdapterKind {
    WiFi,
    Ethernet,
    Virtual,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalAddress {
    pub address: Ipv4Addr,
    pub adapter: String,
    pub kind: AdapterKind,
    pub profile: NetworkProfile,
}

impl LocalAddress {
    /// A phone on the same Wi-Fi can reach this address through Camber's firewall rule.
    pub fn is_recommended(&self) -> bool {
        matches!(self.kind, AdapterKind::WiFi | AdapterKind::Ethernet) && self.profile != NetworkProfile::Public
    }

    fn rank(&self) -> u8 {
        // Physical networks always come first: a phone can reach a Public network once its
        // profile is changed, but never a virtual switch inside this PC.
        let kind = match self.kind {
            AdapterKind::WiFi => 0,
            AdapterKind::Ethernet => 1,
            AdapterKind::Other => 4,
            AdapterKind::Virtual => 8,
        };
        let profile = if self.profile == NetworkProfile::Public { 2 } else { 0 };
        kind + profile
    }
}

const IF_TYPE_ETHERNET_CSMACD: u32 = 6;
const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const IF_TYPE_IEEE80211: u32 = 71;

fn classify(description: &str, friendly: &str, if_type: u32) -> AdapterKind {
    let text = format!("{description} {friendly}").to_lowercase();
    const VIRTUAL: [&str; 10] =
        ["virtual", "vethernet", "hyper-v", "vmware", "virtualbox", "tailscale", "wireguard", "vpn", "tap-windows", "zerotier"];
    if VIRTUAL.iter().any(|word| text.contains(word)) {
        AdapterKind::Virtual
    } else if if_type == IF_TYPE_IEEE80211 {
        AdapterKind::WiFi
    } else if if_type == IF_TYPE_ETHERNET_CSMACD {
        AdapterKind::Ethernet
    } else {
        AdapterKind::Other
    }
}

/// Up, non-loopback IPv4 addresses, best candidates first.
pub fn local_addresses() -> Vec<LocalAddress> {
    let profiles = adapter_profiles();
    let mut found = Vec::new();
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 16 * 1024;
    let mut buffer: Vec<u64> = Vec::new();
    for _ in 0..4 {
        buffer = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: the buffer holds `size` bytes, 8-byte aligned as the structure requires.
        let result = unsafe { GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(buffer.as_mut_ptr().cast()), &mut size) };
        if result == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        if result != 0 {
            return found;
        }
        break;
    }
    let mut adapter = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    // SAFETY: walking the linked list GetAdaptersAddresses wrote into `buffer`, which outlives the loop.
    unsafe {
        while !adapter.is_null() {
            let a = &*adapter;
            adapter = a.Next;
            if a.OperStatus != IfOperStatusUp || a.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }
            let friendly = a.FriendlyName.to_string().unwrap_or_default();
            let description = a.Description.to_string().unwrap_or_default();
            let name = a.AdapterName.to_string().unwrap_or_default();
            let profile = GUID::try_from(name.trim_matches(|c| c == '{' || c == '}'))
                .ok()
                .and_then(|guid| profiles.iter().find(|(id, _)| *id == guid).map(|(_, p)| *p))
                .unwrap_or(NetworkProfile::Unknown);
            let kind = classify(&description, &friendly, a.IfType);
            let mut unicast = a.FirstUnicastAddress;
            while !unicast.is_null() {
                let u = &*unicast;
                unicast = u.Next;
                let sockaddr = u.Address.lpSockaddr;
                if sockaddr.is_null() || (*sockaddr).sa_family != AF_INET {
                    continue;
                }
                let v4 = &*(sockaddr as *const SOCKADDR_IN);
                let address = Ipv4Addr::from(u32::from_be(v4.sin_addr.S_un.S_addr));
                if address.is_loopback() || address.is_link_local() || address.is_unspecified() {
                    continue;
                }
                found.push(LocalAddress { address, adapter: friendly.clone(), kind, profile });
            }
        }
    }
    found.sort_by_key(|a| (a.rank(), a.address));
    found
}

pub fn is_local_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !v4.is_loopback() && local_addresses().iter().any(|a| a.address == v4),
        IpAddr::V6(_) => false,
    }
}

fn adapter_profiles() -> Vec<(GUID, NetworkProfile)> {
    let mut result = Vec::new();
    // SAFETY: COM calls on interfaces owned by this function; failures simply return no profiles.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(manager) = CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL) else { return result };
        let Ok(connections) = manager.GetNetworkConnections() else { return result };
        loop {
            let mut item: [Option<INetworkConnection>; 1] = [None];
            let mut fetched = 0u32;
            if connections.Next(&mut item, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let Some(connection) = item[0].take() else { break };
            let (Ok(adapter), Ok(network)) = (connection.GetAdapterId(), connection.GetNetwork()) else { continue };
            let profile = match network.GetCategory() {
                Ok(c) if c == NLM_NETWORK_CATEGORY_PUBLIC => NetworkProfile::Public,
                Ok(c) if c == NLM_NETWORK_CATEGORY_PRIVATE => NetworkProfile::Private,
                Ok(c) if c == NLM_NETWORK_CATEGORY_DOMAIN_AUTHENTICATED => NetworkProfile::Domain,
                _ => NetworkProfile::Unknown,
            };
            result.push((adapter, profile));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_adapters_are_never_recommended() {
        assert_eq!(classify("Tailscale Tunnel", "Tailscale", 53), AdapterKind::Virtual);
        assert_eq!(classify("Hyper-V Virtual Ethernet Adapter", "vEthernet (WSL)", 6), AdapterKind::Virtual);
        assert_eq!(classify("Intel(R) Wi-Fi 6E", "Wi-Fi", 71), AdapterKind::WiFi);
        assert_eq!(classify("Realtek PCIe GbE", "Ethernet", 6), AdapterKind::Ethernet);
    }

    #[test]
    fn public_networks_sort_after_private_ones() {
        let public = LocalAddress {
            address: Ipv4Addr::new(192, 168, 1, 2),
            adapter: "Ethernet".into(),
            kind: AdapterKind::Ethernet,
            profile: NetworkProfile::Public,
        };
        let private =
            LocalAddress { address: Ipv4Addr::new(10, 0, 0, 2), adapter: "Wi-Fi".into(), kind: AdapterKind::WiFi, profile: NetworkProfile::Private };
        assert!(private.rank() < public.rank());
        assert!(private.is_recommended() && !public.is_recommended());
        let virtual_switch = LocalAddress {
            address: Ipv4Addr::new(172, 21, 192, 1),
            adapter: "vEthernet (WSL)".into(),
            kind: AdapterKind::Virtual,
            profile: NetworkProfile::Unknown,
        };
        assert!(public.rank() < virtual_switch.rank(), "a real network the phone can join beats a virtual switch");
    }

    #[test]
    fn enumerates_this_machine_without_failing() {
        for address in local_addresses() {
            assert!(!address.address.is_loopback());
        }
    }
}
