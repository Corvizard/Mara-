//! Limits that keep an internet-facing server standing (plan 0021, Security 5–6):
//! rate limits for guessable endpoints, and caps and timeouts on connections.
//!
//! Every table here is bounded: an attacker cycling through addresses or usernames can't
//! grow memory past a fixed size.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, ready};
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::OwnedSemaphorePermit;
use tokio::time::Sleep;

/* -------------------------------------------------------- rate limits --- */

/// The address to throttle for a request from `peer` (plan 0027). A tunnel or reverse proxy
/// on the server machine (Cloudflare Tunnel, Caddy, nginx) connects from loopback, so every
/// visitor would share one key: one stranger's wrong passwords would hold up everyone's
/// sign-in. From loopback only, the visitor's address is taken from the proxy's header
/// (`CF-Connecting-IP`, else the last `X-Forwarded-For` entry, which the nearest proxy
/// added, else `X-Real-IP`). Other peers can't set it: their headers are ignored.
pub fn client_key(peer: IpAddr, headers: &axum::http::HeaderMap) -> String {
    let forwarded = || {
        let get = |name| headers.get(name).and_then(|v| v.to_str().ok());
        get("cf-connecting-ip")
            .or_else(|| get("x-forwarded-for").and_then(|v| v.rsplit(',').next()))
            .or_else(|| get("x-real-ip"))
            .and_then(|v| v.trim().parse::<IpAddr>().ok())
    };
    let ip = match peer.is_loopback() {
        true => forwarded().unwrap_or(peer),
        false => peer,
    };
    ip_key(ip)
}

/// Most entries a [`Throttle`] keeps; past it, the stalest are dropped.
const MAX_ENTRIES: usize = 50_000;

#[derive(Clone, Copy)]
struct Entry {
    /// Failures in a row.
    fails: u32,
    /// No attempt allowed before this.
    until: Instant,
    last: Instant,
}

/// Failure-based throttle: after `free` failures in a row, each further failure blocks the
/// key for a doubling time, up to `max`. A success clears the key. Used per IP address and
/// per account, so neither many addresses against one account nor one address against many
/// accounts gets far.
pub struct Throttle {
    free: u32,
    base: Duration,
    max: Duration,
    map: Mutex<HashMap<String, Entry>>,
}

impl Throttle {
    pub fn new(free: u32, base: Duration, max: Duration) -> Self {
        Self {
            free,
            base,
            max,
            map: Mutex::default(),
        }
    }

    /// How long `key` must still wait, if it is blocked.
    pub fn blocked(&self, key: &str) -> Option<Duration> {
        let now = Instant::now();
        let map = self.map.lock().unwrap();
        map.get(key)
            .and_then(|e| e.until.checked_duration_since(now))
            .filter(|d| !d.is_zero())
    }

    pub fn failed(&self, key: &str) {
        let now = Instant::now();
        let mut map = self.map.lock().unwrap();
        if map.len() >= MAX_ENTRIES && !map.contains_key(key) {
            prune(&mut map, now, self.max);
        }
        let e = map.entry(key.to_owned()).or_insert(Entry {
            fails: 0,
            until: now,
            last: now,
        });
        // A long quiet spell forgives earlier failures.
        if now.duration_since(e.last) > self.max * 2 {
            e.fails = 0;
        }
        e.fails = e.fails.saturating_add(1);
        e.last = now;
        if e.fails > self.free {
            let n = (e.fails - self.free - 1).min(20);
            e.until = now + (self.base * 2u32.pow(n)).min(self.max);
        }
    }

    pub fn succeeded(&self, key: &str) {
        self.map.lock().unwrap().remove(key);
    }
}

/// Drop entries that no longer block and have been quiet; if still full, the stalest half.
fn prune(map: &mut HashMap<String, Entry>, now: Instant, max: Duration) {
    map.retain(|_, e| e.until > now || now.duration_since(e.last) < max);
    if map.len() >= MAX_ENTRIES {
        let mut lasts: Vec<Instant> = map.values().map(|e| e.last).collect();
        lasts.sort_unstable();
        let cut = lasts[lasts.len() / 2];
        map.retain(|_, e| e.last > cut);
    }
}

/// Fixed-window counter: at most `max` events per key per `window` (sign-ups per address).
pub struct Quota {
    max: u32,
    window: Duration,
    map: Mutex<HashMap<String, (Instant, u32)>>,
}

