//! UDP socket shared by discovery and the session.

use socket2::{Domain, Protocol, Socket, Type};
use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub struct Datagram {
    pub at: Instant,
    pub from: SocketAddr,
    pub data: Vec<u8>,
}

/// `T` is any other message that should wake the receiver.
pub enum Incoming<T> {
    Datagram(Datagram),
    Other(T),
}

pub struct Link<T = ()> {
    socket: UdpSocket,
    incoming: Receiver<Incoming<T>>,
    sender: Sender<Incoming<T>>,
    closed: Arc<AtomicBool>,
    pub port: u16,
}

impl<T: Send + 'static> Link<T> {
    pub fn open() -> io::Result<Self> {
        let (sender, incoming) = channel();
        let (socket, closed, port) = listen(&sender)?;
        Ok(Self { socket, incoming, sender, closed, port })
    }

    /// Goes on from another local port, so that a device takes this for a new client. Keeps the queue.
    pub fn renew(&mut self) -> io::Result<()> {
        // The old socket is still open here, so the new one can't get the same port.
        let (socket, closed, port) = listen(&self.sender)?;
        self.close();
        (self.socket, self.closed, self.port) = (socket, closed, port);
        Ok(())
    }

    /// Lets other threads put messages in the queue.
    pub fn sender(&self) -> Sender<Incoming<T>> {
        self.sender.clone()
    }

    pub fn send(&self, data: &[u8], to: SocketAddr) {
        // Unreachable addresses are normal while scanning, and lost packets are repeated.
        let _ = self.socket.send_to(data, to);
    }

    pub fn receive_any(&self, wait: Duration) -> Option<Incoming<T>> {
        self.incoming.recv_timeout(wait).ok()
    }

    /// Waits for a datagram only. Other messages are dropped.
    pub fn receive(&self, wait: Duration) -> Option<Datagram> {
        match self.receive_any(wait) {
            Some(Incoming::Datagram(d)) => Some(d),
            _ => None,
        }
    }
}

impl<T> Link<T> {
    fn close(&self) {
        // The reading thread is blocked, so wake it with a packet to ourselves.
        self.closed.store(true, Ordering::Relaxed);
        let _ = self.socket.send_to(&[], (Ipv4Addr::LOCALHOST, self.port));
    }
}

impl<T> Drop for Link<T> {
    fn drop(&mut self) {
        self.close();
    }
}

/// Opens a socket and passes on what arrives there. Returns it with its stop signal and port.
fn listen<T: Send + 'static>(to: &Sender<Incoming<T>>) -> io::Result<(UdpSocket, Arc<AtomicBool>, u16)> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // The Windows default of 64 KB is smaller than one burst of video.
    let _ = socket.set_recv_buffer_size(4 << 20);
    // On Linux, packets to addresses nobody has fill this for seconds while searching a network.
    let _ = socket.set_send_buffer_size(4 << 20);
    let at = |port| SocketAddr::from(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port)).into();
    socket.bind(&at(openaurga_proto::CLIENT_PORT)).or_else(|_| socket.bind(&at(0)))?;
    let socket: UdpSocket = socket.into();
    let port = socket.local_addr()?.port();

    // A reading thread gives exact arrival times. Socket timeouts are coarse on Windows.
    let send = to.clone();
    let reader = socket.try_clone()?;
    let closed = Arc::new(AtomicBool::new(false));
    let stop = closed.clone();
    thread::spawn(move || {
        let mut buf = vec![0u8; 65536];
        while !stop.load(Ordering::Relaxed) {
            match reader.recv_from(&mut buf) {
                Ok((n, from)) => {
                    let d = Datagram { at: Instant::now(), from, data: buf[..n].to_vec() };
                    if send.send(Incoming::Datagram(d)).is_err() {
                        return;
                    }
                }
                // Windows reports an earlier unreachable address here. It is harmless.
                Err(_) => thread::sleep(Duration::from_millis(1)),
            }
        }
    });
    Ok((socket, closed, port))
}
