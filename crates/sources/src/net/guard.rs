//! Keeps pasted links from reaching the user's own network. Names are checked after DNS
//! resolution, so neither a redirect nor a hostile DNS answer can point back inside.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::Url;

use crate::SourceError;

/// Parses a link and refuses anything that is not a public https address.
pub(crate) fn parse_public(link: &str) -> Result<Url, SourceError> {
    let link = link.trim();
    // Old links are often saved with http even though the site has served https for years.
    let upgraded = match link.split_at_checked(7) {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http://") => {
            format!("https://{rest}")
        }
        _ if link.contains("://") => link.to_owned(),
        _ => format!("https://{link}"),
    };
    let url = Url::parse(&upgraded).map_err(|_| SourceError::Unsupported("not a link".into()))?;
    if is_public(&url) {
        Ok(url)
    } else {
        Err(SourceError::Unsupported("not a public https link".into()))
    }
}

pub(crate) fn is_public(url: &Url) -> bool {
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_end_matches('.');
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        return is_public_ip(ip);
    }
    let local = ["localhost", "local", "internal", "home.arpa", "lan"];
    host.contains('.') && !local.iter().any(|suffix| has_suffix(host, suffix))
}

/// True when `host` is `domain` or one of its subdomains.
pub(crate) fn has_suffix(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    // 198.18.0.0/15 is left out on purpose: VPN clients hand out "fake" addresses from it.
    let blocked = ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_documentation()
        || a == 0
        || a >= 240
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0);
    !blocked
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    let embedded = |hi: u16, lo: u16| {
        let ([a, b], [c, d]) = (hi.to_be_bytes(), lo.to_be_bytes());
        is_public_v4(Ipv4Addr::new(a, b, c, d))
    };
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    match s[0] {
        0x0064 if s[1] == 0xff9b => embedded(s[6], s[7]),
        0x2002 => embedded(s[1], s[2]),
        // Global unicast is 2000::/3; everything else is local, reserved or multicast.
        first => (0x2000..0x4000).contains(&first) && !(first == 0x2001 && s[1] == 0x0db8),
    }
}

#[derive(Debug)]
pub(crate) struct PrivateAddress;

impl fmt::Display for PrivateAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the link points to a private address")
    }
}

impl std::error::Error for PrivateAddress {}

pub(super) struct PublicDns;

impl Resolve for PublicDns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            // Links to localhost never get here, so this can only be the user's own proxy.
            if name.as_str().eq_ignore_ascii_case("localhost") {
                return Ok(Box::new(found.into_iter()) as Addrs);
            }
            let public: Vec<_> = found
                .into_iter()
                .filter(|address| is_public_ip(address.ip()))
                .collect();
            if public.is_empty() {
                return Err(PrivateAddress.into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_public_links() {
        for link in [
            "https://example.com/a.mp3",
            "http://example.com/a.mp3",
            "example.com/a.mp3",
            "https://1.1.1.1/a.mp3",
            "https://[2606:4700::1111]/a.mp3",
        ] {
            assert_eq!(parse_public(link).unwrap().scheme(), "https", "{link}");
        }
    }

    #[test]
    fn refuses_private_and_odd_links() {
        for link in [
            "https://localhost/a",
            "https://foo.localhost/a",
            "https://router.local/a",
            "https://intranet/a",
            "https://127.0.0.1/a",
            "https://2130706433/a",
            "https://0x7f.1/a",
            "https://10.0.0.1/a",
            "https://192.168.1.1/a",
            "https://169.254.169.254/latest",
            "https://100.100.100.100/a",
            "https://0.0.0.0/a",
            "https://[::1]/a",
            "https://[::ffff:127.0.0.1]/a",
            "https://[fd00::1]/a",
            "https://[fe80::1]/a",
            "https://[64:ff9b::7f00:1]/a",
            "https://[2002:7f00:1::]/a",
            "https://user:pass@example.com/a",
            "ftp://example.com/a",
            "file:///etc/passwd",
            "",
        ] {
            assert!(parse_public(link).is_err(), "{link}");
        }
    }

    #[test]
    fn suffix_needs_a_whole_label() {
        assert!(has_suffix("www.youtube.com", "youtube.com"));
        assert!(has_suffix("youtube.com", "youtube.com"));
        assert!(!has_suffix("notyoutube.com", "youtube.com"));
    }
}
