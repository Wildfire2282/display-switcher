//! Windows platform wrappers: instance, autostart, dialogs, links, pump.
//!
//! `app` and `ui` call in through these typed boundaries, never raw Win32.

pub mod autostart;
pub(crate) mod ccd;
pub mod dialog;
pub mod hotkey;
pub mod instance;
pub mod locale;
pub(crate) mod logging;
pub mod pump;
pub mod shell;
pub use autostart::{
    AutostartError, AutostartState, RUN_SUBKEY, RUN_VALUE_NAME, autostart_state, get_exe_path,
    normalize_autostart_entry, set_autostart,
};
pub use dialog::{show_critical, show_error, show_warning};
pub use instance::{InstanceError, SingleInstanceGuard};
pub use locale::{Lang, LangMode, is_intl_change, system_lang};
pub use logging::init_logging;
pub use pump::{PumpError, PumpEvent};
pub use shell::{ABOUT_URL, Url, UrlError, open_url};
