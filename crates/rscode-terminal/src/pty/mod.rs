//! Platform PTY/ConPTY process spawning and I/O handles.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub(crate) use unix::PtyHandle;
#[cfg(windows)]
pub(crate) use windows::PtyHandle;

/// Events delivered from the background PTY reader thread to the session consumer.
#[derive(Debug)]
pub(crate) enum PtyEvent {
    /// Coalesced output bytes read from the PTY master stream.
    Output(Vec<u8>),
    /// Child process exited with the given exit status.
    Exited(i32),
}
