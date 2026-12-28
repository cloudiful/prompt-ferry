//! The framed transport of a peer link.
//!
//! A peer link speaks two frame kinds: the JSON frames of the handshake
//! phase and the binary frames of the existing bridge codec. The transport
//! is abstracted so the handshake and the session are transport independent
//! and can be driven by in-memory streams.

#[cfg(test)]
use anyhow::anyhow;
use peerweave::WebSocketLimits;
pub(crate) use peerweave::transport::{
    AxumPeerReader, AxumPeerWriter, TungstenitePeerReader, TungstenitePeerWriter,
};
pub use peerweave::transport::{PeerFrame, PeerReader, PeerWriter};
use tokio_tungstenite::WebSocketStream;

/// Split an accepted websocket into its two halves.
pub(crate) fn axum_peer_transport(
    socket: axum::extract::ws::WebSocket,
) -> (AxumPeerReader, AxumPeerWriter) {
    peerweave::transport::axum_peer_transport(socket, peer_websocket_limits())
}

/// The websocket limits of an authenticated peer link.
///
/// The link is authenticated before the upgrade, so the frames of the link
/// may be as large as the bridge contract allows. The limits are the ones of
/// the bridge, so a legitimate frame is never refused by a smaller default.
pub(crate) fn peer_socket_config() -> tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
    peerweave::transport::websocket_config(peer_websocket_limits())
}

fn peer_websocket_limits() -> WebSocketLimits {
    WebSocketLimits {
        max_frame_bytes: peer_max_frame_bytes(),
        max_message_bytes: peer_max_message_bytes(),
    }
}

/// The biggest frame of a peer link.
///
/// The frame of a peer link is a peer envelope around a bridge frame, so the
/// limit of the bridge grows by the biggest header of an envelope.
pub(crate) fn peer_max_frame_bytes() -> usize {
    crate::bridge::wire::BRIDGE_WS_MAX_FRAME_BYTES + super::wire::PEER_ENVELOPE_MAX_HEADER_BYTES
}

/// The biggest message of a peer link.
pub(crate) fn peer_max_message_bytes() -> usize {
    crate::bridge::wire::BRIDGE_WS_MAX_MESSAGE_BYTES + super::wire::PEER_ENVELOPE_MAX_HEADER_BYTES
}

/// Split a dialed websocket into its two halves.
pub(crate) fn tungstenite_peer_transport<S>(
    socket: WebSocketStream<S>,
) -> (TungstenitePeerReader<S>, TungstenitePeerWriter<S>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send,
{
    peerweave::transport::tungstenite_peer_transport(socket, peer_websocket_limits())
}

/// An in-memory peer link.
///
/// The two halves exchange frames over bounded channels, so the handshake
/// and the session can be exercised without a socket and without a server.
#[cfg(test)]
pub(crate) struct MemoryPeer {
    /// The frames this half writes.
    outbound: tokio::sync::mpsc::Sender<PeerFrame>,
    /// The frames this half reads.
    inbound: tokio::sync::mpsc::Receiver<PeerFrame>,
}

/// The reading half of an in-memory peer link.
#[cfg(test)]
pub(crate) struct MemoryPeerReader {
    inbound: tokio::sync::mpsc::Receiver<PeerFrame>,
}

/// The writing half of an in-memory peer link.
#[cfg(test)]
pub(crate) struct MemoryPeerWriter {
    outbound: tokio::sync::mpsc::Sender<PeerFrame>,
}

#[cfg(test)]
impl MemoryPeer {
    /// Build the two halves of an in-memory link.
    ///
    /// The frames of one half reach the other half: the link is a pipe
    /// between the two sides, not two pipes into themselves.
    pub(crate) fn pair(buffer: usize) -> (MemoryPeer, MemoryPeer) {
        let (left_tx, right_rx) = tokio::sync::mpsc::channel(buffer);
        let (right_tx, left_rx) = tokio::sync::mpsc::channel(buffer);
        (
            MemoryPeer {
                outbound: left_tx,
                inbound: left_rx,
            },
            MemoryPeer {
                outbound: right_tx,
                inbound: right_rx,
            },
        )
    }

    /// Split the half into its reading and its writing part.
    pub(crate) fn into_halves(self) -> (MemoryPeerReader, MemoryPeerWriter) {
        (
            MemoryPeerReader {
                inbound: self.inbound,
            },
            MemoryPeerWriter {
                outbound: self.outbound,
            },
        )
    }
}

#[cfg(test)]
impl PeerReader for MemoryPeerReader {
    async fn recv(&mut self) -> anyhow::Result<Option<PeerFrame>> {
        Ok(self.inbound.recv().await)
    }
}

#[cfg(test)]
impl PeerWriter for MemoryPeerWriter {
    async fn send_binary(&mut self, bytes: Vec<u8>) -> anyhow::Result<()> {
        self.outbound
            .send(PeerFrame::Binary(bytes))
            .await
            .map_err(|_| anyhow!("the peer link is closed"))
    }

    async fn flush(&mut self) -> anyhow::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{peer_max_frame_bytes, peer_max_message_bytes, peer_socket_config};
    use crate::bridge::wire::BRIDGE_WS_MAX_FRAME_BYTES;

    #[test]
    fn the_peer_link_uses_the_limits_of_the_bridge_contract() {
        let config = peer_socket_config();
        assert_eq!(
            config.max_frame_size,
            Some(BRIDGE_WS_MAX_FRAME_BYTES + super::super::wire::PEER_ENVELOPE_MAX_HEADER_BYTES)
        );
        assert_eq!(config.max_message_size, Some(peer_max_message_bytes()));
        assert!(peer_max_frame_bytes() > BRIDGE_WS_MAX_FRAME_BYTES);
    }
}
