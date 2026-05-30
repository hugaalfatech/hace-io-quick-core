use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

pub struct TokenEntry {
    pub token_id: i32,
    pub logprob: f32,
    pub flags: u8,
}

pub struct TokenRingBuffer {
    pub head: AtomicU64,
    pub tail: AtomicU64,
    pub capacity: u32,
    _data: Vec<TokenEntry>,
}

impl TokenRingBuffer {
    pub fn new() -> Self {
        Self {
            head: AtomicU64::new(0),
            tail: AtomicU64::new(0),
            capacity: 2048,
            _data: Vec::new(),
        }
    }
}

pub struct SignalChannel;

impl SignalChannel {
    pub fn signal(&self) {}
}