impl Quota {
    pub fn new(max: u32, window: Duration) -> Self {
        Self {
            max,
            window,
            map: Mutex::default(),
        }
    }

    /// Count one event; false if the key is over its quota (then it isn't counted).
    pub fn take(&self, key: &str) -> bool {
        let now = Instant::now();
        let mut map = self.map.lock().unwrap();
        if map.len() >= MAX_ENTRIES && !map.contains_key(key) {
            map.retain(|_, (start, _)| now.duration_since(*start) < self.window);
            if map.len() >= MAX_ENTRIES {
                return false; // under attack from very many addresses: refuse new ones
            }
        }
        let (start, n) = map.entry(key.to_owned()).or_insert((now, 0));
        if now.duration_since(*start) >= self.window {
            *start = now;
            *n = 0;
        }
        if *n >= self.max {
            return false;
        }
        *n += 1;
        true
    }
}

/// The key for limits per address: IPv4 as is, IPv6 by its /64 (one household or host
/// usually owns a whole /64, so single addresses are free to cycle).
pub fn ip_key(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let s = v6.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
        },
    }
}

/// The limits the API applies, shared by all requests.
pub struct Guards {
    /// Wrong passwords or recovery codes, per address and per account.
    pub login_ip: Throttle,
    pub login_user: Throttle,
    /// Sign-ups per address, and in all (an open server can't be flooded with accounts).
    pub signup_ip: Quota,
    pub signup_all: Quota,
    /// Request bodies (and blobs read for replies) held in memory at once, in KiB.
    budget: Arc<tokio::sync::Semaphore>,
    /// Bytes each account has in flight, so one account can't take the whole budget.
    per_user: Mutex<HashMap<String, usize>>,
}

/// Memory for request bodies and blob replies, in all and per account.
pub const MEMORY_BUDGET: usize = 512 << 20;
pub const MEMORY_PER_USER: usize = 160 << 20;
/// How long a request waits for memory before it's told to come back later.
const BUDGET_WAIT: Duration = Duration::from_secs(30);

impl Default for Guards {
    fn default() -> Self {
        Self {
            // Per address: 10 free tries, then 1 s doubling up to 15 minutes.
            login_ip: Throttle::new(10, Duration::from_secs(1), Duration::from_secs(15 * 60)),
            // Per account: 5 free tries, then 2 s doubling up to 15 minutes (about 100
            // guesses a day). It can be this long because it holds up only devices the
            // account has never used: known devices skip it (plan 0027).
            login_user: Throttle::new(5, Duration::from_secs(2), Duration::from_secs(15 * 60)),
            signup_ip: Quota::new(3, Duration::from_secs(3600)),
            signup_all: Quota::new(30, Duration::from_secs(3600)),
            budget: Arc::new(tokio::sync::Semaphore::new(MEMORY_BUDGET >> 10)),
            per_user: Mutex::default(),
        }
    }
}

/// Memory reserved for one request; given back when dropped.
pub struct Reserved {
    _permits: OwnedSemaphorePermit,
    guards: Arc<Guards>,
    user: String,
    bytes: usize,
}

