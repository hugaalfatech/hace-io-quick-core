pub struct BackpressureController;

impl BackpressureController {
    pub fn check(&self) -> PressureLevel {
        PressureLevel::Normal
    }
}

pub enum PressureLevel {
    Normal,
    High,
    Critical,
}