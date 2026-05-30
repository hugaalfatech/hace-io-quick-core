pub struct WindowsBackend;

impl WindowsBackend {
    pub fn create_arena(&self) -> alloc::string::String {
        "Global\\RacinArena".to_string()
    }
}