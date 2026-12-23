//! Comment threads through PPTX: only the modern part is written (it keeps replies and resolved
//! state; PowerPoint showed a package with a legacy copy too as two sets of comments), the legacy
//! part stays readable with its replies threaded, and a package with both imports every thread
//! once.

use std::io::Read;
use std::sync::Arc;

use turappt_model::{Comment, Presentation, defaults};

fn deck() -> Presentation {
    let mut p = defaults::new_presentation(None);
    let s = Arc::make_mut(&mut p.slides[0]);
    s.comments = vec![
        Comment {
            author: "Ada".into(),
            initials: "AL".into(),
            text: "Top thread\nsecond line".into(),
            date: "2025-03-04T05:06:07Z".into(),
            x: 90.0,
            y: 45.0,
            resolved: true,
            replies: vec![
                Comment { author: "Bob".into(), text: "A <reply> & more".into(), date: "2025-03-04T06:00:00Z".into(), ..Default::default() },
                Comment {
                    author: "Ada".into(),
                    text: "Another reply".into(),
                    date: "2025-03-04T06:30:00Z".into(),
                    resolved: true,
                    ..Default::default()
                },
            ],
            shape: None,
        },
        Comment {
            author: "Bob".into(),
            initials: "BC".into(),
            text: "Open thread".into(),
            date: "2025-03-05T01:02:03Z".into(),
            x: 120.0,
            y: 60.0,
            resolved: false,
            replies: vec![],
            shape: None,
        },
    ];
    p
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
    let mut out = String::new();
    z.by_name(name).expect("part").read_to_string(&mut out).expect("utf8");
    out
}

/// Rewrite the package with entries replaced (by name) or added.
fn replace(bytes: &[u8], drop: &[&str], add: &[(&str, String)]) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("entry");
        if drop.contains(&f.name()) || add.iter().any(|(n, _)| *n == f.name()) {
            continue;
        }
        out.start_file(f.name(), zip::write::SimpleFileOptions::default()).expect("start");
        std::io::copy(&mut f, &mut out).expect("copy");
    }
    for (name, data) in add {
        out.start_file(*name, zip::write::SimpleFileOptions::default()).expect("start");
        std::io::Write::write_all(&mut out, data.as_bytes()).expect("write");
    }
    out.finish().expect("finish").into_inner()
}

const LEGACY_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";
const LEGACY_CT: &str = "application/vnd.openxmlformats-officedocument.presentationml.comments+xml";

/// One legacy `p:cm`: (author id, idx, text, parent thread's (author id, idx) as PowerPoint
/// 2013-2019 write it in `p15:threadingInfo`).
type Legacy<'a> = (u32, u32, &'a str, Option<(u32, u32)>);

