//! System language detection for the bilingual UI.
//!
//! Resolved at startup and re-resolved on `intl` setting changes (see
//! `App`). Nothing is persisted: an explicit lock lives only in `App` for
//! the session, and `Lang` itself is a passive value.
//!
//! Contract: `Lang` is a passive value type; `dialog`/`shell` may name it for
//! translated copy but must never call back into locale functions (no listener
//! coupling across `platform/*`).

/// UI language: Simplified Chinese on Chinese systems, English otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub(crate) enum Lang {
    /// Simplified-Chinese locales.
    Zh,
    /// Everything else (Traditional-Chinese locales fall back here:
    /// untranslated, see crate docs).
    En,
}

impl Lang {
    /// Map a locale name (`"zh-CN"`, `"en-US"`) to a language. Pure and
    /// branch-tested.
    #[must_use]
    pub(crate) fn for_locale(name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("zh") {
            // Explicit script wins: `zh-Hans-HK` is Simplified despite the
            // HK region; `zh-Hant-*` is Traditional wherever it appears.
            let traditional = lower.contains("hant")
                || (!lower.contains("hans")
                    && ["-hk", "-tw", "-mo", "_hk", "_tw", "_mo"]
                        .iter()
                        .any(|suffix| lower.ends_with(suffix)));
            if traditional {
                return Self::En;
            }
            return Self::Zh;
        }
        Self::En
    }
}

/// Session language mode: follow-system default, explicit lock until exit.
///
/// Stateless tools persist nothing; the mode lives in `App` and only decides
/// which [`Lang`] labels render in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub(crate) enum LangMode {
    /// Follow the OS locale (startup + `intl` switches).
    #[default]
    System,
    /// Locked Simplified Chinese for this session.
    Zh,
    /// Locked English for this session.
    En,
}

impl LangMode {
    /// Effective UI language: `System` re-reads the OS locale now, explicit
    /// locks bypass it. Never panics.
    #[must_use]
    pub(crate) fn resolve(self) -> Lang {
        match self {
            Self::System => system_lang(),
            Self::Zh => Lang::Zh,
            Self::En => Lang::En,
        }
    }
}

/// Resolve the current OS language. Read failure (empty locale name) falls
/// back to English and the caller logs; never panics.
#[must_use]
pub(crate) fn system_lang() -> Lang {
    Lang::for_locale(&system_locale_name())
}

/// Read the user locale name (e.g. `"zh-CN"`, `"en-US"`).
///
/// Returns an empty string when the read fails; the caller falls back to
/// English and logs. Never panics.
#[must_use]
fn system_locale_name() -> String {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    // LOCALE_NAME_MAX_LENGTH (85) including the NUL.
    let mut buf = [0u16; 85];
    // SAFETY: buffer sized for the API contract, alive through the call.
    let written = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if written <= 0 {
        return String::new();
    }
    let len = (written as usize).min(buf.len());
    let slice = &buf[..len];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(len);
    String::from_utf16_lossy(&slice[..end])
}

/// Whether a `WM_SETTINGCHANGE` `lParam` announces a locale switch.
///
/// Compares the NUL-terminated wide section name case-sensitively (`"intl"`);
/// any other section (or a null pointer) leaves the language alone.
#[must_use]
pub(crate) fn is_intl_change(lparam: windows::Win32::Foundation::LPARAM) -> bool {
    if lparam.0 == 0 {
        return false;
    }
    // SAFETY: while `WM_SETTINGCHANGE` is dispatched, `lParam` is a valid
    // NUL-terminated wide section name. Read one unit at a time and stop at
    // the NUL (bounded at 64): never form a slice past the terminator.
    let base = lparam.0 as *const u16;
    let mut units = [0u16; 64];
    let mut len = 0usize;
    for slot in units.iter_mut() {
        // SAFETY: within the contract string; the loop breaks at its NUL.
        let c = unsafe { base.add(len).read() };
        if c == 0 {
            break;
        }
        *slot = c;
        len += 1;
    }
    units[..len]
        == [
            u16::from(b'i'),
            u16::from(b'n'),
            u16::from(b't'),
            u16::from(b'l'),
        ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_mapping_branches() {
        assert_eq!(Lang::for_locale("zh-CN"), Lang::Zh);
        assert_eq!(Lang::for_locale("zh-SG"), Lang::Zh);
        assert_eq!(Lang::for_locale("ZH-cn"), Lang::Zh);
        // Explicit Simplified script beats a Traditional region suffix.
        assert_eq!(Lang::for_locale("zh-Hans-HK"), Lang::Zh);
        assert_eq!(Lang::for_locale("zh-Hans"), Lang::Zh);
        // Traditional falls back to English (untranslated; see crate docs).
        for name in ["zh-HK", "zh-TW", "zh-MO", "zh-Hant", "zh-Hant-HK"] {
            assert_eq!(Lang::for_locale(name), Lang::En, "{name}");
        }
        assert_eq!(Lang::for_locale("en-US"), Lang::En);
        assert_eq!(Lang::for_locale("ja-JP"), Lang::En);
        assert_eq!(Lang::for_locale(""), Lang::En);
    }

    #[test]
    #[cfg(windows)]
    fn intl_section_matches_exactly() {
        use windows::Win32::Foundation::LPARAM;
        // Each case keeps its buffer alive in its own iteration; the pointer
        // never outlives the Vec it points into.
        for (text, expected) in [
            ("intl", true),
            ("ImmersiveColorSet", false),
            ("INTL", false),
            ("", false),
        ] {
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: buffer alive for this iteration; bounded NUL scan.
            let lp = LPARAM(wide.as_ptr() as isize);
            assert_eq!(is_intl_change(lp), expected, "{text}");
        }
        assert!(!is_intl_change(LPARAM(0)));
    }

    #[test]
    fn session_mode_resolve() {
        assert_eq!(LangMode::Zh.resolve(), Lang::Zh);
        assert_eq!(LangMode::En.resolve(), Lang::En);
        // System tracks the OS; on this machine it equals `system_lang()`.
        assert_eq!(LangMode::System.resolve(), system_lang());
        assert_eq!(LangMode::default(), LangMode::System);
    }
}
