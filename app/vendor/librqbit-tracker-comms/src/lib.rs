/// Pro Internet Manager: with a proxy, trackers that need UDP are not used, because UDP does not go
/// through the proxy.
pub static NO_UDP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

mod tracker_comms;
mod tracker_comms_http;
mod tracker_comms_udp;

pub use tracker_comms::*;
pub use tracker_comms_udp::UdpTrackerClient;
