//! Shared label helpers for menu and tooltip text.
//!
//! Monitor names come from EDID and may contain control characters or run
//! long; both [`crate::ui::menu`] and [`crate::ui::tooltip`] funnel through
//! here so truncation and sanitization cannot drift apart.

/// Maximum label width for menu entries.
pub(crate) const MAX_LABEL_CHARS: usize = 60;

/// Replace every control character (CR/LF/TAB/BEL/ESC/DEL/...) with a
/// plain space for UI display; EDID names are driver-supplied.
#[must_use]
pub(crate) fn sanitize_label(name: &str) -> String {
    if name.chars().any(char::is_control) {
        name.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    } else {
        name.to_string()
    }
}

/// Truncate `raw` to `max_chars` characters, sanitizing first.
///
/// Short inputs are returned unchanged (single pass, no double counting).
#[must_use]
pub(crate) fn truncate_label(raw: &str, max_chars: usize) -> String {
    debug_assert!(max_chars >= 2, "max_chars must leave room for ellipsis");
    let sanitized = sanitize_label(raw);
    if sanitized.chars().count() <= max_chars {
        return sanitized;
    }
    let kept: String = sanitized
        .chars()
        .take(max_chars.saturating_sub(2))
        .collect();
    format!("{kept}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_passthrough() {
        assert_eq!(truncate_label("Monitor 1", MAX_LABEL_CHARS), "Monitor 1");
    }

    #[test]
    fn sanitizes_control_chars() {
        assert_eq!(truncate_label("A\nB\rC\tD", MAX_LABEL_CHARS), "A B C D");
        assert_eq!(
            truncate_label("A\u{7}B\u{1b}C\u{7f}D", MAX_LABEL_CHARS),
            "A B C D"
        );
    }

    #[test]
    fn truncates_long() {
        let long = "A".repeat(100);
        let out = truncate_label(&long, MAX_LABEL_CHARS);
        assert_eq!(out.chars().count(), MAX_LABEL_CHARS - 1);
        assert!(out.ends_with('…'));
    }
}
