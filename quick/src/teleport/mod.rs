use crate::{error::Result, session::QuickSession};

/// `fn_teleport` handles the teleportation of payloads using the QUICK transport layer.
/// 
/// # Arguments
/// - `session`: A `QuickSession` object that manages the QUIC connection.
/// - `payload`: The data to be sent over the transport layer.
/// 
/// # Returns
/// - A `Result` containing the response payload or an error.
/// 
/// # Example
/// ```rust
/// let session = QuickSession::new();
/// let response = fn_teleport(&session, vec![1, 2, 3]).await?;
/// ```
pub async fn fn_teleport(session: &QuickSession, payload: Vec<u8>) -> Result<Vec<u8>> {
    let mut ch = session.open_fn_channel().await?;
    ch.send_atrino(payload).await?;
    let result = ch.recv_aton().await?;
    Ok(result)
}
