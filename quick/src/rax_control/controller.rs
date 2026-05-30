use std::time::Duration;

use haceto::time::sleep;

use crate::{error::Result, rax_control::signal::ControlSignal};

use super::registry::StreamRegistry;

pub struct ControlPlane {
    pub registry: StreamRegistry,
}

impl ControlPlane {
    pub fn new(registry: StreamRegistry) -> Self {
        Self { registry }
    }

    pub async fn send_signal(&self, id: u64, signal: ControlSignal) {
        if let Some(state) = self.registry.get(&id) {
            let mut s = state.lock().await;

            match signal {
                ControlSignal::Cancel => s.cancelled = true,
                ControlSignal::Pause => s.paused = true,
                ControlSignal::Resume => s.paused = false,
                ControlSignal::Priority(p) => s.priority = p,
            }
        }
    }
}

pub async fn controlled_stream(
    stream_id: u64,
    recv: &mut quick_core::RecvStream,
    registry: &StreamRegistry,
    mut on_data: impl FnMut(Vec<u8>),
) -> Result<()> {
    loop {
        let state = match registry.get(&stream_id) {
            Some(state) => state,
            None => break,
        };

        let s = state.lock().await;

        if s.cancelled {
            return Ok(());
        }

        if s.paused {
            drop(s);
            sleep(Duration::from_millis(10)).await;
            continue;
        }

        drop(s);

        let mut buf = [0u8; 4096];
        let n = recv.read(&mut buf).await?;

        let Some(n) = n else {
            break;
        };

        if n == 0 {
            break;
        }

        on_data(buf[..n].to_vec());
    }

    Ok(())
}
