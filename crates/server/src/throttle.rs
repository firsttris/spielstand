//! Logins and pairing attempts are counted the moment they start; past a limit within a
//! minute, further attempts are refused before they are checked. Counting at the start (not
//! after a failure) also holds against many guesses sent at once. A successful attempt does
//! not count.
//!
//! Every caller has a limit of its own, so one that guesses does not lock the others out. All of
//! them together have a higher one: for many addresses in one hand, and it bounds what is kept.

use std::{
    collections::VecDeque,
    convert::Infallible,
    net::{IpAddr, Ipv6Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::request::Parts,
};

/// Where a connection comes from. Never from a header such as `X-Forwarded-For`, which a caller
/// writes as it likes; so everyone behind one reverse proxy is one caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peer(IpAddr);

impl From<IpAddr> for Peer {
    /// An IPv6 network of 64 bits counts as one address: a single PC can use all of it.
    fn from(address: IpAddr) -> Self {
        Self(match address.to_canonical() {
            IpAddr::V6(v6) => Ipv6Addr::from_bits(v6.to_bits() & (!0 << 64)).into(),
            v4 => v4,
        })
    }
}

impl<S: Sync> FromRequestParts<S> for Peer {
    type Rejection = Infallible;

    /// Served without addresses (`into_make_service_with_connect_info`), all callers are one.
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        let info = parts.extensions.get::<ConnectInfo<SocketAddr>>();
        let address = info.map_or(Ipv6Addr::UNSPECIFIED.into(), |ConnectInfo(a)| a.ip());
        Ok(address.into())
    }
}

struct Counted {
    id: u64,
    peer: Peer,
    at: Instant,
}

/// The next attempt's id, and the attempts still inside the window; at most `max_of_all`.
type Recent = (u64, VecDeque<Counted>);

#[derive(Clone)]
pub struct Throttle {
    max_per_peer: usize,
    max_of_all: usize,
    window: Duration,
    attempts: Arc<Mutex<Recent>>,
}

/// One counted attempt; `succeeded` takes it back.
pub struct Attempt {
    id: u64,
    throttle: Throttle,
}

impl Attempt {
    pub fn succeeded(self) {
        let mut guard = self.throttle.attempts.lock().unwrap();
        guard.1.retain(|counted| counted.id != self.id);
    }
}

impl Throttle {
    pub fn new(max_per_peer: usize, max_of_all: usize, window: Duration) -> Self {
        Self {
            max_per_peer,
            max_of_all,
            window,
            attempts: Arc::default(),
        }
    }

    /// Counts an attempt; `None` while too many were made recently.
    pub fn attempt(&self, peer: Peer, now: Instant) -> Option<Attempt> {
        let mut guard = self.attempts.lock().unwrap();
        let (next, list) = &mut *guard;
        while list
            .front()
            .is_some_and(|counted| now.duration_since(counted.at) > self.window)
        {
            list.pop_front();
        }
        let own = list.iter().filter(|counted| counted.peer == peer).count();
        if own >= self.max_per_peer || list.len() >= self.max_of_all {
            return None;
        }
        *next += 1;
        list.push_back(Counted {
            id: *next,
            peer,
            at: now,
        });
        Some(Attempt {
            id: *next,
            throttle: self.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    fn peer(address: &str) -> Peer {
        address.parse::<IpAddr>().unwrap().into()
    }

    #[test]
    fn attempts_are_refused_past_the_limit_until_the_window_passed() {
        let (t, a) = (Throttle::new(3, 9, MINUTE), peer("192.168.0.7"));
        let start = Instant::now();
        let held: Vec<Attempt> = (0..3).map(|_| t.attempt(a, start).unwrap()).collect();
        assert!(t.attempt(a, start + Duration::from_secs(59)).is_none());
        assert!(t.attempt(a, start + Duration::from_secs(61)).is_some());
        drop(held);
    }

    #[test]
    fn successful_attempts_do_not_count() {
        let (t, a) = (Throttle::new(2, 9, MINUTE), peer("192.168.0.7"));
        let now = Instant::now();
        for _ in 0..10 {
            t.attempt(a, now).unwrap().succeeded();
        }
        assert!(t.attempt(a, now).is_some());
    }

    #[test]
    fn one_caller_uses_up_only_its_own_attempts_and_all_together_have_a_limit() {
        let t = Throttle::new(3, 5, MINUTE);
        let now = Instant::now();
        let tries = |address: &str| {
            let made = (0..4).filter(|_| t.attempt(peer(address), now).is_some());
            made.count()
        };
        assert_eq!(
            [tries("10.0.0.1"), tries("10.0.0.2"), tries("10.0.0.3")],
            [3, 2, 0]
        );
        assert_eq!(t.attempts.lock().unwrap().1.len(), 5, "refused ones are not kept");
    }

    #[test]
    fn a_caller_is_its_address_or_its_ipv6_network() {
        assert_eq!(peer("::ffff:10.0.0.1"), peer("10.0.0.1"));
        assert_ne!(peer("10.0.0.2"), peer("10.0.0.1"));
        assert_eq!(peer("2001:db8::1"), peer("2001:db8::ffff:0:0:2"));
        assert_ne!(peer("2001:db8::1"), peer("2001:db8:0:1::1"));
    }
}
