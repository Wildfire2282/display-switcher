//! Build script: embed the app manifest and the program icon.
//!
//! The manifest `assemblyIdentity` version and the VERSIONINFO resource are
//! both generated from `CARGO_PKG_VERSION` (first three segments plus `.0`,
//! pre-release suffixes stripped), so `Cargo.toml` stays the single source.
#![allow(missing_docs)]

fn version_quad() -> (String, u64) {
    let raw = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION is set by cargo");
    let base = raw.split('-').next().unwrap_or(&raw);
    let mut parts = base.split('.').map(|p| p.parse::<u16>().unwrap_or(0));
    let (major, minor, patch) = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    let dotted = format!("{major}.{minor}.{patch}.0");
    let packed = (u64::from(major) << 48) | (u64::from(minor) << 32) | (u64::from(patch) << 16);
    (dotted, packed)
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=display-switcher.manifest");
    println!("cargo:rerun-if-changed=icons/app.ico");
    #[cfg(not(windows))]
    return;
    #[cfg(windows)]
    {
        let (dotted, packed) = version_quad();
        let source = std::fs::read_to_string("display-switcher.manifest")
            .expect("display-switcher.manifest must exist");
        // Replace the assemblyIdentity version attribute, keeping the rest byte-identical.
        let mut out = String::with_capacity(source.len());
        let mut replaced = false;
        for line in source.lines() {
            if !replaced && line.contains("<assemblyIdentity") && line.contains("version=\"") {
                let mut rebuilt = String::with_capacity(line.len());
                let mut rest = line;
                if let Some(start) = rest.find("version=\"") {
                    rebuilt.push_str(&rest[..start + 9]);
                    rebuilt.push_str(&dotted);
                    rest = &rest[start + 9..];
                    if let Some(end) = rest.find('"') {
                        rebuilt.push_str(&rest[end..]);
                        replaced = true;
                    }
                }
                out.push_str(&rebuilt);
            } else {
                out.push_str(line);
            }
            out.push('\n');
        }
        assert!(
            replaced,
            "display-switcher.manifest must carry an assemblyIdentity version"
        );
        let dir = std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo");
        let generated = format!("{dir}/app.manifest");
        std::fs::write(&generated, out).expect("write generated manifest");
        embed_manifest::embed_manifest_file(&generated)
            .expect("generated manifest missing or invalid");

        let mut res = winres::WindowsResource::new();
        res.set_icon("icons/app.ico");
        res.set_version_info(winres::VersionInfo::FILEVERSION, packed);
        res.set_version_info(winres::VersionInfo::PRODUCTVERSION, packed);
        res.compile().expect("winres compile failed");
    }
}
