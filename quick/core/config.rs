#[derive(Clone)]
pub struct QuickConfig {
    pub max_packet_size: usize,
    pub channel_buffer: usize,
}

impl Default for QuickConfig {
    fn default() -> Self {
        Self {
            max_packet_size: 64 * 1024,
            channel_buffer: 1024,
        }
    }
}