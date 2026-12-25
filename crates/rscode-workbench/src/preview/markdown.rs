//! Pure-CPU Markdown parser (`pulldown-cmark`) and cached renderer (`M8-AC1`).
//!
//! Parses Markdown into structured blocks only when the source buffer version changes,
//! highlights fenced code blocks via `rscode_syntax::SyntaxEngine`, and renders local
//! SVG/PNG images from pre-rasterized background-loaded `cpui::Bitmap` entries.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use cpui::{Bitmap, Color, Response, Style, Ui};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use ropey::Rope;
use rscode_core::BufferId;
use rscode_syntax::{HighlightSpan, LanguageId, SyntaxEngine};
use rscode_theme::{Rgba8, ThemePackage};

use crate::to_cpui_color;

/// Inline styled text fragment inside a Markdown block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MdRun {
    /// Literal UTF-8 text.
    pub text: String,
    /// Bold emphasis (`**...**`).
    pub bold: bool,
    /// Italic emphasis (`*...*`).
    pub italic: bool,
    /// Strikethrough (`~~...~~`).
    pub strikethrough: bool,
    /// Inline monospace code (`` `...` ``).
    pub code: bool,
    /// Link URL when wrapped in `[label](url)`.
    pub is_link: bool,
}

/// Structured block emitted by [`parse_markdown_document`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdBlock {
    /// ATX or Setext heading (`H1`–`H6`).
    Heading {
        /// Heading level (`1..=6`).
        level: u8,
        /// Inline styled runs.
        runs: Vec<MdRun>,
    },
    /// Standard prose paragraph.
    Paragraph(Vec<MdRun>),
    /// Ordered, unordered, or task list item.
    ListItem {
        /// Pre-formatted bullet/number prefix (`"• "`, `"1. "`, `"☑ "`, `"☐ "`).
        prefix: String,
        /// Nesting depth (`0` = top level).
        depth: usize,
        /// Inline styled runs.
        runs: Vec<MdRun>,
    },
    /// Quoted block paragraph (`>`).
    Blockquote(Vec<MdRun>),
    /// GFM table with header row and body rows.
    Table {
        /// Header cell runs.
        headers: Vec<Vec<MdRun>>,
        /// Body rows of cell runs.
        rows: Vec<Vec<Vec<MdRun>>>,
    },
    /// Syntax-highlighted fenced or indented code block.
    CodeFence {
        /// Resolved language label shown in the code block header.
        lang_label: String,
        /// Source lines without trailing newlines.
        lines: Vec<String>,
        /// Per-line highlight spans produced by `rscode-syntax`.
        highlights: Vec<Vec<HighlightSpan>>,
    },
    /// Local or remote image reference (`![alt](src)`).
    Image {
        /// Alt text caption.
        alt: String,
        /// Raw `src` path as written in Markdown.
        src: String,
        /// Resolved absolute path on disk when a base directory is known.
        resolved_path: Option<PathBuf>,
    },
    /// Horizontal divider (`---`).
    Rule,
}

/// Cached parsed Markdown preview document tied to a source buffer version.
#[derive(Clone, Debug)]
pub struct CachedMarkdownDoc {
    /// Source buffer version represented by `blocks`.
    pub version: u64,
    /// Parsed pure-CPU blocks.
    pub blocks: Vec<MdBlock>,
    /// Collected local image paths referenced by `blocks`.
    pub referenced_images: Vec<PathBuf>,
}

/// Loaded preview bitmap state keyed by absolute image path.
pub enum PreviewImageEntry {
    /// Image read and rasterized off-thread and ready to draw.
    Ready {
        /// Pre-decoded RGBA bitmap.
        bitmap: Bitmap,
        /// Natural width in pixels.
        width: u32,
        /// Natural height in pixels.
        height: u32,
        /// Pre-formatted dimensions label (`"256 × 256 px"`).
        dims_label: String,
    },
    /// Loading failed with a human-readable message.
    Failed(String),
}

