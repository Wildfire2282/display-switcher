//! Tray context menu: fixed shape, ids, and in-place state sync.
//!
//! Shape (top-down): grayed title `{DisplayName} v{ver}` → separator →
//! device group (grayed header + monitors) → separator → mode group
//! (复制 + 扩展) → separator → fixed tail (Refresh Devices → autostart →
//! language submenu → About → Exit last, no separators inside the tail).
//! Empty device lists omit the header and the mode-group separator. Only
//! `menu::id` constants and [`from_id`] live here; business meaning belongs
//! to [`crate::app::Action`].

use muda::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};

use crate::domain::{ConnectedMonitor, MonitorKey, Topology};
use crate::platform::hotkey;
use crate::platform::{
    AutostartState,
    locale::{Lang, LangMode},
};
use crate::ui::UiState;
use crate::ui::i18n::{Key, tr};
use crate::ui::text::{MAX_LABEL_CHARS, truncate_label};

/// Stable menu item ids; unknown ids follow the unknown-id path in `app`.
pub(crate) mod id {
    use crate::domain::MonitorKey;

    /// Grayed, non-clickable title.
    pub(crate) const TITLE: &str = "title";
    /// Prefix for per-monitor entries; the remainder is `{adapter_low}:{target_id}`.
    pub(crate) const SINGLE_PREFIX: &str = "single:";
    /// Manual refresh after the device group (sleep-resume fallback).
    pub(crate) const REFRESH: &str = "refresh";
    /// Extend across all monitors.
    pub(crate) const EXTEND: &str = "extend";
    /// Clone one image onto every monitor (Windows duplicate mode).
    pub(crate) const DUPLICATE: &str = "duplicate";
    /// Run-at-login toggle.
    pub(crate) const AUTOSTART: &str = "autostart";
    /// Grayed section header above the monitor list (disabled, never parsed).
    pub(crate) const DEVICES_HEADER: &str = "devices_header";
    /// Language submenu.
    pub(crate) const LANGUAGE: &str = "language";
    /// Follow the system language (session mode).
    pub(crate) const LANG_SYSTEM: &str = "lang_system";
    /// Lock Simplified Chinese for this session.
    pub(crate) const LANG_ZH: &str = "lang_zh";
    /// Lock English for this session.
    pub(crate) const LANG_EN: &str = "lang_en";
    /// Open the release homepage.
    pub(crate) const ABOUT: &str = "about";
    /// Exit the process (always last).
    pub(crate) const EXIT: &str = "exit";

    /// Build the per-monitor id for a CCD `(adapter, target)` key. Both parts
    /// are encoded: two adapters may report the same target id, and matching
    /// on the target alone can light the wrong monitor.
    #[must_use]
    pub(crate) fn single(key: MonitorKey) -> String {
        format!("{SINGLE_PREFIX}{}:{}", key.adapter_low, key.target_id)
    }

    /// Parse a per-monitor id back into its `(adapter, target)` key.
    #[must_use]
    pub(crate) fn parse_single(id_str: &str) -> Option<MonitorKey> {
        let rest = id_str.strip_prefix(SINGLE_PREFIX)?;
        let (adapter, target) = rest.split_once(':')?;
        Some(MonitorKey::new(adapter.parse().ok()?, target.parse().ok()?))
    }
}

/// Parsed menu identity; `app::Action` maps from this (ui owns no semantics).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub(crate) enum MenuId {
    /// Title row (non-clickable; clicks should not reach here).
    Title,
    /// Per-monitor entry with its CCD `(adapter, target)` key.
    Single(MonitorKey),
    /// Manual refresh.
    Refresh,
    /// Extend toggle.
    Extend,
    /// Clone one image onto every monitor.
    Duplicate,
    /// Autostart toggle.
    AutostartToggle,
    /// Follow the system language.
    LangSystem,
    /// Lock Simplified Chinese.
    LangZh,
    /// Lock English.
    LangEn,
    /// About link.
    About,
    /// Exit.
    Exit,
}

