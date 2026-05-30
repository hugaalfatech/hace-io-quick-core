pub trait RacTransport {
    type Error;

    fn send(&mut self, _data: &[u8]) -> Result<(), Self::Error>;
    fn recv(&mut self) -> alloc::vec::Vec<u8>;
}