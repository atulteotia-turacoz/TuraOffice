//! `turaoffice-server`, the TuraOffice server for TuraWord, TuraPPT and TuraExcel: see
//! `docs/account-server.md`.

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;

use turaoffice_server::pg::PgStore;
use turaoffice_server::{App, Limits, config};

/// Log lines to standard error. Levels: `RUST_LOG=warn|info|debug`. Nothing logged holds a password,
/// a token or the database URL.
struct Stderr;

static LOGGER: Stderr = Stderr;

impl log::Log for Stderr {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        m.level() <= log::max_level() && m.target().starts_with("turaoffice")
    }
    fn log(&self, r: &log::Record<'_>) {
        if self.enabled(r.metadata()) {
            let _ = writeln!(std::io::stderr(), "{} {}", r.level(), r.args());
        }
    }
    fn flush(&self) {}
}

async fn shutdown() {
    let _ = tokio::signal::ctrl_c().await;
    log::info!("stopping");
}

fn main() -> ExitCode {
    let level = match std::env::var("RUST_LOG").unwrap_or_default().as_str() {
        "debug" => log::LevelFilter::Debug,
        "warn" => log::LevelFilter::Warn,
        "error" => log::LevelFilter::Error,
        _ => log::LevelFilter::Info,
    };
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(level);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = match config::from_args(&args, &|k| std::env::var(k).ok()) {
        Ok(c) => c,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "{e}");
            return ExitCode::from(2);
        }
    };
    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "can't start: {e}");
            return ExitCode::FAILURE;
        }
    };
    rt.block_on(async move {
        let store = match PgStore::open(&cfg.database_url, None).await {
            Ok(s) => s,
            Err(e) => {
                let _ = writeln!(std::io::stderr(), "{e}");
                return ExitCode::FAILURE;
            }
        };
        if !cfg.command.is_empty() {
            let mut out = std::io::stdout();
            // Only the template commands need the templates folder.
            let templates = if cfg.command.first().is_some_and(|c| c == "template") {
                match turaoffice_server::Blobs::disk(&cfg.templates).await {
                    Ok(b) => Some(b),
                    Err(e) => {
                        let _ = writeln!(std::io::stderr(), "{e}");
                        return ExitCode::FAILURE;
                    }
                }
            } else {
                None
            };
            let server = turaoffice_server::cli::Server { secret: cfg.assist.secret.as_ref(), canva_env: cfg.canva.client_id.is_some() };
            let lib = templates.as_ref().map(|blobs| turaoffice_server::templates::Library { store: &store, blobs, max: cfg.max_template });
            return match turaoffice_server::cli::run_with(
                &store,
                lib.as_ref(),
                server,
                &cfg.command,
                &mut turaoffice_server::cli::ask_password,
                &mut out,
            )
            .await
            {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    let _ = writeln!(std::io::stderr(), "{e}");
                    ExitCode::FAILURE
                }
            };
        }
        // Shared documents' versions: the folder must be there and writable before serving.
        let blobs = match turaoffice_server::Blobs::disk(&cfg.documents).await {
            Ok(b) => b,
            Err(e) => {
                let _ = writeln!(std::io::stderr(), "{e}");
                return ExitCode::FAILURE;
            }
        };
        // The organisation's templates: the same.
        let templates = match turaoffice_server::Blobs::disk(&cfg.templates).await {
            Ok(b) => b,
            Err(e) => {
                let _ = writeln!(std::io::stderr(), "{e}");
                return ExitCode::FAILURE;
            }
        };
        let listener = match tokio::net::TcpListener::bind(cfg.listen).await {
            Ok(l) => l,
            Err(e) => {
                let _ = writeln!(std::io::stderr(), "can't listen on {}: {e}", cfg.listen);
                return ExitCode::FAILURE;
            }
        };
        if cfg.allow_public_http {
            log::warn!("serving plain HTTP on {}: make sure only an HTTPS reverse proxy reaches it", cfg.listen);
        }
        match &cfg.languagetool {
            Some(url) => log::info!("grammar checks go to LanguageTool at {url}"),
            None => log::info!("grammar checks are off (TURAOFFICE_LANGUAGETOOL_URL is not set)"),
        }
        let a = &cfg.assist;
        log::info!(
            "AI assistant: {} (personal keys {}; organisation keys: Claude {}, OpenAI {}; models {} / {})",
            a.mode.name(),
            if a.secret.is_some() { "can be saved" } else { "can't be saved: TURAOFFICE_SECRET_KEY is not set" },
            if a.claude_org_key.is_some() { "set" } else { "not set" },
            if a.openai_org_key.is_some() { "set" } else { "not set" },
            a.claude_model,
            a.openai_model
        );
        log::info!("listening on http://{} (database connected; sign-up: {})", cfg.listen, cfg.signup.name());
        let app = App::new(store, Limits::default())
            .with_signup(cfg.signup)
            .with_default_apps(cfg.default_apps.clone())
            .with_downloads(cfg.downloads.clone())
            .with_web(Some(cfg.web.clone()))
            .with_blobs(blobs)
            .with_max_document(cfg.max_document)
            .with_templates(templates)
            .with_max_template(cfg.max_template)
            .with_languagetool(cfg.languagetool.as_deref())
            .with_assist(cfg.assist.clone())
            .with_canva(cfg.canva.clone())
            .with_connector(turaoffice_server::connector::Settings { public_url: cfg.public_url.clone(), allow_http_cimd: false });
        match turaoffice_server::serve(listener, Arc::new(app), shutdown()).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                let _ = writeln!(std::io::stderr(), "server failed: {e}");
                ExitCode::FAILURE
            }
        }
    })
}
