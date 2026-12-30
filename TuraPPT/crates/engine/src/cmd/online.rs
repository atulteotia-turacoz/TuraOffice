//! Insert › Online Pictures and Online Icons: search openly licensed collections (Openverse,
//! Wikimedia Commons, Iconify) and insert a result with its credit (`crate::online`).

use serde_json::{Value, json};
use turappt_account::online::{self, Hit, Provider};
use turappt_model::text::{Paragraph, TextBody};

use super::{CommandSpec, always, bad, base64_decode, cmd, has_slide, str_param};
use crate::{EngineError, Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            query "online.status",
            "Online Resources",
            [],
            None,
            "{} → {enabled, reason?, setting, noticeSeen, providers: [{id, name, host}]}",
            always,
            status
        ),
        cmd!(
            noundo "online.acknowledge",
            "Acknowledge Online Notice",
            [],
            None,
            "{} — the person read that search words go to the named service; later searches don't ask again",
            always,
            acknowledge
        ),
        cmd!(
            query "online.search",
            "Search Online",
            [],
            None,
            "{provider: openverse|wikimedia|iconify, query} → {provider, results: [{title, creator, licence, licenceUrl, sourceUrl, thumbUrl, fileUrl, needsCredit, icon, attribution}]} (sends the words to that service; refused until online.acknowledge)",
            has_slide,
            search
        ),
        cmd!(
            "online.insert",
            "Insert Online Picture",
            ["Insert", "Images"],
            None,
            "{hit: a result of online.search, data?: base64 (else downloaded), credit?: notes|slide (default notes)} → {id, attribution} — the picture with the credit line in its alt text and the slide's notes; `slide` also puts it under the picture",
            has_slide,
            insert
        ),
    ]
}

fn status(s: &mut Session, _p: &Value) -> Result<Value> {
    let reason = crate::online::refusal(s);
    let providers: Vec<Value> = Provider::ALL.iter().map(|p| json!({"id": p.id(), "name": p.name(), "host": p.host()})).collect();
    Ok(json!({
        "enabled": reason.is_none(),
        "reason": reason,
        "setting": s.prefs.online_resources,
        "noticeSeen": s.prefs.online_notice_seen,
        "providers": providers,
    }))
}

fn acknowledge(s: &mut Session, _p: &Value) -> Result<Value> {
    s.prefs.online_notice_seen = true;
    Ok(json!({"noticeSeen": true}))
}

fn allowed(s: &Session, cmd: &str) -> Result<std::sync::Arc<dyn online::Fetch>> {
    if let Some(reason) = crate::online::refusal(s) {
        return Err(bad(cmd, reason));
    }
    if !s.prefs.online_notice_seen {
        return Err(bad(cmd, "the online notice has not been acknowledged (online.acknowledge)"));
    }
    s.online.fetch.clone().ok_or_else(|| bad(cmd, "online pictures and icons are not available here"))
}

fn hit_json(h: &Hit) -> Value {
    let mut v = serde_json::to_value(h).unwrap_or(Value::Null);
    if let Some(o) = v.as_object_mut() {
        o.insert("attribution".into(), json!(h.attribution()));
    }
    v
}

fn search(s: &mut Session, p: &Value) -> Result<Value> {
    let provider =
        str_param(p, "provider").and_then(Provider::from_id).ok_or_else(|| bad("online.search", "`provider` is openverse, wikimedia or iconify"))?;
    let query = str_param(p, "query").unwrap_or("");
    let fetch = allowed(s, "online.search")?;
    let hits = online::search(fetch.as_ref(), &s.online.bases, provider, query).map_err(|e| EngineError::Other(e.to_string()))?;
    Ok(json!({"provider": provider.id(), "results": hits.iter().map(hit_json).collect::<Vec<_>>()}))
}

/// The file name for `hit`'s picture: its title, cut short, with the file's extension.
fn file_name(hit: &Hit) -> String {
    let stem: String = hit.title.chars().filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-').take(40).collect();
    let stem = stem.trim();
    let ext = hit
        .file_url
        .rsplit('/')
        .next()
        .and_then(|last| last.rsplit_once('.'))
        .map(|(_, e)| e.to_lowercase())
        .filter(|e| e.len() <= 4 && e.chars().all(|c| c.is_ascii_alphanumeric()));
    format!("{}.{}", if stem.is_empty() { "online picture" } else { stem }, ext.unwrap_or_else(|| if hit.icon { "svg".into() } else { "png".into() }))
}

