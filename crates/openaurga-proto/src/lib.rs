//! Packet formats and frame reassembly for the AURGA Viewer local protocol.
//! Nothing here touches the network, so every client can share it.

pub mod discovery;
pub mod manage;
pub mod packet;
pub mod passcode;
pub mod regions;
pub mod session;
pub mod sps;
pub mod video;
pub mod wake;

pub const DISCOVERY_PORT: u16 = 32469;
pub const SESSION_PORT: u16 = 36459;
pub const CLIENT_PORT: u16 = 36549;
