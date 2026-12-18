//! Printing straight to a printer: the system's printers and a print job of the presentation.
//!
//! The pages are the print PDF (`file.export` with `format: pdf` and the same params: layout,
//! slides, paper, orientation, frame, grayscale, Pure Black and White, comments, Scale to Fit
//! Paper, High Quality), handed to the system spooler: CUPS (`lp`) on
//! macOS, Linux and FreeBSD, the Windows spooler on Windows. The browser has no spooler TuraPPT can
//! reach: there the commands say so, and the web app prints the PDF from the browser instead.
//!
//! Automation confined to folders (`turappt-cli mcp --automation-*-root`) cannot print: a printer
//! is outside the folders it was given.

use serde_json::Value;

use super::{CommandSpec, bad, bool_or, cmd, has_doc, str_param};
use crate::{Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            query "file.printers",
            "Printers",
            [],
            None,
            "{} → [{name, description, default: bool, twoSided: bool|null}]: the printers the system knows (none in the browser)",
            super::always,
            printers
        ),
        cmd!(
            noundo "file.print",
            "Print",
            ["File"],
            None,
            "{printer?: name (else the system default), copies?: 1-999 (1), collate?: bool (true), sides?: one|long|short (else the printer's default), fit?: bool (false: actual size; true: shrink sheets that are larger than the paper), dryRun?: bool (make the pages, send nothing), layout?, perPage?, slides?, includeHidden?, frame?, paper?, orientation?, grayscale?, blackAndWhite?, comments?, scaleToFit?, highQuality?, dpi? (as file.export to PDF)} → {printer, pages, copies, message} or, with dryRun, {printer, pages, copies, command}",
            has_doc,
            print
        ),
    ]
}

/// The pages of the print job as a PDF, and how many there are.
fn print_pdf(s: &Session, p: &Value) -> Result<(Vec<u8>, usize)> {
    let st = s.active().ok_or_else(|| bad("file.print", "no presentation open"))?;
    let doc = &st.doc;
    let opts = super::file::pdf_options(p, doc.slides.len())?;
    let bytes = turappt_pdf::export(doc, &opts).map_err(|e| bad("file.print", e.to_string()))?;
    Ok((bytes, turappt_pdf::page_count(doc, &opts)))
}

/// Copies, collation, sides and fitting from `p`: checked here, so a dry run refuses what a real
/// job would.
struct JobParams {
    printer: Option<String>,
    copies: u32,
    collate: bool,
    sides: Option<&'static str>,
    fit: bool,
    /// The pages are grey (Grayscale or Pure Black and White): the printer is asked for its grey mode.
    grayscale: bool,
}

fn job_params(p: &Value) -> Result<JobParams> {
    let copies = match p.get("copies") {
        None | Some(Value::Null) => 1,
        Some(v) => {
            v.as_u64().filter(|n| (1..=999).contains(n)).ok_or_else(|| bad("file.print", format!("copies {v} isn't a whole number from 1 to 999")))?
                as u32
        }
    };
    let sides = match str_param(p, "sides") {
        None => None,
        Some("one") => Some("one"),
        Some("long") => Some("long"),
        Some("short") => Some("short"),
        Some(other) => return Err(bad("file.print", format!("sides “{other}” isn't one, long or short"))),
    };
    let printer = str_param(p, "printer").map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    Ok(JobParams {
        printer,
        copies,
        collate: bool_or(p, "collate", true),
        sides,
        fit: bool_or(p, "fit", false),
        grayscale: bool_or(p, "grayscale", false) || bool_or(p, "blackAndWhite", false),
    })
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use serde_json::{Value, json};

    use super::{JobParams, bad, bool_or, job_params, print_pdf};
    use crate::{Result, Session};

    pub(super) fn printers(_: &mut Session, _: &Value) -> Result<Value> {
        let list: Vec<Value> = craft_print::printers()
            .into_iter()
            .map(|pr| json!({"name": pr.name, "description": pr.description, "default": pr.default, "twoSided": pr.two_sided}))
            .collect();
        Ok(Value::Array(list))
    }

    fn job(j: &JobParams, title: String) -> craft_print::Job {
        use craft_print::{Duplex, Scaling};
        craft_print::Job {
            printer: j.printer.clone(),
            copies: j.copies,
            collate: j.collate,
            duplex: j.sides.map(|s| match s {
                "long" => Duplex::LongEdge,
                "short" => Duplex::ShortEdge,
                _ => Duplex::Off,
            }),
            scaling: if j.fit { Scaling::ShrinkToFit } else { Scaling::Exact },
            grayscale: j.grayscale,
            // The pages are already grey when asked: a driver without a grey mode still prints them.
            grey_pages: j.grayscale,
            title,
            ..Default::default()
        }
    }

    pub(super) fn print(s: &mut Session, p: &Value) -> Result<Value> {
        if crate::file_access::current().is_some() {
            return Err(bad(
                "file.print",
                "printing isn't allowed while automation is confined to folders: export a PDF into the write root instead",
            ));
        }
        let j = job_params(p)?;
        let title = s.active().map(|d| d.title()).unwrap_or_default();
        let (pdf, pages) = print_pdf(s, p)?;
        let job = job(&j, title);
        let printer = j.printer.clone().map_or(Value::Null, Value::String);
        if bool_or(p, "dryRun", false) {
            let command = craft_print::command_preview(&job).map_err(|e| bad("file.print", e.to_string()))?;
            return Ok(json!({"printer": printer, "pages": pages, "copies": j.copies, "command": command}));
        }
        let message = craft_print::submit(&pdf, &job).map_err(|e| bad("file.print", e.to_string()))?;
        Ok(json!({"printer": printer, "pages": pages, "copies": j.copies, "message": message}))
    }
}

