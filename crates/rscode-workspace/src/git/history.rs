//! Background `git log` history parsing and deterministic multi-lane swimlane topology
//! matching upstream `Code - OSS 1.151.1` `src/vs/workbench/contrib/scm/browser/scmHistory.ts`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::GitFileStatus;

use super::{GitError, resolve_git_dir, run_git, validate_rel_path, format_git_path};

/// Maximum commits fetched per SCM Graph snapshot.
pub const DEFAULT_HISTORY_LIMIT: usize = 50;

/// Color palette index matching upstream `historyItemRefColor` (`#3794FF`).
pub const GRAPH_COLOR_HEAD_REF: u8 = 5;
/// Color palette index matching upstream `historyItemRemoteRefColor` (`#B180D7`).
pub const GRAPH_COLOR_REMOTE_REF: u8 = 6;
/// Color palette index matching upstream `historyItemBaseRefColor` (`#EA5C00`).
pub const GRAPH_COLOR_TAG_REF: u8 = 7;

/// Kind of Git reference attached to a commit in the SCM History Graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitRefKind {
    /// Current `HEAD` branch (or detached `HEAD`).
    Head,
    /// Local branch (`refs/heads/...`).
    LocalBranch,
    /// Remote-tracking branch (`refs/remotes/...`).
    RemoteBranch,
    /// Tag (`refs/tags/...`).
    Tag,
}

/// A parsed Git reference badge attached to a commit node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitHistoryRef {
    /// Display name (e.g. `"main"`, `"origin/main"`, `"v0.3.5"`).
    pub name: String,
    /// Ref classification used for badge icon and color.
    pub kind: GitRefKind,
    /// Assigned palette color index (`0..=4` swimlane, `5` head/local, `6` remote, `7` tag).
    pub color_idx: u8,
}

/// Vertical extent of a [`SwimlaneSegmentKind::Vertical`] segment within one `22px` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwimlaneHalf {
    /// Spans the entire row (`y: 0 -> 22`).
    Full,
    /// Incoming stem from top of row to commit circle (`y: 0 -> 11`).
    Top,
    /// Outgoing stem from commit circle to bottom of row (`y: 11 -> 22`).
    Bottom,
}

/// Geometry primitive for one swimlane curve/line in a commit row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwimlaneSegmentKind {
    /// Vertical line on `from_lane` (`to_lane == from_lane`).
    Vertical {
        /// Vertical span within the row.
        half: SwimlaneHalf,
    },
    /// Pass-through lane shifting smoothly from `from_lane` (top) to `to_lane` (bottom).
    Shift,
    /// Merge commit fork curve from `from_lane` (circle row `y=11`) down to `to_lane` (`y=22`).
    ForkFromCircle,
    /// Incoming branch lane merging from `from_lane` (`y=0`) into `to_lane` (circle row `y=11`).
    MergeIntoCircle,
}

/// Precomputed draw instruction for a commit row's pure-CPU swimlane canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwimlaneSegment {
    /// Starting lane column index (`0`-based).
    pub from_lane: u16,
    /// Ending lane column index (`0`-based).
    pub to_lane: u16,
    /// Color palette index (`0..=4` graph palette, `5` head/local ref).
    pub color_idx: u8,
    /// Segment shape.
    pub kind: SwimlaneSegmentKind,
}

/// A single commit row with precomputed swimlane coordinates and pre-formatted labels
/// (so steady-frame `ui()` performs zero heap allocations).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitHistoryCommit {
    /// Full commit SHA.
    pub hash: String,
    /// Abbreviated 7-char commit SHA.
    pub short_hash: String,
    /// Full SHAs of parent commits (`0` for root, `1` for normal, `>= 2` for merge).
    pub parents: Vec<String>,
    /// Commit subject line (`%s`).
    pub subject: String,
    /// Unwrapped commit message for Copy Commit Message.
    pub message: String,
    /// Committer's local date, including UTC offset, prepared by Git.
    pub date: String,
    /// Localized change summary for the history hover, empty for an empty commit.
    pub stats: String,
    /// Commit author name (`%an`).
    pub author: String,
    /// Unix commit timestamp in seconds (`%ct`).
    pub timestamp: i64,
    /// Attached refs sorted `HEAD` -> local -> remote -> tag.
    pub refs: Vec<GitHistoryRef>,
    /// `true` when this commit is currently checked out (`HEAD`).
    pub is_head: bool,
    /// `true` when this commit has `>= 2` parents.
    pub is_merge: bool,
    /// Swimlane column index (`0`-based) of this commit's circle dot.
    pub lane: u16,
    /// Number of active swimlane columns across this row (`>= 1`).
    pub lane_count: u16,
    /// Color palette index for this commit's dot and outgoing stem.
    pub color_idx: u8,
    /// Precomputed swimlane line/curve segments for this row.
    pub segments: Vec<SwimlaneSegment>,
}

