//! Lossless `file://` URI conversion for `lsp_types::Uri` (`fluent-uri`).
//!
//! Handles spaces, percent-encoding, CJK/Emoji UTF-8, Unix paths, Windows drive
//! letters, and UNC paths without depending on the `url` crate.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Strips Windows extended-length verbatim path prefixes (`\\?\` and `\\?\UNC\`)
/// before passing paths to external child processes or building `file://` URIs.
#[must_use]
pub fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    let Some(raw) = path.to_str() else {
        return path.to_path_buf();
    };
    PathBuf::from(strip_windows_verbatim_str(raw))
}

/// String-level helper for [`strip_windows_verbatim_prefix`], testable on all platforms.
pub(crate) fn strip_windows_verbatim_str(raw: &str) -> String {
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}");
    }
    if let Some(unc) = raw.strip_prefix("//?/UNC/") {
        return format!("//{unc}");
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        return rest.to_owned();
    }
    if let Some(rest) = raw.strip_prefix("//?/") {
        return rest.to_owned();
    }
    raw.to_owned()
}

/// Converts an absolute local filesystem path into an `lsp_types::Uri` (`file://...`).
///
/// Returns `None` if the path is relative or cannot be represented as a valid URI.
#[must_use]
pub fn path_to_uri(path: &Path) -> Option<lsp_types::Uri> {
    let clean = strip_windows_verbatim_prefix(path);
    let raw = clean.to_str()?;
    let uri_string = encode_file_path(raw)?;
    uri_string.parse::<lsp_types::Uri>().ok()
}

/// Converts a `file://` [`lsp_types::Uri`] back into a local [`PathBuf`].
///
/// Returns `None` for non-`file` schemes or malformed percent-encoding.
#[must_use]
pub fn uri_to_path(uri: &lsp_types::Uri) -> Option<PathBuf> {
    decode_file_uri(uri.as_str(), cfg!(windows))
}

/// Encodes a Unix or Windows path string as a `file://` URI string.
pub(crate) fn encode_file_path(raw: &str) -> Option<String> {
    if raw.is_empty() {
        return None;
    }

    // Windows UNC path: `\\server\share\rest`
    if let Some(unc) = raw.strip_prefix(r"\\") {
        let normalized = unc.replace('\\', "/");
        let mut parts = normalized.split('/');
        let host = parts.next().filter(|h| !h.is_empty())?;
        let mut out = String::from("file://");
        percent_encode_into(host, &mut out, false);
        for segment in parts {
            out.push('/');
            percent_encode_into(segment, &mut out, false);
        }
        return Some(out);
    }

    // Windows drive path: `C:\foo\bar` or `C:/foo/bar`
    let bytes = raw.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        let drive = bytes[0] as char;
        let rest = &raw[3..];
        let mut out = String::with_capacity(raw.len() + 16);
        out.push_str("file:///");
        out.push(drive);
        out.push(':');
        for segment in rest.split(['\\', '/']) {
            out.push('/');
            percent_encode_into(segment, &mut out, false);
        }
        return Some(out);
    }

    // Unix absolute path: `/foo/bar`
    if raw.starts_with('/') {
        let mut out = String::with_capacity(raw.len() + 16);
        out.push_str("file://");
        for segment in raw.split('/').skip(1) {
            out.push('/');
            percent_encode_into(segment, &mut out, true);
        }
        return Some(out);
    }

    None
}