/// Parse a menu-event id; unknown ids yield `None` (see `app` unknown-id path).
#[must_use]
pub(crate) fn from_id(id_str: &str) -> Option<MenuId> {
    if let Some(key) = id::parse_single(id_str) {
        return Some(MenuId::Single(key));
    }
    match id_str {
        id::TITLE => Some(MenuId::Title),
        id::REFRESH => Some(MenuId::Refresh),
        id::EXTEND => Some(MenuId::Extend),
        id::DUPLICATE => Some(MenuId::Duplicate),
        id::AUTOSTART => Some(MenuId::AutostartToggle),
        id::LANG_SYSTEM => Some(MenuId::LangSystem),
        id::LANG_ZH => Some(MenuId::LangZh),
        id::LANG_EN => Some(MenuId::LangEn),
        id::ABOUT => Some(MenuId::About),
        id::EXIT => Some(MenuId::Exit),
        _ => None,
    }
}

/// Title row text: `{DisplayName} v{ver}` from the single Cargo source.
#[must_use]
pub(crate) fn title_text() -> String {
    format!("{} v{}", crate::TOOL_ID_PASCAL, env!("CARGO_PKG_VERSION"))
}

fn monitor_label(name: &str, hotkey_id: Option<i32>) -> String {
    let short = truncate_label(name, MAX_LABEL_CHARS);
    match hotkey_id {
        Some(id) => format!("{short}\t{}", hotkey::describe_hotkey(id)),
        None => short,
    }
}

/// `set_checked` only when the value differs from what Win32 was last
/// given, so an unchanged refresh issues no menu calls at all.
fn set_check(item: &CheckMenuItem, tracked: &mut bool, want: bool) {
    if *tracked != want {
        item.set_checked(want);
        *tracked = want;
    }
}

/// `set_enabled` only on change (see `set_check`).
fn set_enabled(item: &CheckMenuItem, tracked: &mut bool, want: bool) {
    if *tracked != want {
        item.set_enabled(want);
        *tracked = want;
    }
}

/// Handles keeping the menu alive plus the keys needed for in-place sync.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each *_checked/*_enabled bool mirrors one menu item's last-sent Win32 state; the items are independent, not modes"
)]
pub(crate) struct MenuHandles {
    /// The menu itself; must stay alive while the tray shows it.
    pub menu: Menu,
    monitor_keys: Vec<(MonitorKey, String)>,
    monitor_items: Vec<CheckMenuItem>,
    /// Checked state last sent to Win32 per monitor item (parallel to
    /// `monitor_items`, seeded at build); sync re-sends only on change.
    monitor_checked: Vec<bool>,
    duplicate_checked: bool,
    duplicate_enabled: bool,
    extend_checked: bool,
    extend_enabled: bool,
    autostart_checked: bool,
    autostart_enabled: bool,
    lang_system_checked: bool,
    lang_zh_checked: bool,
    lang_en_checked: bool,
    extend_item: CheckMenuItem,
    duplicate_item: CheckMenuItem,
    autostart_item: CheckMenuItem,
    /// Session language mode the checks were built for (change rebuilds).
    lang_mode: LangMode,
    /// Language labels were rendered in (baked at build; change rebuilds).
    lang: Lang,
    lang_system: CheckMenuItem,
    lang_zh: CheckMenuItem,
    lang_en: CheckMenuItem,
}

impl std::fmt::Debug for MenuHandles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuHandles")
            .field("monitors", &self.monitor_keys.len())
            .field("lang_mode", &self.lang_mode)
            .field("lang", &self.lang)
            .finish_non_exhaustive()
    }
}