/// A file changed in a specific commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitCommitFile {
    /// Repository-relative path.
    pub rel_path: PathBuf,
    /// Status classification (`M`/`A`/`D`/`R`).
    pub status: GitFileStatus,
    /// Pre-formatted single-letter status badge (`"M"`, `"A"`, `"D"`, `"R"`).
    pub badge: &'static str,
}

/// Immutable details for one clicked/inspected commit, fetched on the background worker thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitCommitDetails {
    /// Full commit SHA.
    pub hash: String,
    /// Subject line.
    pub subject: String,
    /// Author name.
    pub author: String,
    /// Unix commit timestamp in seconds.
    pub timestamp: i64,
    /// Pre-formatted short header string (e.g. `"abc1234 · alice"`).
    pub summary_line: String,
    /// Changed files in this commit.
    pub files: Vec<GitCommitFile>,
}

/// Immutable snapshot of recent Git commit history and deterministic swimlane layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitHistorySnapshot {
    /// Full SHA of current `HEAD`, if any.
    pub head_hash: Option<String>,
    /// Commit rows in `--topo-order`, with swimlane assignments computed off-thread.
    pub commits: Vec<GitHistoryCommit>,
    /// Maximum swimlane column count across all commits (`>= 1` when non-empty).
    pub max_lanes: u16,
}

#[derive(Clone, Debug)]
struct LaneNode {
    target_hash: String,
    color_idx: u8,
}

/// Fetches recent commit history via `git log` and assigns deterministic multi-lane swimlanes.
///
/// Returns an empty snapshot cleanly on repositories with an unborn `HEAD` (zero commits).
pub fn read_git_history(root: &Path, limit: usize) -> Result<GitHistorySnapshot, GitError> {
    if resolve_git_dir(root).is_none() {
        return Err(GitError::NotARepository(root.to_path_buf()));
    }
    let limit_str = limit.clamp(1, 500).to_string();
    let head_hash = read_head_hash(root);
    let output = match run_git(
        root,
        &[
            "--no-optional-locks",
            "log",
            "--all",
            "--topo-order",
            "--decorate=full",
            "-n",
            &limit_str,
            "--no-ext-diff",
            "--no-textconv",
            "--shortstat",
            "--pretty=format:%x1e%H%x1f%P%x1f%an%x1f%ct%x1f%D%x1f%s%x00%ci%x00%B%x00",
        ],
    ) {
        Ok(bytes) => bytes,
        Err(GitError::CommandFailed { stderr, .. }) if is_unborn_history_error(&stderr) => {
            return Ok(GitHistorySnapshot::default());
        }
        Err(err) => return Err(err),
    };
    let mut commits = parse_git_log_output(&output, head_hash.as_deref());
    let max_lanes = assign_swimlanes(&mut commits);
    Ok(GitHistorySnapshot {
        head_hash,
        commits,
        max_lanes,
    })
}

/// Fetches the changed file list for a single commit (`git show --name-status`).
pub fn read_commit_details(root: &Path, hash: &str) -> Result<GitCommitDetails, GitError> {
    if hash.is_empty() || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(GitError::CommandFailed {
            args: "show".to_owned(),
            stderr: format!("invalid commit hash: {hash}"),
        });
    }
    let output = run_git(
        root,
        &[
            "--no-optional-locks",
            "show",
            "--no-color",
            "--name-status",
            "-z",
            "--no-renames",
            "-m",
            "--first-parent",
            "--pretty=format:%H%x1f%an%x1f%ct%x1f%s%x1e",
            hash,
        ],
    )?;
    parse_commit_details_output(&output, hash)
}

