//! Lane assignment for the commit graph.
//!
//! Commits arrive in topological order (children before parents). We keep a list
//! of lanes, each "waiting" for a specific commit id. Lanes never move sideways
//! while passing through, which keeps the drawing stable and cheap.

use crate::types::{CommitInfo, GraphRow, Segment, SegmentKind};

pub fn layout(commits: Vec<CommitInfo>) -> Vec<GraphRow> {
    let mut lanes: Vec<Option<String>> = Vec::new();
    let mut rows = Vec::with_capacity(commits.len());

    for commit in commits {
        let mut segments = Vec::new();
        let lanes_in = lanes.clone();

        // Column for this commit: the first lane waiting for it, else a free slot.
        let column = match lanes.iter().position(|l| l.as_deref() == Some(&commit.id)) {
            Some(i) => i,
            None => alloc(&mut lanes, None),
        };

        // Lanes entering from the top.
        for (i, lane) in lanes_in.iter().enumerate() {
            match lane {
                Some(id) if *id == commit.id => {
                    segments.push(Segment { from: i, to: column, kind: SegmentKind::In, color: i });
                    lanes[i] = None;
                }
                Some(_) => segments.push(Segment { from: i, to: i, kind: SegmentKind::Pass, color: i }),
                None => {}
            }
        }

        // Edges to parents.
        for (n, parent) in commit.parents.iter().enumerate() {
            let target = match lanes.iter().position(|l| l.as_deref() == Some(parent)) {
                // First parent already awaited further right: pull that lane over to
                // this column so branches merge back towards the left.
                Some(j) if n == 0 && j > column && lanes[column].is_none() => {
                    lanes[column] = lanes[j].take();
                    if let Some(s) = segments
                        .iter_mut()
                        .find(|s| s.kind == SegmentKind::Pass && s.from == j)
                    {
                        s.to = column;
                    }
                    column
                }
                Some(j) => j,
                None if n == 0 && lanes[column].is_none() => {
                    lanes[column] = Some(parent.clone());
                    column
                }
                None => {
                    let j = alloc(&mut lanes, Some(column));
                    lanes[j] = Some(parent.clone());
                    j
                }
            };
            segments.push(Segment { from: column, to: target, kind: SegmentKind::Out, color: target });
        }

        while matches!(lanes.last(), Some(None)) {
            lanes.pop();
        }

        let width = segments
            .iter()
            .map(|s| s.from.max(s.to) + 1)
            .chain([column + 1])
            .max()
            .unwrap_or(1);
        rows.push(GraphRow { commit, column, segments, width });
    }
    rows
}

/// Returns the index of a free lane (growing the list if needed), skipping `avoid`.
fn alloc(lanes: &mut Vec<Option<String>>, avoid: Option<usize>) -> usize {
    if let Some(i) = lanes.iter().enumerate().position(|(i, l)| l.is_none() && Some(i) != avoid) {
        return i;
    }
    lanes.push(None);
    if Some(lanes.len() - 1) == avoid {
        lanes.push(None);
    }
    lanes.len() - 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Signature;

    fn c(id: &str, parents: &[&str]) -> CommitInfo {
        let sig = Signature { name: String::new(), email: String::new(), time: 0 };
        CommitInfo {
            id: id.into(),
            short_id: id.into(),
            summary: String::new(),
            message: String::new(),
            author: sig.clone(),
            committer: sig,
            parents: parents.iter().map(|s| s.to_string()).collect(),
            refs: vec![],
            pushed: true,
        }
    }

    #[test]
    fn linear_history_stays_in_column_zero() {
        let rows = layout(vec![c("c", &["b"]), c("b", &["a"]), c("a", &[])]);
        assert!(rows.iter().all(|r| r.column == 0));
    }

    #[test]
    fn merge_opens_and_closes_a_lane() {
        // m merges f into b; f and b both come from a.
        let rows = layout(vec![c("m", &["b", "f"]), c("f", &["a"]), c("b", &["a"]), c("a", &[])]);
        assert_eq!(rows[0].column, 0);
        assert_eq!(rows[1].column, 1); // feature branch on its own lane
        assert_eq!(rows[2].column, 0);
        // The feature lane is pulled back into column 0 while passing b ...
        assert!(rows[2].segments.iter().any(|s| s.kind == SegmentKind::Pass && s.from == 1 && s.to == 0));
        // ... so the root sits in column 0 with a single incoming lane.
        assert_eq!(rows[3].column, 0);
        assert_eq!(rows[3].width, 1);
    }
}
