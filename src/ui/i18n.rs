//! UI copy in two languages: Simplified Chinese on Chinese systems, English
//! everywhere else (see `platform::locale`).
//!
//! Copy is keyed by the [`Key`] enum, so a missing or mistyped translation
//! is a compile error, never a silently untranslated label. [`tr`] returns
//! borrowed statics; template keys carry `{name}` placeholders for the
//! caller to substitute.

use crate::platform::locale::Lang;

/// Every user-visible string key. Add a variant here and both languages in
/// [`tr`]; there is no stringly-typed fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub(crate) enum Key {
    /// Refresh Devices menu entry.
    Refresh,
    /// Extend menu entry (verb).
    Extend,
    /// Duplicate menu entry.
    Duplicate,
    /// Run-at-login menu entry.
    Autostart,
    /// About menu entry.
    About,
    /// Exit menu entry.
    Exit,
    /// Extended status word (tooltip, adjective).
    Extended,
    /// Single-display failure label.
    SingleDisplay,
    /// About-link-invalid dialog prefix.
    AboutInvalid,
    /// Display-devices section header.
    Devices,
    /// Language submenu title.
    Language,
    /// Follow System language entry.
    System,
    /// 中文 language entry (endonym in both languages).
    Chinese,
    /// English language entry (endonym in both languages).
    English,
    /// Autostart failure guidance; `{source}` is the technical detail.
    AutostartHint,
    /// Link-open failure; `{url}` and `{code}` are substituted by the caller.
    OpenLinkFailed,
}

/// Translate `key` for `lang`.
#[must_use]
pub(crate) fn tr(key: Key, lang: Lang) -> &'static str {
    let zh = lang == Lang::Zh;
    match key {
        Key::Refresh => pick(zh, "刷新设备列表", "Refresh Devices"),
        Key::Extend => pick(zh, "扩展", "Extend"),
        Key::Duplicate => pick(zh, "复制", "Duplicate"),
        Key::Autostart => pick(zh, "开机自启", "Run at startup"),
        Key::About => pick(zh, "关于", "About"),
        Key::Exit => pick(zh, "退出", "Exit"),
        Key::Extended => pick(zh, "扩展", "Extended"),
        Key::SingleDisplay => pick(zh, "单屏显示", "Single display"),
        Key::AboutInvalid => pick(zh, "关于链接无效", "About link is invalid"),
        Key::Devices => pick(zh, "显示设备", "Display Devices"),
        Key::Language => pick(zh, "语言", "Language"),
        Key::System => pick(zh, "跟随系统", "Follow System"),
        Key::Chinese => "中文",
        Key::English => "English",
        Key::AutostartHint => pick(
            zh,
            "无法更新开机自启：\n{source}\n\n仍可在任务管理器 > 启动应用中手动启用。",
            "Run-at-login could not be updated:\n{source}\n\nYou can still enable it manually in Task Manager > Startup apps.",
        ),
        Key::OpenLinkFailed => pick(
            zh,
            "无法打开链接：\n{url}\n\nShell 错误代码 {code}。",
            "Could not open link:\n{url}\n\nShell error code {code}.",
        ),
    }
}

fn pick(zh: bool, zh_text: &'static str, en_text: &'static str) -> &'static str {
    if zh { zh_text } else { en_text }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Key; 16] = [
        Key::Refresh,
        Key::Extend,
        Key::Duplicate,
        Key::Autostart,
        Key::About,
        Key::Exit,
        Key::Extended,
        Key::SingleDisplay,
        Key::AboutInvalid,
        Key::Devices,
        Key::Language,
        Key::System,
        Key::Chinese,
        Key::English,
        Key::AutostartHint,
        Key::OpenLinkFailed,
    ];

    #[test]
    fn every_key_translates_in_both_languages() {
        for key in ALL {
            let zh = tr(key, Lang::Zh);
            let en = tr(key, Lang::En);
            assert!(!zh.is_empty(), "{key:?}");
            assert!(!en.is_empty(), "{key:?}");
        }
        // Menu copy is genuinely bilingual, not an English echo. Endonyms
        // intentionally read the same in both languages.
        assert_eq!(tr(Key::Refresh, Lang::Zh), "刷新设备列表");
        assert_eq!(tr(Key::Exit, Lang::Zh), "退出");
        assert_eq!(tr(Key::Refresh, Lang::En), "Refresh Devices");
        assert_eq!(tr(Key::Devices, Lang::Zh), "显示设备");
        assert_eq!(tr(Key::Devices, Lang::En), "Display Devices");
        assert_eq!(tr(Key::Chinese, Lang::En), "中文");
        assert_eq!(tr(Key::English, Lang::Zh), "English");
        // One word for extending in menu and tooltip alike.
        assert_eq!(tr(Key::Extend, Lang::Zh), tr(Key::Extended, Lang::Zh));
        // Templates keep their placeholders for caller substitution.
        assert!(tr(Key::AutostartHint, Lang::En).contains("{source}"));
        assert!(tr(Key::OpenLinkFailed, Lang::Zh).contains("{url}"));
        assert!(tr(Key::OpenLinkFailed, Lang::En).contains("{code}"));
    }
}
