use git2::{Delta, Diff, DiffDelta, Patch};

use crate::error::Result;
use crate::types::{ChangeKind, ChangedFile, DiffLine, FileDiff, Hunk};

/// Lines beyond this are dropped to keep the UI responsive on huge files.
const MAX_LINES: usize = 20_000;

pub fn kind_of(delta: Delta) -> ChangeKind {
    match delta {
        Delta::Added | Delta::Copied => ChangeKind::Added,
        Delta::Deleted => ChangeKind::Deleted,
        Delta::Renamed => ChangeKind::Renamed,
        Delta::Typechange => ChangeKind::Typechange,
        Delta::Untracked => ChangeKind::Untracked,
        Delta::Conflicted => ChangeKind::Conflicted,
        _ => ChangeKind::Modified,
    }
}

fn to_slash(p: &std::path::Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn paths(delta: &DiffDelta) -> (String, Option<String>) {
    let new = delta.new_file().path().map(to_slash);
    let old = delta.old_file().path().map(to_slash);
    let path = new.clone().or_else(|| old.clone()).unwrap_or_default();
    let old_path = if delta.status() == Delta::Renamed { old } else { None };
    (path, old_path)
}

pub fn changed_files(diff: &Diff) -> Vec<ChangedFile> {
    diff.deltas()
        .map(|d| {
            let (path, old_path) = paths(&d);
            ChangedFile { path, old_path, kind: kind_of(d.status()) }
        })
        .collect()
}

/// Converts every delta of `diff` into a [`FileDiff`].
pub fn file_diffs(diff: &Diff) -> Result<Vec<FileDiff>> {
    let mut out = Vec::new();
    for idx in 0..diff.deltas().len() {
        let delta = diff.get_delta(idx).expect("index in range");
        let (path, old_path) = paths(&delta);
        let kind = kind_of(delta.status());
        let mut fd = FileDiff { path, old_path, kind, is_binary: false, truncated: false, hunks: vec![] };

        match Patch::from_diff(diff, idx)? {
            Some(patch) if !patch.delta().flags().is_binary() => {
                let mut total = 0;
                'hunks: for h in 0..patch.num_hunks() {
                    let (hunk, n_lines) = patch.hunk(h)?;
                    let header = String::from_utf8_lossy(hunk.header()).trim_end().to_string();
                    let mut lines = Vec::with_capacity(n_lines);
                    for l in 0..n_lines {
                        if total >= MAX_LINES {
                            fd.truncated = true;
                            fd.hunks.push(Hunk { header, lines });
                            break 'hunks;
                        }
                        let line = patch.line_in_hunk(h, l)?;
                        let origin = match line.origin() {
                            '+' | '>' => '+',
                            '-' | '<' => '-',
                            _ => ' ',
                        };
                        let content = String::from_utf8_lossy(line.content())
                            .trim_end_matches(['\n', '\r'])
                            .to_string();
                        lines.push(DiffLine {
                            origin,
                            old_lineno: line.old_lineno(),
                            new_lineno: line.new_lineno(),
                            content,
                        });
                        total += 1;
                    }
                    fd.hunks.push(Hunk { header, lines });
                }
            }
            _ => fd.is_binary = true,
        }
        out.push(fd);
    }
    Ok(out)
}
