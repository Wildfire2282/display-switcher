//! User-intent dispatch: [`Action`] mapping plus `App` action handling.

use super::App;
use crate::domain::{DisplayBackend, DisplayError, MonitorKey};
use crate::platform::{
    ABOUT_URL, AutostartState, LangMode, Url, UrlError, autostart_state, open_url, set_autostart,
    show_error, show_warning,
};
use crate::ui::i18n::{Key, tr};
use crate::ui::menu::{MenuId, from_id};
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

impl<B: DisplayBackend> App<B> {
    pub(super) fn finish(&mut self, result: Result<(), DisplayError>, label: &str) {
        match result {
            Ok(()) => self.refresh_ui(),
            Err(err) => show_error(&format!("{label} failed: {err}")),
        }
    }

    pub(super) fn handle(&mut self, action: Action) {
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

    pub(super) fn apply_autostart(&mut self, enabled: bool) {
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
    pub(super) fn set_lang_mode(&mut self, mode: LangMode) {
        if self.lang_mode != mode {
            self.lang_mode = mode;
            self.refresh_ui();
        }
    }
}

#[cfg(test)]
mod tests;
