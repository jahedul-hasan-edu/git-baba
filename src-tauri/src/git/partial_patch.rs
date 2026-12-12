//! Port of src/shared/partialPatch.ts: a patch with only some hunks / lines of a single-file
//! unified diff, for staging, unstaging or discarding part of a file. Works on the raw diff
//! text so line endings and "\ No newline at end of file" markers survive exactly.

use crate::js::JS_DOT;
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::{HashMap, HashSet};

/// Changed lines to keep in one hunk: indexes into its body, or every line.
#[derive(Debug, Clone)]
pub enum Pick {
    All,
    Lines(HashSet<usize>),
}

pub fn build_partial_patch(
    raw: &str,
    selection: &HashMap<usize, Pick>,
    reverse: bool,
) -> Option<String> {
    static HUNK: Lazy<Regex> = Lazy::new(|| {
        Regex::new(&format!(
            r"^@@ -([0-9]+)(?:,[0-9]+)? \+([0-9]+)(?:,[0-9]+)? @@({JS_DOT}*)$"
        ))
        .unwrap()
    });
    let mut lines: Vec<&str> = raw.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let mut i = 0;
    let mut header = Vec::new();
    while i < lines.len() && !lines[i].starts_with("@@") {
        header.push(lines[i].to_string());
        i += 1;
    }
    if !header.iter().any(|l| l.starts_with("--- "))
        || !header.iter().any(|l| l.starts_with("+++ "))
    {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    let mut hunk_idx: isize = -1;
    let mut any = false;
    while i < lines.len() {
        let Some(m) = HUNK.captures(lines[i]) else {
            i += 1;
            continue;
        };
        hunk_idx += 1;
        i += 1;
        let start = i;
        while i < lines.len() && !lines[i].starts_with("@@") {
            i += 1;
        }
        let body = &lines[start..i];
        let Some(sel) = selection.get(&(hunk_idx as usize)) else {
            continue;
        };
        let mut kept: Vec<String> = Vec::new();
        let (mut old_n, mut new_n) = (0u64, 0u64);
        let mut changed = false;
        let mut last_kept = true;
        for (k, l) in body.iter().enumerate() {
            let t = l.chars().next();
            if t == Some('\\') {
                if last_kept {
                    kept.push(l.to_string());
                }
                continue;
            }
            let chosen = match sel {
                Pick::All => true,
                Pick::Lines(s) => s.contains(&k),
            };
            match t {
                Some(' ') | None => {
                    kept.push(if l.is_empty() {
                        " ".into()
                    } else {
                        l.to_string()
                    });
                    old_n += 1;
                    new_n += 1;
                    last_kept = true;
                }
                Some('+') => {
                    if chosen {
                        kept.push(l.to_string());
                        new_n += 1;
                        changed = true;
                        last_kept = true;
                    } else if reverse {
                        kept.push(format!(" {}", &l[1..]));
                        old_n += 1;
                        new_n += 1;
                        last_kept = true;
                    } else {
                        last_kept = false;
                    }
                }
                Some('-') => {
                    if chosen {
                        kept.push(l.to_string());
                        old_n += 1;
                        changed = true;
                        last_kept = true;
                    } else if !reverse {
                        kept.push(format!(" {}", &l[1..]));
                        old_n += 1;
                        new_n += 1;
                        last_kept = true;
                    } else {
                        last_kept = false;
                    }
                }
                _ => {}
            }
        }
        if !changed {
            continue;
        }
        any = true;
        out.push(format!(
            "@@ -{},{old_n} +{},{new_n} @@{}",
            &m[1], &m[2], &m[3]
        ));
        out.extend(kept);
    }
    if !any {
        return None;
    }
    let mut all = header;
    all.extend(out);
    Some(all.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str =
        "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@ ctx\n one\n-two\n+TWO\n three\n";

    #[test]
    fn forward_and_reverse() {
        let mut sel = HashMap::new();
        sel.insert(0, Pick::Lines([2].into_iter().collect()));
        // Stage only the "+TWO": "-two" becomes context.
        assert_eq!(
            build_partial_patch(DIFF, &sel, false).unwrap(),
            "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,3 +1,4 @@ ctx\n one\n two\n+TWO\n three\n"
        );
        // Reverse: unselected "-two" is dropped.
        assert_eq!(
            build_partial_patch(DIFF, &sel, true).unwrap(),
            "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,2 +1,3 @@ ctx\n one\n+TWO\n three\n"
        );
        sel.insert(0, Pick::Lines(HashSet::new()));
        assert_eq!(build_partial_patch(DIFF, &sel, false), None);
        assert_eq!(
            build_partial_patch("no header", &HashMap::new(), false),
            None
        );
    }
}