fn build_monitor_entries(
    monitors: &[ConnectedMonitor],
    topology: Topology,
) -> Vec<(MonitorKey, String, CheckMenuItem)> {
    let single = topology == Topology::Single;
    monitors
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let hotkey_id = match i {
                0 => Some(hotkey::HOTKEY_ID_MONITOR_1),
                1 => Some(hotkey::HOTKEY_ID_MONITOR_2),
                _ => None,
            };
            let key = m.key;
            let item = CheckMenuItem::with_id(
                id::single(key),
                monitor_label(&m.name, hotkey_id),
                true,
                single && m.is_active,
                None,
            );
            (key, m.name.clone(), item)
        })
        .collect()
}

/// Build the full fixed-shape menu for `monitors` + `autostart`, labels in
/// `lang` (baked; a language/mode change must rebuild, see `sync_state`).
/// Checks on the language submenu follow `mode`, never the effective `lang`;
/// device/mode checks follow `topology`.
/// # Panics
///
/// Panics when muda cannot create a menu item (OS handle exhaustion);
/// construction has no other failure path by design.
#[must_use]
pub(crate) fn build_menu(state: UiState<'_>) -> MenuHandles {
    let UiState {
        monitors,
        autostart,
        lang_mode: mode,
        lang,
        topology,
    } = state;
    let menu = Menu::new();

    let title = MenuItem::with_id(id::TITLE, title_text(), false, None);
    let _ = menu.append(&title);
    let _ = menu.append(&PredefinedMenuItem::separator());
    // Grayed section header; omitted when the list is empty (a CCD failure
    // shows the bare tool state).
    if !monitors.is_empty() {
        let devices_header =
            MenuItem::with_id(id::DEVICES_HEADER, tr(Key::Devices, lang), false, None);
        let _ = menu.append(&devices_header);
    }

    let mut monitor_keys = Vec::with_capacity(monitors.len());
    let mut monitor_items = Vec::with_capacity(monitors.len());
    for (key, name, item) in build_monitor_entries(monitors, topology) {
        let _ = menu.append(&item);
        monitor_keys.push((key, name));
        monitor_items.push(item);
    }
    // Mode group (Windows display modes): duplicate + extend stand apart
    // from the per-monitor single-out entries. The separator is omitted
    // with an empty device list so no double separator follows the title.
    if !monitors.is_empty() {
        let _ = menu.append(&PredefinedMenuItem::separator());
    }
    let duplicate_item = CheckMenuItem::with_id(
        id::DUPLICATE,
        tr(Key::Duplicate, lang),
        monitors.len() >= 2,
        topology == Topology::Duplicate,
        None,
    );
    let _ = menu.append(&duplicate_item);
    let extend_item = CheckMenuItem::with_id(
        id::EXTEND,
        format!(
            "{}\t{}",
            tr(Key::Extend, lang),
            hotkey::describe_hotkey(hotkey::HOTKEY_ID_EXTEND)
        ),
        monitors.len() >= 2,
        topology == Topology::Extend,
        None,
    );
    let _ = menu.append(&extend_item);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let refresh = MenuItem::with_id(id::REFRESH, tr(Key::Refresh, lang), true, None);
    let _ = menu.append(&refresh);
    let (autostart_checked, autostart_enabled) = match autostart {
        AutostartState::Enabled => (true, true),
        AutostartState::Disabled => (false, true),
        AutostartState::Unknown(_) => (false, false),
    };
    let autostart_item = CheckMenuItem::with_id(
        id::AUTOSTART,
        tr(Key::Autostart, lang),
        autostart_enabled,
        autostart_checked,
        None,
    );
    let _ = menu.append(&autostart_item);
    let lang_system = CheckMenuItem::with_id(
        id::LANG_SYSTEM,
        tr(Key::System, lang),
        true,
        mode == LangMode::System,
        None,
    );
    let lang_zh = CheckMenuItem::with_id(
        id::LANG_ZH,
        tr(Key::Chinese, lang),
        true,
        mode == LangMode::Zh,
        None,
    );
    let lang_en = CheckMenuItem::with_id(
        id::LANG_EN,
        tr(Key::English, lang),
        true,
        mode == LangMode::En,
        None,
    );
    let lang_sub = Submenu::with_id_and_items(
        id::LANGUAGE,
        tr(Key::Language, lang),
        true,
        &[&lang_system, &lang_zh, &lang_en],
    )
    .expect("language submenu");
    let _ = menu.append(&lang_sub);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let about = MenuItem::with_id(id::ABOUT, tr(Key::About, lang), true, None);
    let _ = menu.append(&about);
    let exit = MenuItem::with_id(id::EXIT, tr(Key::Exit, lang), true, None);
    let _ = menu.append(&exit);

    MenuHandles {
        menu,
        monitor_keys,
        monitor_items,
        monitor_checked: monitors
            .iter()
            .map(|m| topology == Topology::Single && m.is_active)
            .collect(),
        duplicate_item,
        duplicate_checked: topology == Topology::Duplicate,
        duplicate_enabled: monitors.len() >= 2,
        extend_item,
        extend_checked: topology == Topology::Extend,
        extend_enabled: monitors.len() >= 2,
        autostart_item,
        autostart_checked,
        autostart_enabled,
        lang_mode: mode,
        lang,
        lang_system,
        lang_system_checked: mode == LangMode::System,
        lang_zh,
        lang_zh_checked: mode == LangMode::Zh,
        lang_en,
        lang_en_checked: mode == LangMode::En,
    }
}

