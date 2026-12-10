//! One-line tray tooltip with a fixed character budget.

use std::borrow::Cow;

use crate::domain::{ConnectedMonitor, Topology};
use crate::platform::locale::Lang;
use crate::ui::i18n::tr;
use crate::ui::text::truncate_label;

/// Tooltip budget in characters (Win32 tooltip limit is 128; one line, 64 max).
pub const TOOLTIP_BUDGET: usize = 64;

/// Build the tray tooltip: `DisplaySwitcher: <status>` on a single line.
///
/// The status names the live topology: a lone active monitor shows its
/// name; several active monitors show `Extended (N)` or `Duplicate (N)`
/// matching `topology`; with nothing active only the tool name remains.
/// Always within [`TOOLTIP_BUDGET`] characters.
#[must_use]
pub fn format_tooltip(monitors: &[ConnectedMonitor], topology: Topology, lang: Lang) -> String {
    let mut active = monitors.iter().filter(|m| m.is_active);
    let Some(first) = active.next() else {
        return crate::TOOL_ID_PASCAL.to_string();
    };
    let status: Cow<'_, str> = match active.next() {
        None => Cow::Borrowed(first.name.as_str()),
        // Two consumed plus the rest still waiting in the iterator.
        Some(_) => {
            let count = 2 + active.count();
            let word = match topology {
                Topology::Duplicate => tr("duplicate", lang),
                _ => tr("extended", lang),
            };
            Cow::Owned(format!("{word} ({count})"))
        }
    };
    truncate_label(
        &format!("{}: {status}", crate::TOOL_ID_PASCAL),
        TOOLTIP_BUDGET,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(name: &str, active: bool) -> ConnectedMonitor {
        ConnectedMonitor {
            adapter_low: 1,
            target_id: 1001,
            name: name.to_string(),
            is_active: active,
        }
    }

    fn two_active() -> Vec<ConnectedMonitor> {
        vec![monitor("Display 1", true), monitor("Display 2", true)]
    }

    #[test]
    fn tooltip_is_single_line_within_budget() {
        let tip = format_tooltip(&[monitor("Display 1", true)], Topology::Single, Lang::En);
        assert_eq!(tip, "DisplaySwitcher: Display 1");
        assert!(!tip.contains('\n'));

        let tip = format_tooltip(&two_active(), Topology::Extend, Lang::En);
        assert_eq!(tip, "DisplaySwitcher: Extended (2)");
    }

    #[test]
    fn tooltip_names_duplicate_topology() {
        let tip = format_tooltip(&two_active(), Topology::Duplicate, Lang::En);
        assert_eq!(tip, "DisplaySwitcher: Duplicate (2)");
        let tip = format_tooltip(&two_active(), Topology::Duplicate, Lang::Zh);
        assert_eq!(tip, "DisplaySwitcher: 复制 (2)");
    }

    #[test]
    fn tooltip_renders_chinese_status_on_zh() {
        let tip = format_tooltip(&two_active(), Topology::Extend, Lang::Zh);
        assert_eq!(tip, "DisplaySwitcher: 扩展 (2)");
        assert!(tip.chars().count() <= TOOLTIP_BUDGET, "{tip}");
    }

    #[test]
    fn tooltip_truncates_long_names_to_budget() {
        for lang in [Lang::En, Lang::Zh] {
            let tip = format_tooltip(&[monitor(&"M".repeat(100), true)], Topology::Single, lang);
            assert!(tip.chars().count() <= TOOLTIP_BUDGET, "{tip}");
            assert!(tip.starts_with("DisplaySwitcher: "));
        }
    }

    #[test]
    fn tooltip_falls_back_to_tool_name() {
        let tip = format_tooltip(&[monitor("Display 1", false)], Topology::Single, Lang::En);
        assert_eq!(tip, "DisplaySwitcher");
    }

    #[test]
    fn tooltip_sanitizes_newlines() {
        let tip = format_tooltip(&[monitor("A\nB", true)], Topology::Single, Lang::En);
        assert!(!tip.contains('\n'));
    }
}
