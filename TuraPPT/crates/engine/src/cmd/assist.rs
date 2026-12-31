//! The AI assistant (`crate::assist`, `docs/ai-assistant.md`): ask, improve, paraphrase,
//! summarize and translate text; draft a slide, speaker notes or minutes of meeting. Requests go
//! with the person's own ChatGPT sign-in (prepared by the TuraOffice server, sent from this
//! computer) or, when the administrator allows it, through the server with an API key saved on the
//! website. Nothing is sent before the person agreed to the server's data notice (`assist.consent`).
//!
//! Running a request changes nothing in the presentation; its answer is put in with the commands
//! that apply it (`assist.replace`, `assist.insert`, `assist.draftSlide`, `slide.notes`,
//! `mom.slides`), each one undo step.

use serde_json::{Value, json};
use turappt_account::assist::{AssistRequest, known_action, known_choice};
use turappt_model::LayoutType;

use super::{CommandSpec, always, bad, bool_param, cmd, has_doc, has_slide, str_param, usize_param};
use crate::assist::{Finished, MAX_CONTEXT_CHARS, cut, deck_text, error_json, outline, selected_text, slide_text};
use crate::minutes::{self, Minutes};
use crate::{EngineError, Result, Session};

/// What `draftSlide` asks for.
const DRAFT_INSTRUCTION: &str = "Draft one presentation slide about the request below. Reply with the slide title on the first line as a markdown \
heading, then 3 to 6 short bullet points, one per line starting with \"- \" (indent sub-points by two spaces). No other text.";
/// What `speakerNotes` asks for.
const NOTES_INSTRUCTION: &str = "Write speaker notes for this slide: what the presenter should say, in short plain sentences, about one minute of speech. No headings, no bullet symbols.";
/// What `summarizeSlide` and `summarizeDeck` ask for.
const SUMMARY_INSTRUCTION: &str = "Summarize the slide content below in a few short bullet points.";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            query "assist.status",
            "AI Assistant Status",
            [],
            None,
            "{refresh?: bool} → {known, enabled?, disabledReason?, modes?: [chatgpt_signin|api_key], providers?, preferred?, ownKeys?, orgKey?, hasKey?, consent?: {given, version, at}, noticeVersion?, notice?, noticeChanged, error?: {kind, message, detail?}, provider, choice, chatgpt: {available, signedIn, email, planUsage, models: [{slug, displayName}], model, welcomePending, signingIn, signedOutRevoked?, error?}, running?: {job, action}, result?} (refresh asks the server again; in the window the answer comes with assist.poll)",
            always,
            status
        ),
        cmd!(
            noundo "assist.run",
            "Run AI Assistant",
            [],
            None,
            "{action?: ask|improve|paraphrase|shorten|expand|formal|simple|fluent|summarize|translate|continue|mom|explain, task?: draftSlide|speakerNotes|summarizeSlide|summarizeDeck|mom|generateSlides|designIdeas|rewriteDiagram, text?, source?: selection|slide|deck|none, slide?, instruction?, provider?: chatgpt|claude|openai, language?, followUp?: bool} → {job, action, ok, text, provider, model, truncated} | {started: job} in the window (assist.poll gives the answer) (text defaults to the source: the selected text, else the selected shapes' text)",
            always,
            run
        ),
        cmd!(
            query "assist.poll",
            "AI Assistant Answer",
            [],
            None,
            "{} → {running?: {job, action}, result?: {job, action, ok, text?, provider?, model?, truncated?, error?: {kind, message}}, status?}",
            always,
            poll
        ),
        cmd!(noundo "assist.cancel", "Cancel AI Request", [], None, "{} → {cancelled} (its answer is dropped when it comes)", always, cancel),
        cmd!(
            query "assist.context",
            "Selected and Slide Text",
            [],
            None,
            "{slide?: index (default the current slide)} → {slide, slides, selection: text or null, slideText, notes} (the selected text, else the selected shapes' text; the slide's title, text boxes and speaker notes; nothing is changed or sent)",
            has_doc,
            context
        ),
        cmd!(query "assist.chat", "AI Chat", [], None, "{} → [{role: user|assistant, content}]", always, chat),
        cmd!(noundo "assist.clearChat", "New AI Chat", [], None, "{} → {cleared}", always, clear_chat),
        cmd!(
            noundo "assist.consent",
            "AI Data Notice Consent",
            [],
            None,
            "{accept?: bool (default true; false withdraws)} → status (agrees to the notice version the server showed; the server keeps it. In the window {started: true} and the status comes with assist.poll)",
            always,
            consent
        ),
        cmd!(noundo "assist.acceptNotice", "Accept AI Data Notice", [], None, "{accept?: bool} → like assist.consent (older name)", always, consent),
        cmd!(
            noundo "assist.provider",
            "AI Provider",
            [],
            None,
            "{value: chatgpt|claude|openai|\"\"} → {provider} (chatgpt: your own ChatGPT sign-in; claude/openai: an API key on your account page; \"\": ChatGPT when allowed, else the website's choice)",
            always,
            provider
        ),
        cmd!(noundo "assist.setProvider", "Set AI Provider", [], None, "{value} → like assist.provider", always, provider),
        cmd!(
            noundo "assist.signIn",
            "Continue with ChatGPT",
            [],
            None,
            "{newAccount?: bool} → {started} | status (opens the system browser to sign in with your ChatGPT account; desktop only. The tokens stay on this computer)",
            always,
            sign_in
        ),
        cmd!(noundo "assist.signInCancel", "Cancel ChatGPT Sign-in", [], None, "{} → {cancelled}", always, sign_in_cancel),
        cmd!(
            noundo "assist.signOut",
            "Disconnect ChatGPT",
            [],
            None,
            "{} → {started} | status (ends the session at OpenAI and clears the tokens on this computer; chatgpt.signedOutRevoked says whether OpenAI confirmed it)",
            always,
            sign_out
        ),
        cmd!(query "assist.models", "ChatGPT Models", [], None, "{refresh?: bool} → {models: [{slug, displayName}], model}", always, models),
        cmd!(noundo "assist.setModel", "Set ChatGPT Model", [], None, "{model: slug (\"\": the first one listed)} → {model}", always, set_model),
        cmd!(noundo "assist.dismissWelcome", "Dismiss ChatGPT Plan Message", [], None, "{} → {dismissed} (the one-time \"You're using your ChatGPT plan\")", always, dismiss_welcome),
        cmd!(
            "assist.replace",
            "Replace with AI Text",
            [],
            None,
            "{text} → {replaced} (replaces the selected text, or the whole text of the shape being edited or selected; one undo step)",
            has_slide,
            replace
        ),
        cmd!(
            "assist.insert",
            "Insert AI Text",
            [],
            None,
            "{text} → {inserted} (a new paragraph after the selection's, else appended to the selected shape, else a new text box; one undo step)",
            has_slide,
            insert
        ),
        cmd!(
            "assist.draftSlide",
            "Draft Slide",
            [],
            None,
            "{text, newSlide?: bool} → {index, title, bullets} (the reply's title and bullets into the current slide when its title and body are empty, else a new Title and Content slide after it)",
            has_doc,
            draft_slide
        ),
        cmd!(
            "mom.slides",
            "Minutes of Meeting Slides",
            [],
            None,
            "{text, parse?: bool (default true: text is the assistant's minutes), title?, date?} → {first, slides, minutes} (title, Attendees, Agenda, Discussion points, Decisions, Action items table, Next steps after the current slide; parse false keeps the text, a transcript, in the Discussion slide's notes)",
            has_doc,
            mom_slides
        ),
    ]
}

