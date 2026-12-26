//! File menu: new, open, save, close, export, properties, options.

use serde_json::{Value as Json, json};

use super::{CommandSpec, Result, Session, always, bad, bool_param, cmd, edit, has_doc, ok, str_param, target_sheet, u32_param};
use crate::{DocState, EngineError};

mod losses;
#[cfg(test)]
mod tests;
pub use losses::{SaveLosses, save_losses, xlsx_save_losses};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(noundo "file.new", "New Workbook", ["File"], Some("Cmd+N"), "{sample?: \"budget\"|\"sales\"|\"grades\"} | {template: path} | {template: name, base64} (a new, unsaved workbook from a template: .xltx, .xltm or any workbook; titled after it, as Budget1 from Budget.xltx), plus {password} for a password-protected template", always, new_workbook),
        cmd!(noundo "file.encrypt", "Encrypt with Password", ["File", "Info"], None, "{password, confirmPassword?} (an empty password removes it) → {encrypted}: the password to open the workbook; saving as .xlsx encrypts the file with it (agile encryption, AES-256, SHA-512), as Excel does. Without `password` asks for it", has_doc, encrypt),
        cmd!(noundo "file.open", "Open…", ["File"], Some("Cmd+O"), "{path} | {name, base64}, plus {password} for a password-protected workbook, {modifyPassword} for one with a password to modify (or {readOnly: true} to open it without; Save then asks for a new file), and {csvAsText?: bool} to keep every csv/tsv/txt field as text, with no number or date conversion (xlsx, xlsm; an .xltx or .xltm template opens as a new untitled workbook made from it; xls import (Excel 97-2003, also password-protected, and Excel 5.0/95), xlsb and ods data import, csv, tsv, txt, json)", always, open),
        cmd!(noundo "file.save", "Save", ["File"], Some("Cmd+S"), "{path?} (xlsx by default; .xlsm/.xltx/.xltm/.ods/.csv/.txt/.tsv/.json/.html/.pdf by extension; .ods, .csv, .txt, .html and .pdf are copies that leave the workbook's own file alone) → {path, bytes, warnings?: what the format could not keep}", has_doc, |s, p| losses::reported(s, "file.save", p, save)),
        cmd!(noundo "file.saveAs", "Save As…", ["File"], Some("Cmd+Shift+S"), "{path} (.xlsx, .xlsm (keeps the workbook's macros, never runs them), .xltx, .xltm, .ods, .csv, .txt, .tsv, .json, .html, or .pdf: a PDF of the active sheet) → {path, bytes, warnings?: what the format could not keep}", has_doc, |s, p| losses::reported(s, "file.saveAs", p, save_as)),
        cmd!(query "file.saveBytes", "Encode Workbook", [], None, "{format?: xlsx|xlsm|xltx|xltm|ods|csv|txt|tsv|json|html, encoding?: \"utf-8\"|\"windows-1252\" (csv and txt)} → {name, base64, warnings?: what the format could not keep}", has_doc, |s, p| losses::reported_bytes(s, p, save_bytes)),
        cmd!(noundo "file.close", "Close", ["File"], Some("Cmd+W"), "{force?: bool, document?: bool} (closes the active window, or with `document` the workbook and all its windows; the workbook closes with its last window)", has_doc, close),
        cmd!(noundo "file.exportCsv", "Export as CSV", ["File", "Export"], None, "{path, sheet?, values?: bool, encoding?: \"utf-8\"|\"windows-1252\"} → {path, bytes, warnings?}: writes the cells as displayed, like Excel's Save As CSV; `values: true` writes raw values instead (full-precision numbers, ISO 8601 dates and times, TRUE/FALSE). UTF-8 by default (CSV UTF-8); `windows-1252` is CSV (Comma delimited), where a character the code page lacks becomes ?", has_doc, |s, p| export(s, p, "csv")),
        cmd!(noundo "file.exportText", "Export as Text (Tab delimited)", ["File", "Export"], None, "{path, sheet?, encoding?: \"utf-8\"|\"windows-1252\"} → {path, bytes, warnings?}: the active sheet as tab-delimited text (.txt), cells as displayed; UTF-8 by default", has_doc, |s, p| export(s, p, "txt")),
        cmd!(noundo "file.exportHtml", "Save as Web Page", ["File", "Export"], None, "{path}", has_doc, |s, p| export(s, p, "html")),
        cmd!("file.properties", "Properties", ["File"], None, "{title?, subject?, author?, company?, keywords?, description?}", has_doc, properties),
        cmd!(
            query "file.options",
            "Options",
            ["File"],
            None,
            "{} → {calculation: {mode, iterative, maxIterations, maxChange, precisionAsDisplayed}} for the active workbook (the interface opens File › Options; change settings with their own commands, e.g. formulas.calculationOptions, view.theme, app.language.set)",
            always,
            options
        ),
        cmd!(noundo "window.activate", "Switch Window", ["Window"], None, "{window} | {doc} | {index} (a window id, a workbook id, or the workbook's position in the list)", has_doc, activate_window),
        cmd!(noundo "window.close", "Close Window", ["Window"], None, "{window?, doc?, force?: bool} → {closed, document}: closes a window (the active one by default); its workbook closes with its last window, asking first when it has unsaved changes unless `force`", has_doc, close_window),
        cmd!(query "window.list", "Windows", ["Window"], None, "{} → [{window, doc, index, title, dirty, active, hidden}]", always, |s, _| Ok(s.window_list())),
    ]
}