/// Parses a Markdown document into cached [`MdBlock`]s with `rscode-syntax` fenced code highlighting.
///
/// Local image references are lexically confined within `boundary_root` (or `base_dir` if absent).
pub fn parse_markdown_document(
    markdown: &str,
    version: u64,
    base_dir: Option<&Path>,
    boundary_root: Option<&Path>,
    engine: &mut SyntaxEngine,
) -> CachedMarkdownDoc {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    let parser = Parser::new_ext(markdown, opts);

    let mut blocks: Vec<MdBlock> = Vec::new();
    let mut referenced_images: Vec<PathBuf> = Vec::new();
    let mut runs: Vec<MdRun> = Vec::new();
    let mut bold_depth = 0_usize;
    let mut italic_depth = 0_usize;
    let mut strike_depth = 0_usize;
    let mut link_depth = 0_usize;
    let mut blockquote_depth = 0_usize;
    let mut heading_level: Option<u8> = None;
    let mut list_stack: Vec<Option<u64>> = Vec::new();
    let mut pending_item_prefix: Option<String> = None;
    let mut in_item = false;
    let mut in_code_block = false;
    let mut code_lang_label = String::new();
    let mut code_lang = LanguageId::PlainText;
    let mut code_buf = String::new();

    // Table builder state.
    let mut in_table = false;
    let mut in_table_head = false;
    let mut table_headers: Vec<Vec<MdRun>> = Vec::new();
    let mut table_rows: Vec<Vec<Vec<MdRun>>> = Vec::new();
    let mut current_row: Vec<Vec<MdRun>> = Vec::new();

    // Image builder state.
    let mut active_image: Option<(String, String)> = None;

    let flush_current = |blocks: &mut Vec<MdBlock>,
                         runs: &mut Vec<MdRun>,
                         heading: Option<u8>,
                         in_item: bool,
                         prefix: &mut Option<String>,
                         list_depth: usize,
                         blockquote_depth: usize| {
        if runs.is_empty() {
            return;
        }
        let taken = std::mem::take(runs);
        if let Some(level) = heading {
            blocks.push(MdBlock::Heading { level, runs: taken });
        } else if in_item {
            let pfx = prefix.take().unwrap_or_else(|| "• ".to_owned());
            blocks.push(MdBlock::ListItem {
                prefix: pfx,
                depth: list_depth.saturating_sub(1),
                runs: taken,
            });
        } else if blockquote_depth > 0 {
            blocks.push(MdBlock::Blockquote(taken));
        } else {
            blocks.push(MdBlock::Paragraph(taken));
        }
    };

    for event in parser {
        match event {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    flush_current(
                        &mut blocks,
                        &mut runs,
                        heading_level,
                        in_item,
                        &mut pending_item_prefix,
                        list_stack.len(),
                        blockquote_depth,
                    );
                    heading_level = Some(heading_level_num(level));
                }
                Tag::Paragraph => {
                    if !in_item {
                        flush_current(
                            &mut blocks,
                            &mut runs,
                            heading_level,
                            false,
                            &mut pending_item_prefix,
                            list_stack.len(),
                            blockquote_depth,
                        );
                    }
                }
                Tag::BlockQuote(_) => {
                    flush_current(
                        &mut blocks,
                        &mut runs,
                        heading_level,
                        in_item,
                        &mut pending_item_prefix,
                        list_stack.len(),
                        blockquote_depth,
                    );
                    blockquote_depth += 1;
                }
                Tag::List(start) => {
                    flush_current(
                        &mut blocks,
                        &mut runs,
                        heading_level,
                        in_item,
                        &mut pending_item_prefix,
                        list_stack.len(),
                        blockquote_depth,
                    );
                    list_stack.push(start);
                }
                Tag::Item => {
                    in_item = true;
                    let prefix = match list_stack.last_mut() {
                        Some(Some(next_num)) => {
                            let n = *next_num;
                            *next_num += 1;
                            format!("{n}. ")
                        }
                        _ => "• ".to_owned(),
                    };
                    pending_item_prefix = Some(prefix);
                }
                Tag::Table(_) => {
                    flush_current(
                        &mut blocks,
                        &mut runs,
                        heading_level,
                        in_item,
                        &mut pending_item_prefix,
                        list_stack.len(),
                        blockquote_depth,
                    );
                    in_table = true;
                    table_headers.clear();
                    table_rows.clear();
                }
                Tag::TableHead => in_table_head = true,
                Tag::TableRow => current_row.clear(),
                Tag::TableCell => runs.clear(),
                Tag::CodeBlock(kind) => {
                    flush_current(
                        &mut blocks,
                        &mut runs,
                        heading_level,
                        in_item,
                        &mut pending_item_prefix,
                        list_stack.len(),
                        blockquote_depth,
                    );
                    in_code_block = true;
                    code_buf.clear();
                    let raw_lang = match kind {
                        CodeBlockKind::Fenced(info) => info
                            .split(|c: char| c.is_whitespace() || c == ',')
                            .next()
                            .unwrap_or("")
                            .to_owned(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    code_lang = resolve_fence_language(&raw_lang);
                    code_lang_label = if raw_lang.is_empty() {
                        "text".to_owned()
                    } else {
                        raw_lang
                    };
                }
                Tag::Image { dest_url, .. } => {
                    active_image = Some((String::new(), dest_url.into_string()));
                }
                Tag::Strong => bold_depth += 1,
                Tag::Emphasis => italic_depth += 1,
                Tag::Strikethrough => strike_depth += 1,
                Tag::Link { .. } => link_depth += 1,
                _ => {}
            },
            Event::End(tag_end) => match tag_end {
                TagEnd::Heading(_) => {
                    flush_current(
                        &mut blocks,
                        &mut runs,
                        heading_level,
                        false,
                        &mut pending_item_prefix,
                        list_stack.len(),
                        blockquote_depth,
                    );
                    heading_level = None;
                }
                TagEnd::Paragraph => {
                    if !in_item {
                        flush_current(
                            &mut blocks,
                            &mut runs,
                            None,
                            false,
                            &mut pending_item_prefix,
                            list_stack.len(),
                            blockquote_depth,
                        );
                    }
                }
                TagEnd::BlockQuote(_) => {
                    flush_current(
                        &mut blocks,
                        &mut runs,
                        None,
                        false,
                        &mut pending_item_prefix,
                        list_stack.len(),
                        blockquote_depth,
                    );
                    blockquote_depth = blockquote_depth.saturating_sub(1);
                }
                TagEnd::List(_) => {
                    list_stack.pop();
                }
                TagEnd::Item => {
                    flush_current(
                        &mut blocks,
                        &mut runs,
                        None,
                        true,
                        &mut pending_item_prefix,
                        list_stack.len(),
                        blockquote_depth,
                    );
                    in_item = false;
                    pending_item_prefix = None;
                }
                TagEnd::TableCell => {
                    if in_table {
                        let cell = std::mem::take(&mut runs);
                        if in_table_head {
                            table_headers.push(cell);
                        } else {
                            current_row.push(cell);
                        }
                    }
                }
                TagEnd::TableRow => {
                    if in_table && !in_table_head {
                        table_rows.push(std::mem::take(&mut current_row));
                    }
                }
                TagEnd::TableHead => in_table_head = false,
                TagEnd::Table => {
                    in_table = false;
                    blocks.push(MdBlock::Table {
                        headers: std::mem::take(&mut table_headers),
                        rows: std::mem::take(&mut table_rows),
                    });
                }
                TagEnd::CodeBlock => {
                    in_code_block = false;
                    let trimmed = code_buf.strip_suffix('\n').unwrap_or(&code_buf);
                    let trimmed = trimmed.strip_suffix('\r').unwrap_or(trimmed);
                    let normalized = trimmed.replace("\r\n", "\n");
                    let lines: Vec<String> = normalized.split('\n').map(str::to_owned).collect();
                    let highlights = if code_lang != LanguageId::PlainText {
                        let rope = Rope::from_str(&normalized);
                        let snap = engine.parse_full(BufferId(u64::MAX - 1), version, code_lang, &rope);
                        let mut hl = snap.line_highlights.clone();
                        hl.resize_with(lines.len(), Vec::new);
                        hl
                    } else {
                        vec![Vec::new(); lines.len()]
                    };
                    blocks.push(MdBlock::CodeFence {
                        lang_label: std::mem::take(&mut code_lang_label),
                        lines,
                        highlights,
                    });
                    code_buf.clear();
                }
                TagEnd::Image => {
                    if let Some((alt, src)) = active_image.take() {
                        flush_current(
                            &mut blocks,
                            &mut runs,
                            heading_level,
                            in_item,
                            &mut pending_item_prefix,
                            list_stack.len(),
                            blockquote_depth,
                        );
                        let resolved = resolve_local_image_path(&src, base_dir, boundary_root);
                        if let Some(ref abs) = resolved
                            && !referenced_images.contains(abs)
                        {
                            referenced_images.push(abs.clone());
                        }
                        blocks.push(MdBlock::Image {
                            alt,
                            src,
                            resolved_path: resolved,
                        });
                    }
                }
                TagEnd::Strong => bold_depth = bold_depth.saturating_sub(1),
                TagEnd::Emphasis => italic_depth = italic_depth.saturating_sub(1),
                TagEnd::Strikethrough => strike_depth = strike_depth.saturating_sub(1),
                TagEnd::Link => link_depth = link_depth.saturating_sub(1),
                _ => {}
            },
            Event::TaskListMarker(checked) => {
                pending_item_prefix = Some(if checked { "☑ " } else { "☐ " }.to_owned());
            }
            Event::Text(text) => {
                if let Some((alt, _)) = active_image.as_mut() {
                    alt.push_str(&text);
                } else if in_code_block {
                    code_buf.push_str(&text);
                } else {
                    push_run(
                        &mut runs,
                        &text,
                        bold_depth > 0,
                        italic_depth > 0,
                        strike_depth > 0,
                        false,
                        link_depth > 0,
                    );
                }
            }
            Event::Code(code) => {
                if in_code_block {
                    code_buf.push_str(&code);
                } else {
                    push_run(
                        &mut runs,
                        &code,
                        bold_depth > 0,
                        italic_depth > 0,
                        strike_depth > 0,
                        true,
                        link_depth > 0,
                    );
                }
            }
            Event::SoftBreak => {
                if in_code_block {
                    code_buf.push('\n');
                } else {
                    push_run(
                        &mut runs,
                        " ",
                        bold_depth > 0,
                        italic_depth > 0,
                        strike_depth > 0,
                        false,
                        link_depth > 0,
                    );
                }
            }
            Event::HardBreak => {
                if in_code_block {
                    code_buf.push('\n');
                } else {
                    push_run(
                        &mut runs,
                        "\n",
                        bold_depth > 0,
                        italic_depth > 0,
                        strike_depth > 0,
                        false,
                        link_depth > 0,
                    );
                }
            }
            Event::Rule => {
                flush_current(
                    &mut blocks,
                    &mut runs,
                    heading_level,
                    in_item,
                    &mut pending_item_prefix,
                    list_stack.len(),
                    blockquote_depth,
                );
                blocks.push(MdBlock::Rule);
            }
            _ => {}
        }
    }

    flush_current(
        &mut blocks,
        &mut runs,
        heading_level,
        in_item,
        &mut pending_item_prefix,
        list_stack.len(),
        blockquote_depth,
    );

    CachedMarkdownDoc {
        version,
        blocks,
        referenced_images,
    }
}

