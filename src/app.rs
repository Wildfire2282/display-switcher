//! Runtime: `Action` dispatch plus the tray message pump.
//!
//! The pump sleeps in `MsgWaitForMultipleObjectsEx` (200ms) and drains with
//! `PeekMessageW`; display-change bursts coalesce through a 100ms debounce
//! into exactly one update per burst.

use std::time::{Duration, Instant};

use muda::MenuEvent;

use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, TranslateMessage, WM_DEVICECHANGE, WM_DISPLAYCHANGE, WM_HOTKEY,
    WM_QUIT, WM_SETTINGCHANGE,
};

use crate::domain::{self, ConnectedMonitor, Topology};
use crate::hotkey::{self, HotkeyAction, HotkeyGuard};
use crate::platform::{
    ABOUT_URL, AutostartState, Lang, LangMode, Url, autostart_state, is_intl_change,
    normalize_autostart_entry, open_url, set_autostart, show_autostart_error, show_msgbox,
    system_lang,
};
use crate::ui::TrayWrapper;
use crate::ui::i18n::tr;
use crate::ui::menu::{MenuId, from_id};

/// Pump wake interval: bounds tooltip/menu refresh latency for periodic work.
const PUMP_TIMEOUT_MS: u32 = 200;
/// `MsgWaitForMultipleObjectsEx` failure sentinel (`WAIT_FAILED`).
const WAIT_FAILED: u32 = u32::MAX;
/// Display-change bursts coalesce into one update per quiet window.
const DEBOUNCE: Duration = Duration::from_millis(100);

/// Whether a tray `Click` should refresh the status view: left-button release
/// only. Presses, other buttons, and hovers never refresh (left never changes
/// system state — it only re-reads it).
fn is_left_click_refresh(
    button: &tray_icon::MouseButton,
    state: &tray_icon::MouseButtonState,
) -> bool {
    matches!(button, tray_icon::MouseButton::Left)
        && matches!(state, tray_icon::MouseButtonState::Up)
}

/// User-intent actions; menu ids and hotkeys both map into this enum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Manual device refresh (sleep-resume/callback-loss fallback).
    Refresh,
    /// Open the release homepage.
    About,
    /// Exit the process.
    Exit,
    /// Flip run-at-login.
    AutostartToggle,
    /// Follow the system language (session mode).
    LangSystem,
    /// Lock Simplified Chinese for this session.
    LangZh,
    /// Lock English for this session.
    LangEn,
    /// Light up one `(adapter, target)` CCD key.
    Single(u32, u32),
    /// Extend across all monitors.
    Extend,
    /// Clone one image onto every monitor.
    Duplicate,
}

impl Action {
    /// Map a parsed menu id; `Title` (and nothing else) has no action.
    pub(crate) fn from_menu_id(id: MenuId) -> Option<Self> {
        match id {
            MenuId::Single(adapter, target) => Some(Self::Single(adapter, target)),
            MenuId::Refresh => Some(Self::Refresh),
            MenuId::Extend => Some(Self::Extend),
            MenuId::Duplicate => Some(Self::Duplicate),
            MenuId::AutostartToggle => Some(Self::AutostartToggle),
            MenuId::LangSystem => Some(Self::LangSystem),
            MenuId::LangZh => Some(Self::LangZh),
            MenuId::LangEn => Some(Self::LangEn),
            MenuId::About => Some(Self::About),
            MenuId::Exit => Some(Self::Exit),
            MenuId::Title => None,
        }
    }

    /// Map a raw menu-event string; unknown ids yield `None` (callers
    /// `debug_assert` + warn + ignore in release).
    pub(crate) fn from_menu_event(id_str: &str) -> Option<Self> {
        Self::from_menu_id(from_id(id_str)?)
    }
}

/// Whether a display-change burst is due for its single debounced update.
fn burst_is_due(burst_at: Option<Instant>, now: Instant) -> bool {
    burst_at.is_some_and(|at| now.duration_since(at) >= DEBOUNCE)
}

