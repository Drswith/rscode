//! gotoLineQuickAccess.ts resolves both the instruction and the destination against the live model.
use super::{QuickInputAction, QuickInputItem, strip_mode_prefix};
use crate::WorkbenchApp;
use crate::editor_canvas::{EDITOR_TAB_WIDTH, char_cell_width};

fn instruction(label: impl Into<String>) -> QuickInputItem {
    QuickInputItem::new(label, "", "", QuickInputAction::Instruction).with_plain_hint()
}

// parseInt(value, 10) accepts a signed decimal prefix, including an incomplete column.
fn number(value: &str) -> Option<i64> {
    let s = value.trim_start();
    let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
    let len = digits.bytes().take_while(u8::is_ascii_digit).count();
    s[..s.len() - digits.len() + len].parse().ok()
}

fn width(c: char, col: u32, tabs: u32) -> u32 {
    // CursorColumns also counts emoji as two cells (strings.ts isEmojiImprecise).
    match c as u32 {
        0x1f1e6..=0x1f1ff
        | 8986
        | 8987
        | 9200
        | 9203
        | 9728..=10175
        | 11088
        | 11093
        | 127744..=128591
        | 128640..=128764
        | 128992..=129008
        | 129280..=129535
        | 129648..=129782 => 2,
        _ => char_cell_width(c, col, tabs),
    }
}

impl WorkbenchApp {
    pub(super) fn goto_line_item(&self) -> QuickInputItem {
        let Some(entry) = self.active_buffer_entry() else {
            return instruction("Open a text editor first to go to a line or an offset.");
        };
        let buf = &entry.buffer;
        let rope = buf.rope();
        let tabs = crate::status_bar::active_buffer_indentation(self).1;
        let value = strip_mode_prefix(&self.quick_input_query);
        let (line, index, label) = if let Some(offset) = value.strip_prefix(':') {
            let end = rope.len_utf16_cu() as i64;
            let Some(n) = number(offset) else {
                return instruction(format!(
                    "Type a character position to go to (from 1 to {end})."
                ));
            };
            let unit = if n < 0 { end + n + 1 } else { n - 1 };
            let at = rope.utf16_cu_to_char(unit.clamp(0, end) as usize);
            let row = rope.char_to_line(at) as u32;
            let range = buf.line_range_at(row);
            let index = at.min(range.end);
            let col = rope
                .slice(range.start..index)
                .chars()
                .fold(0, |x, c| x + width(c, x, tabs));
            (row + 1, index, destination(row + 1, col + 1))
        } else {
            let mut parts = value.split([',', ':', '#']);
            let last = i64::from(buf.line_count());
            let Some(n) = parts.next().and_then(number) else {
                return instruction(format!("Type a line number to go to (from 1 to {last})."));
            };
            let line = (if n < 0 { last + 1 + n } else { n }).clamp(1, last) as u32;
            let range = buf.line_range_at(line - 1);
            let Some(column) = parts.next() else {
                return item(
                    line,
                    1,
                    format!(
                        "Press 'Enter' to go to line {line} or enter colon : to add a column number."
                    ),
                );
            };
            let text = rope.slice(range.clone());
            let requested = number(column);
            let last = || text.chars().fold(0, |x, c| x + width(c, x, tabs)) + 1;
            let Some(n) = requested else {
                let last = last();
                return item(
                    line,
                    1,
                    format!(
                        "Press 'Enter' to go to line {line} or enter a column number (from 1 to {last})."
                    ),
                );
            };
            let col = (if n < 0 { i64::from(last()) + n } else { n }).clamp(1, i64::from(u32::MAX))
                as u32;
            // Snap inside a tab or wide glyph to the nearer edge, breaking ties to the left.
            let mut x = 0;
            let mut index = range.start;
            for ch in text.chars() {
                let w = width(ch, x, tabs);
                if col - 1 <= x + w {
                    if col - 1 > x + w / 2 {
                        index += 1;
                    }
                    x += w;
                    break;
                }
                x += w;
                index += 1;
            }
            (line, index, destination(line, col.min(x + 1)))
        };
        // The shared GotoLine action uses the buffer's tab-expanded coordinate system.
        item(
            line,
            buf.visual_col_of_char(index, EDITOR_TAB_WIDTH).1 + 1,
            label,
        )
    }
}

fn destination(line: u32, col: u32) -> String {
    format!("Press 'Enter' to go to line {line} at column {col}.")
}

fn item(line: u32, col: u32, label: String) -> QuickInputItem {
    QuickInputItem::new(
        label,
        "",
        "",
        QuickInputAction::GotoLine {
            line,
            col: Some(col),
        },
    )
    .with_plain_hint()
}
