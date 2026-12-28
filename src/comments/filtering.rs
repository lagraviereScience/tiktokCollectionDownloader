use crate::comments::models::RawComment;

/// Result of applying text-only filtering to a list of raw comments.
#[derive(Debug, Clone)]
pub struct FilteredComments {
    pub kept: Vec<RawComment>,
    pub media_only_skipped: usize,
}

/// Returns `true` when a comment contains meaningful textual content.
/// Comments with text alongside an image, GIF, or sticker are **kept** (media is dropped elsewhere).
/// Comments with empty or whitespace-only text (e.g. image-only, GIF-only, sticker-only) are **discarded**.
pub fn has_retainable_text(comment: &RawComment) -> bool {
    !comment.text.trim().is_empty()
}

/// Filter a batch of raw comments down to text-bearing comments only.
/// Preserves the exact original `text` string (Unicode, emojis, line breaks, hashtags, mentions, URLs as text).
/// Discards empty/media-only entries and never keeps attachment metadata.
pub fn filter_text_only(comments: Vec<RawComment>) -> FilteredComments {
    let mut kept = Vec::with_capacity(comments.len());
    let mut media_only_skipped = 0usize;

    for mut c in comments {
        if has_retainable_text(&c) {
            // Clear attachment flag after retention decision; no media URLs ever enter RawComment.
            c.has_media_attachment = false;
            kept.push(c);
        } else {
            media_only_skipped += 1;
        }
    }

    FilteredComments {
        kept,
        media_only_skipped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(id: &str, text: &str, media: bool) -> RawComment {
        RawComment {
            id: id.to_string(),
            video_id: "1".to_string(),
            parent_id: None,
            reply_to_comment_id: None,
            author_display_name: Some("Alice".to_string()),
            author_username: Some("alice".to_string()),
            text: text.to_string(),
            created_at_unix: Some(1_700_000_000),
            like_count: Some(5),
            reply_count: Some(0),
            pinned: false,
            has_media_attachment: media,
            source_index: 0,
        }
    }

    #[test]
    fn keeps_text_with_emoji_unicode_and_text_plus_media() {
        let input = vec![
            mk("1", "Great video! 🔥 #tech @bob", false),
            mk("2", "Look at this screenshot\nline 2", true),
            mk("3", "   \n\t  ", true),
            mk("4", "", false),
            mk("5", "日本語テスト café https://example.com", false),
        ];

        let out = filter_text_only(input);
        assert_eq!(out.kept.len(), 3);
        assert_eq!(out.media_only_skipped, 2);
        assert_eq!(out.kept[0].text, "Great video! 🔥 #tech @bob");
        assert_eq!(out.kept[1].text, "Look at this screenshot\nline 2");
        assert_eq!(out.kept[2].text, "日本語テスト café https://example.com");
    }
}