/// Reads the raw bytes of `rel_path` at commit revision `rev` (e.g. `<hash>` or `<hash>^`).
/// Returns `Ok(Vec::new())` when the file or parent commit does not exist (e.g. added/root).
pub fn read_commit_blob(root: &Path, rev: &str, rel_path: &Path) -> Result<Vec<u8>, GitError> {
    validate_rel_path(rel_path)?;
    if rev.is_empty()
        || !rev
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b'^' || b == b'~')
    {
        return Err(GitError::CommandFailed {
            args: "show".into(),
            stderr: format!("invalid revision: {rev}"),
        });
    }
    let path = format_git_path(rel_path);
    let spec = format!("{rev}:{path}");
    match run_git(root, &["--no-optional-locks", "show", &spec]) {
        Ok(bytes) => Ok(bytes),
        Err(err @ GitError::CommandFailed { .. }) => {
            // Git may report a missing path even for a nonexistent full object ID.
            // Verify absence against the tree, independently of Git's stderr locale.
            let entries = run_git(root, &["--literal-pathspecs", "ls-tree", "-z", rev, "--", &path]);
            if entries.is_ok_and(|bytes| bytes.is_empty()) {
                return Ok(Vec::new());
            }
            if let Some(commit) = rev.strip_suffix('^')
                && let Ok(raw) = run_git(root, &["cat-file", "commit", commit])
                && raw.split(|&b| b == b'\n').nth(1).is_some_and(|line| line.starts_with(b"author "))
            {
                return Ok(Vec::new());
            }
            Err(err)
        }
        Err(err) => Err(err),
    }
}

fn read_head_hash(root: &Path) -> Option<String> {
    let out = run_git(root, &["--no-optional-locks", "rev-parse", "--verify", "HEAD"]).ok()?;
    let sha = String::from_utf8_lossy(&out).trim().to_owned();
    (!sha.is_empty()).then_some(sha)
}

fn is_unborn_history_error(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("does not have any commits yet")
        || lower.contains("bad default revision 'head'")
        || lower.contains("ambiguous argument 'head'")
}

/// Parses `git log --pretty=format:%H%x1f%P%x1f%an%x1f%ct%x1f%D%x1f%s%x1e` output.
#[must_use]
pub fn parse_git_log_output(bytes: &[u8], head_hash: Option<&str>) -> Vec<GitHistoryCommit> {
    let text = String::from_utf8_lossy(bytes);
    let mut commits = Vec::new();
    for raw_rec in text.split('\x1e') {
        let rec = raw_rec.trim_start_matches(['\r', '\n']);
        if rec.is_empty() {
            continue;
        }
        let mut fields = rec.splitn(6, '\x1f');
        let Some(hash) = fields.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let parents_raw = fields.next().unwrap_or("");
        let author = fields.next().unwrap_or("").trim();
        let timestamp = fields
            .next()
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(0);
        let refs_raw = fields.next().unwrap_or("");
        let mut extra = fields.next().unwrap_or("").splitn(4, '\0');
        let subject = extra.next().unwrap_or("").trim();
        let date = extra.next().unwrap_or("").trim();
        let message = extra
            .next()
            .unwrap_or(subject)
            .trim_end_matches(['\r', '\n']);
        let stats = extra.next().unwrap_or("").trim();

        let parents: Vec<String> = parents_raw
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let (mut refs, ref_is_head) = parse_decorate_refs(refs_raw);
        let is_head = ref_is_head || head_hash == Some(hash);
        refs.sort_by_key(|r| match r.kind {
            GitRefKind::Head => 0,
            GitRefKind::LocalBranch => 1,
            GitRefKind::RemoteBranch => 2,
            GitRefKind::Tag => 3,
        });
        let short_len = hash.len().min(7);
        let is_merge = parents.len() > 1;
        commits.push(GitHistoryCommit {
            hash: hash.to_owned(),
            short_hash: hash[..short_len].to_owned(),
            parents,
            subject: subject.to_owned(),
            message: message.to_owned(),
            date: date.to_owned(),
            stats: stats.to_owned(),
            author: author.to_owned(),
            timestamp,
            refs,
            is_head,
            is_merge,
            lane: 0,
            lane_count: 1,
            color_idx: GRAPH_COLOR_HEAD_REF,
            segments: Vec::new(),
        });
    }
    commits
}

