//! Bounded `Content-Length` stdio framing reader and writer for the
//! Debug Adapter Protocol (DAP).

use std::io::{self, BufRead, Write};

const MAX_CONTENT_LENGTH: usize = 64 * 1024 * 1024;

/// Reads a single `Content-Length`-framed DAP JSON message from `reader`.
///
/// Returns `Ok(None)` on clean EOF before any header line is read.
pub(crate) fn read_message<R: BufRead>(reader: &mut R) -> io::Result<Option<serde_json::Value>> {
    let mut content_length: Option<usize> = None;
    let mut line = String::new();

    loop {
        line.clear();
        let bytes_read = reader.read_line(&mut line)?;
        if bytes_read == 0 {
            if content_length.is_none() {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "EOF while reading DAP headers",
            ));
        }

        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }

        if let Some((name, value)) = trimmed.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            let parsed = value.trim().parse::<usize>().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "invalid Content-Length header")
            })?;
            if parsed > MAX_CONTENT_LENGTH {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "DAP Content-Length exceeds 64 MiB limit",
                ));
            }
            content_length = Some(parsed);
        }
    }

    let len = content_length.ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "missing Content-Length header")
    })?;

    let mut body = vec![0_u8; len];
    reader.read_exact(&mut body)?;
    let value: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    Ok(Some(value))
}

/// Writes a single DAP JSON message framed with `Content-Length: N\r\n\r\n` and flushes.
pub(crate) fn write_message<W: Write>(
    writer: &mut W,
    message: &serde_json::Value,
) -> io::Result<()> {
    let body = serde_json::to_vec(message)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn frames_and_parses_case_insensitive_headers_and_utf8() {
        let m1 = serde_json::json!({ "seq": 1, "type": "request", "command": "initialize" });
        let m2 = serde_json::json!({ "seq": 2, "type": "event", "event": "output", "body": { "output": "中文😀\n" } });

        let mut wire = Vec::new();
        write_message(&mut wire, &m1).unwrap();
        let body2 = serde_json::to_vec(&m2).unwrap();
        write!(
            wire,
            "X-Custom: ok\r\ncontent-length: {}\r\n\r\n",
            body2.len()
        )
        .unwrap();
        wire.extend_from_slice(&body2);

        let mut reader = Cursor::new(wire);
        assert_eq!(read_message(&mut reader).unwrap(), Some(m1));
        assert_eq!(read_message(&mut reader).unwrap(), Some(m2));
        assert_eq!(read_message(&mut reader).unwrap(), None);
    }

    #[test]
    fn rejects_missing_or_oversized_content_length() {
        let mut missing = Cursor::new(b"\r\n{}".as_slice());
        assert!(read_message(&mut missing).is_err());

        let mut oversized = Cursor::new(b"Content-Length: 67108865\r\n\r\n".as_slice());
        assert!(read_message(&mut oversized).is_err());

        let mut bad_num = Cursor::new(b"Content-Length: abc\r\n\r\n".as_slice());
        assert!(read_message(&mut bad_num).is_err());
    }

    #[test]
    fn rejects_truncated_headers_and_body() {
        let mut trunc_hdr = Cursor::new(b"Content-Length: 10\r\n".as_slice());
        assert!(read_message(&mut trunc_hdr).is_err());

        let mut trunc_body = Cursor::new(b"Content-Length: 10\r\n\r\n{}".as_slice());
        assert!(read_message(&mut trunc_body).is_err());
    }
}