fn insert(s: &mut Session, p: &Value) -> Result<Value> {
    let hit: Hit =
        p.get("hit").cloned().and_then(|h| serde_json::from_value(h).ok()).ok_or_else(|| bad("online.insert", "missing or unreadable `hit`"))?;
    let credit = str_param(p, "credit").unwrap_or("notes");
    if !matches!(credit, "notes" | "slide") {
        return Err(bad("online.insert", format!("`credit` is `notes` or `slide`, not `{credit}`")));
    }
    let fetch = allowed(s, "online.insert")?;
    let bytes = match str_param(p, "data") {
        Some(d) => base64_decode(d).ok_or_else(|| bad("online.insert", "invalid base64 `data`"))?,
        None => online::download(fetch.as_ref(), &hit).map_err(|e| EngineError::Other(e.to_string()))?,
    };
    let attribution = hit.attribution();
    let size = s.doc()?.doc.slide_size;
    // An icon goes in at icon size; a picture as large as fits a third of the slide's height up to
    // its own size (insert.picture's fit), so it can be placed without shrinking it first.
    let mut params = json!({"data": super::base64_encode(&bytes), "name": file_name(&hit)});
    if hit.icon {
        let side = (size.height * 0.2).clamp(48.0, 144.0);
        params["rect"] = json!([(size.width - side) / 2.0, (size.height - side) / 2.0, side, side]);
    }
    let id = super::insert::picture_cmd(s, &params)?;
    let shape_id = turappt_model::ShapeId(
        id.get("id")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| bad("online.insert", "the picture was not inserted"))?,
    );
    let rect = s.doc()?.shape(shape_id).and_then(|sh| sh.xfrm);
    s.edit(|doc, sel| {
        let slide = sel.slide;
        let list = crate::shapes_mut(doc, sel).ok_or_else(|| bad("online.insert", "no slide"))?;
        if let Some(sh) = list.iter_mut().find(|x| x.id == shape_id) {
            sh.descr = format!("{} \u{2014} {attribution}", hit.title);
            sh.title = hit.title.clone();
        }
        if let Some(sl) = doc.slides.get_mut(slide) {
            let sl = std::sync::Arc::make_mut(sl);
            let line = format!("Credit: {attribution}");
            if sl.notes.is_empty() {
                sl.notes = TextBody::from_text(&line);
            } else {
                sl.notes.paragraphs.push(Paragraph::new(&line));
            }
        }
        Ok(())
    })?;
    if credit == "slide"
        && let Some(r) = rect
    {
        let caption = turappt_geom::Xfrm::new(r.x, (r.y + r.h + 4.0).min(size.height - 20.0), r.w.max(200.0).min(size.width - r.x), 20.0);
        let mut text = super::insert::new_text_box(caption, &format!("Credit: {attribution}"));
        if let Some(body) = text.text.as_mut() {
            for para in &mut body.paragraphs {
                for run in &mut para.runs {
                    run.props.size = Some(9.0);
                }
            }
        }
        text.name = "Credit".into();
        super::insert::add_shape(s, "online.insert", text, false)?;
        s.select(|_, sel| sel.shapes = vec![shape_id])?;
    }
    Ok(json!({"id": shape_id.0, "attribution": attribution}))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use turappt_account::online::{Bases, FakeFetch};

    use crate::Session;

    fn png() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(40, 30, image::Rgba([200, 30, 30, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn session(fetch: FakeFetch) -> Session {
        let mut s = Session::with_new();
        s.online.fetch = Some(Arc::new(fetch));
        s.online.bases =
            Bases { openverse: "http://127.0.0.1:1/ov".into(), wikimedia: "http://127.0.0.1:1/wm".into(), iconify: "http://127.0.0.1:1/ic".into() };
        s
    }

    fn openverse() -> FakeFetch {
        let body = json!({"results": [{"title": "Lab bench", "creator": "Sam Lee", "license": "by", "license_version": "4.0", "license_url": "https://creativecommons.org/licenses/by/4.0/", "url": "http://127.0.0.1:1/files/bench.png", "foreign_landing_url": "https://example.org/bench"}]});
        FakeFetch::default().answer("http://127.0.0.1:1/ov/", body.to_string()).answer("http://127.0.0.1:1/files/bench.png", png())
    }

    #[test]
    fn nothing_is_searched_before_the_notice_or_when_turned_off() {
        let mut s = session(openverse());
        let status = s.execute("online.status", &json!({})).unwrap();
        assert_eq!(status["enabled"], true);
        assert_eq!(status["noticeSeen"], false);
        assert_eq!(status["providers"].as_array().unwrap().len(), 3);
        let refused = s.execute("online.search", &json!({"provider": "openverse", "query": "lab"})).unwrap_err();
        assert!(refused.to_string().contains("acknowledge"), "{refused}");
        s.execute("online.acknowledge", &json!({})).unwrap();
        s.prefs.online_resources = false;
        assert!(s.execute("online.search", &json!({"provider": "openverse", "query": "lab"})).unwrap_err().to_string().contains("Preferences"));
        s.prefs.online_resources = true;
        s.online.organisation = Some(false);
        let org = s.execute("online.search", &json!({"provider": "openverse", "query": "lab"})).unwrap_err();
        assert!(org.to_string().contains("organisation"), "{org}");
        assert_eq!(s.execute("online.status", &json!({})).unwrap()["enabled"], false);
        // No fetcher (a build without online access): said plainly.
        let mut bare = Session::with_new();
        bare.prefs.online_notice_seen = true;
        assert!(bare.execute("online.search", &json!({"provider": "openverse", "query": "x"})).unwrap_err().to_string().contains("not available"));
    }

    #[test]
    fn an_online_picture_goes_in_with_its_credit_in_notes_alt_text_and_on_the_slide() {
        let mut s = session(openverse());
        s.execute("online.acknowledge", &json!({})).unwrap();
        let found = s.execute("online.search", &json!({"provider": "openverse", "query": "lab bench"})).unwrap();
        let hit = found["results"][0].clone();
        assert_eq!(hit["licence"], "CC BY 4.0");
        assert_eq!(hit["creator"], "Sam Lee");
        let shapes_before = s.doc().unwrap().shapes().len();
        let done = s.execute("online.insert", &json!({"hit": hit, "credit": "slide"})).unwrap();
        let attribution = done["attribution"].as_str().unwrap().to_string();
        assert!(attribution.contains("Sam Lee") && attribution.contains("CC BY 4.0") && attribution.contains("Openverse"), "{attribution}");
        let st = s.doc().unwrap();
        assert_eq!(st.shapes().len(), shapes_before + 2, "the picture and its credit line");
        let pic = st.shape(turappt_model::ShapeId(done["id"].as_u64().unwrap() as u32)).unwrap();
        assert!(matches!(pic.kind, turappt_model::ShapeKind::Picture { .. }));
        assert!(pic.descr.contains(&attribution));
        assert!(st.doc.slides[st.selection.slide].notes_text().contains(&attribution));
        assert!(st.shapes().iter().any(|sh| sh.name == "Credit" && sh.text.as_ref().is_some_and(|t| t.text().contains("Sam Lee"))));
        // One undo takes it all back; the credit survives a .pptx round trip.
        let back = turappt_pptx::import(&turappt_pptx::export(&st.doc).unwrap()).unwrap();
        assert!(back.slides[st.selection.slide].notes_text().contains("Sam Lee"));
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().shapes().len(), shapes_before);
        assert!(s.execute("online.insert", &json!({"hit": {"x": 1}})).is_err());
    }

    #[test]
    fn an_online_icon_goes_in_at_icon_size_as_a_vector_picture() {
        let svg =
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="M4 4h16v16H4z" fill="#000"/></svg>"##;
        let body = json!({"icons": ["tabler:pill"], "collections": {"tabler": {"name": "Tabler Icons", "license": {"title": "MIT", "spdx": "MIT"}, "author": {"name": "Tabler"}}}});
        let fetch =
            FakeFetch::default().answer("http://127.0.0.1:1/ic/search", body.to_string()).answer("http://127.0.0.1:1/ic/tabler/pill.svg", svg);
        let mut s = session(fetch);
        s.execute("online.acknowledge", &json!({})).unwrap();
        let found = s.execute("online.search", &json!({"provider": "iconify", "query": "pill"})).unwrap();
        let done = s.execute("online.insert", &json!({"hit": found["results"][0]})).unwrap();
        let st = s.doc().unwrap();
        let pic = st.shape(turappt_model::ShapeId(done["id"].as_u64().unwrap() as u32)).unwrap();
        let turappt_model::ShapeKind::Picture { fill } = &pic.kind else { panic!("{:?}", pic.kind) };
        assert!(fill.svg.is_some(), "kept as SVG with a PNG copy, as PowerPoint keeps it");
        let r = pic.xfrm.unwrap();
        assert!(r.w <= 144.0 && (r.w - r.h).abs() < 1e-6, "{r:?}");
        assert!(st.doc.slides[st.selection.slide].notes_text().contains("MIT"));
    }
}
