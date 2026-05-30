#[derive(Debug)]
pub enum QuickError {
    Closed,
    SendFailed,
    RecvFailed,
    SizeExceeded,
}

pub type QuickResult<T> = Result<T, QuickError>;