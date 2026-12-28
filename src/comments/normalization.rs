use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};

use crate::comments::models::{ArchivedComment, CommentAuthor, RawComment};

pub struct NormalizedTree {
    pub roots: Vec<ArchivedComment>,
    pub root_count: usize,
    pub reply_count: usize,
}

fn format_unix_utc(ts: Option<i64>) -> Option<String> {
    let secs = ts?;
    if secs <= 0 {
        return None;
    }
    DateTime::<Utc>::from_timestamp(secs, 0).map(|dt| dt.to_rfc3339())
}

fn normalize_parent_id(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty() && *s != "0")
        .map(ToString::to_string)
}

/// Deduplicate comments by ID, preserve original ordering, convert timestamps to UTC RFC3339,
/// and attach replies to their corresponding root comment (preserving `reply_to_comment_id` and
/// `reply_to_username` for nested thread clarity without risking infinite nesting or lost replies).
pub fn normalize_comment_tree(
    raw_roots: Vec<RawComment>,
    raw_replies: Vec<RawComment>,
) -> NormalizedTree {
    let mut seen_ids = HashSet::new();
    let mut roots = Vec::new();
    let mut root_index_by_id: HashMap<String, usize> = HashMap::new();
    let mut username_by_id: HashMap<String, String> = HashMap::new();

    let mut ordered_roots = raw_roots;
    ordered_roots.sort_by_key(|c| c.source_index);

    for r in ordered_roots {
        if r.id.is_empty() || !seen_ids.insert(r.id.clone()) {
            continue;
        }
        if let Some(ref uname) = r.author_username {
            if !uname.is_empty() {
                username_by_id.insert(r.id.clone(), uname.clone());
            }
        }
        let idx = roots.len();
        root_index_by_id.insert(r.id.clone(), idx);
        roots.push(ArchivedComment {
            id: r.id,
            parent_comment_id: None,
            reply_to_comment_id: None,
            reply_to_username: None,
            author: CommentAuthor {
                display_name: r.author_display_name.filter(|s| !s.trim().is_empty()),
                username: r.author_username.filter(|s| !s.trim().is_empty()),
            },
            text: r.text,
            created_at: format_unix_utc(r.created_at_unix),
            like_count: r.like_count,
            reply_count: r.reply_count,
            pinned: r.pinned,
            children: Vec::new(),
        });
    }

    let mut ordered_replies = raw_replies;
    ordered_replies.sort_by_key(|c| c.source_index);

    // First pass: index usernames for reply-to labels
    for rep in &ordered_replies {
        if let Some(ref uname) = rep.author_username {
            if !uname.is_empty() && !rep.id.is_empty() {
                username_by_id
                    .entry(rep.id.clone())
                    .or_insert_with(|| uname.clone());
            }
        }
    }

    let mut reply_count = 0usize;
    for rep in ordered_replies {
        if rep.id.is_empty() || !seen_ids.insert(rep.id.clone()) {
            continue;
        }
        let parent_id = normalize_parent_id(rep.parent_id.as_deref());
        let reply_to_id = normalize_parent_id(rep.reply_to_comment_id.as_deref());
        let reply_to_username = reply_to_id
            .as_ref()
            .and_then(|tid| username_by_id.get(tid).cloned());

        let node = ArchivedComment {
            id: rep.id,
            parent_comment_id: parent_id.clone(),
            reply_to_comment_id: reply_to_id,
            reply_to_username,
            author: CommentAuthor {
                display_name: rep.author_display_name.filter(|s| !s.trim().is_empty()),
                username: rep.author_username.filter(|s| !s.trim().is_empty()),
            },
            text: rep.text,
            created_at: format_unix_utc(rep.created_at_unix),
            like_count: rep.like_count,
            reply_count: rep.reply_count,
            pinned: rep.pinned,
            children: Vec::new(),
        };

        if let Some(pid) = parent_id.as_deref() {
            if let Some(&idx) = root_index_by_id.get(pid) {
                roots[idx].children.push(node);
                reply_count += 1;
                continue;
            }
        }

        // If parent root was omitted (e.g. media-only root comment whose text reply survived),
        // promote the reply as a standalone root entry so no text discussion is lost.
        let idx = roots.len();
        root_index_by_id.insert(node.id.clone(), idx);
        roots.push(node);
    }

    let root_count = roots.len();
    NormalizedTree {
        roots,
        root_count,
        reply_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(
        id: &str,
        parent: Option<&str>,
        r2r: Option<&str>,
        user: &str,
        text: &str,
        idx: usize,
    ) -> RawComment {
        RawComment {
            id: id.to_string(),
            video_id: "v1".to_string(),
            parent_id: parent.map(ToString::to_string),
            reply_to_comment_id: r2r.map(ToString::to_string),
            author_display_name: Some(user.to_uppercase()),
            author_username: Some(user.to_string()),
            text: text.to_string(),
            created_at_unix: Some(1_700_000_000),
            like_count: Some(10),
            reply_count: Some(0),
            pinned: id == "c1",
            has_media_attachment: false,
            source_index: idx,
        }
    }

    #[test]
    fn builds_deduplicated_tree_with_reply_to_metadata() {
        let roots = vec![
            mk("c1", None, None, "alice", "Root 1", 0),
            mk("c1", None, None, "alice", "Duplicate root", 1),
            mk("c2", None, None, "bob", "Root 2", 2),
        ];
        let replies = vec![
            mk("r1", Some("c1"), None, "carol", "First reply", 0),
            mk("r2", Some("c1"), Some("r1"), "dave", "Replying to Carol", 1),
            mk("r1", Some("c1"), None, "carol", "Dup reply", 2),
            mk(
                "orphan",
                Some("media-root"),
                None,
                "eve",
                "Survived reply",
                3,
            ),
        ];

        let tree = normalize_comment_tree(roots, replies);
        assert_eq!(tree.root_count, 3);
        assert_eq!(tree.reply_count, 2);
        assert!(tree.roots[0].pinned);
        assert_eq!(tree.roots[0].children.len(), 2);
        assert_eq!(tree.roots[0].children[0].id, "r1");
        assert_eq!(
            tree.roots[0].children[1].reply_to_comment_id.as_deref(),
            Some("r1")
        );
        assert_eq!(
            tree.roots[0].children[1].reply_to_username.as_deref(),
            Some("carol")
        );
        assert_eq!(tree.roots[2].id, "orphan");
    }
}
