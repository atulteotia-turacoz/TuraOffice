use super::common::menu_button;
use super::{WordApp, json};
use craft::behavior::IconId;
use craft::keymap::CommandRef;
use craft::menu::{RibbonGroup, RibbonRow};
use craft::ui::buttons::{Arrangement, Button, ToggleButton};
use craft::ui::contract::{Gap, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::Divider;
use craft::ui::layout_components::Stack;
use craft::ui::menu::MenuItem;

pub(super) fn references(row: &mut RibbonRow<'_>, app: &mut WordApp) {
    row.group(RibbonGroup::new("Table of Contents", crate::tl!("Table of Contents"), IconId::new("toc").into()), |ui| {
        menu_button(
            ui,
            Button::new(crate::tl!("Table of\nContents"))
                .icon(IconId::new("toc"))
                .tooltip(crate::tl!("Table of Contents"))
                .arrangement(Arrangement::Stacked),
            crate::tl!("Table of Contents"),
            Some("references.toc"),
            |ui, _| {
                for (label, params) in [
                    ("Automatic Table 1 (3 levels)", json!({"levels": 3})),
                    ("Automatic Table 2 (2 levels)", json!({"levels": 2, "title": "Table of Contents"})),
                ] {
                    MenuItem::command(CommandRef::with_params("references.toc", params)).label(crate::tl!(label)).show(ui);
                }
                Divider::horizontal().show(ui);
                MenuItem::command(CommandRef::with_params("ui.dialog", json!({"name": "toc"})))
                    .label(crate::tl!("Custom Table of Contents…"))
                    .show(ui);
                MenuItem::command(CommandRef::with_params("references.removeToc", json!({}))).label(crate::tl!("Remove Table of Contents")).show(ui);
            },
        );
        Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
            menu_button(
                ui,
                Button::new(crate::tl!("Add Text")).icon(IconId::new("addText")).tooltip(crate::tl!("Add Text")),
                crate::tl!("Add Text"),
                Some("references.addText"),
                |ui, _| {
                    MenuItem::command(CommandRef::with_params("references.addText", json!({"level": 0})))
                        .label(crate::tl!("Do Not Show in TOC"))
                        .show(ui);
                    for l in 1..=3u64 {
                        let label = format!("Level {l}");
                        MenuItem::command(CommandRef::with_params("references.addText", json!({"level": l})))
                            .label(crate::tl!(&label).to_string())
                            .show(ui);
                    }
                },
            );
            Button::command(CommandRef::with_params("references.updateToc", json!({})))
                .label(crate::tl!("Update Table"))
                .icon(IconId::new("updateTable"))
                .show(ui);
        });
    });
    row.group(RibbonGroup::new("Footnotes", crate::tl!("Footnotes"), crate::icons::spec("footnote")).launcher("references.noteOptions"), |ui| {
        Button::command(CommandRef::with_params("references.footnote", json!({})))
            .label(crate::tl!("Insert\nFootnote"))
            .icon(crate::icons::spec("footnote"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
            for (key, label, id) in [
                ("endnote", "Insert Endnote", "references.endnote"),
                ("nextFootnote", "Next Footnote", "references.nextFootnote"),
                ("showNotes", "Show Notes", "references.notes"),
            ] {
                Button::command(CommandRef::with_params(id, json!({}))).label(crate::tl!(label)).icon(crate::icons::spec(key)).show(ui);
            }
        });
    });
    row.group(RibbonGroup::new("Research", crate::tl!("Research"), IconId::new("researcher").into()), |ui| {
        Button::command(CommandRef::with_params("references.researcher", json!({})))
            .label(crate::tl!("Researcher"))
            .icon(IconId::new("researcher"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
    row.group(RibbonGroup::new("Citations & Bibliography", crate::tl!("Citations & Bibliography"), crate::icons::spec("citation")), |ui| {
        // The document's sources to cite, then a new one (Create Source, #402).
        menu_button(
            ui,
            Button::new(crate::tl!("Insert\nCitation"))
                .icon(crate::icons::spec("citation"))
                .tooltip(crate::tl!("Insert Citation"))
                .arrangement(Arrangement::Stacked),
            crate::tl!("Insert Citation"),
            Some("references.citation"),
            |ui, _| {
                for s in &app.session.doc.sources {
                    let label = format!("{} — {}", s.author, s.title);
                    MenuItem::command(CommandRef::with_params("references.citation", json!({"tag": s.tag}))).label(label).show(ui);
                }
                if !app.session.doc.sources.is_empty() {
                    Divider::horizontal().show(ui);
                }
                MenuItem::command(CommandRef::with_params("ui.dialog", json!({"name": "createSource"})))
                    .label(crate::tl!("Add New Source…"))
                    .show(ui);
            },
        );
        let current = app.session.bib_style.clone();
        Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
            Button::command(CommandRef::with_params("references.sources", json!({})))
                .label(crate::tl!("Manage Sources"))
                .icon(IconId::new("sources"))
                .show(ui);
            let label = crate::i18n::fmt(crate::tl!("Style: {style}"), &[("style", &current)]);
            menu_button(
                ui,
                Button::new(label).icon(crate::icons::spec("styles")).tooltip(crate::tl!("Citation Style")),
                crate::tl!("Citation Style"),
                Some("references.citationStyle"),
                |ui, _| {
                    for st in &turaword_engine::cmd::citations::STYLES {
                        MenuItem::command(CommandRef::with_params("references.citationStyle", json!({"style": st.name})))
                            .label(crate::tl!(st.name))
                            .radio_mark(st.name == current)
                            .show(ui);
                    }
                },
            );
            Button::command(CommandRef::with_params("references.bibliography", json!({})))
                .label(crate::tl!("Bibliography"))
                .icon(IconId::new("bibliography"))
                .show(ui);
        });
    });
    row.group(RibbonGroup::new("Captions", crate::tl!("Captions"), IconId::new("caption").into()), |ui| {
        Button::command(CommandRef::with_params("references.caption", json!({})))
            .label(crate::tl!("Insert\nCaption"))
            .icon(IconId::new("caption"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
            for (key, label, tip, id) in [
                ("tableOfFigures", "Insert Table of Figures", "Insert Table of Figures", "references.tableOfFigures"),
                ("update", "Update Table", "Update Table of Figures", "references.updateFigures"),
                ("crossRef", "Cross-reference", "Cross-reference", "insert.crossReference"),
            ] {
                Button::command(CommandRef::with_params(id, json!({})))
                    .label(crate::tl!(label))
                    .icon(crate::icons::spec(key))
                    .tooltip(crate::tl!(tip))
                    .show(ui);
            }
        });
    });
    row.group(RibbonGroup::new("Index", crate::tl!("Index"), crate::icons::spec("index")), |ui| {
        Button::command(CommandRef::with_params("references.markEntry", json!({})))
            .label(crate::tl!("Mark\nEntry"))
            .icon(crate::icons::spec("markEntry"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
            for (key, label, id) in [("index", "Insert Index", "references.index"), ("update", "Update Index", "references.updateIndex")] {
                Button::command(CommandRef::with_params(id, json!({}))).label(crate::tl!(label)).icon(crate::icons::spec(key)).show(ui);
            }
        });
    });
    row.group(RibbonGroup::new("Table of Authorities", crate::tl!("Table of Authorities"), crate::icons::spec("tableOfAuthorities")), |ui| {
        Button::command(CommandRef::with_params("references.markCitation", json!({})))
            .label(crate::tl!("Mark\nCitation"))
            .icon(crate::icons::spec("markCitation"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
            for (key, label, id) in [
                ("tableOfAuthorities", "Insert Table of Authorities", "references.tableOfAuthorities"),
                ("update", "Update Table", "references.updateAuthorities"),
            ] {
                Button::command(CommandRef::with_params(id, json!({}))).label(crate::tl!(label)).icon(crate::icons::spec(key)).show(ui);
            }
        });
    });
}

/// The Citations tab: its Provider menu picks the citation provider, and the groups follow it.
/// Zotero (`docs/zotero.md`): the Zotero desktop app does the work in its own window. EndNote
/// (`docs/endnote.md`): TuraWord works with EndNote's citation fields itself, from the user's
/// imported library and the references the document carries.
pub(super) fn zotero(row: &mut RibbonRow<'_>, app: &mut WordApp) {
    let big = |ui: &mut egui::Ui, key: &'static str, label: &'static str, id: &'static str| {
        Button::command(CommandRef::with_params(id, json!({})))
            .label(crate::tl!(label))
            .icon(crate::icons::spec(key))
            .arrangement(Arrangement::Stacked)
            .show(ui);
    };
    let endnote = app.ui.citation_provider == "endnote";
    row.group(RibbonGroup::new("Provider", crate::tl!("Provider"), crate::icons::spec("citation")), |ui| {
        menu_button(
            ui,
            Button::new(crate::tl!("Provider")).icon(crate::icons::spec("citation")).tooltip(crate::tl!("Citation Provider")),
            crate::tl!("Citation Provider"),
            Some("ui.citations.provider"),
            |ui, _| {
                MenuItem::command(CommandRef::with_params("ui.citations.provider", json!({"value": "zotero"})))
                    .label(crate::tl!("Zotero"))
                    .radio_mark(!endnote)
                    .show(ui);
                // Our own citing, from a library file (EndNote's .enl), exports or the document's references.
                MenuItem::command(CommandRef::with_params("ui.citations.provider", json!({"value": "endnote"})))
                    .label(crate::tl!("Reference Library (EndNote library files)"))
                    .radio_mark(endnote)
                    .show(ui);
            },
        );
    });
    if endnote {
        endnote_groups(row, app);
        return;
    }
    row.group(RibbonGroup::new("Citations", crate::tl!("Citations"), crate::icons::spec("citation")), |ui| {
        big(ui, "citation", "Add/Edit\nCitation", "ui.zotero.addEditCitation");
        big(ui, "addNote", "Add\nNote", "ui.zotero.addNote");
        big(ui, "pastCitation", "Move Past\nCitation", "caret.pastCitation");
    });
    row.group(RibbonGroup::new("Bibliography", crate::tl!("Bibliography"), IconId::new("bibliography").into()), |ui| {
        big(ui, "bibliography", "Add/Edit\nBibliography", "ui.zotero.addEditBibliography");
    });
    row.group(RibbonGroup::new("Document", crate::tl!("Document"), IconId::new("docPrefs").into()), |ui| {
        big(ui, "update", "Refresh", "ui.zotero.refresh");
        big(ui, "docPrefs", "Document\nPreferences", "ui.zotero.setDocPrefs");
        big(ui, "unlinkCitations", "Unlink\nCitations", "ui.zotero.removeCodes");
    });
}

