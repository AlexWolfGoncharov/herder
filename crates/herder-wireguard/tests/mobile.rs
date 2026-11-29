//! A tunnel on a mobile network: through a NAT that forgets idle mappings, across a change of
//! path, and over a link that loses a handshake. In real time, over loopback UDP: boringtun's
//! timers run on the system's clock.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use herder_wireguard::{Endpoint, IpCidr, Key, Peer, TcpStream, Tunnel, TunnelConfig};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UdpSocket;

const HUB: Ipv4Addr = Ipv4Addr::new(10, 247, 0, 1);
const DEVICE: Ipv4Addr = Ipv4Addr::new(10, 247, 0, 2);
const SERVICE: u16 = 7447;

/// One device address's way through the NAT: a socket of its own towards the endpoint.
struct Mapping {
    inner: Arc<UdpSocket>,
    last_out: Arc<Mutex<Instant>>,
    alive: Arc<AtomicBool>,
}

/// A NAT between the device and the endpoint, as a mobile carrier's: each address the
/// device sends from is mapped to a port of its own, which is forgotten `idle` after the
/// device last sent through it; the endpoint's datagrams to a forgotten port go nowhere.
struct Nat {
    addr: SocketAddr,
    mappings: Arc<Mutex<HashMap<SocketAddr, Mapping>>>,
    /// Device addresses whose path is gone, as a Wi-Fi network the device left.
    dead: Arc<Mutex<Vec<SocketAddr>>>,
    /// Handshake initiations still to be lost on the way.
    lose_initiations: Arc<AtomicUsize>,
}

impl Nat {
    async fn new(endpoint: SocketAddr, idle: Duration) -> Self {
        let outer = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let nat = Self {
            addr: outer.local_addr().unwrap(),
            mappings: Arc::default(),
            dead: Arc::default(),
            lose_initiations: Arc::default(),
        };
        let (mappings, dead, lose) = (
            Arc::clone(&nat.mappings),
            Arc::clone(&nat.dead),
            Arc::clone(&nat.lose_initiations),
        );
        tokio::spawn(async move {
            let mut buf = vec![0u8; 2048];
            loop {
                let (len, device) = outer.recv_from(&mut buf).await.unwrap();
                if dead.lock().unwrap().contains(&device) {
                    continue;
                }
                if buf[0] == 1
                    && lose
                        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                        .is_ok()
                {
                    continue;
                }
                let inner = {
                    let mut mappings = mappings.lock().unwrap();
                    let fresh = mappings.get(&device).is_some_and(|mapping| {
                        mapping.alive.load(Ordering::SeqCst)
                            && mapping.last_out.lock().unwrap().elapsed() < idle
                    });
                    if !fresh {
                        if let Some(old) = mappings.remove(&device) {
                            old.alive.store(false, Ordering::SeqCst);
                        }
                        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
                        socket.set_nonblocking(true).unwrap();
                        let inner = Arc::new(UdpSocket::from_std(socket).unwrap());
                        let mapping = Mapping {
                            inner: Arc::clone(&inner),
                            last_out: Arc::new(Mutex::new(Instant::now())),
                            alive: Arc::new(AtomicBool::new(true)),
                        };
                        back(
                            &mapping,
                            Arc::clone(&outer),
                            device,
                            idle,
                            Arc::clone(&dead),
                        );
                        mappings.insert(device, mapping);
                    }
                    let mapping = &mappings[&device];
                    *mapping.last_out.lock().unwrap() = Instant::now();
                    Arc::clone(&mapping.inner)
                };
                let _ = inner.send_to(&buf[..len], endpoint).await;
            }
        });
        nat
    }

    /// The device's paths so far are gone.
    fn kill_paths(&self) {
        let mappings = self.mappings.lock().unwrap();
        self.dead.lock().unwrap().extend(mappings.keys().copied());
    }

    /// Forgets every mapping at once.
    fn forget(&self) {
        for mapping in self.mappings.lock().unwrap().values() {
            mapping.alive.store(false, Ordering::SeqCst);
        }
    }
}

/// Forwards what the endpoint sends to `mapping`'s port back to `device`, while the mapping
/// is remembered and the device's path is there.
fn back(
    mapping: &Mapping,
    outer: Arc<UdpSocket>,
    device: SocketAddr,
    idle: Duration,
    dead: Arc<Mutex<Vec<SocketAddr>>>,
) {
    let (inner, last_out, alive) = (
        Arc::clone(&mapping.inner),
        Arc::clone(&mapping.last_out),
        Arc::clone(&mapping.alive),
    );
    tokio::spawn(async move {
        let mut buf = vec![0u8; 2048];
        loop {
            let Ok(len) = inner.recv(&mut buf).await else {
                return;
            };
            let remembered =
                alive.load(Ordering::SeqCst) && last_out.lock().unwrap().elapsed() < idle;
            if !remembered {
                alive.store(false, Ordering::SeqCst);
                continue;
            }
            if dead.lock().unwrap().contains(&device) {
                continue;
            }
            let _ = outer.send_to(&buf[..len], device).await;
        }
    });
}