/// Create a blank or sample workbook using the session region before its first calculation.
fn new_workbook(s: &mut Session, p: &Json) -> Result<Json> {
    if let Some(template) = str_param(p, "template") {
        return from_template(s, p, template);
    }
    let i = match str_param(p, "sample") {
        Some(name) => {
            let mut wb = crate::sample::build(name).ok_or_else(|| bad("file.new", format!("unknown sample `{name}`")))?;
            wb.region = s.region();
            let title = crate::sample::title(name);
            s.add_document(DocState::new(wb, None, title, crate::Trust::Local))
        }
        None => s.new_workbook(),
    };
    Ok(json!({"index": i, "title": s.doc()?.display_title()}))
}

/// File › New from a template: a new workbook with the template's sheets, styles and settings,
/// unsaved and named after the template with a number (`Budget1`), so Save asks where to put it
/// and never writes over the template.
fn from_template(s: &mut Session, p: &Json, template: &str) -> Result<Json> {
    let (name, bytes) = match str_param(p, "base64") {
        Some(b) => (template.to_string(), crate::io::base64_decode(b).ok_or_else(|| bad("file.new", "invalid base64"))?),
        None => (template.to_string(), crate::io::read_file(template)?),
    };
    let file = std::path::Path::new(&name).file_name().and_then(std::ffi::OsStr::to_str).unwrap_or(&name).to_string();
    if !matches!(crate::io::FileKind::from_path(&file), Some(crate::io::FileKind::Xlsx))
        && turaexcel_xlsx::sniff(&bytes) != turaexcel_xlsx::Format::Xlsx
    {
        return Err(bad("file.new", format!("'{file}' is not a template or workbook TuraExcel can open (.xltx, .xltm, .xlsx, .xlsm).")));
    }
    let (mut wb, warnings) = crate::io::open_bytes_with(&file, &bytes, str_param(p, "password"), false)?;
    wb.region = s.region();
    let stem = std::path::Path::new(&file).file_stem().and_then(std::ffi::OsStr::to_str).unwrap_or("Book").to_string();
    // Excel numbers the workbooks made from a template: Budget1, Budget2…
    let taken = |t: &str| s.documents().iter().any(|d| d.display_title() == t || d.title == t);
    let title = (1..).map(|n| format!("{stem}{n}")).find(|t| !taken(t)).unwrap_or(stem);
    let doc = DocState::new(wb, None, title, crate::Trust::FromFile);
    let i = s.add_document(doc);
    let warnings: Vec<&String> = warnings.iter().filter(|w| *w != crate::io::DECRYPTED_NOTICE).collect();
    Ok(json!({"index": i, "title": s.doc()?.display_title(), "warnings": warnings}))
}

/// Whether `file` is an Excel template (`.xltx`, `.xltm`) by its extension.
fn is_template(file: &str) -> bool {
    std::path::Path::new(file)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("xltx") || ext.eq_ignore_ascii_case("xltm"))
}