fn parse_decorate_refs(raw: &str) -> (Vec<GitHistoryRef>, bool) {
    let mut refs = Vec::new();
    let mut is_head = false;
    for part in raw.split(',') {
        let token = part.trim();
        if token.is_empty() {
            continue;
        }
        if let Some(target) = token.strip_prefix("HEAD -> ") {
            is_head = true;
            let name = target
                .strip_prefix("refs/heads/")
                .unwrap_or(target)
                .trim();
            if !name.is_empty() {
                refs.push(GitHistoryRef {
                    name: name.to_owned(),
                    kind: GitRefKind::Head,
                    color_idx: GRAPH_COLOR_HEAD_REF,
                });
            }
        } else if token == "HEAD" {
            is_head = true;
        } else if let Some(tag_raw) = token.strip_prefix("tag: ") {
            let name = tag_raw
                .strip_prefix("refs/tags/")
                .unwrap_or(tag_raw)
                .trim();
            if !name.is_empty() {
                refs.push(GitHistoryRef {
                    name: name.to_owned(),
                    kind: GitRefKind::Tag,
                    color_idx: GRAPH_COLOR_TAG_REF,
                });
            }
        } else if let Some(local) = token.strip_prefix("refs/heads/") {
            refs.push(GitHistoryRef {
                name: local.to_owned(),
                kind: GitRefKind::LocalBranch,
                color_idx: GRAPH_COLOR_HEAD_REF,
            });
        } else if let Some(remote) = token.strip_prefix("refs/remotes/") {
            if !remote.ends_with("/HEAD") {
                refs.push(GitHistoryRef {
                    name: remote.to_owned(),
                    kind: GitRefKind::RemoteBranch,
                    color_idx: GRAPH_COLOR_REMOTE_REF,
                });
            }
        } else {
            refs.push(GitHistoryRef {
                name: token.to_owned(),
                kind: GitRefKind::LocalBranch,
                color_idx: GRAPH_COLOR_HEAD_REF,
            });
        }
    }
    (refs, is_head)
}