/// The Citations tab with EndNote as the provider: the buttons of EndNote's own word-processor
/// tab, each running an `endnote.*` command (a command given no settings opens its dialog).
fn endnote_groups(row: &mut RibbonRow<'_>, app: &mut WordApp) {
    let lay = turaword_engine::cmd::endnote::layout(&app.session.doc);
    row.group(RibbonGroup::new("EndNote Citations", crate::tl!("Citations"), crate::icons::spec("citation")), |ui| {
        Button::command(CommandRef::with_params("endnote.insertCitation", json!({})))
            .label(crate::tl!("Insert\nCitation"))
            .icon(crate::icons::spec("citation"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
            for (key, label, id) in [
                ("editor", "Edit & Manage Citation(s)", "endnote.editCitation"),
                ("sources", "Reference Library", "ui.endnote.library"),
                ("pastCitation", "Move Past Citation", "caret.pastCitation"),
            ] {
                Button::command(CommandRef::with_params(id, json!({}))).label(crate::tl!(label)).icon(crate::icons::spec(key)).show(ui);
            }
        });
    });
    row.group(RibbonGroup::new("EndNote Bibliography", crate::tl!("Bibliography"), IconId::new("bibliography").into()), |ui| {
        Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
            menu_button(
                ui,
                Button::new(crate::tl!(turaword_reflib::style::find(&lay.style).unwrap_or_else(turaword_reflib::style::default_style).name))
                    .icon(crate::icons::spec("styles"))
                    .tooltip(crate::tl!("Citation Style")),
                crate::tl!("Citation Style"),
                Some("endnote.style"),
                |ui, _| {
                    for st in turaword_reflib::style::STYLES.iter() {
                        MenuItem::command(CommandRef::with_params("endnote.style", json!({"style": st.name})))
                            .label(crate::tl!(st.name))
                            .radio_mark(lay.style == st.name)
                            .show(ui);
                    }
                },
            );
            Button::command(CommandRef::with_params("endnote.update", json!({})))
                .label(crate::tl!("Update Citations and Bibliography"))
                .icon(crate::icons::spec("update"))
                .show(ui);
            menu_button(
                ui,
                Button::new(crate::tl!("Convert Citations and Bibliography")).icon(crate::icons::spec("unlinkCitations")),
                crate::tl!("Convert Citations and Bibliography"),
                Some("endnote.unformat"),
                |ui, _| {
                    MenuItem::command(CommandRef::with_params("endnote.unformat", json!({})))
                        .label(crate::tl!("Convert to Unformatted Citations"))
                        .show(ui);
                    MenuItem::command(CommandRef::with_params("endnote.plainText", json!({}))).label(crate::tl!("Convert to Plain Text")).show(ui);
                },
            );
        });
        Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
            Button::command(CommandRef::with_params("endnote.bibliographyLayout", json!({})))
                .label(crate::tl!("Configure Bibliography"))
                .icon(crate::icons::spec("bibliography"))
                .show(ui);
            let label = if lay.instant { crate::tl!("Instant Formatting is On") } else { crate::tl!("Instant Formatting is Off") };
            ToggleButton::command(CommandRef::with_params("endnote.instantFormatting", json!({"on": !lay.instant})))
                .label(label)
                .icon(crate::icons::spec("update"))
                .selected(lay.instant)
                .show(ui);
        });
    });
    row.group(RibbonGroup::new("EndNote Tools", crate::tl!("Tools"), IconId::new("export").into()), |ui| {
        let linked = turaword_engine::cmd::endnote::linked_library(&app.session).map(|l| l.path.clone());
        let tip = match &linked {
            Some(path) => crate::i18n::fmt(crate::tl!("Linked to {path}; it is read again when it changes"), &[("path", path)]),
            None => crate::tl!("Open an EndNote library file (.enl) and keep its references in step").to_string(),
        };
        Button::command(CommandRef::with_params("ui.endnote.openLibrary", json!({})))
            .label(crate::tl!("Open\nLibrary"))
            .icon(crate::icons::spec("sources"))
            .tooltip(tip)
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Button::command(CommandRef::with_params("ui.endnote.importLibrary", json!({})))
            .label(crate::tl!("Import\nReferences"))
            .icon(crate::icons::spec("sources"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Button::command(CommandRef::with_params("ui.endnote.exportTraveling", json!({})))
            .label(crate::tl!("Export\nReferences"))
            .icon(crate::icons::spec("export"))
            .tooltip(crate::tl!("Save the references this document cites as an EndNote XML file"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
}