/// File › Info › Protect Workbook › Encrypt with Password: sets (or with an empty password
/// removes) the password an `.xlsx` save encrypts the workbook with.
fn encrypt(s: &mut Session, p: &Json) -> Result<Json> {
    let Some(password) = p.get("password") else {
        s.ui_requests.push(crate::UiRequest::Dialog("encryptPassword".into(), json!({})));
        return ok();
    };
    let password = password.as_str().ok_or_else(|| bad("file.encrypt", "`password` must be text"))?;
    if let Some(confirm) = p.get("confirmPassword")
        && confirm.as_str() != Some(password)
    {
        return Err(bad("file.encrypt", "The passwords don't match."));
    }
    // Excel's limit for a password to open.
    if password.chars().count() > 255 {
        return Err(bad("file.encrypt", "A password can be at most 255 characters long."));
    }
    let d = s.doc_mut()?;
    d.open_password = (!password.is_empty()).then(|| crate::OpenPassword::new(password));
    Ok(json!({"encrypted": d.open_password.is_some()}))
}

/// `bytes` of an `.xlsx` save of `d`, encrypted with its password to open when it has one.
fn protected(d: &DocState, bytes: Vec<u8>) -> Result<Vec<u8>> {
    match &d.open_password {
        Some(pw) => turaexcel_xlsx::encrypt(&bytes, pw.get()).map_err(|e| EngineError::Other(format!("The workbook couldn't be encrypted: {e}."))),
        None => Ok(bytes),
    }
}

