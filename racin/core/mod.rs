pub struct RacinConfig {
    pub arena_size_mb: usize,
    pub max_slots: u32,
    pub thermal_governor: bool,
}

impl Default for RacinConfig {
    fn default() -> Self {
        Self {
            arena_size_mb: 256,
            max_slots: 8,
            thermal_governor: true,
        }
    }
}

pub struct RacinCore {
    config: RacinConfig,
}

impl RacinCore {
    pub fn init(config: RacinConfig) -> Self {
        Self { config }
    }

    pub fn shutdown(self) {}
}