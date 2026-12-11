//! Architecture rules that used to live only in prose.
//!
//! Each of these is cheap to violate and expensive to notice: a stray Win32
//! call in `ui` compiles, ships, and only a later refactor pays for the
//! broken layering. `tests/architecture.rs` in the sibling audio-switcher
//! crate pioneered this gate; this is the display-switcher adaptation:
//! layering now includes the pure `domain`, and the tray tooltip (the
//! feedback channel here, unlike audio's overlay) needs no ban.

use std::fs;
use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn src_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut out);
    out.sort();
    out
}

/// Source with `//` line comments cut, so a doc mention of a banned token
/// is not a violation. String handling is deliberately naive: the banned
/// token below (`windows::`) never occurs inside a string in the scanned
/// trees, and a false cut only ever hides a comment.
fn stripped(text: &str) -> String {
    text.lines()
        .map(|line| match line.find("//") {
            Some(idx) => &line[..idx],
            None => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Layering (see the crate docs): Win32 lives in `platform` only. `ui`,
/// `domain` and `app` stay portable, and `domain` in particular is pure:
/// the CCD backend call path goes through `platform::ccd`.
#[test]
fn ui_domain_and_app_never_touch_win32() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for layer in ["ui", "domain", "app"] {
        let mut files = Vec::new();
        rust_files(&root.join(layer), &mut files);
        for path in files {
            let text = fs::read_to_string(&path).expect("readable source");
            assert!(
                !stripped(&text).contains("windows::"),
                "{} must not reference the windows crate; Win32 belongs in platform/",
                path.display()
            );
        }
    }
}

/// The `windows` crate feature list is the release size budget's main
/// lever, so it may only change deliberately — and the change has to be
/// recorded here.
#[test]
fn windows_features_are_the_approved_set() {
    let cargo = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
        .expect("readable Cargo.toml");
    let start = cargo
        .find("dependencies.windows]")
        .expect("windows dependency section must exist");
    let block = &cargo[start..];
    let open = block
        .find("features = [")
        .expect("features list must exist");
    let rest = &block[open..];
    let close = rest.find(']').expect("features list must close");
    let mut found: Vec<&str> = rest[..close]
        .lines()
        .filter_map(|line| {
            let open = line.find('"')?;
            let close = line[open + 1..].find('"')? + open + 1;
            Some(&line[open + 1..close])
        })
        .collect();
    found.sort_unstable();
    let mut approved = [
        "Win32_Devices_Display",
        "Win32_Foundation",
        "Win32_Globalization",
        "Win32_Security",
        "Win32_System_Registry",
        "Win32_System_Threading",
        "Win32_UI_Input_KeyboardAndMouse",
        "Win32_UI_Shell",
        "Win32_UI_WindowsAndMessaging",
    ];
    approved.sort_unstable();
    assert_eq!(
        found, approved,
        "windows features changed: update Cargo.toml and this approved set together"
    );
}

/// Line index where a trailing inline `#[cfg(test)] mod tests {` block
/// starts, if the file has one. Inline test modules must trail the file
/// (gated non-test helpers between production items are a different
/// shape and do not count here).
#[must_use]
fn inline_test_start(lines: &[&str]) -> Option<usize> {
    for i in 0..lines.len() {
        if lines[i].trim() != "#[cfg(test)]" {
            continue;
        }
        for next in lines.iter().skip(i + 1).take(2) {
            let trimmed = next.trim();
            if trimmed.starts_with("mod tests {") {
                return Some(i);
            }
            if !trimmed.starts_with("#[") {
                break;
            }
        }
    }
    None
}

#[test]
fn inline_test_start_finds_trailing_module_only() {
    let trailing = ["fn a() {}", "#[cfg(test)]", "mod tests {", "}"];
    assert_eq!(inline_test_start(&trailing), Some(1));
    let decl_only = ["fn a() {}", "#[cfg(test)]", "mod tests;"];
    assert_eq!(
        inline_test_start(&decl_only),
        None,
        "a path declaration is not an inline module"
    );
    let none = ["fn a() {}"];
    assert_eq!(inline_test_start(&none), None);
}

/// Unit tests for a module live beside it, not inside it. A production
/// read must not drag a test corpus along, and the sibling file still
/// reaches every private item through `use super::*`. A short trailing
/// inline module (<= 50 lines) is tolerated for tiny modules.
#[test]
fn inline_test_modules_stay_small() {
    const LIMIT: usize = 50;
    for path in src_files() {
        if path
            .file_name()
            .is_some_and(|n| n == "tests.rs" || n == "mock.rs")
        {
            continue;
        }
        let text = fs::read_to_string(&path).expect("readable source");
        let lines: Vec<&str> = text.lines().collect();
        if let Some(start) = inline_test_start(&lines) {
            let span = lines.len() - start;
            assert!(
                span <= LIMIT,
                "{} carries a {span}-line inline test module (limit {LIMIT}): \
                 move it to a sibling tests.rs",
                path.display()
            );
        }
    }
}

/// Production lines of a file: everything before a trailing inline test
/// module. Sibling `tests.rs`/`mock.rs` files are skipped by callers.
#[must_use]
fn production_lines(text: &str) -> usize {
    let lines: Vec<&str> = text.lines().collect();
    match inline_test_start(&lines) {
        Some(start) => start,
        None => lines.len(),
    }
}

/// A file an agent cannot read in one pass is a file it will mis-edit.
/// The limit is the ceiling, not the target: split along a seam instead
/// of raising it, and lower the number once the worst file shrinks.
#[test]
fn no_source_file_outgrows_one_reading_pass() {
    const LIMIT: usize = 800;
    for path in src_files() {
        if path
            .file_name()
            .is_some_and(|n| n == "tests.rs" || n == "mock.rs")
        {
            continue;
        }
        let text = fs::read_to_string(&path).expect("readable source");
        let production = production_lines(&text);
        assert!(
            production <= LIMIT,
            "{} is {production} production lines (limit {LIMIT}): split it along \
             a seam instead of raising the limit",
            path.display()
        );
    }
}

/// `AGENTS.md` is injected into every session, so its size is a fixed tax
/// paid before any work starts — the one document whose cost is not
/// opt-in. Keep it within budget: raise deliberately or trim, never creep.
#[test]
fn agent_doc_stays_within_its_budget() {
    const LIMIT: usize = 4096;
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("AGENTS.md"))
        .expect("AGENTS.md must exist (tracked, not gitignored)");
    assert!(
        text.len() <= LIMIT,
        "AGENTS.md is {} bytes (limit {LIMIT}): trim it; stable facts belong in src/lib.rs",
        text.len()
    );
}

/// Whether `text` contains a 64-hex-digit hash (a pasted checksum).
#[must_use]
fn has_hash_token(text: &str) -> bool {
    let bytes: Vec<char> = text.chars().collect();
    bytes
        .windows(64)
        .any(|w| w.iter().all(|c| c.is_ascii_hexdigit()))
}

/// Release notes are content, not build output: bilingual mirrors of
/// each other, Chinese sections first, user-visible behaviour only.
#[test]
fn release_notes_are_bilingual_and_user_visible() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".github")
        .join("release-notes");
    let mut files = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            if entry.path().extension().is_some_and(|e| e == "md") {
                files.push(entry.path());
            }
        }
    }
    assert!(
        !files.is_empty(),
        "at least one release-notes file must exist"
    );
    for path in files {
        let text = fs::read_to_string(&path).expect("readable release notes");
        assert!(
            text.starts_with("## ["),
            "{} must start with a version heading",
            path.display()
        );
        assert!(
            !has_hash_token(&text),
            "{} must not embed a checksum hash",
            path.display()
        );
        let headings: Vec<&str> = text
            .lines()
            .filter_map(|l| l.strip_prefix("### "))
            .collect();
        assert!(
            !headings.is_empty(),
            "{} must carry at least one section per language",
            path.display()
        );
        let is_cjk = |h: &str| h.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
        let zh = headings.iter().filter(|h| is_cjk(h)).count();
        let en = headings.len() - zh;
        assert_eq!(
            zh,
            en,
            "{}: Chinese sections ({zh}) must mirror English sections ({en}) one-to-one",
            path.display()
        );
        let first_en = headings.iter().position(|h| !is_cjk(h)).unwrap_or(0);
        assert!(
            headings[..first_en].iter().all(|h| is_cjk(h)),
            "{}: Chinese sections must come first",
            path.display()
        );
    }
}