/// Open a file or supplied bytes, then attach its document under the current session region.
fn open(s: &mut Session, p: &Json) -> Result<Json> {
    // Opening a template makes a new, untitled workbook from it (Budget1 from Budget.xltx), so
    // Save asks where to put it and never writes over the template.
    if let Some(template) = str_param(p, "path").or_else(|| str_param(p, "name")).filter(|f| is_template(f)) {
        return from_template(s, p, template);
    }
    let (name, bytes, empty_placeholder) = if let Some(b) = str_param(p, "base64") {
        (
            str_param(p, "name").unwrap_or("Book.xlsx").to_string(),
            crate::io::base64_decode(b).ok_or_else(|| bad("file.open", "invalid base64"))?,
            false,
        )
    } else if let Some(path) = str_param(p, "path") {
        // Already open? Switch to it.
        if let Some(i) = s.documents().iter().position(|d| d.path.as_deref() == Some(path)) {
            s.set_active(i);
            return Ok(json!({"index": i, "alreadyOpen": true}));
        }
        let bytes = crate::io::read_file(path)?;
        // Only an existing empty .xlsx on disk is a placeholder for a new workbook.
        let empty_placeholder = bytes.is_empty()
            && std::path::Path::new(path).extension().and_then(std::ffi::OsStr::to_str).is_some_and(|ext| ext.eq_ignore_ascii_case("xlsx"));
        (path.to_string(), bytes, empty_placeholder)
    } else {
        s.ui_requests.push(crate::UiRequest::Dialog("open".into(), json!({})));
        return ok();
    };
    let encrypted = turaexcel_xlsx::sniff(&bytes) == turaexcel_xlsx::Format::Encrypted;
    // An encrypted .xls opens as an import; its .xlsx is encrypted with the same password.
    let encrypted_xls = turaexcel_xlsx::sniff(&bytes) == turaexcel_xlsx::Format::Xls && turaexcel_xlsx::is_encrypted_xls(&bytes);
    let (mut wb, mut warnings) = if empty_placeholder {
        (turaexcel_model::Workbook::new(), Vec::new())
    } else {
        crate::io::open_bytes_with(&name, &bytes, str_param(p, "password"), bool_param(p, "csvAsText").unwrap_or(false))?
    };
    // A password to modify: the right one or a read-only open, or the workbook doesn't open.
    let mut read_only = false;
    if let Some(hash) = wb.write_reservation.as_ref().and_then(|r| r.password.as_ref()) {
        read_only = bool_param(p, "readOnly").unwrap_or(false);
        match str_param(p, "modifyPassword") {
            _ if read_only => {}
            None => return Err(EngineError::Other(format!("'{name}' {}", crate::io::MODIFY_PASSWORD_REQUIRED))),
            Some(pw) if !hash.verify(pw).map_err(|e| bad("file.open", e))? => {
                return Err(EngineError::Other(crate::io::WRONG_PASSWORD.into()));
            }
            Some(_) => {}
        }
    }
    // DATEVALUE and TIMEVALUE must use the session region on the first opening-time recalc.
    wb.region = s.region();
    wb.source_dir = str_param(p, "path").and_then(crate::io::source_dir);
    // What `CELL("filename")` reports (#1489). A workbook opened from bytes knows its name but
    // never a folder, so it reports `[name]Sheet` with none; an import reports the file it came
    // from, as Excel does, even though Save must still ask where to put the .xlsx.
    wb.source_path = match str_param(p, "path") {
        Some(path) => crate::io::source_path(path),
        None => Some(std::path::PathBuf::from(&name)),
    };
    let imported =
        matches!(crate::io::FileKind::from_path(&name), Some(crate::io::FileKind::Ods | crate::io::FileKind::Xlsb | crate::io::FileKind::Xls))
            || matches!(turaexcel_xlsx::sniff(&bytes), turaexcel_xlsx::Format::Ods | turaexcel_xlsx::Format::Xlsb | turaexcel_xlsx::Format::Xls);
    let title = if imported {
        format!("{} (imported).xlsx", std::path::Path::new(&name).file_stem().and_then(std::ffi::OsStr::to_str).unwrap_or("Book"))
    } else {
        std::path::Path::new(&name).file_name().and_then(std::ffi::OsStr::to_str).unwrap_or("Book").to_string()
    };
    // An import has no save target: ordinary Save must ask for a new destination. A workbook
    // decrypted with its password keeps its file: Save encrypts it again with that password.
    let path = str_param(p, "path").filter(|_| !imported && !read_only).map(str::to_string);
    // Replace an untouched blank Book1 like Excel does.
    if s.documents().len() == 1
        && s.active().is_some_and(|d| d.path.is_none() && !d.is_dirty() && d.undo.is_empty() && d.wb.sheets.iter().all(|sh| sh.cells.is_empty()))
    {
        s.close_document(0);
    }
    // Someone else may have made the file: its active content asks before it runs.
    let mut doc = DocState::new(wb, path, title, crate::Trust::FromFile);
    if encrypted && !imported {
        doc.open_password = str_param(p, "password").map(crate::OpenPassword::new);
    } else if encrypted_xls {
        // Not when Excel's default password opened it: that workbook had no password to open.
        doc.open_password = str_param(p, "password").filter(|pw| turaexcel_xlsx::decrypt_xls(&bytes, Some(pw)).is_ok()).map(crate::OpenPassword::new);
    }
    if read_only {
        doc.read_only_source = str_param(p, "path").map(str::to_string);
    }
    if crate::io::FileKind::from_path(&name).is_none() && turaexcel_xlsx::sniff(&bytes) == turaexcel_xlsx::Format::Xlsx {
        doc.content_kind = Some(crate::io::FileKind::Xlsx);
    }
    warnings.extend(super::whatif::out_of_date(&doc.wb));
    let i = s.add_document(doc);
    // The decrypted-workbook notice is for the info bar, not a message box.
    let shown: Vec<&str> = warnings.iter().map(String::as_str).filter(|w| *w != crate::io::DECRYPTED_NOTICE).collect();
    if !shown.is_empty() {
        let mut message = shown.iter().take(5).copied().collect::<Vec<_>>().join("\n\n");
        if shown.len() > 5 {
            message.push_str(&format!("\n\n{} additional import warnings.", shown.len() - 5));
        }
        s.ui_requests.push(crate::UiRequest::Message(message));
    }
    let d = s.doc()?;
    Ok(
        json!({"index": i, "title": d.display_title(), "sheets": d.wb.sheets.iter().map(|s| s.name.clone()).collect::<Vec<_>>(), "warnings": warnings}),
    )
}

/// Whether two paths name one file, whatever their spelling (`./book.xlsx`, a symlink).
fn same_file(a: &str, b: &str) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

