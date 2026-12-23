//! Comment threads through PPTX: only the modern part is written (it keeps replies and resolved
//! state; PowerPoint showed a package with a legacy copy too as two sets of comments), the legacy
//! part stays readable with its replies threaded, and a package with both imports every thread
//! once.

use super::common;

use std::sync::Arc;

use common::{add_slide, export, import, part, rewrite};
use craft_pptx::{Comment, Presentation};

fn deck() -> Presentation {
    let mut p = common::deck();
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

const LEGACY_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";

/// Whether the package has a part of that name.
fn has_part(pptx: &[u8], name: &str) -> bool {
    craft_opc::Package::open(pptx, &craft_pptx::LIMITS).unwrap().get(name).is_some()
}

/// One legacy `p:cm`: (author id, idx, text, the parent thread's (author id, idx) as PowerPoint
/// 2013-2019 write it in `p15:threadingInfo`).
type Legacy<'a> = (u32, u32, &'a str, Option<(u32, u32)>);

/// Adds a legacy comments part to slide `n` (and `commentAuthors.xml`: Ada = 0, Bob = 1), as
/// PowerPoint 2013-2019 and earlier versions of this writer did. `without_modern` also drops the
/// slide's modern part, its relationship and anchor, and the modern authors.
fn with_legacy(bytes: &[u8], n: usize, comments: &[Legacy<'_>], without_modern: bool) -> Vec<u8> {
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
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:cmLst xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">{cms}</p:cmLst>"#
    );
    let authors = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:cmAuthorLst xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cmAuthor id="0" name="Ada" initials="AL" lastIdx="9" clrIdx="0"/><p:cmAuthor id="1" name="Bob" initials="BC" lastIdx="9" clrIdx="1"/></p:cmAuthorLst>"#;
    let rels_name = format!("ppt/slides/_rels/slide{n}.xml.rels");
    let slide_name = format!("ppt/slides/slide{n}.xml");
    let name = format!("ppt/comments/comment{n}.xml");
    let mut rels = part(bytes, &rels_name);
    if without_modern && let Some(at) = rels.find("2018/10/relationships/comments") {
        let (start, end) = (rels[..at].rfind("<Relationship ").unwrap(), at + rels[at..].find("/>").unwrap() + 2);
        rels.replace_range(start..end, "");
    }
    let rels = rels.replace(
        "</Relationships>",
        &format!(r#"<Relationship Id="rIdLegacy" Type="{LEGACY_REL}" Target="../comments/comment{n}.xml"/></Relationships>"#),
    );
    let mut pres_rels = part(bytes, "ppt/_rels/presentation.xml.rels");
    if !pres_rels.contains("commentAuthors") {
        pres_rels = pres_rels.replace(
            "</Relationships>",
            r#"<Relationship Id="rIdAuthors" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/commentAuthors" Target="commentAuthors.xml"/></Relationships>"#,
        );
    }
    let modern = format!("ppt/comments/modernComment{n}.xml");
    rewrite(
        bytes,
        |part_name, data| {
            if without_modern && (part_name == modern || part_name == "ppt/authors.xml") {
                return None;
            }
            if part_name == rels_name.as_str() || part_name == "ppt/_rels/presentation.xml.rels" {
                return None;
            }
            let mut xml = String::from_utf8_lossy(data).into_owned();
            if without_modern
                && part_name == slide_name
                && let Some(start) = xml.find("<p:extLst>")
            {
                let end = xml.find("</p:extLst>").map(|e| e + "</p:extLst>".len()).unwrap_or(xml.len());
                xml.replace_range(start..end, "");
                return Some(xml.into_bytes());
            }
            Some(data.to_vec())
        },
        &[
            (rels_name.as_str(), rels.as_str()),
            (name.as_str(), legacy.as_str()),
            ("ppt/commentAuthors.xml", authors),
            ("ppt/_rels/presentation.xml.rels", pres_rels.as_str()),
        ],
    )
}

/// The legacy copy of [`deck`]'s first slide with its replies flattened, as earlier versions wrote it.
const FLAT: [Legacy<'static>; 4] = [(0, 1, "Top thread", None), (1, 1, "A reply", None), (0, 2, "Another reply", None), (1, 2, "Open thread", None)];

#[test]
fn threads_and_resolved_round_trip() {
    let p = deck();
    let bytes = export(&p);
    let q = import(&bytes);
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
/// comment twice.
#[test]
fn package_carries_only_the_modern_part_and_the_slide_anchor() {
    let bytes = export(&deck());
    let modern = part(&bytes, "ppt/comments/modernComment1.xml");
    assert!(modern.contains("p188:cmLst"), "{modern}");
    // The thread and the second reply are resolved; the first reply is not.
    assert_eq!(modern.matches(r#"status="resolved""#).count(), 2, "{modern}");
    assert!(modern.contains("p188:replyLst") && modern.contains("A &lt;reply&gt; &amp; more"), "{modern}");
    assert!(modern.contains(r#"<a:t>second line</a:t>"#), "{modern}");
    assert_eq!((modern.matches("<p188:cm ").count(), modern.matches("<p188:reply ").count()), (2, 2), "{modern}");
    assert!(!has_part(&bytes, "ppt/comments/comment1.xml") && !has_part(&bytes, "ppt/commentAuthors.xml"), "a legacy copy was written");
    let authors = part(&bytes, "ppt/authors.xml");
    assert!(authors.contains("p188:authorLst") && authors.contains("Ada"), "{authors}");
    let rels = part(&bytes, "ppt/slides/_rels/slide1.xml.rels");
    assert!(rels.contains("2018/10/relationships/comments"), "{rels}");
    assert!(!rels.contains(LEGACY_REL), "{rels}");
    // The slide's commentRel anchor names the relationship that points at THIS modern part —
    // the wiring PowerPoint needs and the reader does not check.
    let slide = part(&bytes, "ppt/slides/slide1.xml");
    assert!(slide.contains("commentRel") && slide.contains("{6950BFC3-D8DA-4A85-94F7-54DA5524770B}"), "{slide}");
    let anchor_at = slide.find("commentRel").expect("anchor");
    let rid = slide[anchor_at..].split(r#"r:id=""#).nth(1).and_then(|s| s.split('"').next()).expect("anchor r:id");
    let rel = rels.split("<Relationship ").find(|r| r.contains(&format!(r#"Id="{rid}""#))).expect("anchor rel");
    assert!(rel.contains("2018/10/relationships/comments") && rel.contains("../comments/modernComment1.xml"), "{rel}");
    let ct = part(&bytes, "[Content_Types].xml");
    assert!(ct.contains("application/vnd.ms-powerpoint.comments+xml") && ct.contains("application/vnd.ms-powerpoint.authors+xml"), "{ct}");
}

/// Comments on several slides: every comment slide gets its own numbered part and its own
/// anchor; comment-free slides get none.
#[test]
fn comments_on_several_slides_round_trip() {
    let mut p = deck();
    while p.slides.len() < 3 {
        add_slide(&mut p);
    }
    let s = Arc::make_mut(&mut p.slides[2]);
    s.comments = vec![Comment { author: "Cara".into(), text: "Slide three".into(), date: "2025-03-06T00:00:00Z".into(), ..Default::default() }];
    let bytes = export(&p);
    assert!(part(&bytes, "ppt/comments/modernComment1.xml").contains("Top thread"));
    // The parts are numbered by comment slide: the comment-free middle slide is skipped.
    assert!(part(&bytes, "ppt/comments/modernComment2.xml").contains("Slide three"));
    assert!(!has_part(&bytes, "ppt/comments/comment2.xml"));
    let rels2 = part(&bytes, "ppt/slides/_rels/slide2.xml.rels");
    assert!(!rels2.contains("relationships/comments"), "{rels2}");
    let q = import(&bytes);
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
    add_slide(&mut p);
    Arc::make_mut(&mut p.slides[1]).comments = vec![Comment { author: "Cara".into(), text: "Slide two".into(), ..Default::default() }];
    // Slide two also names a legacy part of its own, as packages with both parts do.
    let bytes = with_legacy(&export(&p), 2, &[(0, 7, "Slide two", None)], false);
    let rels2 = part(&bytes, "ppt/slides/_rels/slide2.xml.rels").replace("modernComment2.xml", "modernComment1.xml");
    assert!(rels2.contains("../comments/comment2.xml"), "{rels2}");
    let q = import(&rewrite(
        &bytes,
        |name, data| Some(if name == "ppt/slides/_rels/slide2.xml.rels" { rels2.clone().into_bytes() } else { data.to_vec() }),
        &[],
    ));
    assert_eq!(q.slides[0].comments.len(), 2);
    assert!(q.slides[1].comments.is_empty(), "{:?}", q.slides[1].comments);
}

/// A legacy-only package (what older tools read and write) still imports: 1/8 pt positions,
/// authors by number, replies flattened when the file names no thread.
#[test]
fn legacy_only_package_imports() {
    let legacy_pkg = with_legacy(&export(&deck()), 1, &FLAT, true);
    assert!(!part(&legacy_pkg, "ppt/slides/_rels/slide1.xml.rels").contains("2018/10"));
    let q = import(&legacy_pkg);
    let b = &q.slides[0].comments;
    assert_eq!(b.len(), 4, "{b:?}");
    assert_eq!(b[0].text, "Top thread");
    assert_eq!((b[0].author.as_str(), b[0].initials.as_str()), ("Ada", "AL"));
    // The legacy format has no resolved state — exactly what the modern part adds.
    assert!(!b[0].resolved);
    assert_eq!((b[0].x, b[0].y), (90.0, 45.0), "legacy positions are 1/8 pt");
    assert!(b.iter().all(|c| c.replies.is_empty()));
}

/// PowerPoint 2013-2019 name a reply's thread in `p15:threadingInfo`: it opens as a reply under
/// that thread, not as a comment of its own; a parent the part doesn't have leaves it a thread.
#[test]
fn legacy_replies_open_in_their_thread() {
    let threaded: [Legacy<'static>; 5] = [
        (0, 1, "Top thread", None),
        (1, 1, "A reply", Some((0, 1))),
        (0, 2, "Another reply", Some((0, 1))),
        (1, 2, "Open thread", None),
        (1, 3, "Lost parent", Some((0, 9))),
    ];
    let q = import(&with_legacy(&export(&deck()), 1, &threaded, true));
    let b = &q.slides[0].comments;
    assert_eq!(b.len(), 3, "{b:?}");
    let replies: Vec<(&str, &str)> = b[0].replies.iter().map(|r| (r.author.as_str(), r.text.as_str())).collect();
    assert_eq!(replies, [("Bob", "A reply"), ("Ada", "Another reply")]);
    assert_eq!((b[1].text.as_str(), b[2].text.as_str()), ("Open thread", "Lost parent"));
}

/// A package with both parts opens with each comment once: the modern part wins.
#[test]
fn a_package_with_both_parts_imports_each_comment_once() {
    let q = import(&with_legacy(&export(&deck()), 1, &FLAT, false));
    assert_eq!(q.slides[0].comments.len(), 2, "{:?}", q.slides[0].comments);
    assert_eq!(q.slides[0].comments[0].replies.len(), 2);
    assert!(!has_part(&export(&q), "ppt/comments/comment1.xml"), "saved again, the legacy copy is gone");
}

/// A modern-only package (no legacy part, as PowerPoint for Microsoft 365 writes) imports threads
/// and EMU positions.
#[test]
fn modern_only_package_imports() {
    let q = import(&export(&deck()));
    let b = &q.slides[0].comments;
    assert_eq!(b.len(), 2, "{b:?}");
    assert_eq!(b[0].replies.len(), 2);
    assert!(b[0].resolved);
    assert_eq!((b[0].x, b[0].y), (90.0, 45.0), "modern positions are EMU");
}

/// Every prefix an exported part uses is bound: PowerPoint refuses a package whose part is not
/// namespace-well-formed (the modern comments part once used `a:` without declaring it).
#[test]
fn every_written_xml_part_binds_its_prefixes() {
    let bytes = export(&deck());
    let pkg = craft_opc::Package::open(&bytes, &craft_pptx::LIMITS).unwrap();
    let mut modern = 0;
    for name in pkg.names().filter(|n| n.ends_with(".xml") || n.ends_with(".rels")) {
        modern += usize::from(name.contains("modernComment"));
        common::assert_prefixes_bound(name, pkg.get(name).unwrap());
    }
    assert!(modern > 0, "the deck should write a modern comments part");
}

#[test]
#[should_panic(expected = "unbound prefix on <a:t>")]
fn the_prefix_check_catches_an_unbound_prefix() {
    common::assert_prefixes_bound("x.xml", br#"<p:cmLst xmlns:p="urn:p"><p:cm><a:t/></p:cm></p:cmLst>"#);
}
