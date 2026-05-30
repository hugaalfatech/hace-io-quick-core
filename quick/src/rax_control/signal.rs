#[derive(Clone, Debug)]
pub enum ControlSignal {
    Cancel,
    Pause,
    Resume,
    Priority(u8),
}