fn save(s: &mut Session, p: &Json) -> Result<Json> {
    // A workbook kept on the TuraOffice server saves there (`share.save`): a new version, never
    // over someone else's newer one.
    if str_param(p, "path").is_none()
        && let Some(uid) = s.active().map(|d| d.uid).filter(|uid| s.cloud.doc(*uid).is_some())
    {
        return crate::cloud::save(s, uid);
    }
    let server_doc = s.active().map(|d| d.uid).filter(|uid| s.cloud.doc(*uid).is_some());
    let path = match str_param(p, "path").map(str::to_string).or_else(|| s.active().and_then(|d| d.path.clone())) {
        Some(p) => p,
        None => {
            s.ui_requests.push(crate::UiRequest::Dialog("saveAs".into(), json!({"saveAs": false})));
            return ok();
        }
    };
    if s.active().and_then(|d| d.read_only_source.as_deref()).is_some_and(|src| same_file(src, &path)) {
        return Err(bad("file.save", "is reserved by its author and open read-only. Save As to another file."));
    }
    // A PDF is a print of the sheet (Page Setup applies), not a copy of the workbook: the
    // document keeps its file and its unsaved changes.
    if std::path::Path::new(&path).extension().and_then(std::ffi::OsStr::to_str).is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        return super::print::export_pdf(s, &json!({"path": path}));
    }
    let d = s.doc_mut()?;
    // Relative paths to linked workbooks are rewritten for the new folder.
    let kind = save_kind(d, &path);
    let rebased = crate::io::source_dir(&path).and_then(|f| turaexcel_xlsx::rebase_links(&d.wb, &f));
    let wb = rebased.as_ref().unwrap_or(&d.wb);
    let (bytes, format_warnings) = match kind {
        Some(crate::io::FileKind::Ods) => crate::io::save_ods(wb)?,
        Some(kind) => (crate::io::save_bytes_as(wb, &path, kind)?, Vec::new()),
        None => (crate::io::save_bytes(wb, &path)?, Vec::new()),
    };
    let xlsx = kind.or_else(|| crate::io::FileKind::from_path(&path)) == Some(crate::io::FileKind::Xlsx);
    let bytes = if xlsx { protected(d, bytes)? } else { bytes };
    crate::io::write_file(&path, &bytes)?;
    // Only a field the user was not told about yet raises the notice: a known path is no proof,
    // since a Distinct Count added after an earlier save is still unreported.
    let distinct = distinct_count_fields(wb);
    let distinct_notice = kind == Some(crate::io::FileKind::Xlsx) && distinct.iter().any(|f| !d.distinct_disclosed.contains(f));
    if kind == Some(crate::io::FileKind::Xlsx) {
        d.distinct_disclosed = distinct;
    }
    // Only a full-fidelity format clears the dirty flag and becomes the document's file.
    if matches!(kind, Some(crate::io::FileKind::Xlsx | crate::io::FileKind::Json)) {
        // The new file is the workbook's own now, so `CELL("filename")` reports it (#1489). Set
        // before the `saved` snapshot, or the workbook would read as dirty the moment it was
        // saved; and only when it changes, so an ordinary Save does not clone the workbook.
        let file = crate::io::source_path(&path);
        if d.wb.source_path != file {
            std::sync::Arc::make_mut(&mut d.wb).source_path = file;
        }
        d.saved = d.wb.clone();
        d.path = Some(path.clone());
    }
    if distinct_notice {
        s.ui_requests.push(crate::UiRequest::Message(DISTINCT_COUNT_NOTICE.into()));
    }
    // Saved to this computer as a workbook: it stops being a server workbook and gives back its
    // edit lock (Save As to this computer, the way out of a conflict).
    if let Some(uid) = server_doc.filter(|_| matches!(kind, Some(crate::io::FileKind::Xlsx | crate::io::FileKind::Json))) {
        crate::cloud::detach(s, uid)?;
    }
    let mut r = json!({"path": path, "bytes": bytes.len()});
    if !format_warnings.is_empty() {
        r["warnings"] = json!(format_warnings);
    }
    Ok(r)
}

/// The format saving `d` at `path` writes: the document's own file keeps the format its content
/// had when opened; any other path goes by its extension.
fn save_kind(d: &DocState, path: &str) -> Option<crate::io::FileKind> {
    crate::io::FileKind::from_path(path).or(d.content_kind.filter(|_| d.path.as_deref() == Some(path)))
}

/// Shown when a workbook with a Distinct Count PivotTable value field is saved as .xlsx for the first time (#3336): the
/// file stores a plain Count that only TuraExcel's private marker turns back into Distinct Count.
const DISTINCT_COUNT_NOTICE: &str = "This workbook has a PivotTable with a Distinct Count value field. In the .xlsx file it is stored as a plain Count plus a marker that only TuraExcel reads, so Excel's Refresh turns it into a plain count.";

