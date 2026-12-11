//! Runtime: `Action` dispatch plus the tray message pump.
//!
//! The pump blocks on `platform::pump` until input arrives (or the
//! debounce deadline, when a burst is pending) and drains classified
//! events; display-change bursts coalesce through a 100ms debounce into
//! exactly one update per burst. All raw Win32 pump calls live in
//! `platform::pump`; this module owns policy only.

mod action;
mod handler;
mod poll;
mod setup;
mod steps;

pub use action::Action;

use std::time::Instant;

use crate::domain::{ConnectedMonitor, DisplayBackend, Topology};
use crate::platform::ccd::CcdBackend;
use crate::platform::hotkey::HotkeyGuard;
use crate::platform::{
    AutostartState, Lang, LangMode, autostart_state,
    pump::{self, PumpEvent},
    system_lang,
};
use crate::ui::TrayWrapper;
use crate::ui::UiState;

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
        setup::prepare_autostart();
        self.hotkeys = setup::register_hotkeys();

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
            pump::wait(steps::pump_timeout_ms(self.burst_at, Instant::now()))?;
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
            if steps::burst_is_due(self.burst_at, Instant::now()) {
                self.burst_at = None;
                self.refresh_ui();
            }
        }
        Ok(())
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
