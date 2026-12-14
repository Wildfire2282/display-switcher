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

#[test]
fn malformed_hosts_are_rejected() {
    for raw in ["https://.github.com/owner", "https://foo..github.com/owner"] {
        assert_eq!(raw.parse::<Url>(), Err(UrlError::InvalidUrl), "{raw}");
    }
}