/// Every Distinct Count value field of the workbook, as (sheet, pivot, value) positions.
fn distinct_count_fields(wb: &turaexcel_model::Workbook) -> Vec<(usize, usize, usize)> {
    let mut fields = Vec::new();
    for (si, sheet) in wb.sheets.iter().enumerate() {
        for (pi, pt) in sheet.pivots.iter().enumerate() {
            for (vi, v) in pt.values.iter().enumerate() {
                if v.func == turaexcel_model::PivotFunc::DistinctCount {
                    fields.push((si, pi, vi));
                }
            }
        }
    }
    fields
}

fn save_as(s: &mut Session, p: &Json) -> Result<Json> {
    if str_param(p, "path").is_none() {
        s.ui_requests.push(crate::UiRequest::Dialog("saveAs".into(), json!({"saveAs": true})));
        return ok();
    }
    save(s, p)
}

fn save_bytes(s: &mut Session, p: &Json) -> Result<Json> {
    let fmt = str_param(p, "format").unwrap_or("xlsx");
    let d = s.doc()?;
    let name = format!("{}.{fmt}", std::path::Path::new(&d.display_title()).file_stem().and_then(|x| x.to_str()).unwrap_or("Book"));
    // The file name goes into a PivotChart's link to its PivotTable.
    let (bytes, warnings) = match fmt {
        "ods" => crate::io::save_ods(&d.wb)?,
        "xlsx" | "xlsm" | "xltx" | "xltm" => (protected(d, crate::io::save_bytes(&d.wb, &name)?)?, Vec::new()),
        "csv" | "txt" | "tsv" => encoded(p, "file.saveBytes", crate::io::save_bytes(&d.wb, &name)?)?,
        _ => (crate::io::save_bytes(&d.wb, &name)?, Vec::new()),
    };
    if fmt == "xlsx" && !distinct_count_fields(&d.wb).is_empty() {
        s.ui_requests.push(crate::UiRequest::Message(DISTINCT_COUNT_NOTICE.into()));
    }
    let mut r = json!({"name": name, "base64": crate::io::base64_encode(&bytes), "bytes": bytes.len()});
    if !warnings.is_empty() {
        r["warnings"] = json!(warnings);
    }
    Ok(r)
}

/// File › Close closes the active window; the workbook closes with its last window.
fn close(s: &mut Session, p: &Json) -> Result<Json> {
    if !bool_param(p, "document").unwrap_or(false)
        && let Some(id) = s.active_window()
        && let Some(doc) = s.window(id).map(|w| w.doc_uid)
        && s.windows().iter().filter(|w| w.doc_uid == doc).count() > 1
    {
        s.close_window(id);
        return Ok(json!({"closed": true, "document": false}));
    }
    let force = bool_param(p, "force").unwrap_or(false);
    let d = s.doc()?;
    if d.is_dirty() && !force {
        s.ui_requests.push(crate::UiRequest::Dialog("saveChanges".into(), json!({"title": d.display_title()})));
        return Ok(json!({"closed": false, "dirty": true}));
    }
    let i = s.active_index();
    s.close_document(i);
    Ok(json!({"closed": true}))
}

fn export(s: &mut Session, p: &Json, ext: &str) -> Result<Json> {
    let path = str_param(p, "path").ok_or_else(|| bad("file.export", "missing `path`"))?.to_string();
    let d = s.doc()?;
    let wb = (*d.wb).clone();
    if p.get("sheet").is_some() {
        wb.set_active_sheet(target_sheet(s, p)?);
    }
    let target = if path.ends_with(&format!(".{ext}")) { path.clone() } else { format!("{path}.{ext}") };
    let bytes = if ext == "csv" && bool_param(p, "values").unwrap_or(false) {
        crate::io::csv_values_bytes(&wb)?
    } else {
        crate::io::save_bytes(&wb, &target)?
    };
    let (bytes, warnings) = encoded(p, "file.export", bytes)?;
    crate::io::write_file(&target, &bytes)?;
    let mut r = json!({"path": target, "bytes": bytes.len()});
    if !warnings.is_empty() {
        r["warnings"] = json!(warnings);
    }
    Ok(r)
}