#[cfg(not(target_arch = "wasm32"))]
use native::{print, printers};

#[cfg(target_arch = "wasm32")]
fn printers(_: &mut Session, _: &Value) -> Result<Value> {
    Ok(Value::Array(Vec::new()))
}

#[cfg(target_arch = "wasm32")]
fn print(s: &mut Session, p: &Value) -> Result<Value> {
    // Checked first, so the browser reports a bad param the same way the desktop does.
    job_params(p)?;
    print_pdf(s, p)?;
    Err(bad("file.print", "the browser can't send to a printer directly: export a PDF and print it from the browser"))
}

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use crate::Session;

    fn deck(slides: usize) -> Session {
        let mut s = Session::with_new();
        for _ in 1..slides {
            s.execute("slide.new", &json!({})).unwrap();
        }
        s
    }

    #[test]
    fn a_dry_run_makes_the_pages_and_the_spooler_job_without_sending_it() {
        let mut s = deck(5);
        let r = s
            .execute(
                "file.print",
                &json!({"dryRun": true, "printer": "Office", "copies": 3, "collate": false, "sides": "long", "grayscale": true, "layout": "handouts", "perPage": 2}),
            )
            .unwrap();
        assert_eq!(r["pages"], 3, "5 slides at 2 a page");
        assert_eq!(r["copies"], 3);
        assert_eq!(r["printer"], "Office");
        let command: Vec<String> = serde_json::from_value(r["command"].clone()).unwrap();
        if cfg!(unix) {
            let has = |a: &str, b: &str| command.windows(2).any(|w| w[0] == a && w[1] == b);
            assert_eq!(command[0], "lp");
            assert!(has("-d", "Office") && has("-n", "3"), "{command:?}");
            assert!(has("-o", "collate=false") && has("-o", "sides=two-sided-long-edge") && has("-o", "print-color-mode=monochrome"), "{command:?}");
            assert!(has("-o", "fit-to-page=false"), "actual size unless asked to fit: {command:?}");
        }
        // Outline pages flow by text, not by slide.
        let r = s.execute("file.print", &json!({"dryRun": true, "layout": "outline"})).unwrap();
        assert_eq!(r["pages"], 1);
        assert!(r["printer"].is_null(), "no printer named: the system default");
    }

    /// Pure Black and White asks the printer for its grey mode as Grayscale does; Print Comments
    /// adds the comment page to the job; High Quality and Scale to Fit Paper reach the PDF.
    #[test]
    fn black_and_white_comments_and_scale_to_fit_reach_the_job() {
        let mut s = deck(2);
        s.execute("comment.add", &json!({"text": "Check this"})).unwrap();
        let plain = s.execute("file.print", &json!({"dryRun": true})).unwrap();
        let r = s.execute("file.print", &json!({"dryRun": true, "comments": true, "blackAndWhite": true})).unwrap();
        assert_eq!(r["pages"].as_u64(), plain["pages"].as_u64().map(|n| n + 1), "one comment page more");
        if cfg!(unix) {
            let command: Vec<String> = serde_json::from_value(r["command"].clone()).unwrap();
            assert!(command.iter().any(|a| a == "print-color-mode=monochrome"), "{command:?}");
        }
        let doc = &s.active().unwrap().doc;
        let o =
            crate::cmd::file::pdf_options(&json!({"scaleToFit": true, "paper": "a4", "orientation": "landscape", "highQuality": true}), 2).unwrap();
        assert!(o.scale_to_fit && o.dpi >= 300.0);
        assert_eq!(turappt_pdf::slide_page_size(doc, &o), o.paper);
        let o = crate::cmd::file::pdf_options(&json!({"highQuality": true, "dpi": 96}), 2).unwrap();
        assert_eq!(o.dpi, 96.0, "an explicit dpi wins");
    }

    #[test]
    fn print_refuses_bad_copies_and_sides_and_an_empty_range() {
        let mut s = deck(2);
        for (p, word) in [
            (json!({"dryRun": true, "copies": 0}), "copies"),
            (json!({"dryRun": true, "copies": 1000}), "copies"),
            (json!({"dryRun": true, "copies": "two"}), "copies"),
            (json!({"dryRun": true, "sides": "both"}), "sides"),
            (json!({"dryRun": true, "slides": "7"}), "outside"),
        ] {
            let e = s.execute("file.print", &p).unwrap_err().to_string();
            assert!(e.contains(word), "{p}: {e}");
        }
    }

    #[test]
    fn automation_confined_to_folders_cannot_print() {
        let base = std::env::temp_dir().join(format!("turappt-print-confined-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let roots = crate::file_access::AutomationRoots::new(std::slice::from_ref(&base), std::slice::from_ref(&base)).unwrap().unwrap();
        let mut s = deck(1);
        let e = crate::file_access::confine(Some(&roots), || s.execute("file.print", &json!({"dryRun": true}))).unwrap_err().to_string();
        assert!(e.contains("confined"), "{e}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn printers_is_a_list_and_print_needs_a_presentation() {
        let mut s = Session::new();
        assert!(s.execute("file.printers", &json!({})).unwrap().is_array());
        assert!(s.execute("file.print", &json!({"dryRun": true})).is_err());
    }
}