impl Drop for Reserved {
    fn drop(&mut self) {
        let mut m = self.guards.per_user.lock().unwrap();
        if let Some(n) = m.get_mut(&self.user) {
            *n -= self.bytes;
            if *n == 0 {
                m.remove(&self.user);
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Busy {
    /// The account already has too much in flight.
    User,
    /// The server is out of request memory for now.
    Server,
}

impl Guards {
    /// Login throttling: how long `ip`/`user` must still wait, if at all.
    pub fn login_blocked(&self, ip: &str, user: &str) -> Option<Duration> {
        match (self.login_ip.blocked(ip), self.login_user.blocked(user)) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }

    /// A login from a device the account knows (plan 0027): only its address is throttled,
    /// so guessing at the account doesn't hold up its owner's own devices.
    pub fn device_login_blocked(&self, ip: &str) -> Option<Duration> {
        self.login_ip.blocked(ip)
    }

    /// The result of a known device's login. It leaves the account's count alone: a
    /// success there would hand someone guessing at the account fresh free tries.
    pub fn device_login_result(&self, ip: &str, ok: bool) {
        if ok {
            self.login_ip.succeeded(ip);
        } else {
            self.login_ip.failed(ip);
        }
    }

    pub fn login_result(&self, ip: &str, user: &str, ok: bool) {
        if ok {
            self.login_ip.succeeded(ip);
            self.login_user.succeeded(user);
        } else {
            self.login_ip.failed(ip);
            self.login_user.failed(user);
        }
    }

    /// Reserve `bytes` of memory for `user`, waiting a while for others to finish.
    pub async fn reserve(self: &Arc<Self>, user: &str, bytes: usize) -> Result<Reserved, Busy> {
        let bytes = bytes.max(1);
        {
            let mut m = self.per_user.lock().unwrap();
            let n = m.entry(user.to_owned()).or_insert(0);
            if *n + bytes > MEMORY_PER_USER {
                if *n == 0 {
                    m.remove(user);
                }
                return Err(Busy::User);
            }
            *n += bytes;
        }
        let reserved = Reserved {
            _permits: match tokio::time::timeout(
                BUDGET_WAIT,
                self.budget
                    .clone()
                    .acquire_many_owned(bytes.div_ceil(1024) as u32),
            )
            .await
            {
                Ok(Ok(p)) => p,
                _ => {
                    // Give the account's share back (Reserved isn't built yet).
                    let mut m = self.per_user.lock().unwrap();
                    if let Some(n) = m.get_mut(user) {
                        *n -= bytes;
                        if *n == 0 {
                            m.remove(user);
                        }
                    }
                    return Err(Busy::Server);
                }
            },
            guards: self.clone(),
            user: user.to_owned(),
            bytes,
        };
        Ok(reserved)
    }
}

/* ------------------------------------------------------- connections --- */

/// Most connections at once, in all, and from one address (as [`ip_key`]).
pub const MAX_CONNECTIONS: usize = 1024;
pub const MAX_PER_IP: usize = 32;
/// A connection that moves no bytes either way for this long is closed (slow clients that
/// hold sockets open: "slowloris").
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// No connection lives longer; clients reconnect. Bounds what a trickle can hold.
pub const MAX_LIFETIME: Duration = Duration::from_secs(15 * 60);

/// Admission for new connections.
pub struct Gate {
    all: Arc<tokio::sync::Semaphore>,
    per_ip: Mutex<HashMap<String, usize>>,
}

impl Default for Gate {
    fn default() -> Self {
        Self {
            all: Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS)),
            per_ip: Mutex::default(),
        }
    }
}

/// Held for a connection's life; frees its places when dropped.
pub struct Pass {
    _all: OwnedSemaphorePermit,
    gate: Arc<Gate>,
    key: String,
}

impl Drop for Pass {
    fn drop(&mut self) {
        let mut m = self.gate.per_ip.lock().unwrap();
        if let Some(n) = m.get_mut(&self.key) {
            *n -= 1;
            if *n == 0 {
                m.remove(&self.key);
            }
        }
    }
}

impl Gate {
    /// A place for a connection from `addr`, or None if the server or that address is full.
    /// Loopback has no per-address cap: there it is a tunnel or proxy carrying every
    /// visitor (plan 0027), and only the server machine can connect from it.
    pub fn admit(self: &Arc<Self>, addr: SocketAddr) -> Option<Pass> {
        let all = self.all.clone().try_acquire_owned().ok()?;
        let key = ip_key(addr.ip());
        let mut m = self.per_ip.lock().unwrap();
        let n = m.entry(key.clone()).or_insert(0);
        if *n >= MAX_PER_IP && !addr.ip().is_loopback() {
            return None;
        }
        *n += 1;
        Some(Pass {
            _all: all,
            gate: self.clone(),
            key,
        })
    }
}

/// A connection with an idle timeout and a lifetime limit, holding its [`Pass`].
pub struct Guarded<S> {
    inner: S,
    idle: Pin<Box<Sleep>>,
    end: Pin<Box<Sleep>>,
    _pass: Pass,
}

impl<S> Guarded<S> {
    pub fn new(inner: S, pass: Pass) -> Self {
        Self {
            inner,
            idle: Box::pin(tokio::time::sleep(IDLE_TIMEOUT)),
            end: Box::pin(tokio::time::sleep(MAX_LIFETIME)),
            _pass: pass,
        }
    }

    /// Err once the connection was idle too long or lived too long.
    fn expired(&mut self, cx: &mut Context<'_>) -> io::Result<()> {
        if self.idle.as_mut().poll(cx).is_ready() || self.end.as_mut().poll(cx).is_ready() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "connection timed out",
            ));
        }
        Ok(())
    }

    fn progressed(&mut self) {
        self.idle
            .as_mut()
            .reset(tokio::time::Instant::now() + IDLE_TIMEOUT);
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Guarded<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        match Pin::new(&mut self.inner).poll_read(cx, buf) {
            Poll::Ready(r) => {
                if buf.filled().len() > before {
                    self.progressed();
                }
                Poll::Ready(r)
            }
            Poll::Pending => {
                self.expired(cx)?;
                Poll::Pending
            }
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Guarded<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        if let Poll::Ready(r) = Pin::new(&mut self.inner).poll_write(cx, data) {
            if matches!(r, Ok(n) if n > 0) {
                self.progressed();
            }
            return Poll::Ready(r);
        }
        self.expired(cx)?;
        Poll::Pending
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if let Poll::Ready(r) = Pin::new(&mut self.inner).poll_flush(cx) {
            return Poll::Ready(r);
        }
        self.expired(cx)?;
        Poll::Pending
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        ready!(Pin::new(&mut self.inner).poll_shutdown(cx))?;
        Poll::Ready(Ok(()))
    }
}