fn push_run(
    runs: &mut Vec<MdRun>,
    text: &str,
    bold: bool,
    italic: bool,
    strikethrough: bool,
    code: bool,
    is_link: bool,
) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = runs.last_mut()
        && last.bold == bold
        && last.italic == italic
        && last.strikethrough == strikethrough
        && last.code == code
        && last.is_link == is_link
    {
        last.text.push_str(text);
        return;
    }
    runs.push(MdRun {
        text: text.to_owned(),
        bold,
        italic,
        strikethrough,
        code,
        is_link,
    });
}

const fn heading_level_num(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn normalize_lexical(path: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            Component::Normal(s) => out.push(s),
        }
    }
    Some(out)
}

fn resolve_local_image_path(
    src: &str,
    base_dir: Option<&Path>,
    boundary_root: Option<&Path>,
) -> Option<PathBuf> {
    let trimmed = src.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("data:")
        || trimmed.starts_with("file:")
    {
        return None;
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute() {
        return None;
    }
    let base = base_dir?;
    let boundary = boundary_root.unwrap_or(base);
    let norm_boundary = normalize_lexical(boundary)?;
    let norm_target = normalize_lexical(&base.join(rel))?;
    norm_target.starts_with(&norm_boundary).then_some(norm_target)
}

fn resolve_fence_language(info: &str) -> LanguageId {
    match info.trim().to_ascii_lowercase().as_str() {
        "rust" | "rs" => LanguageId::Rust,
        "typescript" | "ts" | "mts" | "cts" => LanguageId::TypeScript,
        "tsx" | "typescriptreact" => LanguageId::Tsx,
        "javascript" | "js" | "mjs" | "cjs" | "jsx" | "javascriptreact" => LanguageId::JavaScript,
        "json" | "jsonc" => LanguageId::Json,
        "toml" => LanguageId::Toml,
        "markdown" | "md" => LanguageId::Markdown,
        "python" | "py" | "pyi" => LanguageId::Python,
        "bash" | "sh" | "zsh" | "shell" | "shellscript" => LanguageId::Bash,
        "css" => LanguageId::Css,
        "html" | "htm" => LanguageId::Html,
        _ => LanguageId::PlainText,
    }
}

/// Renders a cached Markdown preview document inside a scrollable pure-CPU viewport.
///
/// Returns `(scroll_response, current_ratio)` so callers can synchronize scroll positions.
pub fn render_markdown_preview(
    ui: &mut Ui<'_>,
    doc: &CachedMarkdownDoc,
    images: &HashMap<PathBuf, PreviewImageEntry>,
    target_scroll_ratio: Option<f32>,
    theme: &ThemePackage,
) -> (Response, f32) {
    let colors = &theme.colors;
    let bg = to_cpui_color(colors.editor_bg);
    let fg = to_cpui_color(colors.editor_fg);
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let border = to_cpui_color(colors.side_bar_border);
    let accent = to_cpui_color(colors.activity_bar_active_border);
    let code_bg = to_cpui_color(if theme.is_dark {
        Rgba8::rgb(0x16181D)
    } else {
        Rgba8::rgb(0xF5F6F8)
    });
    let quote_bg = to_cpui_color(if theme.is_dark {
        Rgba8::rgba(0xFFFFFF0A)
    } else {
        Rgba8::rgba(0x00000008)
    });
    let inline_code_bg = to_cpui_color(if theme.is_dark {
        Rgba8::rgba(0xFFFFFF1C)
    } else {
        Rgba8::rgba(0x00000014)
    });
    let table_header_bg = to_cpui_color(if theme.is_dark {
        Rgba8::rgb(0x252830)
    } else {
        Rgba8::rgb(0xEAECEF)
    });

    let (_, scroll_resp) = crate::vsc_ui::VscScrollArea::new()
        .fill()
        .bg(bg)
        .children_with_response(ui, |ui| {
            ui.container(Style::column().w_fill().px(20).py(16).gap(10))
                .children(|ui| {
                    for block in &doc.blocks {
                        match block {
                            MdBlock::Heading { level, runs } => {
                                let size = match level {
                                    1 => 24.0,
                                    2 => 20.0,
                                    3 => 17.0,
                                    4 => 15.0,
                                    _ => 13.0,
                                };
                                ui.container(Style::column().w_fill().gap(4).pt(if *level <= 2 { 6 } else { 2 }))
                                    .children(|ui| {
                                        render_inline_runs(
                                            ui, runs, size, true, fg, accent, inline_code_bg,
                                        );
                                        if *level <= 2 {
                                            ui.container(Style::row().w_fill().h(1).bg(border))
                                                .children(|_| {});
                                        }
                                    });
                            }
                            MdBlock::Paragraph(runs) => {
                                render_inline_runs(
                                    ui, runs, 13.5, false, fg, accent, inline_code_bg,
                                );
                            }
                            MdBlock::ListItem {
                                prefix,
                                depth,
                                runs,
                            } => {
                                let indent = 8.0 + (*depth as f32) * 16.0;
                                ui.container(
                                    Style::row().w_fill().pl(indent).gap(6).items_start(),
                                )
                                .children(|ui| {
                                    ui.text(prefix.as_str()).text_size(13.5).text_color(accent);
                                    ui.container(Style::row().fill()).children(|ui| {
                                        render_inline_runs(
                                            ui, runs, 13.5, false, fg, accent, inline_code_bg,
                                        );
                                    });
                                });
                            }
                            MdBlock::Blockquote(runs) => {
                                ui.container(Style::row().w_fill().bg(quote_bg).rounded(2))
                                    .children(|ui| {
                                        ui.container(Style::row().w(3).h_fill().bg(accent))
                                            .children(|_| {});
                                        ui.container(Style::row().fill().px(12).py(6))
                                            .children(|ui| {
                                                render_inline_runs(
                                                    ui,
                                                    runs,
                                                    13.0,
                                                    false,
                                                    muted,
                                                    accent,
                                                    inline_code_bg,
                                                );
                                            });
                                    });
                            }
                            MdBlock::Table { headers, rows } => {
                                render_table(
                                    ui,
                                    headers,
                                    rows,
                                    fg,
                                    accent,
                                    border,
                                    table_header_bg,
                                    inline_code_bg,
                                );
                            }
                            MdBlock::CodeFence {
                                lang_label,
                                lines,
                                highlights,
                            } => {
                                ui.container(
                                    Style::column()
                                        .w_fill()
                                        .bg(code_bg)
                                        .border(1, border)
                                        .rounded(4)
                                        .overflow_hidden(),
                                )
                                .children(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h(22)
                                            .px(10)
                                            .bg(table_header_bg)
                                            .items_center(),
                                    )
                                    .children(|ui| {
                                        ui.text(lang_label.as_str())
                                            .text_size(10)
                                            .font_semibold()
                                            .text_color(muted);
                                    });
                                    ui.container(Style::column().w_fill().px(10).py(8).gap(0))
                                        .children(|ui| {
                                            for (idx, line) in lines.iter().enumerate() {
                                                let spans = highlights
                                                    .get(idx)
                                                    .map_or(&[][..], Vec::as_slice);
                                                render_code_line(ui, line, spans, theme, fg);
                                            }
                                        });
                                });
                            }
                            MdBlock::Image {
                                alt,
                                src,
                                resolved_path,
                            } => {
                                render_image_block(
                                    ui,
                                    alt,
                                    src,
                                    resolved_path.as_deref(),
                                    images,
                                    border,
                                    muted,
                                );
                            }
                            MdBlock::Rule => {
                                ui.container(Style::row().w_fill().h(1).bg(border))
                                    .children(|_| {});
                            }
                        }
                    }
                });
        });

    let metrics = ui.scroll_metrics(&scroll_resp);
    let current_ratio = metrics
        .filter(|m| m.max_offset() > 0.0)
        .map_or(0.0, |m| (m.offset / m.max_offset()).clamp(0.0, 1.0));
    if let (Some(target), Some(m)) = (target_scroll_ratio, metrics) {
        let max_off = m.max_offset();
        if max_off > 0.0 {
            let desired = (target.clamp(0.0, 1.0) * max_off).clamp(0.0, max_off);
            if (desired - m.offset).abs() > 0.5 {
                ui.set_scroll_offset(&scroll_resp, desired);
            }
            return (scroll_resp, target.clamp(0.0, 1.0));
        }
    }
    (scroll_resp, current_ratio)
}

