//! UI copy in two languages: Simplified Chinese on Chinese systems, English
//! everywhere else (see `platform::locale`).
//!
//! `tr` translates a menu/tooltip/dialog key for the given [`Lang`]. Known
//! keys return borrowed statics (no allocation); unknown keys pass through
//! owned, which keeps menus debuggable.

use std::borrow::Cow;

use crate::platform::locale::Lang;

/// Translate `key` for `lang`.
#[must_use]
pub fn tr(key: &str, lang: Lang) -> Cow<'static, str> {
    let zh = lang == Lang::Zh;
    match key {
        "refresh" => pick(zh, "刷新设备列表", "Refresh Devices"),
        "extend" => pick(zh, "扩展", "Extend"),
        "duplicate" => pick(zh, "复制", "Duplicate"),
        "autostart" => pick(zh, "开机自启", "Run at startup"),
        "about" => pick(zh, "关于", "About"),
        "exit" => pick(zh, "退出", "Exit"),
        "extended" => pick(zh, "扩展", "Extended"),
        "single_display" => pick(zh, "单屏显示", "Single display"),
        "about_invalid" => pick(zh, "关于链接无效", "About link is invalid"),
        "devices" => pick(zh, "显示设备", "Display Devices"),
        "language" => pick(zh, "语言", "Language"),
        "system" => pick(zh, "跟随系统", "Follow System"),
        "chinese" => Cow::Borrowed("中文"),
        "english" => Cow::Borrowed("English"),
        _ => Cow::Owned(key.to_string()),
    }
}

fn pick(zh: bool, zh_text: &'static str, en_text: &'static str) -> Cow<'static, str> {
    Cow::Borrowed(if zh { zh_text } else { en_text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_covers_menu_and_dialog_keys_in_both_languages() {
        let keys = [
            "refresh",
            "extend",
            "autostart",
            "about",
            "exit",
            "extended",
            "single_display",
            "about_invalid",
            "language",
            "system",
            "chinese",
            "english",
            "devices",
            "duplicate",
        ];
        for key in keys {
            let zh = tr(key, Lang::Zh);
            let en = tr(key, Lang::En);
            assert!(!zh.is_empty(), "{key}");
            assert!(!en.is_empty(), "{key}");
            assert_ne!(&*zh, key, "{key} must translate");
            assert_ne!(&*en, key, "{key} must translate");
        }
        // Menu copy is genuinely bilingual, not an English echo.
        assert_eq!(&*tr("refresh", Lang::Zh), "刷新设备列表");
        assert_eq!(&*tr("exit", Lang::Zh), "退出");
        assert_eq!(&*tr("refresh", Lang::En), "Refresh Devices");
        assert_eq!(&*tr("devices", Lang::Zh), "显示设备");
        assert_eq!(&*tr("devices", Lang::En), "Display Devices");
        // One word for extending in menu and tooltip alike.
        assert_eq!(&*tr("extend", Lang::Zh), "扩展");
        assert_eq!(&*tr("extend", Lang::Zh), &*tr("extended", Lang::Zh));
    }

    #[test]
    fn unknown_keys_pass_through_verbatim() {
        assert_eq!(&*tr("nope", Lang::Zh), "nope");
    }
}