/// Application runtime state; `tray` drops with `App` (menu handles drop
/// before the icon itself, leaving no notification-area residue).
pub struct App {
    tray: Option<TrayWrapper>,
    hotkeys: Option<HotkeyGuard>,
    autostart: AutostartState,
    monitors: Vec<ConnectedMonitor>,
    /// Live desktop topology (re-read on every UI refresh; stale kept on error).
    topology: Topology,
    /// Session language mode (System default; explicit lock until exit).
    lang_mode: LangMode,
    /// Effective UI language (`lang_mode` resolved; labels render in this).
    lang: Lang,
    burst_at: Option<Instant>,
    should_exit: bool,
}

/// Fatal errors from [`App::run`], surfaced by `main` as a critical dialog.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// Tray icon/menu construction failed.
    #[error("failed to create tray icon: {0}")]
    Tray(#[from] crate::ui::tray::TrayError),
    /// `MsgWaitForMultipleObjectsEx` failed; pumping further would spin.
    #[error("message pump wait failed")]
    WaitFailed,
}

impl App {
    /// Fresh runtime; heavy init (hotkeys, tray) happens in [`App::run`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            tray: None,
            hotkeys: None,
            autostart: AutostartState::Unknown("not probed yet".to_string()),
            monitors: Vec::new(),
            topology: Topology::Single,
            lang_mode: LangMode::default(),
            lang: system_lang(),
            burst_at: None,
            should_exit: false,
        }
    }

    /// Initialize, then run the message pump until [`Action::Exit`]/`WM_QUIT`.
    ///
    /// # Errors
    ///
    /// Returns [`RunError`] when the tray cannot be created or the pump's
    /// wait primitive fails.
    pub fn run(&mut self) -> Result<(), RunError> {
        if let Err(err) = normalize_autostart_entry() {
            tracing::warn!(error = %err, "autostart entry normalization failed");
        }
        match hotkey::register_all() {
            Ok(guard) => self.hotkeys = Some(guard),
            Err(err) => show_msgbox(&err.to_string()),
        }

        self.autostart = autostart_state();
        self.lang = system_lang();
        self.topology = domain::current_topology().unwrap_or_else(|err| {
            tracing::warn!(error = %err, "topology query failed at startup");
            Topology::Single
        });
        // A CCD failure must not look healthy: warn with the code, keep the
        // (empty) list, and let the UI show the bare tool state.
        match domain::enumerate_monitors() {
            Ok(monitors) => self.monitors = monitors,
            Err(err) => tracing::warn!(error = %err, "monitor enumeration failed at startup"),
        }
        self.tray = Some(TrayWrapper::new(
            &self.monitors,
            &self.autostart,
            self.lang_mode,
            self.lang,
            self.topology,
        )?);

        // Each `unsafe` below covers exactly one Win32 call: the loop policy,
        // menu polling, and debounce bookkeeping stay in safe code so future
        // edits cannot silently inherit an unchecked context.
        while !self.should_exit {
            // SAFETY: no handles + QS_ALLINPUT waits only for thread-queue
            // input or the timeout.
            let waited = unsafe {
                MsgWaitForMultipleObjectsEx(None, PUMP_TIMEOUT_MS, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
            };
            if waited.0 == WAIT_FAILED {
                tracing::error!("MsgWaitForMultipleObjectsEx failed");
                return Err(RunError::WaitFailed);
            }
            loop {
                let mut msg = MSG::default();
                // SAFETY: `PeekMessageW` drains with `PM_REMOVE` into a
                // stack-owned `MSG`; no pointers escape.
                if !unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                    break;
                }
                if msg.message == WM_QUIT {
                    self.should_exit = true;
                    break;
                }
                if msg.message == WM_HOTKEY {
                    // Hotkey ids are small module constants; truncation cannot
                    // occur in practice (`as` is exact here).
                    self.on_hotkey(msg.wParam.0 as i32);
                } else if msg.message == WM_DISPLAYCHANGE || msg.message == WM_DEVICECHANGE {
                    self.burst_at = Some(Instant::now());
                } else if msg.message == WM_SETTINGCHANGE && is_intl_change(msg.lParam) {
                    // Locale switch: re-resolve in refresh_ui; a changed
                    // language rebuilds the menu there.
                    self.burst_at = Some(Instant::now());
                } else {
                    // SAFETY: `msg` was just drained above; standard
                    // translate/dispatch pair.
                    let _ = unsafe { TranslateMessage(&msg) };
                    // SAFETY: same freshly-drained `msg`.
                    let _ = unsafe { DispatchMessageW(&msg) };
                }
            }
            self.poll_tray();
            self.poll_menu();
            if burst_is_due(self.burst_at, Instant::now()) {
                self.burst_at = None;
                self.refresh_ui();
            }
        }
        Ok(())
    }

    fn on_hotkey(&mut self, id: i32) {
        match hotkey::action_for_hotkey(id) {
            Some(HotkeyAction::MonitorIndex(index)) => {
                self.finish(
                    domain::switch_to_monitor_index(index),
                    hotkey::describe_hotkey(id),
                );
            }
            Some(HotkeyAction::Extend) => self.handle(Action::Extend),
            None => {
                debug_assert!(false, "unknown hotkey id: {id}");
                tracing::warn!(hotkey_id = id, "unknown hotkey id ignored");
            }
        }
    }

    /// Drain tray click events: a left-click re-reads monitors/topology and
    /// refreshes the tooltip, so the click visibly does something instead of
    /// landing in a dead zone. It never changes system state (no modeset).
    /// A double-click produces two left releases first, so it refreshes too.
    fn poll_tray(&mut self) {
        use tray_icon::TrayIconEvent;
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::Click {
                    button,
                    button_state,
                    ..
                } if is_left_click_refresh(&button, &button_state) => self.refresh_ui(),
                // Required: `TrayIconEvent` is `#[non_exhaustive]`, so future
                // shell variants must ignore-and-continue rather than break
                // the build. Hover/move/right/middle clicks stay inert.
                _ => {}
            }
        }
    }

    fn poll_menu(&mut self) {
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            let id_str = event.id.0.as_str();
            match Action::from_menu_event(id_str) {
                Some(action) => self.handle(action),
                None => {
                    debug_assert!(false, "unknown menu id: {id_str}");
                    tracing::warn!(menu_id = id_str, "unknown menu id ignored");
                }
            }
        }
    }

    fn finish(&mut self, result: Result<(), domain::DisplayError>, label: &str) {
        match result {
            Ok(()) => self.refresh_ui(),
            Err(err) => show_msgbox(&format!("{label} failed: {err}")),
        }
    }

    fn handle(&mut self, action: Action) {
        match action {
            Action::Single(adapter, target) => {
                let label = tr("single_display", self.lang);
                self.finish(domain::switch_to_single(adapter, target), &label);
            }
            Action::Extend => {
                let label = tr("extend", self.lang);
                self.finish(domain::switch_to_extend(), &label);
            }
            Action::Duplicate => {
                let label = tr("duplicate", self.lang);
                self.finish(domain::switch_to_duplicate(), &label);
            }
            Action::Refresh => self.refresh_ui(),
            Action::AutostartToggle => {
                // Decide under a shared borrow, then mutate: no clone of the
                // `Unknown` detail on every menu dispatch.
                let next = match &self.autostart {
                    AutostartState::Enabled => Some(false),
                    AutostartState::Disabled => Some(true),
                    AutostartState::Unknown(detail) => {
                        tracing::warn!(detail = %detail, "autostart toggle ignored while state unknown");
                        None
                    }
                };
                if let Some(enable) = next {
                    self.apply_autostart(enable);
                }
            }
            Action::LangSystem => self.set_lang_mode(LangMode::System),
            Action::LangZh => self.set_lang_mode(LangMode::Zh),
            Action::LangEn => self.set_lang_mode(LangMode::En),
            Action::About => match ABOUT_URL.parse::<Url>() {
                Ok(url) => {
                    if open_url(&url).is_err() {
                        tracing::warn!("about link failed to open");
                    }
                }
                Err(err) => show_msgbox(&format!("{}: {err}", tr("about_invalid", self.lang))),
            },
            Action::Exit => self.should_exit = true,
        }
    }

    fn apply_autostart(&mut self, enabled: bool) {
        match set_autostart(enabled) {
            Ok(()) => {
                self.autostart = autostart_state();
                self.refresh_ui();
            }
            Err(err) => show_autostart_error(&err, self.lang),
        }
    }

    /// Lock the session language mode; a changed mode rebuilds the menu in
    /// `refresh_ui` (checks follow the mode, labels the effective language).
    fn set_lang_mode(&mut self, mode: LangMode) {
        if self.lang_mode != mode {
            self.lang_mode = mode;
            self.refresh_ui();
        }
    }

    fn refresh_ui(&mut self) {
        // Keep the stale list on failure (a blind empty list would uncheck the
        // live monitor); the warn carries the CCD code for triage.
        match domain::enumerate_monitors() {
            Ok(monitors) => self.monitors = monitors,
            Err(err) => tracing::warn!(error = %err, "monitor refresh failed; keeping stale list"),
        }
        self.autostart = autostart_state();
        // Topology rides the same refresh: a CCD failure keeps the stale
        // value (same rule as the monitor list), so checks never lie blank.
        if let Ok(topology) = domain::current_topology() {
            self.topology = topology;
        } else {
            tracing::warn!("topology refresh failed; keeping stale value");
        }
        // Labels bake at build: a locale/mode switch (`intl` burst, first
        // sync, or explicit lock) rebuilds instead of syncing stale copy.
        // Explicit locks bypass the OS read; System re-resolves it now.
        let lang = self.lang_mode.resolve();
        let lang_changed = lang != self.lang;
        self.lang = lang;
        if let Some(tray) = self.tray.as_mut() {
            if lang_changed {
                tray.rebuild_menu(
                    &self.monitors,
                    &self.autostart,
                    self.lang_mode,
                    lang,
                    self.topology,
                );
            } else {
                tray.sync_menu(
                    &self.monitors,
                    &self.autostart,
                    self.lang_mode,
                    lang,
                    self.topology,
                );
            }
        }
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_id_maps_to_action() {
        assert_eq!(
            Action::from_menu_event("single:1:1001"),
            Some(Action::Single(1, 1001))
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

    #[test]
    fn only_left_release_refreshes() {
        use tray_icon::{MouseButton, MouseButtonState};
        // Left release refreshes the status view without touching state.
        assert!(is_left_click_refresh(
            &MouseButton::Left,
            &MouseButtonState::Up
        ));
        // Presses, other buttons, and hovers never refresh.
        assert!(!is_left_click_refresh(
            &MouseButton::Left,
            &MouseButtonState::Down
        ));
        assert!(!is_left_click_refresh(
            &MouseButton::Right,
            &MouseButtonState::Up
        ));
        assert!(!is_left_click_refresh(
            &MouseButton::Middle,
            &MouseButtonState::Up
        ));
    }

    #[test]
    fn burst_debounce_coalesces() {
        let now = Instant::now();
        assert!(!burst_is_due(None, now));
        assert!(!burst_is_due(Some(now), now));
        let old = now
            .checked_sub(DEBOUNCE + Duration::from_millis(1))
            .unwrap_or(now);
        assert!(burst_is_due(Some(old), now));
    }
}