/// Deterministic multi-lane swimlane assignment ported from `scmHistory.ts`.
///
/// Mutates `lane`, `lane_count`, `color_idx`, and `segments` on each commit and returns the
/// maximum active lane count across the whole history.
pub fn assign_swimlanes(commits: &mut [GitHistoryCommit]) -> u16 {
    let mut active_lanes: Vec<LaneNode> = Vec::new();
    let mut next_palette: u8 = 0;
    let mut max_lanes: u16 = u16::from(!commits.is_empty());

    let mut alloc_color = || -> u8 {
        let c = next_palette;
        next_palette = (next_palette + 1) % 5;
        c
    };

    for commit in commits.iter_mut() {
        let input = active_lanes.clone();
        let input_idx = input.iter().position(|n| n.target_hash == commit.hash);
        let circle_idx = input_idx.unwrap_or(input.len());

        let mut output: Vec<LaneNode> = Vec::with_capacity(input.len() + commit.parents.len());
        let mut first_parent_added = false;

        if !commit.parents.is_empty() {
            for node in &input {
                if node.target_hash == commit.hash {
                    if !first_parent_added {
                        output.push(LaneNode {
                            target_hash: commit.parents[0].clone(),
                            color_idx: if commit.is_head && input_idx.is_none() {
                                GRAPH_COLOR_HEAD_REF
                            } else {
                                node.color_idx
                            },
                        });
                        first_parent_added = true;
                    }
                    continue;
                }
                output.push(node.clone());
            }
        } else {
            for node in &input {
                if node.target_hash != commit.hash {
                    output.push(node.clone());
                }
            }
        }

        // Add unprocessed parents (e.g. brand-new tip or merge second+ parents).
        let start_parent = usize::from(first_parent_added);
        for (pi, parent_hash) in commit.parents.iter().enumerate().skip(start_parent) {
            let color = if pi == 0 && commit.is_head {
                GRAPH_COLOR_HEAD_REF
            } else {
                alloc_color()
            };
            output.push(LaneNode {
                target_hash: parent_hash.clone(),
                color_idx: color,
            });
        }

        let circle_color = if commit.is_head && input_idx.is_none() {
            GRAPH_COLOR_HEAD_REF
        } else if circle_idx < output.len()
            && commit.parents.first() == Some(&output[circle_idx].target_hash)
        {
            output[circle_idx].color_idx
        } else if let Some(ii) = input_idx {
            input[ii].color_idx
        } else {
            GRAPH_COLOR_HEAD_REF
        };

        let mut segments = Vec::new();
        let mut out_cursor = 0usize;
        for (idx, node) in input.iter().enumerate() {
            if node.target_hash == commit.hash {
                if idx != circle_idx {
                    segments.push(SwimlaneSegment {
                        from_lane: idx as u16,
                        to_lane: circle_idx as u16,
                        color_idx: node.color_idx,
                        kind: SwimlaneSegmentKind::MergeIntoCircle,
                    });
                } else {
                    out_cursor += 1;
                }
            } else if let Some(out_node) = output.get(out_cursor)
                && out_node.target_hash == node.target_hash
            {
                if idx == out_cursor {
                    segments.push(SwimlaneSegment {
                        from_lane: idx as u16,
                        to_lane: idx as u16,
                        color_idx: node.color_idx,
                        kind: SwimlaneSegmentKind::Vertical {
                            half: SwimlaneHalf::Full,
                        },
                    });
                } else {
                    segments.push(SwimlaneSegment {
                        from_lane: idx as u16,
                        to_lane: out_cursor as u16,
                        color_idx: node.color_idx,
                        kind: SwimlaneSegmentKind::Shift,
                    });
                }
                out_cursor += 1;
            }
        }

        // Draw fork curves to second+ parents on merge commits.
        for parent_hash in commit.parents.iter().skip(1) {
            if let Some(parent_out_idx) = output.iter().rposition(|n| &n.target_hash == parent_hash) {
                segments.push(SwimlaneSegment {
                    from_lane: circle_idx as u16,
                    to_lane: parent_out_idx as u16,
                    color_idx: output[parent_out_idx].color_idx,
                    kind: SwimlaneSegmentKind::ForkFromCircle,
                });
            }
        }

        if let Some(ii) = input_idx {
            segments.push(SwimlaneSegment {
                from_lane: circle_idx as u16,
                to_lane: circle_idx as u16,
                color_idx: input[ii].color_idx,
                kind: SwimlaneSegmentKind::Vertical {
                    half: SwimlaneHalf::Top,
                },
            });
        }
        if !commit.parents.is_empty() {
            segments.push(SwimlaneSegment {
                from_lane: circle_idx as u16,
                to_lane: circle_idx as u16,
                color_idx: circle_color,
                kind: SwimlaneSegmentKind::Vertical {
                    half: SwimlaneHalf::Bottom,
                },
            });
        }

        let lane_count = input
            .len()
            .max(output.len())
            .max(circle_idx + 1)
            .max(1) as u16;
        commit.lane = circle_idx as u16;
        commit.lane_count = lane_count;
        commit.color_idx = circle_color;
        commit.segments = segments;
        if lane_count > max_lanes {
            max_lanes = lane_count;
        }
        active_lanes = output;
    }

    max_lanes
}