/// Says what writing text in Windows-1252 lost.
const CODE_PAGE_LOSS: &str =
    "Some characters can't be written in Windows-1252 (CSV (Comma delimited)) and were saved as ?. Save as CSV UTF-8 to keep them.";

/// Text `bytes` (UTF-8) in the encoding `p` asks for, with what that lost.
fn encoded(p: &Json, id: &str, bytes: Vec<u8>) -> Result<(Vec<u8>, Vec<String>)> {
    match str_param(p, "encoding").map(str::to_ascii_lowercase).as_deref() {
        None | Some("utf-8" | "utf8") => Ok((bytes, Vec::new())),
        Some("windows-1252" | "cp1252" | "ansi") => {
            let (bytes, lost) = crate::io::windows_1252(&String::from_utf8_lossy(&bytes));
            Ok((bytes, if lost { vec![CODE_PAGE_LOSS.to_string()] } else { Vec::new() }))
        }
        Some(other) => Err(bad(id, format!("unknown encoding '{other}' (utf-8 or windows-1252)"))),
    }
}

fn properties(s: &mut Session, p: &Json) -> Result<Json> {
    edit(s, |cx| {
        let pr = &mut cx.wb.props;
        let mut fields = serde_json::Map::new();
        for (k, slot) in [
            ("title", &mut pr.title),
            ("subject", &mut pr.subject),
            ("author", &mut pr.author),
            ("company", &mut pr.company),
            ("keywords", &mut pr.keywords),
            ("description", &mut pr.description),
        ] {
            if let Some(v) = str_param(p, k) {
                *slot = v.to_string();
            }
            fields.insert(k.to_owned(), Json::String(slot.clone()));
        }
        Ok(Json::Object(fields))
    })
}

/// File › Options: reports the workbook-level settings and asks the interface to show its Options
/// page. Nothing changes here; every setting has its own command.
fn options(s: &mut Session, _: &Json) -> Result<Json> {
    s.ui_requests.push(crate::UiRequest::Dialog("options".into(), json!({})));
    let calculation = s.active().map(|d| {
        let c = &d.wb.calc;
        let mode = match c.mode {
            turaexcel_model::CalcMode::Automatic => "automatic",
            turaexcel_model::CalcMode::AutomaticExceptTables => "automaticExceptTables",
            turaexcel_model::CalcMode::Manual => "manual",
        };
        json!({"mode": mode, "iterative": c.iterative, "maxIterations": c.max_iterations, "maxChange": c.max_change, "precisionAsDisplayed": c.precision_as_displayed})
    });
    Ok(json!({"calculation": calculation}))
}

fn activate_window(s: &mut Session, p: &Json) -> Result<Json> {
    let id = match u32_param(p, "index").filter(|_| p.get("window").is_none_or(Json::is_null) && p.get("doc").is_none_or(Json::is_null)) {
        Some(i) => {
            let uid = s.documents().get(i as usize).map(|d| d.uid).ok_or_else(|| bad("window.activate", "no such window"))?;
            s.doc_window(uid).ok_or_else(|| bad("window.activate", "no such window"))?
        }
        None if p.get("window").is_none_or(Json::is_null) && p.get("doc").is_none_or(Json::is_null) => {
            return Err(bad("window.activate", "missing `window`"));
        }
        None => super::extra::window_param(s, "window.activate", p)?,
    };
    s.unhide_window(id);
    ok()
}

fn close_window(s: &mut Session, p: &Json) -> Result<Json> {
    let id = super::extra::window_param(s, "window.close", p)?;
    let doc = s.window(id).map(|w| w.doc_uid).unwrap_or_default();
    if s.windows().iter().filter(|w| w.doc_uid == doc).count() > 1 {
        s.close_window(id);
        return Ok(json!({"closed": true, "document": false}));
    }
    let force = bool_param(p, "force").unwrap_or(false);
    let d = s.documents().iter().find(|d| d.uid == doc).ok_or(crate::EngineError::NoDocument)?;
    if d.is_dirty() && !force {
        let title = d.display_title();
        s.activate_window(id);
        s.ui_requests.push(crate::UiRequest::Dialog("saveChanges".into(), json!({"title": title})));
        return Ok(json!({"closed": false, "dirty": true}));
    }
    s.close_window(id);
    Ok(json!({"closed": true, "document": true}))
}
