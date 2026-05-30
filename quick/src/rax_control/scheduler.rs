use super::registry::StreamState;

pub fn compute_score(state: &StreamState) -> i32 {
    let base = state.priority as i32 * 10;

    if state.cancelled {
        return -1000;
    }

    if state.paused {
        return -100;
    }

    base
}