fn finished_or_started(f: Option<Finished>) -> Result<Value> {
    match f {
        Some(f) => match &f.result {
            Ok(_) => Ok(f.json()),
            Err(e) => Err(EngineError::Other(e.to_string())),
        },
        None => Ok(json!({"started": true})),
    }
}

fn status_json(s: &Session) -> Value {
    let a = &s.assist;
    let mut v = json!({
        "known": a.status().is_some(),
        "provider": s.prefs.assist_provider,
        "choice": a.choice(&s.prefs.assist_provider),
        "noticeChanged": a.notice_changed(),
        "chatgpt": a.plan.json(&s.prefs.assist_model, s.prefs.assist_chatgpt_welcomed),
    });
    if let Some(st) = a.status() {
        v["enabled"] = json!(st.enabled);
        v["disabledReason"] = json!(st.disabled_reason);
        v["modes"] = json!(st.modes);
        v["providers"] = json!(st.providers);
        v["preferred"] = json!(st.preferred);
        v["ownKeys"] = json!(st.own_keys);
        v["orgKey"] = json!(st.org_key);
        v["hasKey"] = json!(st.has_key());
        v["consent"] = json!(st.consent);
        v["noticeVersion"] = json!(st.notice_version);
        v["notice"] = json!(st.notice);
    }
    if let Some(e) = a.status_error() {
        v["error"] = error_json(e);
    }
    if let Some(r) = a.running() {
        v["running"] = json!({"job": r.job, "action": r.action});
    }
    if let Some(f) = a.last() {
        v["result"] = f.json();
    }
    v
}

