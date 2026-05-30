use std::cmp::Ordering;
use std::collections::BinaryHeap;
use crate::rax::context::RaxContext;

#[derive(Eq)]
struct Task {
    priority: u8,
    stream_id: u32,
}

impl Ord for Task {
    fn cmp(&self, other: &Self) -> Ordering {
        other.priority.cmp(&self.priority) // lower = higher priority
    }
}

impl PartialOrd for Task {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Task {
    fn eq(&self, other: &Self) -> bool {
        self.stream_id == other.stream_id
    }
}

pub struct Scheduler {
    heap: BinaryHeap<Task>,
}

impl Scheduler {
    pub fn new() -> Self {
        Self {
            heap: BinaryHeap::new(),
        }
    }

    pub fn push(&mut self, ctx: &RaxContext) {
        self.heap.push(Task {
            priority: ctx.priority,
            stream_id: ctx.stream_id,
        });
    }

    pub fn pop(&mut self) -> Option<u32> {
        self.heap.pop().map(|t| t.stream_id)
    }
}