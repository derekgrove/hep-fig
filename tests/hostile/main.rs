//! Inputs nobody should give, but somebody will: every one must end in a figure or in an error message, soon, and
//! never in a panic, a hang or a runaway allocation.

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

/// Run `work` on its own thread and return what it returns; a panic or 20 seconds without an answer fails the test.
fn soon<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = mpsc::channel();
    let worker = std::thread::spawn(move || sender.send(work()));
    match receiver.recv_timeout(Duration::from_secs(20)) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => panic!("{what}: no answer after 20 seconds"),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            let _ = worker.join();
            panic!("{what}: panicked")
        }
    }
}
