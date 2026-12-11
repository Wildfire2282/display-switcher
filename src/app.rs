//! Runtime: `Action` dispatch plus the tray message pump.
//!
//! The pump blocks on `platform::pump` until input arrives (or the
//! debounce deadline, when a burst is pending) and drains classified
//! events; display-change bursts coalesce through a 100ms debounce into
//! exactly one update per burst. All raw Win32 pump calls live in
//! `platform::pump`; this module owns policy only.

use std::time::{Duration, Instant};

use muda::MenuEvent;

use crate::domain::{
    ConnectedMonitor, DisplayBackend, DisplayError, MonitorKey, Topology, monitor_at,
};
use crate::platform::ccd::CcdBackend;
use crate::platform::hotkey::{self, HotkeyAction, HotkeyGuard};
use crate::platform::{
    ABOUT_URL, AutostartState, Lang, LangMode, Url, UrlError, autostart_state,
    normalize_autostart_entry, open_url,
    pump::{self, PumpEvent},
    set_autostart, show_error, show_warning, system_lang,
};
use crate::ui::TrayWrapper;
use crate::ui::UiState;
use crate::ui::i18n::{Key, tr};
use crate::ui::menu::{MenuId, from_id};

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
#[non_exhaustive]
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
    Single(MonitorKey),
    /// Extend across all monitors.
    Extend,
    /// Clone one image onto every monitor.
    Duplicate,
}

