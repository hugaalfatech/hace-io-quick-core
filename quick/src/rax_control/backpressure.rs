#[derive(Clone, Copy, Debug)]
pub struct Backpressure {
    pub max_active_streams: usize,
}

impl Backpressure {
    pub fn should_throttle(&self, current: usize) -> bool {
        current > self.max_active_streams
    }
}