/// Decodes a `file://` URI string into a `PathBuf`.
pub(crate) fn decode_file_uri(raw: &str, windows_mode: bool) -> Option<PathBuf> {
    // Scheme match must be case-insensitive per RFC 3986.
    if raw.len() < 7 || !raw[..7].eq_ignore_ascii_case("file://") {
        return None;
    }
    let after_scheme = &raw[7..];

    // Strip any query or fragment component.
    let without_frag = after_scheme
        .split_once('#')
        .map_or(after_scheme, |(head, _)| head);
    let without_query = without_frag
        .split_once('?')
        .map_or(without_frag, |(head, _)| head);

    let idx = without_query.find('/')?;
    let (authority, path_part) = (&without_query[..idx], &without_query[idx..]);

    let decoded_path_bytes = percent_decode(path_part)?;

    // Reject interior NUL bytes.
    if decoded_path_bytes.contains(&0) {
        return None;
    }

    let authority_decoded = if authority.is_empty() || authority.eq_ignore_ascii_case("localhost") {
        None
    } else {
        let bytes = percent_decode(authority)?;
        Some(String::from_utf8(bytes).ok()?)
    };

    if let Some(host) = authority_decoded {
        let path_str = String::from_utf8(decoded_path_bytes).ok()?;
        let unc = if windows_mode {
            format!(r"\\{}{}", host, path_str.replace('/', r"\"))
        } else {
            format!("//{host}{path_str}")
        };
        return Some(PathBuf::from(unc));
    }

    let path_str = String::from_utf8(decoded_path_bytes).ok()?;
    if windows_mode {
        // Strip leading `/` before Windows drive letter: `/C:/foo` -> `C:\foo`.
        let pb = path_str.as_bytes();
        if pb.len() >= 3 && pb[0] == b'/' && pb[1].is_ascii_alphabetic() && pb[2] == b':' {
            let trimmed = &path_str[1..];
            return Some(PathBuf::from(trimmed.replace('/', r"\")));
        }
        return Some(PathBuf::from(path_str.replace('/', r"\")));
    }

    Some(PathBuf::from(path_str))
}

fn percent_encode_into(segment: &str, out: &mut String, allow_colon: bool) {
    for &b in segment.as_bytes() {
        let is_unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~');
        if is_unreserved || (allow_colon && b == b':') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
}

fn percent_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_digit(bytes[i + 1])?;
            let lo = hex_digit(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(out)
}

const fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_uri_round_trips_spaces_percent_cjk_and_emoji() {
        let cases = [
            "/Users/dev/project/src/main.rs",
            "/Users/dev/my project/hello world.rs",
            "/Users/dev/100%/file#1?.rs",
            "/Users/dev/项目/中文 文件名.rs",
            "/Users/dev/emoji/😀_test.rs",
            "/Users/dev/a:b/c.rs",
        ];
        for raw in cases {
            let path = Path::new(raw);
            let uri = path_to_uri(path).unwrap_or_else(|| panic!("failed to encode {raw}"));
            assert!(uri.as_str().starts_with("file:///"), "uri={}", uri.as_str());
            let decoded = decode_file_uri(uri.as_str(), false)
                .unwrap_or_else(|| panic!("failed to decode {}", uri.as_str()));
            assert_eq!(decoded, path, "round-trip mismatch for {raw}");
        }
    }

    #[test]
    fn windows_drive_and_unc_uri_round_trip() {
        let drive_uri = encode_file_path(r"C:\Users\My Name\项目\lib.rs").expect("encode drive");
        assert!(drive_uri.starts_with("file:///C:/Users/My%20Name/"));
        let parsed: lsp_types::Uri = drive_uri.parse().expect("valid fluent-uri");
        let decoded = decode_file_uri(parsed.as_str(), true).expect("decode drive");
        assert_eq!(decoded, PathBuf::from(r"C:\Users\My Name\项目\lib.rs"));

        // Percent-encoded drive colon (`%3A`) from some servers also decodes cleanly.
        let encoded_colon = decode_file_uri("file:///c%3A/foo%20bar/baz.rs", true).unwrap();
        assert_eq!(encoded_colon, PathBuf::from(r"c:\foo bar\baz.rs"));

        // UNC path.
        let unc_uri = encode_file_path(r"\\server\share name\dir\file.rs").expect("encode unc");
        let parsed_unc: lsp_types::Uri = unc_uri.parse().expect("valid unc uri");
        let decoded_unc = decode_file_uri(parsed_unc.as_str(), true).expect("decode unc");
        assert_eq!(decoded_unc, PathBuf::from(r"\\server\share name\dir\file.rs"));
    }

    #[test]
    fn rejects_relative_and_non_file_uris() {
        assert!(path_to_uri(Path::new("relative/file.rs")).is_none());
        let http_uri: lsp_types::Uri = "https://example.com/a.rs".parse().unwrap();
        assert!(uri_to_path(&http_uri).is_none());
        assert!(decode_file_uri("file:///bad%2", false).is_none());
    }

    #[test]
    fn strips_windows_verbatim_drive_and_unc_prefixes() {
        assert_eq!(
            strip_windows_verbatim_str(r"\\?\C:\Users\dev\repo"),
            r"C:\Users\dev\repo"
        );
        assert_eq!(
            strip_windows_verbatim_str(r"\\?\UNC\server\share\dir"),
            r"\\server\share\dir"
        );
        assert_eq!(
            strip_windows_verbatim_str("//?/C:/repo/src"),
            "C:/repo/src"
        );
        assert_eq!(
            strip_windows_verbatim_str("//?/UNC/server/share/dir"),
            "//server/share/dir"
        );
        assert_eq!(
            strip_windows_verbatim_str("/Users/dev/project"),
            "/Users/dev/project"
        );
    }
}
