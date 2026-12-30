//! Hostile-input stress suite: every pathological input must either render a valid figure or
//! return a clean error quickly, never panicking, hanging, or blowing up memory.

mod curves;
mod plots;
mod render;
mod scene;
mod spec;
mod styles;
mod workflows;
mod yields_report;

use std::sync::mpsc;
use std::time::Duration;

/// Runs `work` on a worker thread, failing the test if it panics or exceeds 60 seconds.
fn soon<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = mpsc::channel();
    let worker = std::thread::spawn(move || sender.send(work()));
    match receiver.recv_timeout(Duration::from_secs(60)) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => panic!("{what}: no answer after 60 seconds"),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            let _ = worker.join();
            panic!("{what}: panicked")
        }
    }
}