impl MenuHandles {
    /// Sync checks/labels in place; `true` means fully synced, `false` means
    /// the device shape changed (add/remove/reorder/rename/language/mode) and
    /// the caller must rebuild.
    #[must_use]
    pub(crate) fn sync_state(&mut self, state: UiState<'_>) -> bool {
        let UiState {
            monitors,
            autostart,
            lang_mode: mode,
            lang,
            topology,
        } = state;
        // Labels bake at build time; a language or mode switch must rebuild.
        if self.lang != lang || self.lang_mode != mode {
            return false;
        }
        if monitors.len() != self.monitor_keys.len() {
            return false;
        }
        for (key, m) in self.monitor_keys.iter().zip(monitors.iter()) {
            if key.0 != m.key || key.1 != m.name {
                return false;
            }
        }
        let single = topology == Topology::Single;
        // Change-only setters: a refresh with the same topology/autostart
        // (the common left-click case) issues no Win32 menu calls.
        for (checked, (item, m)) in self
            .monitor_checked
            .iter_mut()
            .zip(self.monitor_items.iter().zip(monitors.iter()))
        {
            set_check(item, checked, single && m.is_active);
        }
        set_check(
            &self.duplicate_item,
            &mut self.duplicate_checked,
            topology == Topology::Duplicate,
        );
        set_enabled(
            &self.duplicate_item,
            &mut self.duplicate_enabled,
            monitors.len() >= 2,
        );
        set_check(
            &self.extend_item,
            &mut self.extend_checked,
            topology == Topology::Extend,
        );
        set_enabled(
            &self.extend_item,
            &mut self.extend_enabled,
            monitors.len() >= 2,
        );
        let (autostart_checked, autostart_enabled) = match autostart {
            AutostartState::Enabled => (true, true),
            AutostartState::Disabled => (false, true),
            AutostartState::Unknown(_) => (false, false),
        };
        set_check(
            &self.autostart_item,
            &mut self.autostart_checked,
            autostart_checked,
        );
        set_enabled(
            &self.autostart_item,
            &mut self.autostart_enabled,
            autostart_enabled,
        );
        set_check(
            &self.lang_system,
            &mut self.lang_system_checked,
            mode == LangMode::System,
        );
        set_check(
            &self.lang_zh,
            &mut self.lang_zh_checked,
            mode == LangMode::Zh,
        );
        set_check(
            &self.lang_en,
            &mut self.lang_en_checked,
            mode == LangMode::En,
        );
        true
    }
}
#[cfg(test)]
mod tests;