/// The client's address, for handlers (`ConnectInfo<PeerAddr>`), from any of our listeners.
#[derive(Clone, Copy, Debug)]
pub struct PeerAddr(pub SocketAddr);

macro_rules! peer_addr_for {
    ($($listener:ty),*) => {$(
        impl axum::extract::connect_info::Connected<axum::serve::IncomingStream<'_, $listener>>
            for PeerAddr
        {
            fn connect_info(stream: axum::serve::IncomingStream<'_, $listener>) -> Self {
                Self(*stream.remote_addr())
            }
        }
    )*};
}

peer_addr_for!(
    PlainListener,
    crate::tls::TlsListener,
    tokio::net::TcpListener
);

/// Plain-HTTP listener (home networks) with the same connection caps and timeouts.
pub struct PlainListener {
    tcp: tokio::net::TcpListener,
    gate: Arc<Gate>,
}

impl PlainListener {
    pub fn new(tcp: tokio::net::TcpListener) -> Self {
        Self {
            tcp,
            gate: Arc::default(),
        }
    }
}

impl axum::serve::Listener for PlainListener {
    type Io = Guarded<tokio::net::TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            match self.tcp.accept().await {
                Ok((stream, addr)) => {
                    if let Some(pass) = self.gate.admit(addr) {
                        return (Guarded::new(stream, pass), addr);
                    }
                }
                // Out of file descriptors and the like: wait instead of spinning.
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.tcp.local_addr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttle_blocks_after_free_failures_and_success_clears() {
        let t = Throttle::new(3, Duration::from_secs(1), Duration::from_secs(60));
        for _ in 0..3 {
            assert!(t.blocked("a").is_none());
            t.failed("a");
        }
        assert!(t.blocked("a").is_none(), "three free failures");
        t.failed("a");
        let d = t.blocked("a").expect("blocked after the fourth");
        assert!(d <= Duration::from_secs(1));
        t.failed("a");
        assert!(t.blocked("a").unwrap() > Duration::from_secs(1), "doubles");
        assert!(t.blocked("b").is_none(), "per key");
        t.succeeded("a");
        assert!(t.blocked("a").is_none());
    }

    #[test]
    fn throttle_delay_is_capped() {
        let t = Throttle::new(0, Duration::from_secs(1), Duration::from_secs(10));
        for _ in 0..100 {
            t.failed("a");
        }
        assert!(t.blocked("a").unwrap() <= Duration::from_secs(10));
    }

    #[test]
    fn throttle_memory_is_bounded() {
        let t = Throttle::new(0, Duration::from_secs(60), Duration::from_secs(60));
        for i in 0..(MAX_ENTRIES + 10) {
            t.failed(&i.to_string());
        }
        assert!(t.map.lock().unwrap().len() <= MAX_ENTRIES);
    }

    #[tokio::test(flavor = "current_thread", start_paused = true)]
    async fn memory_is_reserved_per_user_and_given_back() {
        let g = Arc::new(Guards::default());
        let a = g.reserve("a", MEMORY_PER_USER).await.unwrap();
        assert_eq!(g.reserve("a", 1).await.err(), Some(Busy::User));
        let b = g.reserve("b", MEMORY_PER_USER).await.unwrap();
        let c = g.reserve("c", MEMORY_PER_USER).await.unwrap();
        // 3 × 160 MiB of 512 MiB taken: d can't get its 160 MiB and gives up after waiting.
        assert_eq!(
            g.reserve("d", MEMORY_PER_USER).await.err(),
            Some(Busy::Server)
        );
        assert!(!g.per_user.lock().unwrap().contains_key("d"));
        drop((a, b, c));
        assert!(g.per_user.lock().unwrap().is_empty());
        assert!(g.reserve("d", MEMORY_PER_USER).await.is_ok());
    }

    #[test]
    fn quota_counts_per_window() {
        let q = Quota::new(2, Duration::from_secs(3600));
        assert!(q.take("a") && q.take("a"));
        assert!(!q.take("a"));
        assert!(q.take("b"));
    }

    #[test]
    fn ipv6_is_limited_per_64() {
        let a = ip_key("2001:db8:1:2:aaaa::1".parse().unwrap());
        let b = ip_key("2001:db8:1:2:bbbb::9".parse().unwrap());
        assert_eq!(a, b);
        assert_ne!(a, ip_key("2001:db8:1:3::1".parse().unwrap()));
        assert_eq!(ip_key("::ffff:192.0.2.1".parse().unwrap()), "192.0.2.1");
    }

    #[test]
    fn gate_caps_per_address_and_frees_on_drop() {
        let g = Arc::new(Gate::default());
        let addr: SocketAddr = "192.0.2.1:1".parse().unwrap();
        let passes: Vec<Pass> = (0..MAX_PER_IP).map(|_| g.admit(addr).unwrap()).collect();
        assert!(g.admit(addr).is_none());
        assert!(g.admit("192.0.2.2:1".parse().unwrap()).is_some());
        drop(passes);
        assert!(g.admit(addr).is_some());
        assert!(g.per_ip.lock().unwrap().len() <= 1);
    }

    #[test]
    fn loopback_connections_have_no_per_address_cap() {
        // A local tunnel carries every visitor; only the total applies (plan 0027).
        let g = Arc::new(Gate::default());
        let addr: SocketAddr = "127.0.0.1:1".parse().unwrap();
        let _passes: Vec<Pass> = (0..=MAX_PER_IP).map(|_| g.admit(addr).unwrap()).collect();
    }

    #[test]
    fn visitor_address_comes_from_a_local_proxy_only() {
        use axum::http::{HeaderMap, HeaderValue};
        let h = |pairs: &[(&'static str, &'static str)]| {
            let mut m = HeaderMap::new();
            for (k, v) in pairs {
                m.insert(*k, HeaderValue::from_static(v));
            }
            m
        };
        let local: IpAddr = "127.0.0.1".parse().unwrap();
        let remote: IpAddr = "198.51.100.7".parse().unwrap();
        let cf = h(&[
            ("cf-connecting-ip", "203.0.113.1"),
            ("x-forwarded-for", "203.0.113.9"),
        ]);
        assert_eq!(client_key(local, &cf), "203.0.113.1");
        // The last X-Forwarded-For entry is the one the nearest proxy added.
        let xff = h(&[("x-forwarded-for", "10.0.0.1, 203.0.113.2")]);
        assert_eq!(client_key(local, &xff), "203.0.113.2");
        assert_eq!(
            client_key(local, &h(&[("x-real-ip", "203.0.113.3")])),
            "203.0.113.3"
        );
        // From anywhere else the headers are ignored: they could be made up.
        assert_eq!(client_key(remote, &cf), "198.51.100.7");
        // Nonsense, or no header: the peer itself.
        assert_eq!(
            client_key(local, &h(&[("cf-connecting-ip", "not an ip")])),
            "127.0.0.1"
        );
        assert_eq!(
            client_key("::1".parse().unwrap(), &HeaderMap::new()),
            "0:0:0:0::/64"
        );
    }

    #[tokio::test(flavor = "current_thread", start_paused = true)]
    async fn idle_connections_time_out() {
        use tokio::io::AsyncReadExt;
        let g = Arc::new(Gate::default());
        let (a, _b) = tokio::io::duplex(64);
        let mut c = Guarded::new(a, g.admit("192.0.2.1:1".parse().unwrap()).unwrap());
        let mut buf = [0u8; 8];
        let r = c.read(&mut buf).await; // nothing ever arrives
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::TimedOut);
    }
}
