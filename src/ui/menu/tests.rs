use super::*;

/// Test-local adapter keeping the historical five-argument call shape
/// at the many call sites below; production code takes [`UiState`].
#[allow(clippy::too_many_arguments)]
fn build_menu(
    monitors: &[ConnectedMonitor],
    autostart: &AutostartState,
    mode: LangMode,
    lang: Lang,
    topology: Topology,
) -> MenuHandles {
    super::build_menu(UiState::new(monitors, autostart, mode, lang, topology))
}

fn monitors() -> Vec<ConnectedMonitor> {
    vec![
        ConnectedMonitor {
            key: MonitorKey::new(1, 1001),
            name: "Display 1".to_string(),
            is_active: true,
        },
        ConnectedMonitor {
            key: MonitorKey::new(1, 1002),
            name: "Display 2".to_string(),
            is_active: false,
        },
    ]
}

#[test]
fn from_id_round_trip() {
    assert_eq!(
        from_id(&id::single(MonitorKey::new(1, 1001))),
        Some(MenuId::Single(MonitorKey::new(1, 1001)))
    );
    assert_eq!(from_id(id::REFRESH), Some(MenuId::Refresh));
    assert_eq!(from_id(id::EXTEND), Some(MenuId::Extend));
    assert_eq!(from_id(id::AUTOSTART), Some(MenuId::AutostartToggle));
    assert_eq!(from_id(id::ABOUT), Some(MenuId::About));
    assert_eq!(from_id(id::EXIT), Some(MenuId::Exit));
    assert_eq!(from_id(id::TITLE), Some(MenuId::Title));
    assert_eq!(from_id("unknown-id"), None);
    assert_eq!(from_id("single:not-a-number"), None);
    assert_eq!(from_id("single:1"), None);
    assert_eq!(from_id("single:1:not-a-number"), None);
}

#[test]
fn title_carries_version() {
    let title = title_text();
    assert!(title.starts_with(crate::TOOL_ID_PASCAL), "{title}");
    assert!(title.contains(env!("CARGO_PKG_VERSION")), "{title}");
}

#[test]
fn menu_has_fixed_shape() {
    use crate::domain::Topology;
    use crate::platform::LangMode;
    let handles = build_menu(
        &monitors(),
        &AutostartState::Disabled,
        LangMode::System,
        Lang::En,
        Topology::Single,
    );
    let items = handles.menu.items();
    // title + sep + header + 2 monitors + sep + duplicate + extend + sep +
    // refresh + autostart + language + sep + about + exit
    assert_eq!(items.len(), 15);
}

#[test]
fn menu_renders_chinese_labels_on_zh() {
    use crate::domain::Topology;
    use crate::platform::LangMode;
    let handles = build_menu(
        &monitors(),
        &AutostartState::Disabled,
        LangMode::System,
        Lang::Zh,
        Topology::Single,
    );
    assert!(handles.extend_item.text().starts_with("扩展"));
    assert_eq!(handles.autostart_item.text(), "开机自启");
    assert_eq!(handles.lang_system.text(), "跟随系统");
    let en = build_menu(
        &monitors(),
        &AutostartState::Disabled,
        LangMode::System,
        Lang::En,
        Topology::Single,
    );
    assert!(en.extend_item.text().starts_with("Extend"));
    assert_eq!(en.autostart_item.text(), "Run at startup");
    assert_eq!(en.lang_system.text(), "Follow System");
}

#[test]
fn autostart_unknown_grays_toggle() {
    use crate::domain::Topology;
    use crate::platform::LangMode;
    let handles = build_menu(
        &monitors(),
        &AutostartState::Unknown("denied".to_string()),
        LangMode::System,
        Lang::En,
        Topology::Single,
    );
    assert!(!handles.autostart_item.is_enabled());
    assert!(!handles.autostart_item.is_checked());
}

#[test]
fn sync_state_updates_checks_without_rebuild() {
    use crate::domain::Topology;
    use crate::platform::LangMode;
    let mut handles = build_menu(
        &monitors(),
        &AutostartState::Disabled,
        LangMode::System,
        Lang::En,
        Topology::Single,
    );
    let mut extended = monitors();
    for m in &mut extended {
        m.is_active = true;
    }
    assert!(handles.sync_state(UiState::new(
        &extended,
        &AutostartState::Enabled,
        LangMode::System,
        Lang::En,
        Topology::Extend
    )));
    assert!(handles.extend_item.is_checked());
    assert!(handles.autostart_item.is_checked());
}

#[test]
fn sync_state_requests_rebuild_on_shape_change() {
    use crate::domain::Topology;
    use crate::platform::LangMode;
    let mut handles = build_menu(
        &monitors(),
        &AutostartState::Disabled,
        LangMode::System,
        Lang::En,
        Topology::Single,
    );
    let mut changed = monitors();
    changed.pop();
    assert!(!handles.sync_state(UiState::new(
        &changed,
        &AutostartState::Disabled,
        LangMode::System,
        Lang::En,
        Topology::Single
    )));
    let mut renamed = monitors();
    renamed[0].name = "Other".to_string();
    assert!(!handles.sync_state(UiState::new(
        &renamed,
        &AutostartState::Disabled,
        LangMode::System,
        Lang::En,
        Topology::Single
    )));
}

#[test]
fn sync_state_requests_rebuild_on_language_change() {
    use crate::domain::Topology;
    use crate::platform::LangMode;
    let mut handles = build_menu(
        &monitors(),
        &AutostartState::Disabled,
        LangMode::System,
        Lang::En,
        Topology::Single,
    );
    assert!(!handles.sync_state(UiState::new(
        &monitors(),
        &AutostartState::Disabled,
        LangMode::System,
        Lang::Zh,
        Topology::Single
    )));
    // A session-mode switch rebuilds even when labels stay put.
    assert!(!handles.sync_state(UiState::new(
        &monitors(),
        &AutostartState::Disabled,
        LangMode::En,
        Lang::En,
        Topology::Single
    )));
}

