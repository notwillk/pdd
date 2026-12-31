//! Runs work on untrusted input that might never finish.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

/// Far longer than any real file needs.
const TIME_LIMIT: Duration = Duration::from_secs(2);

/// Enough for the deepest nesting that can be reached within the time limit.
const STACK_SIZE: usize = 64 * 1024 * 1024;

/// Runs `work` on its own thread. After `TIME_LIMIT` it is abandoned, not stopped,
/// and the error says why there is no result.
pub fn run<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(move || {
            // Fails only if the caller has already given up.
            let _ = sender.send(work());
        })
        .map_err(|error| format!("cannot start a thread: {error}"))?;
    receiver
        .recv_timeout(TIME_LIMIT)
        .map_err(|error| match error {
            RecvTimeoutError::Timeout => {
                format!("it took longer than {} seconds", TIME_LIMIT.as_secs())
            }
            RecvTimeoutError::Disconnected => "it crashed the parser".to_string(),
        })
}
