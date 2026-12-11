use super::*;
use crate::domain::mock::{DisplayCall, MockDisplayBackend};
use crate::domain::{ConnectedMonitor, Topology};

#[test]
fn menu_id_maps_to_action() {
    assert_eq!(
        Action::from_menu_event("single:1:1001"),
        Some(Action::Single(MonitorKey::new(1, 1001)))
    );
    assert_eq!(Action::from_menu_event("refresh"), Some(Action::Refresh));
    assert_eq!(Action::from_menu_event("extend"), Some(Action::Extend));
    assert_eq!(
        Action::from_menu_event("duplicate"),
        Some(Action::Duplicate)
    );
    assert_eq!(
        Action::from_menu_event("autostart"),
        Some(Action::AutostartToggle)
    );
    assert_eq!(Action::from_menu_event("about"), Some(Action::About));
    assert_eq!(Action::from_menu_event("exit"), Some(Action::Exit));
}

#[test]
fn lang_id_maps_to_action() {
    assert_eq!(
        Action::from_menu_event("lang_system"),
        Some(Action::LangSystem)
    );
    assert_eq!(Action::from_menu_event("lang_zh"), Some(Action::LangZh));
    assert_eq!(Action::from_menu_event("lang_en"), Some(Action::LangEn));
}

#[test]
fn unknown_id_path_yields_none() {
    // Unknown ids hit debug_assert + warn + ignore in `poll_menu`; the
    // mapping itself must stay total-None so release ignores them.
    assert_eq!(Action::from_menu_event("nope"), None);
    assert_eq!(Action::from_menu_event(""), None);
    assert_eq!(Action::from_menu_event("single:"), None);
    assert_eq!(Action::from_menu_event("single:1"), None);
    assert_eq!(Action::from_menu_event("single:1:x"), None);
    assert_eq!(Action::from_menu_id(MenuId::Title), None);
}

fn app_with(monitors: Vec<ConnectedMonitor>) -> App<MockDisplayBackend> {
    App::with_backend(MockDisplayBackend::with_snapshot(
        monitors,
        Topology::Single,
    ))
}

#[test]
fn single_routes_key_to_backend_then_refreshes() {
    let key = MonitorKey::new(1, 1001);
    let mut app = app_with(vec![ConnectedMonitor {
        key,
        name: "A".into(),
        is_active: false,
    }]);
    app.handle(Action::Single(key));
    assert_eq!(
        app.backend.calls,
        [DisplayCall::Single(key), DisplayCall::Snapshot],
        "a successful switch refreshes the snapshot exactly once"
    );
}

#[test]
fn extend_routes_to_backend_then_refreshes() {
    let mut app = app_with(vec![]);
    app.handle(Action::Extend);
    assert_eq!(
        app.backend.calls,
        [DisplayCall::Extend, DisplayCall::Snapshot]
    );
}

#[test]
fn refresh_only_snapshots() {
    let mut app = app_with(vec![]);
    app.handle(Action::Refresh);
    assert_eq!(app.backend.calls, [DisplayCall::Snapshot]);
}

#[test]
fn exit_sets_should_exit_without_touching_backend() {
    let mut app = app_with(vec![]);
    app.handle(Action::Exit);
    assert!(app.should_exit, "exit must stop the run loop");
    assert!(
        app.backend.calls.is_empty(),
        "exit must not query the driver: {:?}",
        app.backend.calls
    );
}