fn status(s: &mut Session, p: &Value) -> Result<Value> {
    s.assist.take_inbox();
    if bool_param(p, "refresh") == Some(true) {
        crate::assist::refresh_status(s);
    }
    Ok(status_json(s))
}

fn poll(s: &mut Session, _: &Value) -> Result<Value> {
    s.assist.take_inbox();
    let mut v = json!({});
    if let Some(r) = s.assist.running() {
        v["running"] = json!({"job": r.job, "action": r.action});
    }
    if let Some(f) = s.assist.last() {
        v["result"] = f.json();
    }
    v["status"] = status_json(s);
    Ok(v)
}

fn cancel(s: &mut Session, _: &Value) -> Result<Value> {
    s.assist.take_inbox();
    Ok(json!({"cancelled": s.assist.cancel()}))
}

/// `assist.context`: what an assistant outside the app reads before it edits: the selection's text
/// and one slide's text and notes.
fn context(s: &mut Session, p: &Value) -> Result<Value> {
    let st = s.doc()?;
    let i = usize_param(p, "slide").unwrap_or(st.selection.slide);
    let slide = st.doc.slides.get(i).ok_or_else(|| bad("assist.context", format!("no slide {i}")))?;
    Ok(json!({
        "slide": i,
        "slides": st.doc.slides.len(),
        "selection": selected_text(st),
        "slideText": slide_text(st, i).unwrap_or_default(),
        "notes": slide.notes_text(),
    }))
}

fn chat(s: &mut Session, _: &Value) -> Result<Value> {
    s.assist.take_inbox();
    Ok(json!(s.assist.chat()))
}

fn clear_chat(s: &mut Session, _: &Value) -> Result<Value> {
    s.assist.clear_chat();
    Ok(json!({"cleared": true}))
}

fn failed(e: &turappt_account::assist::AssistError) -> EngineError {
    EngineError::Other(e.to_string())
}

/// `{started: true}` in the window (the answer comes with assist.poll), else the status now.
fn started_or_status(s: &Session) -> Value {
    if s.assist.running_in_background() { json!({"started": true}) } else { status_json(s) }
}

fn consent(s: &mut Session, p: &Value) -> Result<Value> {
    let accept = bool_param(p, "accept").unwrap_or(true);
    crate::assist::consent(s, accept).map_err(|e| failed(&e))?;
    Ok(started_or_status(s))
}

fn provider(s: &mut Session, p: &Value) -> Result<Value> {
    let v = str_param(p, "value").ok_or_else(|| bad("assist.provider", "missing `value`"))?;
    if !v.is_empty() && !known_choice(v) {
        return Err(bad("assist.provider", "the provider is chatgpt, claude or openai"));
    }
    s.prefs.assist_provider = v.to_string();
    Ok(json!({"provider": v}))
}

