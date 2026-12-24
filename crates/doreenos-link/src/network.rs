use std::net::{IpAddr, Ipv4Addr};

/// One address this PC has right now, with what tells a home network from a VPN or a virtual
/// adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Address {
    /// The address itself.
    pub ip: IpAddr,
    /// Its adapter has a router. Virtual adapters (Hyper-V, WSL, VirtualBox) have none.
    pub gateway: bool,
    /// Its adapter is a VPN or another tunnel, which devices at home can't reach.
    pub tunnel: bool,
    /// How much Windows likes the adapter: lower is better.
    pub metric: u32,
}

/// The address DoreenOS should listen on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    /// The address, or this PC only (127.0.0.1) when there is none.
    pub ip: IpAddr,
    /// Good enough to save. Otherwise it's only a way to run until the network is up.
    pub sure: bool,
}

/// Picks the address to listen on from what this PC has (`found`).
///
/// The `saved` one stays for as long as the PC has it, whoever chose it. Otherwise the best
/// private IPv4 address wins: no VPN, then one with a router, then the ranges home routers use
/// (`192.168.x.x`, then `10.x.x.x`, then `172.16-31.x.x`), then the adapter Windows prefers.
pub fn pick(saved: Option<IpAddr>, found: &[Address]) -> Pick {
    if let Some(ip) = saved
        && (ip.is_loopback() || found.iter().any(|address| address.ip == ip))
    {
        return Pick { ip, sure: true };
    }
    let private = found.iter().filter_map(|address| match address.ip {
        IpAddr::V4(v4) if v4.is_private() => Some((v4, address)),
        _ => None,
    });
    // min_by_key keeps the first of equal keys, so Windows' own order breaks ties.
    let best = private.min_by_key(|(v4, address)| {
        let range = match v4.octets() {
            [192, 168, ..] => 0,
            [10, ..] => 1,
            _ => 2,
        };
        (address.tunnel, !address.gateway, range, address.metric)
    });
    match best {
        Some((_, address)) => Pick {
            ip: address.ip,
            sure: address.gateway && !address.tunnel,
        },
        None => Pick {
            ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            sure: false,
        },
    }
}

/// The address to move to while DoreenOS listens on `used`, or `None` to stay. A network that is
/// only gone for a moment gives `None`: moving means pairing the devices again.
pub fn moved(used: IpAddr, saved: Option<IpAddr>, found: &[Address]) -> Option<IpAddr> {
    let pick = pick(saved, found);
    (pick.sure && pick.ip != used).then_some(pick.ip)
}

/// Every address this PC has right now, on adapters that are up. Empty if the system won't say.
pub fn addresses() -> Vec<Address> {
    system::addresses().unwrap_or_else(|error| {
        tracing::warn!(%error, "could not read this PC's network addresses");
        Vec::new()
    })
}

/// Asks Windows. The plain address list doesn't say which adapter has a router, so this reads the
/// adapters themselves.
#[cfg(windows)]
mod system {
    use super::Address;
    use std::io;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
    use std::ptr::null;
    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{
        AF_INET, AF_INET6, AF_UNSPEC, IpDadStatePreferred, SOCKADDR_IN, SOCKADDR_IN6,
        SOCKET_ADDRESS,
    };

    /// Adapter types of VPNs and tunnels: PPP, proprietary virtual (WireGuard and others), tunnel.
    const TUNNELS: [u32; 3] = [23, 53, 131];

    pub(super) fn addresses() -> io::Result<Vec<Address>> {
        let flags = GAA_FLAG_SKIP_ANYCAST
            | GAA_FLAG_SKIP_MULTICAST
            | GAA_FLAG_SKIP_DNS_SERVER
            | GAA_FLAG_INCLUDE_GATEWAYS;
        let mut size: u32 = 16 * 1024;
        // Windows says how much room it needs. Adapters can appear in between, so try a few times.
        for _ in 0..4 {
            // u64 items, so the list starts where its structures need it to.
            let mut buffer = vec![0u64; size.div_ceil(8) as usize];
            let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
            // SAFETY: `first` points to at least `size` writable bytes.
            let code = unsafe {
                GetAdaptersAddresses(u32::from(AF_UNSPEC), flags, null(), first, &mut size)
            };
            match code {
                // SAFETY: Windows filled `buffer`, which lives until `read` is done.
                ERROR_SUCCESS => return Ok(unsafe { read(first) }),
                ERROR_NO_DATA => return Ok(Vec::new()),
                ERROR_BUFFER_OVERFLOW => {}
                code => return Err(io::Error::from_raw_os_error(code as i32)),
            }
        }
        Err(io::Error::other("the list of adapters keeps growing"))
    }

    /// Walks the adapters and their addresses.
    ///
    /// SAFETY: `adapter` is null or the start of a list filled by `GetAdaptersAddresses`.
    unsafe fn read(mut adapter: *const IP_ADAPTER_ADDRESSES_LH) -> Vec<Address> {
        let mut found = Vec::new();
        // SAFETY: every pointer in the list is null or points into the same filled buffer.
        unsafe {
            while let Some(this) = adapter.as_ref() {
                adapter = this.Next;
                if this.OperStatus != IfOperStatusUp {
                    continue;
                }
                let mut gateway = false;
                let mut router = this.FirstGatewayAddress;
                while let Some(next) = router.as_ref() {
                    router = next.Next;
                    gateway |=
                        ip(&next.Address).is_some_and(|ip| ip.is_ipv4() && !ip.is_unspecified());
                }
                let mut address = this.FirstUnicastAddress;
                while let Some(next) = address.as_ref() {
                    address = next.Next;
                    // Others can't be listened on yet: Windows still checks that they're free.
                    if next.DadState != IpDadStatePreferred {
                        continue;
                    }
                    if let Some(ip) = ip(&next.Address) {
                        found.push(Address {
                            ip,
                            gateway,
                            tunnel: TUNNELS.contains(&this.IfType),
                            metric: this.Ipv4Metric,
                        });
                    }
                }
            }
        }
        found
    }

    /// SAFETY: `address` points to a socket address of the family it names, or to nothing.
    unsafe fn ip(address: &SOCKET_ADDRESS) -> Option<IpAddr> {
        // SAFETY: the family says which structure is there.
        unsafe {
            match address.lpSockaddr.as_ref()?.sa_family {
                AF_INET => {
                    let v4 = address.lpSockaddr.cast::<SOCKADDR_IN>().read_unaligned();
                    let bytes = v4.sin_addr.S_un.S_addr.to_ne_bytes();
                    Some(IpAddr::V4(Ipv4Addr::from(bytes)))
                }
                AF_INET6 => {
                    let v6 = address.lpSockaddr.cast::<SOCKADDR_IN6>().read_unaligned();
                    Some(IpAddr::V6(Ipv6Addr::from(v6.sin6_addr.u.Byte)))
                }
                _ => None,
            }
        }
    }
}

/// Other systems are for development only: every address counts as one with a router.
#[cfg(not(windows))]
mod system {
    use super::Address;

    pub(super) fn addresses() -> std::io::Result<Vec<Address>> {
        let found = if_addrs::get_if_addrs()?;
        Ok(found
            .iter()
            .filter(|interface| interface.is_oper_up())
            .map(|interface| Address {
                ip: interface.ip(),
                gateway: true,
                tunnel: interface.is_p2p(),
                metric: 0,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests;
