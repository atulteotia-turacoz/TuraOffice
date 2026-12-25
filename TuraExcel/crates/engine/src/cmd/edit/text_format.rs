//! What new content does to the formatting of parts of a cell's old text (rich text).

use serde_json::{Value as Json, json};
use turaexcel_core::{CellRef, Value};
use turaexcel_model::{Cell, Workbook};

/// Whether an entry takes the place of what the cell held, or is that text edited in place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entry {
    Replaces,
    Edits,
}

/// The cells whose formatted words an edit made plain, for the command's result.
#[derive(Default)]
pub(crate) struct LostFormatting {
    cells: usize,
    first: Option<CellRef>,
}

impl LostFormatting {
    /// Gives `new`, about to be stored at `at`, the formatted words of the cell it replaces: all
    /// of them when the text is the same, those an edit in place left alone, otherwise none.
    pub(crate) fn carry(&mut self, wb: &Workbook, sheet: usize, at: CellRef, new: &mut Option<Cell>, entry: Entry) {
        let Some(old) = wb.sheet(sheet).and_then(|sh| sh.cell(at)).filter(|old| old.rich_text().is_some()) else { return };
        // Clearing a cell takes its formatted words along; nothing plain is left in their place.
        let Some(new) = new.as_mut().filter(|new| new.has_content()) else { return };
        let mut lost = true;
        if let (None, Value::Text(text), Some(rich)) = (&new.formula, &new.value, &old.rich) {
            if rich.describes(text) {
                new.rich = old.rich.clone();
                return;
            }
            if entry == Entry::Edits {
                let edited = rich.edited(text);
                new.rich = edited.rich.map(std::sync::Arc::new);
                lost = edited.lost;
            }
        }
        if lost {
            self.cells += 1;
            self.first.get_or_insert(at);
        }
    }

    /// Adds what was lost to a command's result, as `warnings`.
    pub(crate) fn report(&self, mut result: Json) -> Json {
        let (Some(first), Some(fields)) = (self.first, result.as_object_mut()) else { return result };
        let cells = if self.cells == 1 { first.a1() } else { format!("{} and {} more cells", first.a1(), self.cells - 1) };
        fields.insert("warnings".into(), json!([format!("Parts of the text in {cells} had formatting of their own. The new text doesn't have it.")]));
        result
    }
}
