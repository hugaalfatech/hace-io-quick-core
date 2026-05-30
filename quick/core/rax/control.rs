#[derive(Debug, Clone)]
pub enum RaxSignal {
    Cancel { stream_id: u32 },
    Pause { stream_id: u32 },
    Resume { stream_id: u32 },
    Priority { stream_id: u32, level: u8 },
}