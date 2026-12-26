//! The file types every save picker offers: Save As (the Backstage page and the system dialog),
//! Save of a workbook with no file of its own, and Save falling back to a picker.

/// One Save As file type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveType {
    /// What the Backstage page keeps as the chosen type (`csvAnsi` and `csv` share `.csv`).
    pub id: &'static str,
    /// The file name extension, without the dot.
    pub ext: &'static str,
    /// The English label (a translation key).
    pub label: &'static str,
}

impl SaveType {
    const fn new(id: &'static str, ext: &'static str, label: &'static str) -> SaveType {
        SaveType { id, ext, label }
    }

    /// The type chosen as `id`.
    pub fn find(id: &str) -> Option<SaveType> {
        SAVE_TYPES.iter().chain([&NATIVE_WORKBOOK]).find(|t| t.id == id).copied()
    }

    /// A workbook type: saving it makes the file the workbook's own (`file.save`).
    pub fn is_workbook(self) -> bool {
        matches!(self.ext, "xlsx" | "xlsm" | "xltx" | "xltm" | "json")
    }

    /// The command that writes a copy of this type, with the params it needs besides `path`;
    /// `None` for the types `file.save` writes.
    pub fn export(self) -> Option<(&'static str, serde_json::Value)> {
        match self.id {
            "csv" => Some(("file.exportCsv", serde_json::json!({}))),
            "csvAnsi" => Some(("file.exportCsv", serde_json::json!({"encoding": "windows-1252"}))),
            "txt" => Some(("file.exportText", serde_json::json!({}))),
            "html" => Some(("file.exportHtml", serde_json::json!({}))),
            "pdf" => Some(("file.exportPdf", serde_json::json!({}))),
            _ => None,
        }
    }
}

/// The Save As types, in the order of Excel's list. No Excel 97-2003 (.xls) type: TuraExcel opens
/// those files but saves them as one of these.
pub const SAVE_TYPES: [SaveType; 10] = [
    SaveType::new("xlsx", "xlsx", "Excel Workbook (*.xlsx)"),
    SaveType::new("xlsm", "xlsm", "Excel Macro-Enabled Workbook (*.xlsm)"),
    SaveType::new("csv", "csv", "CSV UTF-8 (Comma delimited) (*.csv)"),
    SaveType::new("html", "html", "Web Page (*.html)"),
    SaveType::new("xltx", "xltx", "Excel Template (*.xltx)"),
    SaveType::new("xltm", "xltm", "Excel Macro-Enabled Template (*.xltm)"),
    SaveType::new("txt", "txt", "Text (Tab delimited) (*.txt)"),
    SaveType::new("csvAnsi", "csv", "CSV (Comma delimited) (*.csv)"),
    SaveType::new("pdf", "pdf", "PDF (*.pdf)"),
    SaveType::new("ods", "ods", "OpenDocument Spreadsheet (*.ods)"),
];

/// TuraExcel's own workbook, which the system dialog also offers (a save that would lose
/// something suggests it).
pub const NATIVE_WORKBOOK: SaveType = SaveType::new("json", "json", "TuraExcel Workbook (*.json)");

/// What a system Save dialog lists: every Save As type, then TuraExcel's own workbook, with
/// their labels in `lang`.
pub fn picker_types(lang: crate::i18n::Language) -> Vec<SaveType> {
    SAVE_TYPES.iter().copied().chain([NATIVE_WORKBOOK]).map(|t| SaveType { label: lang.tr(t.label), ..t }).collect()
}

/// The types for a system dialog suggesting `suggested`: its type first (the dialog shows the
/// first filter), the others after in their usual order. A name of no listed type suggests .xlsx.
pub fn ordered_for(suggested: &str, types: &[SaveType]) -> (String, Vec<SaveType>) {
    let path = std::path::Path::new(suggested);
    let stem = path.file_stem().and_then(std::ffi::OsStr::to_str).unwrap_or("Book1");
    let ext = path.extension().and_then(std::ffi::OsStr::to_str).map(str::to_ascii_lowercase);
    let ext = ext.filter(|e| types.iter().any(|t| t.ext == e)).unwrap_or_else(|| "xlsx".into());
    let first = types.iter().position(|t| t.ext == ext).unwrap_or(0);
    let mut ordered = types.to_vec();
    if first < ordered.len() {
        let t = ordered.remove(first);
        ordered.insert(0, t);
    }
    (format!("{stem}.{ext}"), ordered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_has_every_excel_type_but_xls() {
        let exts: Vec<&str> = SAVE_TYPES.iter().map(|t| t.ext).collect();
        for ext in ["xlsx", "xlsm", "xltx", "xltm", "ods", "csv", "txt", "pdf", "html"] {
            assert!(exts.contains(&ext), "{ext}");
        }
        assert!(!exts.contains(&"xls"));
        assert_eq!(SAVE_TYPES.iter().filter(|t| t.ext == "csv").count(), 2, "CSV UTF-8 and CSV (Comma delimited)");
        assert_eq!(SAVE_TYPES[0].ext, "xlsx", "the default");
    }

    #[test]
    fn the_suggested_type_comes_first() {
        let (name, types) = ordered_for("Book1.pdf", &picker_types(crate::i18n::Language::En));
        assert_eq!((name.as_str(), types[0].ext, types.len()), ("Book1.pdf", "pdf", 11));
        let (name, types) = ordered_for("Book1", &picker_types(crate::i18n::Language::En));
        assert_eq!((name.as_str(), types[0].ext), ("Book1.xlsx", "xlsx"));
        let (name, _) = ordered_for("Old.xls", &picker_types(crate::i18n::Language::En));
        assert_eq!(name, "Old.xlsx", "an .xls is saved as .xlsx");
    }
}
