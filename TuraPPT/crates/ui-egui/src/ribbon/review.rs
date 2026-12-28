use super::{Icon, SlideApp, json};
use craft::i18n::Word;
use craft::keymap::CommandRef;
use craft::menu::ribbon::{RibbonGroup, RibbonRow};
use craft::ui::buttons::{Arrangement, Button, SplitButton, SplitMenu, ToggleButton};
use craft::ui::contract::{Entry, Props as _, Show as _, ShowContainer as _, TooltipSpec};
use craft::ui::layout_components::Stack;
use craft::ui::runtime::commands;

/// Opens proofing, comparison and comment commands.
pub(crate) fn review(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    row.group(RibbonGroup::new("review.proofing", "Proofing", Icon::Spelling.id().into()), |ui| {
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "spelling"})))
            .icon(Icon::Spelling.id())
            .label(tl!("Spelling"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Button::command("review.thesaurusPane").icon(Icon::Thesaurus.id()).label(tl!("Thesaurus")).arrangement(Arrangement::Stacked).show(ui);
    });
    // Next to the spelling and grammar checks: the assistant's rewrites of the selected text.
    row.group(RibbonGroup::new("review.assistant", tl!("AI assistant"), Icon::DesignIdeas.id().into()), |ui| ai_group(app, ui));
    row.group(RibbonGroup::new("review.accessibility", "Accessibility", Icon::Accessibility.id().into()), |ui| {
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "accessibility"})))
            .icon(Icon::Accessibility.id())
            .label(crate::i18n::t_flat("Check Accessibility"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
    row.group(RibbonGroup::new("review.language", "Language", Icon::Language.id().into()), |ui| {
        Button::command(CommandRef::with_params("app.assist", json!({"action": "translate"})))
            .icon(Icon::Translate.id())
            .label(tl!("Translate"))
            .arrangement(Arrangement::Stacked)
            .tooltip(TooltipSpec::new(tl!("Translate the selected text with the AI assistant")))
            .show(ui);
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "language"})))
            .icon(Icon::Language.id())
            .label(tl!("Language"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
    row.group(RibbonGroup::new("review.compare", "Compare", Icon::Compare.id().into()), |ui| {
        Button::command("app.compareDialog").icon(Icon::Compare.id()).label(tl!("Compare")).arrangement(Arrangement::Stacked).show(ui);
        let comparing = commands::resolve(ui.ctx(), "review.endCompare").enabled;
        Button::command(CommandRef::with_params("review.accept", json!({"all": true})))
            .icon(Icon::Check.id())
            .label(crate::i18n::t_flat("Accept All"))
            .enabled(comparing)
            .arrangement(Arrangement::Stacked)
            .show(ui);
        if Button::command("review.endCompare").icon(Icon::Close.id()).label(tl!("End Review")).arrangement(Arrangement::Stacked).show(ui).clicked()
            && app.ui.pane.as_deref() == Some("revisions")
        {
            // The pane close follows End Review in the bound command's dispatch queue.
            let _ = commands::fire(ui.ctx(), CommandRef::with_params("view.pane", json!({"pane": null})), commands::FireSource::Pointer);
        }
    });
    row.group(RibbonGroup::new("review.comments", "Comments", Icon::ShowComments.id().into()), |ui| {
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "comment"})))
            .icon(Icon::NewComment.id())
            .label(tl!("New Comment"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Stack::new().show(ui, |ui, _| {
            let params = match app.ui.comment_focus {
                Some((slide, index)) if app.session.active().is_some_and(|d| d.selection.slide == slide) => json!({"slide": slide, "index": index}),
                _ => json!({}),
            };
            Button::command(CommandRef::with_params("comment.prev", params.clone())).icon(Icon::PrevComment.id()).label(tl!("Previous")).show(ui);
            Button::command(CommandRef::with_params("comment.next", params)).icon(Icon::NextComment.id()).label(tl!("Next")).show(ui);
        });
        Button::command("comment.delete").icon(Icon::DeleteComment.id()).label(tl!("Delete")).arrangement(Arrangement::Stacked).show(ui);
        ToggleButton::command(CommandRef::with_params("view.pane", json!({"pane": "comments", "toggle": true})))
            .icon(Icon::ShowComments.id())
            .label(crate::i18n::t_flat("Show Comments"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
}

/// The AI assistant's group: the pane, Improve, Paraphrase (with its modes) and Summarize on the
/// selected text. Each opens the AI Assistant pane with the answer to Replace or Insert.
pub(crate) fn ai_group(app: &mut SlideApp, ui: &mut egui::Ui) {
    Button::command("app.assist").icon(Icon::DesignIdeas.id()).label(tl!("Assistant")).arrangement(Arrangement::Stacked).show(ui);
    Stack::new().show(ui, |ui, _| {
        Button::command(CommandRef::with_params("app.assist", json!({"action": "improve"}))).icon(Icon::Spelling.id()).label(tl!("Improve")).show(ui);
        let entries: Vec<Entry<&str>> =
            crate::panels::assistant::PARAPHRASE.iter().map(|(action, label)| Entry::new(*action, Word::plain(tl!(label)))).collect();
        let picked = SplitButton::command(CommandRef::with_params("app.assist", json!({"action": "paraphrase"})), SplitMenu::Entries(&entries))
            .icon(Icon::ChangeCase.id())
            .label(tl!("Paraphrase"))
            .arrow_label(tl!("Paraphrase modes"))
            .show(ui);
        if let Some(action) = picked.chosen {
            let _ = app.run("app.assist", json!({"action": action}));
        }
        Button::command(CommandRef::with_params("app.assist", json!({"action": "summarize"})))
            .icon(Icon::Notes.id())
            .label(tl!("Summarize"))
            .show(ui);
    });
}