fn render_inline_runs(
    ui: &mut Ui<'_>,
    runs: &[MdRun],
    size: f32,
    force_bold: bool,
    fg: Color,
    link_fg: Color,
    code_bg: Color,
) {
    ui.container(Style::row().w_fill().flex_wrap().gap(0).items_center())
        .children(|ui| {
            for run in runs {
                if run.code {
                    ui.container(
                        Style::row()
                            .bg(code_bg)
                            .rounded(3)
                            .px(4)
                            .py(1)
                            .items_center(),
                    )
                    .children(|ui| {
                        ui.text(run.text.as_str())
                            .mono()
                            .text_size((size - 1.5).max(11.0))
                            .text_color(fg);
                    });
                } else {
                    let color = if run.is_link { link_fg } else { fg };
                    let mut text = ui
                        .text(run.text.as_str())
                        .text_size(size)
                        .text_color(color);
                    if force_bold || run.bold {
                        text = text.font_semibold();
                    }
                    if run.italic {
                        text = text.italic();
                    }
                    let _ = text;
                }
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_table(
    ui: &mut Ui<'_>,
    headers: &[Vec<MdRun>],
    rows: &[Vec<Vec<MdRun>>],
    fg: Color,
    accent: Color,
    border: Color,
    header_bg: Color,
    inline_code_bg: Color,
) {
    ui.container(
        Style::column()
            .w_fill()
            .border(1, border)
            .rounded(3)
            .overflow_hidden(),
    )
    .children(|ui| {
        if !headers.is_empty() {
            ui.container(Style::row().w_fill().bg(header_bg).items_center())
                .children(|ui| {
                    for cell in headers {
                        ui.container(Style::row().fill().px(10).py(6).items_center())
                            .children(|ui| {
                                render_inline_runs(
                                    ui, cell, 12.5, true, fg, accent, inline_code_bg,
                                );
                            });
                    }
                });
            ui.container(Style::row().w_fill().h(1).bg(border)).children(|_| {});
        }
        for (row_idx, row) in rows.iter().enumerate() {
            if row_idx > 0 {
                ui.container(Style::row().w_fill().h(1).bg(border)).children(|_| {});
            }
            ui.container(Style::row().w_fill().items_center())
                .children(|ui| {
                    for cell in row {
                        ui.container(Style::row().fill().px(10).py(5).items_center())
                            .children(|ui| {
                                render_inline_runs(
                                    ui, cell, 12.5, false, fg, accent, inline_code_bg,
                                );
                            });
                    }
                });
        }
    });
}

fn render_code_line(
    ui: &mut Ui<'_>,
    line: &str,
    spans: &[HighlightSpan],
    theme: &ThemePackage,
    default_fg: Color,
) {
    if line.is_empty() {
        ui.container(Style::row().w_fill().h(18).items_center())
            .children(|ui| {
                ui.text(" ").mono().text_size(12.5).text_color(default_fg);
            });
        return;
    }
    if spans.is_empty() {
        ui.container(Style::row().w_fill().h(18).items_center().overflow_hidden())
            .children(|ui| {
                ui.text(line)
                    .mono()
                    .text_size(12.5)
                    .text_color(default_fg);
            });
        return;
    }
    let len = line.len();
    let mut cursor = 0_usize;
    ui.container(Style::row().w_fill().h(18).gap(0).items_center().overflow_hidden())
        .children(|ui| {
            for span in spans {
                let s = span.byte_range.start.min(len);
                let e = span.byte_range.end.min(len);
                if s >= e || !line.is_char_boundary(s) || !line.is_char_boundary(e) {
                    continue;
                }
                if s > cursor && line.is_char_boundary(cursor) {
                    ui.text(&line[cursor..s])
                        .mono()
                        .text_size(12.5)
                        .text_color(default_fg);
                }
                let st = theme.style_for(span.style_id);
                let color = st.fg.map_or(default_fg, to_cpui_color);
                let mut t = ui.text(&line[s..e]).mono().text_size(12.5).text_color(color);
                if st.bold {
                    t = t.font_semibold();
                }
                if st.italic {
                    t = t.italic();
                }
                let _ = t;
                cursor = e;
            }
            if cursor < len && line.is_char_boundary(cursor) {
                ui.text(&line[cursor..len])
                    .mono()
                    .text_size(12.5)
                    .text_color(default_fg);
            }
        });
}

fn render_image_block(
    ui: &mut Ui<'_>,
    alt: &str,
    src: &str,
    resolved: Option<&Path>,
    images: &HashMap<PathBuf, PreviewImageEntry>,
    border: Color,
    muted: Color,
) {
    ui.container(
        Style::column()
            .p(8)
            .gap(4)
            .border(1, border)
            .rounded(4)
            .items_start(),
    )
    .children(|ui| {
        if let Some(path) = resolved
            && let Some(entry) = images.get(path)
        {
            match entry {
                PreviewImageEntry::Ready {
                    bitmap,
                    width,
                    height,
                    dims_label,
                } => {
                    let max_w = 560.0_f32;
                    let w = (*width as f32).min(max_w).max(24.0);
                    let scale = w / (*width as f32).max(1.0);
                    let h = ((*height as f32) * scale).max(24.0);
                    ui.image(bitmap).size(w, h);
                    if !alt.is_empty() {
                        ui.text(alt).text_size(11).text_color(muted);
                    } else {
                        ui.text(dims_label.as_str()).text_size(10).text_color(muted);
                    }
                }
                PreviewImageEntry::Failed(msg) => {
                    ui.text(msg.as_str()).text_size(11).text_color(muted);
                }
            }
        } else {
            let label = if !alt.is_empty() { alt } else { src };
            ui.text(label).text_size(11).text_color(muted);
        }
    });
}