fn sign_in(s: &mut Session, p: &Value) -> Result<Value> {
    s.assist.take_inbox();
    crate::assist_plan::sign_in(s, bool_param(p, "newAccount").unwrap_or(false)).map_err(|e| failed(&e))?;
    if let Some(e) = s.assist.plan.error().filter(|_| !s.assist.running_in_background()) {
        return Err(failed(e));
    }
    Ok(started_or_status(s))
}

fn sign_in_cancel(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({"cancelled": crate::assist_plan::cancel_sign_in(s)}))
}

fn sign_out(s: &mut Session, _: &Value) -> Result<Value> {
    s.assist.take_inbox();
    crate::assist_plan::sign_out(s).map_err(|e| failed(&e))?;
    Ok(started_or_status(s))
}

fn models_json(s: &Session) -> Value {
    let models: Vec<Value> = s.assist.plan.model_entries().into_iter().map(|(slug, name)| json!({"slug": slug, "displayName": name})).collect();
    json!({"models": models, "model": s.assist.plan.model(&s.prefs.assist_model)})
}

fn models(s: &mut Session, p: &Value) -> Result<Value> {
    s.assist.take_inbox();
    if bool_param(p, "refresh") == Some(true) {
        crate::assist_plan::refresh_models(s).map_err(|e| failed(&e))?;
        if let Some(e) = s.assist.plan.error().filter(|_| !s.assist.running_in_background()) {
            return Err(failed(e));
        }
    }
    Ok(models_json(s))
}

fn set_model(s: &mut Session, p: &Value) -> Result<Value> {
    let m = str_param(p, "model").ok_or_else(|| bad("assist.setModel", "missing `model`"))?.trim();
    let listed = s.assist.plan.model_entries();
    if !m.is_empty() && !listed.is_empty() && !listed.iter().any(|(slug, _)| slug == m) {
        return Err(bad("assist.setModel", "that model isn't in this ChatGPT account's list (assist.models)"));
    }
    s.prefs.assist_model = m.to_string();
    Ok(json!({"model": s.assist.plan.model(m)}))
}

fn dismiss_welcome(s: &mut Session, _: &Value) -> Result<Value> {
    s.prefs.assist_chatgpt_welcomed = true;
    Ok(json!({"dismissed": true}))
}

/// The action, instruction and source a task stands for.
/// `generateSlides`, `designIdeas` and `rewriteDiagram` list our diagram layouts and icons
/// (`assist_design.rs`); their answers are JSON for `assist.buildSlides`,
/// `assist.designIdeas` and `assist.rewriteDiagram`.
fn task(name: &str) -> Option<(&'static str, String, &'static str)> {
    Some(match name {
        "draftSlide" => ("ask", DRAFT_INSTRUCTION.to_string(), "none"),
        "speakerNotes" => ("ask", NOTES_INSTRUCTION.to_string(), "slide"),
        "summarizeSlide" => ("summarize", SUMMARY_INSTRUCTION.to_string(), "slide"),
        "summarizeDeck" => ("summarize", SUMMARY_INSTRUCTION.to_string(), "deck"),
        "mom" => ("mom", minutes::INSTRUCTION.to_string(), "selection"),
        "generateSlides" => ("ask", super::assist_design::generate_instruction(), "none"),
        "designIdeas" => ("ask", super::assist_design::ideas_instruction(), "slide"),
        "rewriteDiagram" => ("ask", super::assist_design::diagram_instruction(), "selection"),
        _ => return None,
    })
}

