//! Windows only: embed the app icon and version info (VERSIONINFO) into `turappt.exe`, so it
//! shows in Explorer, the taskbar, the Start menu and Alt-Tab, and the application manifest
//! (`turappt.exe.manifest`: per-monitor v2 DPI awareness, long paths, common controls 6).
//!
//! On every other target this does nothing. A missing resource compiler is a warning, so a
//! cross-compile from macOS or Linux still links, unless `TURAPPT_REQUIRE_WINRES=1` turns it
//! into an error (for release builds).
//!
//! `TURAPPT_BUILD_CHANNEL=nightly-v1` selects the Nightly flavor: `cfg(turappt_nightly_v1)`,
//! the deeper nightly icon, `ProductName "TuraPPT Nightly"` and the exact prepared
//! `TURAPPT_VERSION` as ProductVersion (the Launcher checks ProductVersion, not FileVersion).

#[path = "src/build_channel.rs"]
mod build_channel;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=TURAPPT_BUILD_CHANNEL");
    println!("cargo:rustc-check-cfg=cfg(turappt_nightly_v1)");
    let nightly = match std::env::var("TURAPPT_BUILD_CHANNEL").as_deref() {
        Ok("nightly-v1") => {
            println!("cargo:rustc-cfg=turappt_nightly_v1");
            true
        }
        // An empty value (an unset CI input) means the default stable build.
        Ok("stable" | "") | Err(std::env::VarError::NotPresent) => false,
        _ => {
            eprintln!("unsupported TURAPPT_BUILD_CHANNEL (expected stable or nightly-v1)");
            std::process::exit(1);
        }
    };
    println!("cargo:rerun-if-changed=../../assets/app-icon/turappt.ico");
    println!("cargo:rerun-if-changed=turappt.exe.manifest");
    println!("cargo:rerun-if-changed=../../assets/app-icon/turappt-nightly.ico");
    println!("cargo:rerun-if-env-changed=TURAPPT_REQUIRE_WINRES");
    println!("cargo:rerun-if-env-changed=TURAPPT_VERSION");
    let built_version = if nightly {
        match std::env::var("TURAPPT_VERSION") {
            Ok(version) if build_channel::is_nightly_version(&version) => version,
            _ => {
                eprintln!("nightly-v1 requires an explicit TURAPPT_VERSION feed identity");
                std::process::exit(1);
            }
        }
    } else {
        std::env::var("CARGO_PKG_VERSION").unwrap_or_default()
    };
    println!("cargo:rustc-env=TURAPPT_BUILT_VERSION={built_version}");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon(build_channel::windows_icon_path(nightly))
        .set("ProductName", if nightly { "TuraPPT Nightly" } else { "TuraPPT" })
        .set("FileDescription", if nightly { "TuraPPT Nightly presentations" } else { "TuraPPT presentations" })
        .set("CompanyName", "Learning Machines LLC")
        .set("LegalCopyright", "Copyright (c) the TuraPPT authors. MIT OR Apache-2.0.")
        .set("OriginalFilename", "turappt.exe")
        .set("InternalName", "turappt")
        // Per-monitor (v2) DPI awareness from the first instruction, so Windows never stretches a
        // bitmap of the window on a 125 %, 150 % or 175 % display (blurred text and slides), even if
        // something touches the screen before winit asks for it; long paths; common controls 6.
        .set_manifest_file("turappt.exe.manifest");
    if nightly {
        // The Launcher verifies the PE ProductVersion against the exact feed identity, not FileVersion.
        res.set("ProductVersion", &built_version);
    }
    if let Err(e) = res.compile() {
        if std::env::var_os("TURAPPT_REQUIRE_WINRES").is_some() {
            eprintln!("embedding Windows resources failed: {e}");
            std::process::exit(1);
        }
        println!("cargo:warning=turappt.exe built without icon/version resources: {e}");
    }
}