impl Action {
    /// Map a parsed menu id; `Title` (and nothing else) has no action.
    pub(crate) fn from_menu_id(id: MenuId) -> Option<Self> {
        match id {
            MenuId::Single(key) => Some(Self::Single(key)),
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

/// How long the pump may block: indefinitely when no burst is pending
/// (input messages wake `QS_ALLINPUT` promptly), else the time left in
/// the debounce quiet window; zero once the burst is due.
fn pump_timeout_ms(burst_at: Option<Instant>, now: Instant) -> u32 {
    let Some(at) = burst_at else {
        return pump::WAIT_INFINITE_MS;
    };
    let remaining = DEBOUNCE
        .checked_sub(now.duration_since(at))
        .unwrap_or(Duration::ZERO);
    if remaining.is_zero() {
        0
    } else {
        // `remaining <= DEBOUNCE` (100ms), so the cast cannot truncate;
        // `max(1)` keeps a sub-millisecond remainder from busy-spinning.
        u32::try_from(remaining.as_millis())
            .unwrap_or(u32::MAX)
            .max(1)
    }
}

/// Application runtime state; `tray` drops with `App` (menu handles drop
/// before the icon itself, leaving no notification-area residue).
pub struct App<B: DisplayBackend = CcdBackend> {
    backend: B,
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

impl<B: DisplayBackend> std::fmt::Debug for App<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("hotkeys_registered", &self.hotkeys.is_some())
            .field("tray_built", &self.tray.is_some())
            .field("autostart", &self.autostart)
            .field("monitors", &self.monitors)
            .field("topology", &self.topology)
            .field("lang_mode", &self.lang_mode)
            .field("lang", &self.lang)
            .field("burst_pending", &self.burst_at.is_some())
            .field("should_exit", &self.should_exit)
            .finish_non_exhaustive()
    }
}

/// Fatal errors from [`App::run`], surfaced by `main` as a critical dialog.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RunError {
    /// Tray icon/menu construction failed.
    #[error("failed to create tray icon: {0}")]
    Tray(#[from] crate::ui::tray::TrayError),
    /// The message pump's wait primitive failed.
    #[error(transparent)]
    Pump(#[from] crate::platform::pump::PumpError),
}

impl App<CcdBackend> {
    /// Fresh runtime with the real CCD backend; heavy init (hotkeys, tray)
    /// happens in [`App::run`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_backend(CcdBackend)
    }
}

impl<B: DisplayBackend> App<B> {
    /// Create an `App` with an injected backend (tests use the mock).
    #[must_use]
    pub fn with_backend(backend: B) -> Self {
        Self {
            backend,
            tray: None,
            hotkeys: None,
            autostart: AutostartState::Unknown("not probed yet".to_string()),
            monitors: Vec::new(),
            topology: Topology::Single,
            lang_mode: LangMode::default(),
            // Placeholder only; the OS locale is probed in `run` so the
            // constructor stays free of Win32 calls.
            lang: Lang::En,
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
            Err(err) => show_error(&err.to_string()),
        }

        self.autostart = autostart_state();
        self.lang = system_lang();
        // A CCD failure must not look healthy: warn with the code, keep the
        // (empty) list and default topology, UI shows the bare tool state.
        match self.backend.snapshot() {
            Ok((monitors, topology)) => {
                self.monitors = monitors;
                self.topology = topology;
            }
            Err(err) => tracing::warn!(error = %err, "monitor snapshot failed at startup"),
        }
        self.tray = Some(TrayWrapper::new(UiState::new(
            &self.monitors,
            &self.autostart,
            self.lang_mode,
            self.lang,
            self.topology,
        ))?);

        while !self.should_exit {
            pump::wait(pump_timeout_ms(self.burst_at, Instant::now()))?;
            // Display/locale bursts coalesce into one refresh below; a
            // locale change re-resolves (and rebuilds if changed) there.
            pump::drain(|event| match event {
                PumpEvent::Quit => self.should_exit = true,
                PumpEvent::Hotkey(id) => self.on_hotkey(id),
                PumpEvent::DisplayChanged | PumpEvent::LocaleChanged => {
                    self.burst_at = Some(Instant::now());
                }
            });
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
                let result = monitor_at(&self.monitors, index)
                    .and_then(|key| self.backend.switch_to_single(key));
                self.finish(result, hotkey::describe_hotkey(id));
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

    fn finish(&mut self, result: Result<(), DisplayError>, label: &str) {
        match result {
            Ok(()) => self.refresh_ui(),
            Err(err) => show_error(&format!("{label} failed: {err}")),
        }
    }

    fn handle(&mut self, action: Action) {
        match action {
            Action::Single(key) => {
                let label = tr(Key::SingleDisplay, self.lang);
                let result = self.backend.switch_to_single(key);
                self.finish(result, label);
            }
            Action::Extend => {
                let label = tr(Key::Extend, self.lang);
                let result = self.backend.switch_to_extend();
                self.finish(result, label);
            }
            Action::Duplicate => {
                let label = tr(Key::Duplicate, self.lang);
                let result = self.backend.switch_to_duplicate();
                self.finish(result, label);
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
                Ok(url) => match open_url(&url) {
                    Ok(()) => {}
                    Err(UrlError::ShellFailed(code)) => show_error(
                        &tr(Key::OpenLinkFailed, self.lang)
                            .replace("{url}", url.as_str())
                            .replace("{code}", &code.to_string()),
                    ),
                    Err(err) => {
                        tracing::warn!(error = %err, "about link failed to open");
                        show_error(&err.to_string());
                    }
                },
                Err(err) => show_error(&format!("{}: {err}", tr(Key::AboutInvalid, self.lang))),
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
            Err(err) => show_warning(
                &tr(Key::AutostartHint, self.lang).replace("{source}", &err.to_string()),
            ),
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
        // One CCD query refreshes list and topology together. On failure
        // keep the stale pair (a blind empty list would uncheck the live
        // monitor); the warn carries the CCD code for triage.
        match self.backend.snapshot() {
            Ok((monitors, topology)) => {
                self.monitors = monitors;
                self.topology = topology;
            }
            Err(err) => {
                tracing::warn!(error = %err, "monitor refresh failed; keeping stale list and topology");
            }
        }
        self.autostart = autostart_state();
        // Labels bake at menu build: the tray sync rebuilds on any
        // language/mode/shape change. System mode re-resolves the OS
        // locale now; explicit locks bypass the read.
        self.lang = self.lang_mode.resolve();
        if let Some(tray) = self.tray.as_mut() {
            tray.sync(UiState::new(
                &self.monitors,
                &self.autostart,
                self.lang_mode,
                self.lang,
                self.topology,
            ));
        }
    }
}

impl<B: DisplayBackend + Default> Default for App<B> {
    fn default() -> Self {
        Self::with_backend(B::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn pump_blocks_indefinitely_without_burst() {
        let now = Instant::now();
        assert_eq!(pump_timeout_ms(None, now), pump::WAIT_INFINITE_MS);
        // Fresh burst: within the debounce window, never zero (no spin).
        let fresh = pump_timeout_ms(Some(now), now);
        assert!((1..=100).contains(&fresh), "{fresh}");
        // Due burst: poll once, then refresh below.
        let old = now
            .checked_sub(DEBOUNCE + Duration::from_millis(1))
            .unwrap_or(now);
        assert_eq!(pump_timeout_ms(Some(old), now), 0);
    }
}