fn parse_commit_details_output(bytes: &[u8], expected_hash: &str) -> Result<GitCommitDetails, GitError> {
    let text = String::from_utf8_lossy(bytes);
    let (header, rest) = text.split_once('\x1e').unwrap_or((text.as_ref(), ""));
    let mut fields = header.trim_start_matches(['\r', '\n']).splitn(4, '\x1f');
    let hash = fields.next().unwrap_or(expected_hash).trim().to_owned();
    let author = fields.next().unwrap_or("").trim().to_owned();
    let timestamp = fields
        .next()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(0);
    let subject = fields.next().unwrap_or("").trim().to_owned();

    let mut summary_line = String::with_capacity(author.len() + 12);
    let short_len = hash.len().min(7);
    let _ = write!(&mut summary_line, "{} · {author}", &hash[..short_len]);

    let mut files = Vec::new();
    let mut records = rest.trim_start_matches(['\r', '\n']).split_terminator('\0');
    while let Some(code_raw) = records.next() {
        let path_raw = records.next().ok_or_else(|| GitError::CommandFailed {
            args: "show --name-status -z".into(),
            stderr: "missing path after status".into(),
        })?;
        let (status, badge) = match code_raw.as_bytes().first().copied().unwrap_or(b'M') {
            b'A' => (GitFileStatus::Added, "A"),
            b'D' => (GitFileStatus::Deleted, "D"),
            b'R' => (GitFileStatus::Renamed, "R"),
            b'C' => (GitFileStatus::Added, "C"),
            _ => (GitFileStatus::Modified, "M"),
        };
        files.push(GitCommitFile {
            rel_path: PathBuf::from(path_raw),
            status,
            badge,
        });
    }

    Ok(GitCommitDetails {
        hash,
        subject,
        author,
        timestamp,
        summary_line,
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_summary_stays_attached_to_its_commit() {
        let history = parse_git_log_output(concat!(
            "\x1eabc1234\x1f\x1fBob\x1f123\x1f\x1fFix\0yesterday\0Fix\n\nDetails\n\0\n 2 files changed\n",
            "\x1eabc5678\x1f\x1fAnn\x1f121\x1f\x1fEmpty\0earlier\0Empty\0\n"
        ).as_bytes(), None);
        assert_eq!(history[0].stats, "2 files changed");
        assert_eq!(history[0].message, "Fix\n\nDetails");
        assert_eq!(history[1].date, "earlier");
        assert!(history[1].stats.is_empty());
    }

    #[test]
    fn parse_and_assign_branch_merge_swimlanes() {
        let sample = concat!(
            "aaaaaaa1111111\x1fbbbbbbb1111111 ccccccc1111111\x1falice\x1f1700000004\x1fHEAD -> refs/heads/main\x1fmerge feature\x1e\n",
            "ccccccc1111111\x1fddddddd1111111\x1fbob\x1f1700000003\x1frefs/heads/feat\x1ffeature work\x1e\n",
            "bbbbbbb1111111\x1fddddddd1111111\x1falice\x1f1700000002\x1f\x1fmain work\x1e\n",
            "ddddddd1111111\x1f\x1falice\x1f1700000001\x1f\x1finitial commit\x1e\n",
        );
        let mut commits = parse_git_log_output(sample.as_bytes(), Some("aaaaaaa1111111"));
        assert_eq!(commits.len(), 4);
        assert!(commits[0].is_head);
        assert!(commits[0].is_merge);
        assert_eq!(commits[0].refs[0].name, "main");
        assert_eq!(commits[1].refs[0].name, "feat");
        let max_lanes = assign_swimlanes(&mut commits);
        assert!(max_lanes >= 2, "branch + merge must allocate >= 2 lanes");
        assert!(commits[0].segments.iter().any(|s| s.kind == SwimlaneSegmentKind::ForkFromCircle));
        assert!(commits[1].segments.iter().any(|s| matches!(s.kind, SwimlaneSegmentKind::Vertical { .. })));
        assert!(commits[3].segments.iter().any(|s| s.kind == SwimlaneSegmentKind::MergeIntoCircle));
    }

    #[test]
    fn special_paths_and_missing_sides() {
        let root = std::env::temp_dir().join(format!("rscode-history-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();
        run_git(&root, &["init"]).unwrap();
        let names = [
            "中文 file.txt",
            #[cfg(unix)]
            " \"line\nwith\ttab\" ",
        ];
        for name in names {
            std::fs::write(root.join(name), b"contents").unwrap();
        }
        run_git(&root, &["add", "."]).unwrap();
        run_git(&root, &["-c", "user.email=t@example.org", "-c", "user.name=test",
            "commit", "--no-gpg-sign", "-m", "initial"]).unwrap();
        let hash = read_head_hash(&root).unwrap();
        let details = read_commit_details(&root, &hash).unwrap();
        assert_eq!(details.files.len(), names.len());
        for name in names {
            let path = Path::new(name);
            assert!(details.files.iter().any(|file| file.rel_path == path));
            assert_eq!(read_commit_blob(&root, &hash, path).unwrap(), b"contents");
            assert!(read_commit_blob(&root, &format!("{hash}^"), path).unwrap().is_empty());
        }
        assert!(read_commit_blob(&root, &hash, Path::new("missing")).unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unknown_object_is_a_git_error() {
        assert!(matches!(
            read_commit_blob(Path::new("."), &"0".repeat(40), Path::new("file")),
            Err(GitError::CommandFailed { .. })
        ));
    }
}
