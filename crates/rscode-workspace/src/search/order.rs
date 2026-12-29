//! Code - OSS searchCompare.ts uses comparers.ts::comparePaths for the default sort.
use std::cmp::Ordering;
use std::path::Path;

pub(super) fn compare_paths(a: &Path, b: &Path) -> Ordering {
    let mut left = a.iter().peekable();
    let mut right = b.iter().peekable();
    while let (Some(x), Some(y)) = (left.next(), right.next()) {
        // Files precede child directories at every level.
        let depth = left.peek().is_some().cmp(&right.peek().is_some());
        if depth != Ordering::Equal {
            return depth;
        }
        let x = x.as_encoded_bytes();
        let y = y.as_encoded_bytes();
        if left.peek().is_none() {
            return compare_names(x, y).then_with(|| a.cmp(b));
        }
        let ord = x
            .iter()
            .map(u8::to_ascii_lowercase)
            .cmp(y.iter().map(u8::to_ascii_lowercase));
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a.cmp(b)
}

// shortcut: ASCII case and numeric runs, use a locale collator when the workspace supports ICU.
fn compare_names(mut x: &[u8], mut y: &[u8]) -> Ordering {
    while let (Some(a), Some(b)) = (x.first(), y.first()) {
        let ord = if a.is_ascii_digit() && b.is_ascii_digit() {
            let n = number(&mut x);
            let m = number(&mut y);
            n.len().cmp(&m.len()).then_with(|| n.cmp(m))
        } else {
            x = &x[1..];
            y = &y[1..];
            a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase())
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    x.len().cmp(&y.len())
}

fn number<'a>(s: &mut &'a [u8]) -> &'a [u8] {
    let end = s.iter().take_while(|b| b.is_ascii_digit()).count();
    let (digits, tail) = s.split_at(end);
    *s = tail;
    &digits[digits.iter().take_while(|&&b| b == b'0').count()..]
}
