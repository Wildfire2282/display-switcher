use super::*;
use crate::domain::{ConnectedMonitor, MonitorKey, Topology};
use crate::platform::AutostartState;
use crate::platform::locale::{Lang, LangMode};

fn monitor(name: &str, active: bool) -> ConnectedMonitor {
    ConnectedMonitor {
        key: MonitorKey::new(1, 1001),
        name: name.to_string(),
        is_active: active,
    }
}

fn render(monitors: &[ConnectedMonitor], topology: Topology, lang: Lang) -> String {
    format_tooltip(UiState::new(
        monitors,
        &AutostartState::Disabled,
        LangMode::System,
        lang,
        topology,
    ))
}

fn two_active() -> Vec<ConnectedMonitor> {
    vec![monitor("Display 1", true), monitor("Display 2", true)]
}

#[test]
fn tooltip_is_single_line_within_budget() {
    let tip = render(&[monitor("Display 1", true)], Topology::Single, Lang::En);
    assert_eq!(tip, "DisplaySwitcher: Display 1");
    assert!(!tip.contains('\n'));

    let tip = render(&two_active(), Topology::Extend, Lang::En);
    assert_eq!(tip, "DisplaySwitcher: Extended (2)");
}

#[test]
fn tooltip_names_duplicate_topology() {
    let tip = render(&two_active(), Topology::Duplicate, Lang::En);
    assert_eq!(tip, "DisplaySwitcher: Duplicate (2)");
    let tip = render(&two_active(), Topology::Duplicate, Lang::Zh);
    assert_eq!(tip, "DisplaySwitcher: 复制 (2)");
}

#[test]
fn tooltip_renders_chinese_status_on_zh() {
    let tip = render(&two_active(), Topology::Extend, Lang::Zh);
    assert_eq!(tip, "DisplaySwitcher: 扩展 (2)");
    assert!(tip.chars().count() <= TOOLTIP_BUDGET, "{tip}");
}

#[test]
fn tooltip_truncates_long_names_to_budget() {
    for lang in [Lang::En, Lang::Zh] {
        let tip = render(&[monitor(&"M".repeat(100), true)], Topology::Single, lang);
        assert!(tip.chars().count() <= TOOLTIP_BUDGET, "{tip}");
        assert!(tip.starts_with("DisplaySwitcher: "));
    }
}

#[test]
fn tooltip_falls_back_to_tool_name() {
    let tip = render(&[monitor("Display 1", false)], Topology::Single, Lang::En);
    assert_eq!(tip, "DisplaySwitcher");
}

#[test]
fn tooltip_sanitizes_newlines() {
    let tip = render(&[monitor("A\nB", true)], Topology::Single, Lang::En);
    assert!(!tip.contains('\n'));
}