/// The text a source stands for.
fn source_text(s: &Session, source: &str, p: &Value) -> Result<String> {
    let st = || s.doc().map_err(|_| bad("assist.run", "no presentation open"));
    let text = match source {
        "none" => return Ok(String::new()),
        "selection" => selected_text(st()?),
        "slide" => {
            let st = st()?;
            slide_text(st, usize_param(p, "slide").unwrap_or(st.selection.slide)).filter(|t| !t.trim().is_empty())
        }
        "deck" => Some(deck_text(st()?)).filter(|t| !t.trim().is_empty()),
        _ => return Err(bad("assist.run", "the source is selection, slide, deck or none")),
    };
    text.ok_or_else(|| {
        bad(
            "assist.run",
            match source {
                "slide" => "the slide has no text",
                "deck" => "the presentation has no text",
                _ => "select some text or a shape with text first",
            },
        )
    })
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let (mut action, mut instruction, mut source) = (str_param(p, "action").unwrap_or("ask"), None, "selection");
    if let Some(t) = str_param(p, "task") {
        let (a, i, src) = task(t).ok_or_else(|| {
            bad(
                "assist.run",
                "the task is draftSlide, speakerNotes, summarizeSlide, summarizeDeck, mom, generateSlides, designIdeas or rewriteDiagram",
            )
        })?;
        (action, instruction, source) = (a, Some(i), src);
    }
    if !known_action(action) {
        return Err(bad("assist.run", format!("unknown action `{action}`")));
    }
    if action == "ask" && str_param(p, "task").is_none() {
        source = "none";
    }
    let source = str_param(p, "source").unwrap_or(source);
    let own = str_param(p, "instruction").map(str::trim).filter(|i| !i.is_empty());
    if str_param(p, "task") == Some("generateSlides") && own.is_none() && str_param(p, "text").is_none_or(|t| t.trim().is_empty()) {
        return Err(bad("assist.run", "type what the slides are about, or paste an outline, first"));
    }
    instruction = match (instruction, own) {
        (Some(base), Some(own)) => Some(format!("{base}\n\nRequest: {own}")),
        (base, own) => base.or(own.map(str::to_string)),
    };
    let text = match str_param(p, "text") {
        Some(t) => t.to_string(),
        None => source_text(s, source, p)?,
    };
    if text.trim().is_empty() && instruction.is_none() {
        return Err(bad("assist.run", "type a question or select some text first"));
    }
    let mut request = AssistRequest::new(action, &cut(&text, MAX_CONTEXT_CHARS * 2));
    request.instruction = instruction;
    let chosen = str_param(p, "provider").filter(|v| known_choice(v)).unwrap_or(&s.prefs.assist_provider);
    // Empty: decided once the server's status is known (ChatGPT when allowed).
    request.provider = known_choice(chosen).then(|| chosen.to_string());
    request.language = str_param(p, "language").filter(|l| turappt_account::grammar::check_language(l) && *l != "auto").map(str::to_string);
    let follow_up = bool_param(p, "followUp").unwrap_or(false);
    let started = crate::assist::start(s, request, follow_up).map_err(|e| EngineError::Other(e.to_string()))?;
    finished_or_started(started)
}

fn text_param<'a>(p: &'a Value, cmd: &str) -> Result<&'a str> {
    str_param(p, "text").filter(|t| !t.trim().is_empty()).ok_or_else(|| bad(cmd, "missing `text`"))
}

/// The one shape a shape-level action works on: the selected one with text.
fn target_shape(s: &Session) -> Option<(u64, bool)> {
    let st = s.active()?;
    let sh = st.selected_shapes().into_iter().find(|sh| sh.text.is_some() && !sh.locked)?;
    Some((u64::from(sh.id.0), sh.text.as_ref().is_some_and(|t| t.paragraphs.iter().any(|p| !p.text().is_empty()))))
}

fn replace(s: &mut Session, p: &Value) -> Result<Value> {
    let text = text_param(p, "assist.replace")?.trim_end().to_string();
    let editing = s.active().and_then(|st| st.selection.text.clone());
    if let Some(t) = editing {
        if !t.is_range() {
            s.execute("text.selectAll", &json!({}))?;
        }
        s.execute("text.insert", &json!({"text": text}))?;
        return Ok(json!({"replaced": true}));
    }
    let (id, _) = target_shape(s).ok_or_else(|| bad("assist.replace", "select text or a shape with text first"))?;
    s.execute("text.set", &json!({"id": id, "text": text}))?;
    Ok(json!({"replaced": true}))
}