/// Adds a legacy comments part (and `commentAuthors.xml` with Ada = 0, Bob = 1) to slide `n` of
/// an exported package, as PowerPoint 2013-2019 and earlier TuraPPT versions wrote.
fn with_legacy(bytes: &[u8], n: usize, comments: &[Legacy<'_>]) -> Vec<u8> {
    let mut cms = String::new();
    for (author, idx, text, parent) in comments {
        cms.push_str(&format!(
            r#"<p:cm authorId="{author}" dt="2025-03-04T05:06:07.000" idx="{idx}"><p:pos x="720" y="360"/><p:text>{text}</p:text>"#
        ));
        if let Some((pa, pi)) = parent {
            cms.push_str(&format!(
                r#"<p:extLst><p:ext uri="{{C676402C-5697-4E1C-873F-D02D1690AC5C}}"><p15:threadingInfo xmlns:p15="http://schemas.microsoft.com/office/powerpoint/2012/main" timeZoneBias="0"><p15:parentCm authorId="{pa}" idx="{pi}"/></p15:threadingInfo></p:ext></p:extLst>"#
            ));
        }
        cms.push_str("</p:cm>");
    }
    let legacy = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:cmLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">{cms}</p:cmLst>"#
    );
    let authors = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:cmAuthorLst xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cmAuthor id="0" name="Ada" initials="AL" lastIdx="9" clrIdx="0"/><p:cmAuthor id="1" name="Bob" initials="BC" lastIdx="9" clrIdx="1"/></p:cmAuthorLst>"#;
    let rels_name = format!("ppt/slides/_rels/slide{n}.xml.rels");
    let name = format!("ppt/comments/comment{n}.xml");
    let rels = part(bytes, &rels_name).replace(
        "</Relationships>",
        &format!(r#"<Relationship Id="rIdLegacy" Type="{LEGACY_REL}" Target="../comments/comment{n}.xml"/></Relationships>"#),
    );
    let mut pres_rels = part(bytes, "ppt/_rels/presentation.xml.rels");
    let mut ct =
        part(bytes, "[Content_Types].xml").replace("</Types>", &format!(r#"<Override PartName="/{name}" ContentType="{LEGACY_CT}"/></Types>"#));
    if !pres_rels.contains("commentAuthors") {
        pres_rels = pres_rels.replace(
            "</Relationships>",
            r#"<Relationship Id="rIdAuthors" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/commentAuthors" Target="commentAuthors.xml"/></Relationships>"#,
        );
        ct = ct.replace(
            "</Types>",
            r#"<Override PartName="/ppt/commentAuthors.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.commentAuthors+xml"/></Types>"#,
        );
    }
    replace(
        bytes,
        &[],
        &[
            (rels_name.as_str(), rels),
            (name.as_str(), legacy),
            ("ppt/commentAuthors.xml", authors.to_string()),
            ("ppt/_rels/presentation.xml.rels", pres_rels),
            ("[Content_Types].xml", ct),
        ],
    )
}

/// The legacy copy of [`deck`]'s first slide: the thread, its replies flattened (as earlier
/// TuraPPT versions wrote them) and the second thread.
const FLAT: [Legacy<'static>; 4] = [(0, 1, "Top thread", None), (1, 1, "A reply", None), (0, 2, "Another reply", None), (1, 2, "Open thread", None)];

#[test]
fn threads_and_resolved_round_trip() {
    let p = deck();
    let bytes = turappt_pptx::export(&p).expect("export");
    let q = turappt_pptx::import(&bytes).expect("import");
    let (a, b) = (&p.slides[0].comments, &q.slides[0].comments);
    assert_eq!(b.len(), a.len(), "comments duplicated: {b:?}");
    assert_eq!(b[0].author, "Ada");
    assert_eq!(b[0].initials, "AL");
    assert_eq!(b[0].text, "Top thread\nsecond line");
    assert_eq!(b[0].date, "2025-03-04T05:06:07Z");
    assert!(b[0].resolved);
    assert_eq!((b[0].x, b[0].y), (90.0, 45.0));
    assert_eq!(b[0].replies.len(), 2);
    assert_eq!(b[0].replies[0].author, "Bob");
    assert_eq!(b[0].replies[0].text, "A <reply> & more");
    assert_eq!(b[0].replies[0].date, "2025-03-04T06:00:00Z");
    assert_eq!(b[0].replies[1].text, "Another reply");
    assert!(!b[0].replies[0].resolved);
    assert!(b[0].replies[1].resolved);
    assert_eq!(b[1].author, "Bob");
    assert!(!b[1].resolved);
    assert_eq!(b[1].text, "Open thread");
}

/// Only the modern threaded part is written: a legacy copy next to it made PowerPoint show every
/// comment twice (the legacy set beside the modern one, replies as comments of their own).
#[test]
fn package_carries_only_the_modern_part_and_the_slide_anchor() {
    let bytes = turappt_pptx::export(&deck()).expect("export");
    let modern = part(&bytes, "ppt/comments/modernComment1.xml");
    assert!(modern.contains("p188:cmLst"), "{modern}");
    // The thread and the second reply are resolved; the first reply is not.
    assert_eq!(modern.matches(r#"status="resolved""#).count(), 2, "{modern}");
    assert!(modern.contains("p188:replyLst") && modern.contains("A &lt;reply&gt; &amp; more"), "{modern}");
    assert!(modern.contains(r#"<a:t>second line</a:t>"#), "{modern}");
    // Each comment and reply is written once: two threads, two replies.
    assert_eq!(modern.matches("<p188:cm ").count(), 2, "{modern}");
    assert_eq!(modern.matches("<p188:reply ").count(), 2, "{modern}");
    let authors = part(&bytes, "ppt/authors.xml");
    assert!(authors.contains("p188:authorLst") && authors.contains("Ada"), "{authors}");
    assert_eq!(authors.matches("<p188:author ").count(), 2, "one entry per person: {authors}");
    let names: Vec<String> = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).expect("zip").file_names().map(String::from).collect();
    assert!(!names.iter().any(|n| n == "ppt/comments/comment1.xml" || n == "ppt/commentAuthors.xml"), "a legacy copy was written: {names:?}");
    let rels = part(&bytes, "ppt/slides/_rels/slide1.xml.rels");
    assert!(rels.contains("2018/10/relationships/comments"), "{rels}");
    assert!(!rels.contains(LEGACY_REL), "{rels}");
    assert!(!part(&bytes, "ppt/_rels/presentation.xml.rels").contains("relationships/commentAuthors"));
    // The slide's commentRel anchor names the relationship that points at THIS modern part —
    // the wiring PowerPoint needs and TuraPPT's own reader does not check.
    let slide = part(&bytes, "ppt/slides/slide1.xml");
    assert!(slide.contains("commentRel") && slide.contains("{6950BFC3-D8DA-4A85-94F7-54DA5524770B}"), "{slide}");
    assert_eq!(slide.matches("commentRel").count(), 1, "{slide}");
    let anchor_at = slide.find("commentRel").expect("anchor");
    let rid = slide[anchor_at..].split(r#"r:id=""#).nth(1).and_then(|s| s.split('"').next()).expect("anchor r:id");
    let rel = rels.split("<Relationship ").find(|r| r.contains(&format!(r#"Id="{rid}""#))).expect("anchor rel");
    assert!(rel.contains("2018/10/relationships/comments") && rel.contains("../comments/modernComment1.xml"), "{rel}");
    let ct = part(&bytes, "[Content_Types].xml");
    assert!(ct.contains("application/vnd.ms-powerpoint.comments+xml") && ct.contains("application/vnd.ms-powerpoint.authors+xml"), "{ct}");
    assert!(!ct.contains(LEGACY_CT) && !ct.contains("commentAuthors+xml"), "{ct}");
}

/// Save, reopen, save again: every comment and reply is still there exactly once, and the
/// package keeps one comments part per slide.
#[test]
fn save_reopen_save_keeps_each_comment_once() {
    let once = turappt_pptx::export(&deck()).expect("export");
    let again = turappt_pptx::export(&turappt_pptx::import(&once).expect("import")).expect("export again");
    assert_eq!(part(&once, "ppt/comments/modernComment1.xml"), part(&again, "ppt/comments/modernComment1.xml"));
    let q = turappt_pptx::import(&again).expect("reopen");
    let c = &q.slides[0].comments;
    assert_eq!(c.len(), 2, "{c:?}");
    assert_eq!(c[0].replies.len(), 2, "{c:?}");
    let comment_parts =
        zip::ZipArchive::new(std::io::Cursor::new(&again)).expect("zip").file_names().filter(|n| n.starts_with("ppt/comments/")).count();
    assert_eq!(comment_parts, 1);
}

/// A package with both parts (PowerPoint 2016 and earlier TuraPPT versions wrote them) opens
/// with each comment once: the modern part wins, its legacy copy is skipped. Saved again, the
/// legacy copy is gone.
#[test]
fn a_package_with_both_parts_imports_each_comment_once() {
    let bytes = with_legacy(&turappt_pptx::export(&deck()).expect("export"), 1, &FLAT);
    assert!(part(&bytes, "ppt/slides/_rels/slide1.xml.rels").contains(LEGACY_REL));
    let q = turappt_pptx::import(&bytes).expect("import");
    let c = &q.slides[0].comments;
    assert_eq!(c.len(), 2, "comments duplicated: {c:?}");
    assert_eq!(c[0].replies.len(), 2);
    let saved = turappt_pptx::export(&q).expect("save");
    let names: Vec<String> = zip::ZipArchive::new(std::io::Cursor::new(&saved)).expect("zip").file_names().map(String::from).collect();
    assert!(!names.iter().any(|n| n == "ppt/comments/comment1.xml"), "{names:?}");
}

/// Comments on several slides: every comment slide gets its own numbered part and its own
/// anchor; comment-free slides get none.
#[test]
fn comments_on_several_slides_round_trip() {
    let mut p = deck();
    let layout = p.slides[0].layout;
    while p.slides.len() < 3 {
        let s = defaults::new_slide(&mut p, layout).expect("slide");
        p.slides.push(Arc::new(s));
    }
    let s = Arc::make_mut(&mut p.slides[2]);
    s.comments = vec![Comment { author: "Cara".into(), text: "Slide three".into(), date: "2025-03-06T00:00:00Z".into(), ..Default::default() }];
    let bytes = turappt_pptx::export(&p).expect("export");
    assert!(part(&bytes, "ppt/comments/modernComment1.xml").contains("Top thread"));
    // The parts are numbered by comment slide: the comment-free middle slide is skipped.
    assert!(part(&bytes, "ppt/comments/modernComment2.xml").contains("Slide three"));
    assert!(zip::ZipArchive::new(std::io::Cursor::new(&bytes)).expect("zip").by_name("ppt/comments/comment2.xml").is_err());
    let rels2 = part(&bytes, "ppt/slides/_rels/slide2.xml.rels");
    assert!(!rels2.contains("relationships/comments"), "{rels2}");
    let q = turappt_pptx::import(&bytes).expect("import");
    assert_eq!(q.slides[0].comments.len(), 2);
    assert!(q.slides[1].comments.is_empty());
    assert_eq!(q.slides[2].comments.len(), 1);
    assert_eq!(q.slides[2].comments[0].text, "Slide three");
}

/// A slide that names a modern part another slide already owns, plus its own legacy part, must
/// not import the legacy copy: modern precedence holds even when the modern part is not re-read.
#[test]
fn owned_modern_part_still_suppresses_later_legacy() {
    let mut p = deck();
    let layout = p.slides[0].layout;
    let s2 = defaults::new_slide(&mut p, layout).expect("slide");
    p.slides.push(Arc::new(s2));
    Arc::make_mut(&mut p.slides[1]).comments = vec![Comment { author: "Cara".into(), text: "Slide two".into(), ..Default::default() }];
    // Slide two also names a legacy part of its own, as packages with both parts do.
    let bytes = with_legacy(&turappt_pptx::export(&p).expect("export"), 2, &[(0, 7, "Slide two", None)]);
    let rels2 = part(&bytes, "ppt/slides/_rels/slide2.xml.rels").replace("modernComment2.xml", "modernComment1.xml");
    assert!(rels2.contains("../comments/comment2.xml"), "{rels2}");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).expect("zip");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("entry");
        out.start_file(f.name(), zip::write::SimpleFileOptions::default()).expect("start");
        if f.name() == "ppt/slides/_rels/slide2.xml.rels" {
            std::io::Write::write_all(&mut out, rels2.as_bytes()).expect("write");
        } else {
            std::io::copy(&mut f, &mut out).expect("copy");
        }
    }
    let q = turappt_pptx::import(&out.finish().expect("finish").into_inner()).expect("import");
    assert_eq!(q.slides[0].comments.len(), 2);
    assert!(q.slides[1].comments.is_empty(), "{:?}", q.slides[1].comments);
}

/// Drops the modern part of slide 1 (its file, its relationship, the slide's anchor and the modern
/// authors) from an exported package.
fn without_modern(bytes: &[u8]) -> Vec<u8> {
    let mut rels = part(bytes, "ppt/slides/_rels/slide1.xml.rels");
    let at = rels.find("2018/10/relationships/comments").expect("modern rel");
    let (start, end) = (rels[..at].rfind("<Relationship ").expect("rel start"), at + rels[at..].find("/>").expect("rel end") + 2);
    rels.replace_range(start..end, "");
    let mut slide = part(bytes, "ppt/slides/slide1.xml");
    if let Some(start) = slide.find("<p:extLst>") {
        let end = slide.find("</p:extLst>").map(|e| e + "</p:extLst>".len()).unwrap_or(slide.len());
        slide.replace_range(start..end, "");
    }
    replace(
        bytes,
        &["ppt/comments/modernComment1.xml", "ppt/authors.xml"],
        &[("ppt/slides/_rels/slide1.xml.rels", rels), ("ppt/slides/slide1.xml", slide)],
    )
}

/// A legacy-only package (what older tools read and write) still imports: 1/8 pt positions,
/// authors by number, and replies flattened when the file names no thread.
#[test]
fn legacy_only_package_imports() {
    let legacy_pkg = with_legacy(&without_modern(&turappt_pptx::export(&deck()).expect("export")), 1, &FLAT);
    assert!(!part(&legacy_pkg, "ppt/slides/_rels/slide1.xml.rels").contains("2018/10"));
    let q = turappt_pptx::import(&legacy_pkg).expect("import");
    let b = &q.slides[0].comments;
    // Without threading information the replies are siblings: four top-level comments.
    assert_eq!(b.len(), 4, "{b:?}");
    assert_eq!(b[0].text, "Top thread");
    assert_eq!((b[0].author.as_str(), b[0].initials.as_str()), ("Ada", "AL"));
    assert_eq!(b[1].author, "Bob");
    // The legacy format has no resolved state — exactly what the modern part adds.
    assert!(!b[0].resolved);
    assert_eq!((b[0].x, b[0].y), (90.0, 45.0), "legacy positions are 1/8 pt");
    assert!(b.iter().all(|c| c.replies.is_empty()));
}

/// PowerPoint 2013-2019 keep a reply in the flat legacy list and name its thread in
/// `p15:threadingInfo`: it opens as a reply under that thread, not as a comment of its own.
#[test]
fn legacy_replies_open_in_their_thread() {
    let threaded: [Legacy<'static>; 4] =
        [(0, 1, "Top thread", None), (1, 1, "A reply", Some((0, 1))), (0, 2, "Another reply", Some((0, 1))), (1, 2, "Open thread", None)];
    let q = turappt_pptx::import(&with_legacy(&without_modern(&turappt_pptx::export(&deck()).expect("export")), 1, &threaded)).expect("import");
    let b = &q.slides[0].comments;
    assert_eq!(b.len(), 2, "{b:?}");
    assert_eq!(b[0].text, "Top thread");
    let replies: Vec<(&str, &str)> = b[0].replies.iter().map(|r| (r.author.as_str(), r.text.as_str())).collect();
    assert_eq!(replies, [("Bob", "A reply"), ("Ada", "Another reply")]);
    assert_eq!((b[1].author.as_str(), b[1].text.as_str()), ("Bob", "Open thread"));
    // A parent the part doesn't have leaves the comment a thread of its own.
    let orphan: [Legacy<'static>; 1] = [(1, 5, "Lost parent", Some((0, 9)))];
    let q = turappt_pptx::import(&with_legacy(&without_modern(&turappt_pptx::export(&deck()).expect("export")), 1, &orphan)).expect("import");
    assert_eq!(q.slides[0].comments.len(), 1);
    // Saved, the threads are the modern part's: reopened, still two threads.
    let again = turappt_pptx::import(
        &turappt_pptx::export(
            &turappt_pptx::import(&with_legacy(&without_modern(&turappt_pptx::export(&deck()).expect("export")), 1, &threaded)).expect("import"),
        )
        .expect("save"),
    )
    .expect("reopen");
    assert_eq!(again.slides[0].comments.len(), 2);
    assert_eq!(again.slides[0].comments[0].replies.len(), 2);
}

/// A modern-only package (no legacy part, as PowerPoint for Microsoft 365 writes) imports threads
/// and EMU positions.
#[test]
fn modern_only_package_imports() {
    let bytes = turappt_pptx::export(&deck()).expect("export");
    let q = turappt_pptx::import(&bytes).expect("import");
    let b = &q.slides[0].comments;
    assert_eq!(b.len(), 2, "{b:?}");
    assert_eq!(b[0].replies.len(), 2);
    assert!(b[0].resolved);
    assert_eq!((b[0].x, b[0].y), (90.0, 45.0), "modern positions are EMU");
}

/// Every prefix an exported part uses is bound: PowerPoint refuses a package whose part is not
/// namespace-well-formed (issue #974, the modern comments part used `a:` without declaring it).
#[test]
fn every_written_xml_part_binds_its_prefixes() {
    use quick_xml::events::Event;
    use quick_xml::name::ResolveResult;

    let bytes = turappt_pptx::export(&deck()).expect("export");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).expect("zip");
    let mut modern = 0;
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("entry");
        let name = f.name().to_string();
        if !(name.ends_with(".xml") || name.ends_with(".rels")) {
            continue;
        }
        let mut data = vec![];
        f.read_to_end(&mut data).expect("read");
        modern += usize::from(name.contains("modernComment"));
        let mut r = quick_xml::NsReader::from_reader(data.as_slice());
        loop {
            match r.read_resolved_event() {
                Ok((ns, Event::Start(e) | Event::Empty(e))) => {
                    assert!(!matches!(ns, ResolveResult::Unknown(_)), "{name}: unbound prefix on <{}>", String::from_utf8_lossy(e.name().as_ref()));
                    for attr in e.attributes() {
                        let attr = attr.unwrap_or_else(|err| panic!("{name}: bad attribute: {err}"));
                        let (ns, _) = r.resolver().resolve_attribute(attr.key);
                        assert!(
                            !matches!(ns, ResolveResult::Unknown(_)),
                            "{name}: unbound prefix on attribute {}",
                            String::from_utf8_lossy(attr.key.as_ref())
                        );
                    }
                }
                Ok((_, Event::Eof)) => break,
                Ok(_) => {}
                Err(e) => panic!("{name}: not well-formed: {e}"),
            }
        }
    }
    assert!(modern > 0, "the deck should write a modern comments part");
}
