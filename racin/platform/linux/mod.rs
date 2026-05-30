pub struct LinuxBackend;

impl LinuxBackend {
    pub fn create_arena(&self) -> alloc::string::String {
        "/racin_arena".to_string()
    }
}