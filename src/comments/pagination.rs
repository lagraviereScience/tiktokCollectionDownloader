use std::collections::HashSet;

use serde_json::Value;

/// Parse TikTok's `has_more` field which may arrive as an integer (`0`/`1`) or a boolean.
pub fn parse_has_more(body: &Value) -> bool {
    match body.get("has_more").or_else(|| body.get("hasMore")) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        Some(Value::String(s)) => matches!(s.as_str(), "1" | "true" | "True"),
        _ => false,
    }
}

/// Parse TikTok's pagination `cursor` field into a non-negative integer when valid.
pub fn parse_cursor(body: &Value) -> Option<i64> {
    match body.get("cursor") {
        Some(Value::Number(n)) => n.as_i64().filter(|v| *v >= 0),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok().filter(|v| *v >= 0),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextPageDecision {
    Continue(i64),
    Complete,
    StoppedAtCap,
    StoppedRepeatedCursor,
}

/// Determine whether cursor-based pagination should continue, finish cleanly, or stop safely.
/// Protects against repeated cursors, missing cursors, and infinite loops without relying on item count < page_size.
pub fn decide_next_page(
    current_cursor: i64,
    next_cursor: Option<i64>,
    has_more: bool,
    page_item_count: usize,
    pages_fetched: u32,
    max_pages: u32,
    seen_cursors: &mut HashSet<i64>,
) -> NextPageDecision {
    if !has_more {
        return NextPageDecision::Complete;
    }
    if pages_fetched >= max_pages {
        return NextPageDecision::StoppedAtCap;
    }
    if page_item_count == 0 {
        return NextPageDecision::Complete;
    }
    let Some(next) = next_cursor else {
        return NextPageDecision::StoppedRepeatedCursor;
    };
    if next == current_cursor || !seen_cursors.insert(next) {
        return NextPageDecision::StoppedRepeatedCursor;
    }
    NextPageDecision::Continue(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_has_more_and_cursor_variants() {
        assert!(parse_has_more(&json!({"has_more": 1})));
        assert!(!parse_has_more(&json!({"has_more": 0})));
        assert!(parse_has_more(&json!({"hasMore": true})));
        assert_eq!(parse_cursor(&json!({"cursor": 50})), Some(50));
        assert_eq!(parse_cursor(&json!({"cursor": "100"})), Some(100));
        assert_eq!(parse_cursor(&json!({"cursor": -1})), None);
    }

    #[test]
    fn detects_repeated_cursor_and_respects_has_more_over_short_page() {
        let mut seen = HashSet::from([0]);
        // Short page (12 < 50) with has_more=true MUST continue!
        assert_eq!(
            decide_next_page(0, Some(50), true, 12, 1, 10, &mut seen),
            NextPageDecision::Continue(50)
        );
        // Repeating 50 or 0 MUST stop
        assert_eq!(
            decide_next_page(50, Some(0), true, 50, 2, 10, &mut seen),
            NextPageDecision::StoppedRepeatedCursor
        );
        // Reaching max_pages stops with StoppedAtCap
        assert_eq!(
            decide_next_page(50, Some(100), true, 50, 10, 10, &mut seen),
            NextPageDecision::StoppedAtCap
        );
        // has_more=false completes
        assert_eq!(
            decide_next_page(50, Some(100), false, 10, 2, 10, &mut seen),
            NextPageDecision::Complete
        );
    }
}
