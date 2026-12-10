//! Windows platform wrappers: instance, autostart, dialogs, links.
//!
//! `app` and `ui` call in through these typed boundaries, never raw Win32.

pub mod autostart;
pub mod dialog;
pub mod instance;
pub mod locale;
pub mod shell;
pub use autostart::{
    AutostartError, AutostartState, RUN_SUBKEY, RUN_VALUE_NAME, autostart_state, get_exe_path,
    normalize_autostart_entry, set_autostart,
};
pub use dialog::{show_autostart_error, show_critical, show_msgbox};
pub use instance::{InstanceError, SingleInstanceGuard};
pub use locale::{Lang, LangMode, is_intl_change, system_lang};
pub use shell::{ABOUT_URL, Url, UrlError, open_url};