fn insert(s: &mut Session, p: &Value) -> Result<Value> {
    let text = text_param(p, "assist.insert")?.trim_end().to_string();
    let editing = s.active().and_then(|st| st.selection.text.clone());
    if let Some(t) = editing {
        let (_, (para, _)) = t.ordered();
        let len =
            s.active().and_then(|st| crate::cmd::text::body_of(st, &t)).and_then(|b| b.paragraphs.get(para)).map_or(0, |p| p.text().chars().count());
        s.execute("text.select", &json!({"anchor": [para, len], "caret": [para, len]}))?;
        s.execute("text.insert", &json!({"text": format!("\n{text}")}))?;
        return Ok(json!({"inserted": true}));
    }
    if let Some((id, has_text)) = target_shape(s) {
        let old = s.execute("text.get", &json!({"id": id}))?["text"].as_str().unwrap_or_default().to_string();
        let joined = if has_text { format!("{old}\n{text}") } else { text };
        s.execute("text.set", &json!({"id": id, "text": joined}))?;
        return Ok(json!({"inserted": true}));
    }
    let size = s.doc()?.doc.slide_size;
    let rect = [size.width * 0.1, size.height * 0.25, size.width * 0.8, size.height * 0.5];
    let id = s.execute("insert.textBox", &json!({"rect": rect, "text": text}))?["id"].clone();
    Ok(json!({"inserted": true, "id": id}))
}

/// Whether slide `i`'s title and body placeholders are both empty (a fresh slide to fill).
fn slide_is_blank(s: &Session, i: usize) -> bool {
    let Some(slide) = s.active().and_then(|st| st.doc.slides.get(i)) else { return false };
    let empty = |sh: &turappt_model::Shape| sh.text.as_ref().is_none_or(|t| t.paragraphs.iter().all(|p| p.text().trim().is_empty()));
    let has_title = slide.shapes.iter().any(|sh| sh.ph_type().is_some_and(|k| k.is_title()));
    has_title && slide.shapes.iter().all(|sh| sh.ph.is_none() || empty(sh)) && slide.shapes.iter().all(|sh| sh.ph.is_some())
}

/// A layout keyword `slide.new` knows, by kind.
fn layout_name(kind: LayoutType) -> &'static str {
    match kind {
        LayoutType::Title => "title",
        LayoutType::TitleOnly => "titleOnly",
        _ => "titleAndContent",
    }
}

fn draft_slide(s: &mut Session, p: &Value) -> Result<Value> {
    let reply = text_param(p, "assist.draftSlide")?;
    let o = outline(reply);
    if o.title.is_empty() && o.bullets.is_empty() {
        return Err(bad("assist.draftSlide", "the answer has no slide text"));
    }
    let current = s.doc()?.selection.slide;
    let reuse = !bool_param(p, "newSlide").unwrap_or(false) && !s.doc()?.doc.slides.is_empty() && slide_is_blank(s, current);
    let index = if reuse {
        s.execute("slide.delete", &json!({"index": current}))?;
        let at = current;
        s.execute("slide.new", &json!({"layout": "titleAndContent", "at": at, "title": o.title, "body": o.body()}))?["index"].as_u64().unwrap_or(0)
    } else {
        s.execute("slide.new", &json!({"layout": "titleAndContent", "title": o.title, "body": o.body()}))?["index"].as_u64().unwrap_or(0)
    };
    Ok(json!({"index": index, "title": o.title, "bullets": o.bullets.len()}))
}

/// Up to this many bullets go on one slide; more continue on the next.
const PER_SLIDE: usize = 8;

