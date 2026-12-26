//! Who may talk to the remote server.

use crate::util::lock;
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

const TRIES: u32 = 10;
const WINDOW: Duration = Duration::from_secs(60);
/// Addresses remembered at most, so that nobody can fill the memory.
const MOST_ADDRESSES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Welcome,
    WrongKey,
    TooManyTries,
}

#[derive(Default)]
pub struct Guard {
    key: Mutex<String>,
    /// Wrong keys per address, and when the first of them came.
    failures: Mutex<HashMap<IpAddr, (u32, Instant)>>,
}

impl Guard {
    pub fn set_key(&self, key: &str) {
        *lock(&self.key) = key.to_owned();
    }

    pub fn check(&self, address: IpAddr, given: &str, now: Instant) -> Verdict {
        let mut failures = lock(&self.failures);
        failures.retain(|_, (_, since)| now.duration_since(*since) < WINDOW);
        if failures.get(&address).is_some_and(|(n, _)| *n >= TRIES) {
            return Verdict::TooManyTries;
        }
        let key = lock(&self.key);
        if !key.is_empty() && same(key.as_bytes(), given.as_bytes()) {
            return Verdict::Welcome;
        }
        if failures.len() < MOST_ADDRESSES || failures.contains_key(&address) {
            failures.entry(address).or_insert((0, now)).0 += 1;
        }
        Verdict::WrongKey
    }
}

/// Takes the same time wherever the first difference is.
fn same(a: &[u8], b: &[u8]) -> bool {
    let differences = a.iter().zip(b).fold(0u8, |all, (a, b)| all | (a ^ b));
    a.len() == b.len() && std::hint::black_box(differences) == 0
}

/// Refuses domain names, which a web page could point at this computer.
pub fn is_host_allowed(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or_default(),
        None => host.rsplit_once(':').map_or(host, |(name, _)| name),
    };
    let name = name.to_ascii_lowercase();
    name == "localhost" || name.ends_with(".local") || name.parse::<IpAddr>().is_ok()
}

/// Browsers send `Origin`; only our own page may.
pub fn is_origin_allowed(origin: Option<&str>, host: &str) -> bool {
    origin.is_none_or(|origin| {
        origin
            .strip_prefix("http://")
            .is_some_and(|from| from.eq_ignore_ascii_case(host))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard() -> Guard {
        let guard = Guard::default();
        guard.set_key("secret");
        guard
    }

    #[test]
    fn only_the_exact_key_is_welcome() {
        let guard = guard();
        let (address, now) = ([10, 0, 0, 1].into(), Instant::now());
        assert_eq!(guard.check(address, "secret", now), Verdict::Welcome);
        for wrong in ["", "secre", "secret1", "Secret"] {
            assert_eq!(guard.check(address, wrong, now), Verdict::WrongKey);
        }
        let empty = Guard::default();
        assert_eq!(empty.check(address, "", now), Verdict::WrongKey);
    }

    #[test]
    fn guessing_is_slowed_down_per_address() {
        let guard = guard();
        let (bad, good) = (IpAddr::from([10, 0, 0, 1]), IpAddr::from([10, 0, 0, 2]));
        let start = Instant::now();
        for _ in 0..TRIES {
            assert_eq!(guard.check(bad, "x", start), Verdict::WrongKey);
        }
        assert_eq!(guard.check(bad, "secret", start), Verdict::TooManyTries);
        assert_eq!(guard.check(good, "secret", start), Verdict::Welcome);
        let later = start + WINDOW;
        assert_eq!(guard.check(bad, "secret", later), Verdict::Welcome);
    }

    #[test]
    fn names_that_can_be_forged_are_refused() {
        for host in [
            "192.168.1.2:5252",
            "localhost:1",
            "[::1]:5252",
            "my-pc.local",
            "127.0.0.1",
        ] {
            assert!(is_host_allowed(host), "{host}");
        }
        for host in ["evil.example:5252", "192.168.1.2.evil.example", "", "local"] {
            assert!(!is_host_allowed(host), "{host}");
        }
    }

    #[test]
    fn only_our_page_may_call_from_a_browser() {
        let host = "192.168.1.2:5252";
        assert!(is_origin_allowed(None, host));
        assert!(is_origin_allowed(Some("http://192.168.1.2:5252"), host));
        for origin in ["https://evil.example", "http://192.168.1.2", "null"] {
            assert!(!is_origin_allowed(Some(origin), host), "{origin}");
        }
    }
}
