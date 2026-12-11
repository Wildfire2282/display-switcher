//! External links: validated `https` URLs opened via `ShellExecuteW`.
//!
//! Only the tool's own publishing domain is allowed; anything else is
//! rejected at parse time. Open failures surface a dialog, never silence.

use std::str::FromStr;

use thiserror::Error;

/// Release homepage for the About menu entry.
pub(crate) const ABOUT_URL: &str = "https://github.com/Wildfire2282/display-switcher";

/// Hosts this tool is allowed to open in a browser.
const ALLOWED_HOSTS: &[&str] = &["github.com"];

/// URL parse/validation failure.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub(crate) enum UrlError {
    /// URL has no `https` scheme (or no parseable scheme at all).
    #[error("unsupported URL scheme (only https is allowed)")]
    UnsupportedScheme,
    /// Host is outside the publishing-domain allowlist.
    #[error("URL host is not allowed")]
    HostNotAllowed,
    /// `ShellExecuteW` refused the open; carries its plain error code.
    /// Presentation (dialog) is the caller's job, not this module's.
    #[error("shell error code {0}")]
    ShellFailed(u32),
    /// URL is malformed.
    #[error("malformed URL")]
    InvalidUrl,
}

/// Validated `https` URL on an allowlisted host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Url(String);

impl Url {
    /// Borrow the validated URL string.
    #[must_use]
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Url {
    type Err = UrlError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        // Control characters (incl. tab/CR/LF) and spaces never appear in a
        // URL we would open; reject before any host parsing looks at them.
        if raw.chars().any(|c| c.is_control() || c == ' ') {
            return Err(UrlError::InvalidUrl);
        }
        let rest = raw
            .strip_prefix("https://")
            .ok_or(UrlError::UnsupportedScheme)?;
        let host = rest
            .split(['/', '?', '#'])
            .next()
            .ok_or(UrlError::InvalidUrl)?;
        // Userinfo (`user@host`) and ports make the real authority differ
        // from the text before them; this tool's links never need either.
        if host.contains(['@', ':']) {
            return Err(UrlError::HostNotAllowed);
        }
        let host = host.strip_suffix('.').unwrap_or(host);
        if host.is_empty() {
            return Err(UrlError::InvalidUrl);
        }
        // Exact hosts match without allocating; subdomains lowercase once and
        // compare byte suffixes (ASCII-only, so slicing is safe).
        let allowed = ALLOWED_HOSTS
            .iter()
            .any(|allowed| host.eq_ignore_ascii_case(allowed))
            || {
                let lower = host.to_ascii_lowercase();
                ALLOWED_HOSTS.iter().any(|allowed| {
                    lower.len() > allowed.len()
                        && lower.ends_with(allowed)
                        && lower.as_bytes()[lower.len() - allowed.len() - 1] == b'.'
                })
            };
        if !allowed {
            return Err(UrlError::HostNotAllowed);
        }
        Ok(Self(raw.to_string()))
    }
}

impl std::fmt::Display for Url {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Open `url` in the default browser (`ShellExecuteW`, verb `open`).
///
/// # Errors
///
/// Returns [`UrlError::ShellFailed`] with the shell's plain error code
/// when `ShellExecuteW` reports failure (return `<= 32`).
pub(crate) fn open_url(url: &Url) -> Result<(), UrlError> {
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::PCWSTR;

        fn wide_nul(s: &str) -> Vec<u16> {
            s.encode_utf16().chain(std::iter::once(0)).collect()
        }

        let verb_w = wide_nul("open");
        let url_w = wide_nul(url.as_str());
        // Explicit working dir (the exe folder) instead of inheriting CWD.
        let cwd = crate::platform::get_exe_path()
            .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
            .or_else(|| std::env::current_dir().ok())
            .map(|dir| dir.to_string_lossy().into_owned());
        let cwd_w = cwd.as_deref().map(wide_nul);
        let cwd_arg = cwd_w
            .as_ref()
            .map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr()));
        // SAFETY: all string pointers are NUL-terminated and outlive the call;
        // `open` performs no callback into this process.
        let result = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb_w.as_ptr()),
                PCWSTR(url_w.as_ptr()),
                None,
                cwd_arg,
                SW_SHOWNORMAL,
            )
        };
        if result.0 as usize > 32 {
            Ok(())
        } else {
            Err(UrlError::ShellFailed(result.0 as u32))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_url_points_at_tool_homepage() {
        assert!(ABOUT_URL.starts_with("https://github.com/"), "{ABOUT_URL}");
        let url: Url = ABOUT_URL.parse().expect("ABOUT_URL must validate");
        assert_eq!(url.as_str(), ABOUT_URL);
    }

    #[test]
    fn illegal_schemes_are_rejected() {
        for raw in [
            "http://github.com/owner/repo",
            "file:///C:/Windows/notepad.exe",
            "javascript:alert(1)",
            "github.com/owner/repo",
            "",
        ] {
            assert_eq!(
                raw.parse::<Url>(),
                Err(UrlError::UnsupportedScheme),
                "{raw}"
            );
        }
    }

    #[test]
    fn foreign_hosts_are_rejected() {
        for raw in [
            "https://example.com/",
            "https://github.com.evil.com/owner",
            "https://user@github.com/owner/repo",
            "https://github.com@evil.com/owner",
            "https://github.com:443/owner/repo",
            "https://github.com/owner/repo\nhttps://evil.com/",
            "https://",
        ] {
            assert!(raw.parse::<Url>().is_err(), "{raw}");
        }
    }

    #[test]
    fn allowlisted_hosts_pass() {
        assert!("https://github.com/owner/repo".parse::<Url>().is_ok());
    }
}