#[test]
fn lang_ids_round_trip() {
    assert_eq!(from_id(id::LANG_SYSTEM), Some(MenuId::LangSystem));
    assert_eq!(from_id(id::LANG_ZH), Some(MenuId::LangZh));
    assert_eq!(from_id(id::LANG_EN), Some(MenuId::LangEn));
}

#[test]
fn three_way_lang_group_checks_mode() {
    use crate::domain::Topology;
    use crate::platform::LangMode;
    for mode in [LangMode::System, LangMode::Zh, LangMode::En] {
        let handles = build_menu(
            &monitors(),
            &AutostartState::Disabled,
            mode,
            mode.resolve(),
            Topology::Single,
        );
        assert_eq!(handles.lang_system.is_checked(), mode == LangMode::System);
        assert_eq!(handles.lang_zh.is_checked(), mode == LangMode::Zh);
        assert_eq!(handles.lang_en.is_checked(), mode == LangMode::En);
    }
}

#[test]
fn tail_group_order_is_fixed() {
    use crate::domain::Topology;
    use crate::platform::LangMode;
    let handles = build_menu(
        &monitors(),
        &AutostartState::Disabled,
        LangMode::System,
        Lang::En,
        Topology::Single,
    );
    // Separators carry no stable id; the last five actionable items are
    // the frozen tail: refresh → autostart → language → about → exit.
    let actionable: Vec<String> = handles
        .menu
        .items()
        .into_iter()
        .filter_map(|kind| match kind {
            muda::MenuItemKind::MenuItem(item) => Some(item.id().0.clone()),
            muda::MenuItemKind::Check(item) => Some(item.id().0.clone()),
            muda::MenuItemKind::Submenu(sub) => Some(sub.id().0.clone()),
            _ => None,
        })
        .collect();
    assert!(actionable.len() >= 5, "{actionable:?}");
    assert_eq!(
        actionable[actionable.len() - 5..],
        [
            id::REFRESH,
            id::AUTOSTART,
            id::LANGUAGE,
            id::ABOUT,
            id::EXIT,
        ]
        .map(str::to_string),
    );
}

#[test]
fn device_header_shows_only_with_monitors() {
    use crate::domain::Topology;
    use crate::platform::LangMode;
    let with = build_menu(
        &monitors(),
        &AutostartState::Disabled,
        LangMode::System,
        Lang::Zh,
        Topology::Single,
    );
    let ids: Vec<String> = with
        .menu
        .items()
        .into_iter()
        .filter_map(|kind| match kind {
            muda::MenuItemKind::MenuItem(item) => Some(item.id().0.clone()),
            muda::MenuItemKind::Check(item) => Some(item.id().0.clone()),
            muda::MenuItemKind::Submenu(sub) => Some(sub.id().0.clone()),
            _ => None,
        })
        .collect();
    let pos = ids
        .iter()
        .position(|item| item == id::DEVICES_HEADER)
        .expect("header present above the list");
    assert_eq!(ids[pos + 1], id::single(MonitorKey::new(1, 1001)));
    let header_text = with.menu.items().into_iter().find_map(|kind| match kind {
        muda::MenuItemKind::MenuItem(item) if item.id().0 == id::DEVICES_HEADER => {
            Some(item.text())
        }
        _ => None,
    });
    assert_eq!(header_text.as_deref(), Some("显示设备"));
    // Empty list (CCD failure): no bare header, no mode-group separator;
    // title + sep + duplicate + extend + sep + refresh + autostart +
    // language + sep + about + exit.
    let empty = build_menu(
        &[],
        &AutostartState::Disabled,
        LangMode::System,
        Lang::Zh,
        Topology::Single,
    );
    assert_eq!(empty.menu.items().len(), 11);
}

#[test]
fn duplicate_id_maps() {
    assert_eq!(from_id(id::DUPLICATE), Some(MenuId::Duplicate));
}

#[test]
fn mode_group_checks_topology() {
    use crate::domain::Topology;
    use crate::platform::LangMode;
    for (topology, dup, ext) in [
        (Topology::Single, false, false),
        (Topology::Duplicate, true, false),
        (Topology::Extend, false, true),
    ] {
        let handles = build_menu(
            &monitors(),
            &AutostartState::Disabled,
            LangMode::System,
            Lang::En,
            topology,
        );
        assert_eq!(handles.duplicate_item.is_checked(), dup, "{topology:?}");
        assert_eq!(handles.extend_item.is_checked(), ext, "{topology:?}");
    }
}

#[test]
fn mode_group_labels() {
    use crate::domain::Topology;
    use crate::platform::LangMode;
    let zh = build_menu(
        &monitors(),
        &AutostartState::Disabled,
        LangMode::System,
        Lang::Zh,
        Topology::Single,
    );
    assert!(zh.extend_item.text().starts_with("扩展"));
    let dup_text = zh.menu.items().into_iter().find_map(|kind| match kind {
        muda::MenuItemKind::Check(item) if item.id().0 == id::DUPLICATE => Some(item.text()),
        _ => None,
    });
    assert_eq!(dup_text.as_deref(), Some("复制"));
    let en = build_menu(
        &monitors(),
        &AutostartState::Disabled,
        LangMode::System,
        Lang::En,
        Topology::Single,
    );
    assert!(en.extend_item.text().starts_with("Extend"));
}