/// An endpoint that takes the device's key, and a tunnel to it through `nat`, sending a
/// keepalive every `keepalive` seconds.
async fn endpoint(key: Key) -> Arc<Endpoint> {
    let endpoint = Endpoint::bind(
        "127.0.0.1:0".parse().unwrap(),
        Key::generate().unwrap(),
        IpCidr::new(HUB.into(), 16),
        SocketAddr::new(HUB.into(), SERVICE),
    )
    .await
    .unwrap();
    endpoint.set_peers(vec![Peer {
        public_key: key.public(),
        address: DEVICE.into(),
    }]);
    Arc::new(endpoint)
}

async fn tunnel(endpoint: &Endpoint, nat: &Nat, key: Key, keepalive: u16) -> Tunnel {
    Tunnel::open(TunnelConfig {
        private_key: key,
        peer_public_key: endpoint.public_key(),
        preshared_key: None,
        endpoint: nat.addr.to_string(),
        addresses: vec![(IpAddr::V4(DEVICE), 32)],
        persistent_keepalive: keepalive,
    })
    .await
    .unwrap()
}

/// A connection through `tunnel`, and the endpoint's side of it.
async fn connection(endpoint: &Endpoint, tunnel: &Tunnel) -> (TcpStream, TcpStream) {
    let device = tunnel
        .connect(SocketAddr::new(HUB.into(), SERVICE))
        .await
        .unwrap();
    let hub = tokio::time::timeout(Duration::from_secs(2), endpoint.accept())
        .await
        .unwrap()
        .unwrap()
        .stream;
    (device, hub)
}

/// Whether `bytes` sent on `from` arrive on `to` within `within`.
async fn arrives(from: &mut TcpStream, to: &mut TcpStream, bytes: &[u8], within: Duration) -> bool {
    from.write_all(bytes).await.unwrap();
    let mut got = vec![0u8; bytes.len()];
    matches!(
        tokio::time::timeout(within, to.read_exact(&mut got)).await,
        Ok(Ok(_)) if got == bytes
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn keepalives_keep_a_forgetful_nat_open_for_the_servers_packets() {
    let key = Key::generate().unwrap();
    let endpoint = endpoint(key).await;
    let nat = Nat::new(endpoint.local_addr(), Duration::from_secs(2)).await;
    let tunnel = tunnel(&endpoint, &nat, key, 1).await;
    let (mut device, mut hub) = connection(&endpoint, &tunnel).await;
    assert!(arrives(&mut device, &mut hub, b"hello", Duration::from_secs(1)).await);

    // Longer than the NAT keeps an idle mapping, with nothing to carry.
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(
        arrives(&mut hub, &mut device, b"news", Duration::from_secs(1)).await,
        "the server's packets found the NAT's mapping gone"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_server_follows_a_keepalive_from_a_new_mapping() {
    let key = Key::generate().unwrap();
    let endpoint = endpoint(key).await;
    let nat = Nat::new(endpoint.local_addr(), Duration::from_secs(30)).await;
    let tunnel = tunnel(&endpoint, &nat, key, 1).await;
    let (mut device, mut hub) = connection(&endpoint, &tunnel).await;
    assert!(arrives(&mut device, &mut hub, b"hello", Duration::from_secs(1)).await);

    // Once the connection is quiet, the carrier's NAT forgets the device, whose next
    // keepalive gets a new port.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    nat.forget();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        arrives(&mut hub, &mut device, b"news", Duration::from_secs(1)).await,
        "the server kept sending to the forgotten port"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_connection_carries_on_across_a_change_of_network() {
    let key = Key::generate().unwrap();
    let endpoint = endpoint(key).await;
    let nat = Nat::new(endpoint.local_addr(), Duration::from_secs(30)).await;
    let tunnel = tunnel(&endpoint, &nat, key, 25).await;
    let (mut device, mut hub) = connection(&endpoint, &tunnel).await;
    assert!(arrives(&mut device, &mut hub, b"hello", Duration::from_secs(1)).await);

    // Wi-Fi to cellular: the old path is gone, with what was sent on it and TCP's first
    // retransmission, and a moment later the app says the network changed.
    nat.kill_paths();
    device.write_all(b"lost").await.unwrap();
    tokio::time::sleep(Duration::from_millis(1200)).await;
    tunnel.roam();
    let started = Instant::now();
    let mut lost = [0u8; 4];
    tokio::time::timeout(Duration::from_secs(1), hub.read_exact(&mut lost))
        .await
        .expect("what the old path lost waited for TCP's timer")
        .unwrap();
    assert_eq!(&lost, b"lost");
    assert!(arrives(&mut device, &mut hub, b"up", Duration::from_secs(1)).await);
    assert!(arrives(&mut hub, &mut device, b"down", Duration::from_secs(1)).await);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lost_handshake_is_sent_again_within_a_second_or_so() {
    let key = Key::generate().unwrap();
    let endpoint = endpoint(key).await;
    let nat = Nat::new(endpoint.local_addr(), Duration::from_secs(30)).await;
    nat.lose_initiations.store(1, Ordering::SeqCst);
    let tunnel = tunnel(&endpoint, &nat, key, 25).await;
    let started = Instant::now();
    let (mut device, mut hub) = connection(&endpoint, &tunnel).await;
    assert!(
        started.elapsed() < Duration::from_millis(1800),
        "{:?}",
        started.elapsed()
    );
    assert!(arrives(&mut device, &mut hub, b"hello", Duration::from_secs(1)).await);
}
