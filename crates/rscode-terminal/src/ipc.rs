//! Binary framed IPC protocol for PTY byte streams and control messages.
//!
//! Wire format per frame:
//! `[kind: u8][len: u32 LE][payload: len bytes]`

#![forbid(unsafe_code)]

use thiserror::Error;

/// Maximum permitted payload length per frame (16 MiB) to guard against corrupt streams.
pub const MAX_FRAME_PAYLOAD_LEN: usize = 16 * 1024 * 1024;

const FRAME_HEADER_LEN: usize = 5;

const KIND_OUTPUT: u8 = 1;
const KIND_INPUT: u8 = 2;
const KIND_RESIZE: u8 = 3;
const KIND_EXITED: u8 = 4;
const KIND_SHUTDOWN: u8 = 5;

/// A single framed message exchanged across the PTY IPC boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PtyFrame {
    /// Raw terminal output bytes emitted by the child PTY.
    Output(Vec<u8>),
    /// Raw user input bytes destined for the child PTY.
    Input(Vec<u8>),
    /// Terminal viewport resize event in columns and rows.
    Resize {
        /// New column count.
        cols: u16,
        /// New row count.
        rows: u16,
    },
    /// Child process exit notification.
    Exited {
        /// Process exit code (or negated signal / platform status).
        exit_code: i32,
    },
    /// Graceful shutdown request.
    Shutdown,
}

/// Decoding errors produced by [`FrameDecoder`].
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum IpcError {
    /// Encountered an unrecognized frame kind byte.
    #[error("unknown PTY IPC frame kind: {0}")]
    UnknownKind(u8),
    /// Frame payload exceeded [`MAX_FRAME_PAYLOAD_LEN`].
    #[error("PTY IPC frame payload too large: {len} bytes (max {max})")]
    PayloadTooLarge {
        /// Declared payload byte length.
        len: usize,
        /// Maximum allowed byte length.
        max: usize,
    },
    /// Fixed-size control frame had an unexpected payload length.
    #[error("invalid payload length for frame kind {kind}: expected {expected}, got {actual}")]
    InvalidPayloadLength {
        /// Frame kind discriminant.
        kind: u8,
        /// Expected byte length.
        expected: usize,
        /// Actual byte length.
        actual: usize,
    },
}

impl PtyFrame {
    /// Appends the binary-encoded representation of this frame onto `out`.
    pub fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Self::Output(bytes) => {
                let len = u32::try_from(bytes.len()).expect("frame payload fits in u32");
                out.reserve(FRAME_HEADER_LEN + bytes.len());
                out.push(KIND_OUTPUT);
                out.extend_from_slice(&len.to_le_bytes());
                out.extend_from_slice(bytes);
            }
            Self::Input(bytes) => {
                let len = u32::try_from(bytes.len()).expect("frame payload fits in u32");
                out.reserve(FRAME_HEADER_LEN + bytes.len());
                out.push(KIND_INPUT);
                out.extend_from_slice(&len.to_le_bytes());
                out.extend_from_slice(bytes);
            }
            Self::Resize { cols, rows } => {
                out.reserve(FRAME_HEADER_LEN + 4);
                out.push(KIND_RESIZE);
                out.extend_from_slice(&4u32.to_le_bytes());
                out.extend_from_slice(&cols.to_le_bytes());
                out.extend_from_slice(&rows.to_le_bytes());
            }
            Self::Exited { exit_code } => {
                out.reserve(FRAME_HEADER_LEN + 4);
                out.push(KIND_EXITED);
                out.extend_from_slice(&4u32.to_le_bytes());
                out.extend_from_slice(&exit_code.to_le_bytes());
            }
            Self::Shutdown => {
                out.reserve(FRAME_HEADER_LEN);
                out.push(KIND_SHUTDOWN);
                out.extend_from_slice(&0u32.to_le_bytes());
            }
        }
    }
}

/// Streaming decoder for [`PtyFrame`] byte streams.
#[derive(Clone, Debug, Default)]
pub struct FrameDecoder {
    buf: Vec<u8>,
    read_pos: usize,
}

impl FrameDecoder {
    /// Creates an empty decoder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends raw incoming bytes from a transport stream.
    pub fn push(&mut self, bytes: &[u8]) {
        if self.read_pos > 0 && self.read_pos == self.buf.len() {
            self.buf.clear();
            self.read_pos = 0;
        }
        self.buf.extend_from_slice(bytes);
    }

    /// Number of unconsumed bytes currently buffered.
    #[must_use]
    pub fn buffered_len(&self) -> usize {
        self.buf.len().saturating_sub(self.read_pos)
    }

    /// Attempts to decode the next complete frame from the internal buffer.
    ///
    /// Returns `Ok(None)` when more bytes are needed.
    ///
    /// # Errors
    ///
    /// Returns [`IpcError`] if the stream header is invalid or exceeds size limits.
    pub fn decode(&mut self) -> Result<Option<PtyFrame>, IpcError> {
        let available = self.buffered_len();
        if available < FRAME_HEADER_LEN {
            return Ok(None);
        }

        let start = self.read_pos;
        let kind = self.buf[start];
        let payload_len = u32::from_le_bytes([
            self.buf[start + 1],
            self.buf[start + 2],
            self.buf[start + 3],
            self.buf[start + 4],
        ]) as usize;

        if !matches!(
            kind,
            KIND_OUTPUT | KIND_INPUT | KIND_RESIZE | KIND_EXITED | KIND_SHUTDOWN
        ) {
            return Err(IpcError::UnknownKind(kind));
        }

        if payload_len > MAX_FRAME_PAYLOAD_LEN {
            return Err(IpcError::PayloadTooLarge {
                len: payload_len,
                max: MAX_FRAME_PAYLOAD_LEN,
            });
        }

        let frame_len = FRAME_HEADER_LEN + payload_len;
        if available < frame_len {
            return Ok(None);
        }

        let payload = &self.buf[start + FRAME_HEADER_LEN..start + frame_len];
        let frame = match kind {
            KIND_OUTPUT => PtyFrame::Output(payload.to_vec()),
            KIND_INPUT => PtyFrame::Input(payload.to_vec()),
            KIND_RESIZE => {
                if payload.len() != 4 {
                    return Err(IpcError::InvalidPayloadLength {
                        kind,
                        expected: 4,
                        actual: payload.len(),
                    });
                }
                let cols = u16::from_le_bytes([payload[0], payload[1]]);
                let rows = u16::from_le_bytes([payload[2], payload[3]]);
                PtyFrame::Resize { cols, rows }
            }
            KIND_EXITED => {
                if payload.len() != 4 {
                    return Err(IpcError::InvalidPayloadLength {
                        kind,
                        expected: 4,
                        actual: payload.len(),
                    });
                }
                let exit_code =
                    i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
                PtyFrame::Exited { exit_code }
            }
            KIND_SHUTDOWN => {
                if !payload.is_empty() {
                    return Err(IpcError::InvalidPayloadLength {
                        kind,
                        expected: 0,
                        actual: payload.len(),
                    });
                }
                PtyFrame::Shutdown
            }
            _ => unreachable!("kind validated above"),
        };

        self.read_pos += frame_len;
        self.compact_if_needed();
        Ok(Some(frame))
    }

    fn compact_if_needed(&mut self) {
        if self.read_pos == self.buf.len() {
            self.buf.clear();
            self.read_pos = 0;
        } else if self.read_pos >= 64 * 1024 && self.read_pos * 2 >= self.buf.len() {
            self.buf.drain(..self.read_pos);
            self.read_pos = 0;
        }
    }
}
