//! Windows platform wrappers: instance, autostart, dialogs, links, pump.
//!
//! `app` and `ui` call in through these typed boundaries, never raw Win32.

pub(crate) mod autostart;
pub(crate) mod ccd;
pub(crate) mod dialog;
pub(crate) mod hotkey;
pub(crate) mod instance;
pub(crate) mod locale;
pub(crate) mod logging;
pub(crate) mod pump;
pub(crate) mod shell;
pub(crate) use autostart::{
    AutostartState, autostart_state, get_exe_path, normalize_autostart_entry, set_autostart,
};
pub(crate) use dialog::{show_error, show_warning};
pub(crate) use locale::{Lang, LangMode, system_lang};
pub(crate) use shell::{ABOUT_URL, Url, UrlError, open_url};
