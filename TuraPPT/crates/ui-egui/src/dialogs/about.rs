use craft::ui::dialog::{DialogHost, DialogId};
use craft::ui::patterns::form_dialogs::{AboutImage, AboutInfo, AboutLayout, AboutLink, AboutTab, HostedAbout};
use serde_json::Value;
use turappt_engine::links;

use crate::SlideApp;

/// Product information shared by every opening of About; `organization` is the organization
/// policy's name, said under the blurb when there is one.
fn about_info(organization: &str) -> AboutInfo {
    let mut blurb = format!(
        "{}\n{}",
        tl!("Presentations and slide shows, rebuilt from scratch in pure Rust."),
        tl!("An open-source, clean-room project. Not affiliated with Microsoft.")
    );
    if !organization.is_empty() {
        blurb.push('\n');
        blurb.push_str(&crate::i18n::fmt(tl!("Managed by {organization}"), &[("organization", organization)]));
    }
    AboutInfo::new(crate::flavor::app_name(), blurb, build_version())
        .mark(AboutImage::svg(crate::flavor::app_name(), include_bytes!("../../../../assets/app-icon/turappt-mark.svg")))
        .community(AboutLink::new(tl!("Report an issue"), links::DISCORD))
        .links([AboutLink::new(tl!("Source on GitHub"), links::GITHUB)])
        .built_with(tl!("MIT OR Apache-2.0 · © 2026 ArtCraft Team and the DeckCraft contributors · TuraPPT changes © 2026 Turacoz"))
}

/// "Version X.Y.Z", with the build of [`build_version`].
pub fn version_line() -> String {
    format!("Version {}", build_version())
}

/// "X.Y.Z" plus, for release builds, the short commit and build date. The version comes from
/// `[workspace.package] version` (the single source of truth, `cargo xtask version`); the release
/// workflow sets `TURAPPT_BUILD_SHA` / `TURAPPT_BUILD_DATE` at build time.
fn build_version() -> String {
    let mut s = crate::flavor::version().to_string();
    let sha = option_env!("TURAPPT_BUILD_SHA").map(|s| s.get(..9).unwrap_or(s)).filter(|s| !s.is_empty());
    let date = option_env!("TURAPPT_BUILD_DATE").filter(|s| !s.is_empty());
    match (sha, date) {
        (Some(sha), Some(date)) => s.push_str(&format!(" ({sha}, {date})")),
        (Some(x), None) | (None, Some(x)) => s.push_str(&format!(" ({x})")),
        (None, None) => {}
    }
    s
}

/// Opens the product information or the requested credits tab.
pub(crate) fn open(app: &mut SlideApp, _ctx: &egui::Context, host: &mut DialogHost, params: &Value) -> Result<Option<DialogId>, String> {
    let tab = match params.get("tab").and_then(Value::as_str) {
        Some("contributors") => AboutTab::Contributors,
        Some("models") => AboutTab::Models,
        _ => AboutTab::About,
    };
    Ok(Some(host.open(HostedAbout::new(about_info(&app.policy.organization), super::credits::credits()).layout(AboutLayout::Column).tab(tab))))
}

/// Opens each activated product or contributor link once, including across passes of a frame.
pub(crate) fn pump(app: &mut SlideApp, _ctx: &egui::Context, host: &mut DialogHost) {
    if let Some(url) = host.get_mut::<HostedAbout>().and_then(HostedAbout::take_link) {
        app.open_url(&url);
    }
}