/// Adds a Title and Content slide (more when there are many items) after the current one.
fn list_slides(s: &mut Session, title: &str, items: &[String], empty: &str, notes: Option<&str>) -> Result<Vec<u64>> {
    let mut out = Vec::new();
    let chunks: Vec<&[String]> = if items.is_empty() { vec![&[]] } else { items.chunks(PER_SLIDE).collect() };
    for (n, chunk) in chunks.iter().enumerate() {
        let heading = if n == 0 { title.to_string() } else { format!("{title} (cont.)") };
        let body = if chunk.is_empty() { empty.to_string() } else { chunk.join("\n") };
        let v = s.execute("slide.new", &json!({"layout": layout_name(LayoutType::TitleAndContent), "title": heading, "body": body}))?;
        let index = v["index"].as_u64().unwrap_or(0);
        if n == 0
            && let Some(notes) = notes
        {
            s.execute("slide.notes", &json!({"index": index, "text": notes}))?;
        }
        out.push(index);
    }
    Ok(out)
}

/// The Action items slide: a title and a table Action / Owner / Due.
fn actions_slide(s: &mut Session, m: &Minutes) -> Result<u64> {
    let v = s.execute("slide.new", &json!({"layout": layout_name(LayoutType::TitleOnly), "title": "Action items"}))?;
    let index = v["index"].as_u64().unwrap_or(0);
    let mut data = vec![vec!["Action".to_string(), "Owner".to_string(), "Due".to_string()]];
    data.extend(m.actions.iter().take(30).map(|a| vec![a.action.clone(), a.owner.clone(), a.due.clone()]));
    if data.len() == 1 {
        data.push(vec![String::new(); 3]);
    }
    let size = s.doc()?.doc.slide_size;
    let row = (size.height * 0.6 / data.len() as f64).clamp(18.0, 40.0);
    let rect = [size.width * 0.06, size.height * 0.24, size.width * 0.88, row * data.len() as f64];
    s.execute("insert.table", &json!({"rows": data.len(), "cols": 3, "rect": rect, "data": data}))?;
    Ok(index)
}

fn mom_slides(s: &mut Session, p: &Value) -> Result<Value> {
    let text = text_param(p, "mom.slides")?;
    let parse = bool_param(p, "parse").unwrap_or(true);
    let mut m = if parse { minutes::parse(text) } else { Minutes::default() };
    if parse && m.is_empty() {
        return Err(bad("mom.slides", "the minutes have no sections"));
    }
    if let Some(t) = str_param(p, "title").filter(|t| !t.trim().is_empty()) {
        m.title = t.trim().to_string();
    }
    if let Some(d) = str_param(p, "date").filter(|d| !d.trim().is_empty()) {
        m.date = d.trim().to_string();
    }
    let title = if m.title.is_empty() { "Minutes of meeting".to_string() } else { m.title.clone() };
    let first =
        s.execute("slide.new", &json!({"layout": layout_name(LayoutType::Title), "title": title, "body": m.date}))?["index"].as_u64().unwrap_or(0);
    let mut slides = vec![first];
    let transcript = (!parse).then(|| cut(text, MAX_CONTEXT_CHARS * 4));
    let none = if parse { "None recorded" } else { "" };
    slides.extend(list_slides(s, "Attendees", &m.attendees, none, None)?);
    slides.extend(list_slides(s, "Agenda", &m.agenda, none, None)?);
    slides.extend(list_slides(s, "Discussion points", &m.discussion, none, transcript.as_deref())?);
    slides.extend(list_slides(s, "Decisions", &m.decisions, none, None)?);
    slides.push(actions_slide(s, &m)?);
    slides.extend(list_slides(s, "Next steps", &m.next_steps, none, None)?);
    s.execute("slide.go", &json!({"index": first}))?;
    let actions: Vec<Value> = m.actions.iter().map(|a| json!({"action": a.action, "owner": a.owner, "due": a.due})).collect();
    Ok(json!({
        "first": first, "slides": slides.len(),
        "minutes": {"title": m.title, "date": m.date, "attendees": m.attendees, "agenda": m.agenda, "discussion": m.discussion,
                    "decisions": m.decisions, "actions": actions, "nextSteps": m.next_steps},
    }))
}

#[cfg(test)]
#[path = "assist_tests.rs"]
mod tests;
