pub struct RacexIntent {
    pub fan: alloc::string::String,
    pub payload: alloc::vec::Vec<u8>,
}

pub struct RacexStream {
    pub tokens: alloc::vec::Vec<Token>,
}

pub struct Token {
    pub id: i32,
    pub text: alloc::string::String,
}