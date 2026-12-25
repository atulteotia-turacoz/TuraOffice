//! The theme of a workbook from another program: a save stores it as it was, and the theme commands
//! change in it only what they are about.

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;
use turaexcel_engine::io::{base64_decode, base64_encode};

use crate::drawn_objects::{FILLING, PICTURE, open, part, saved};
use crate::saved_objects::{consistent, parts, run, zipped};

const THEME: &str = "xl/theme/theme1.xml";
const RELS: &str = "xl/theme/_rels/theme1.xml.rels";

const FILLS: &str = r#"<a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:blipFill rotWithShape="1"><a:blip r:embed="rId1"><a:duotone><a:schemeClr val="phClr"><a:shade val="48000"/></a:schemeClr><a:schemeClr val="phClr"><a:tint val="96000"/></a:schemeClr></a:duotone></a:blip><a:stretch/></a:blipFill><a:blipFill><a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:embed="rId7"/><a:tile tx="0" ty="0" sx="50000" sy="50000" flip="none" algn="tl"/></a:blipFill></a:bgFillStyleLst>"#;

/// A theme with everything TuraExcel has no use for: names of its own for the schemes, colours of
/// the system, panose, fonts per script, pictures, the look of new objects, more colours,
/// extensions, a comment and the line breaks of another program.
fn theme() -> String {
    let fonts = |latin: &str, panose: &str, jpan: &str| {
        format!(
            r#"<a:latin typeface="{latin}" panose="{panose}"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Jpan" typeface="{jpan}"/><a:font script="Arab" typeface="Arial"/>"#
        )
    };
    let colors: String = [
        ("dk1", r#"<a:sysClr val="windowText" lastClr="000000"/>"#),
        ("lt1", r#"<a:sysClr val="window" lastClr="FFFFFF"/>"#),
        ("dk2", r#"<a:srgbClr val="203040"/>"#),
        ("lt2", r#"<a:srgbClr val="e0e1e2"/>"#),
        ("accent1", r#"<a:srgbClr val="AA1100"/>"#),
        ("accent2", r#"<a:srgbClr val="AA2200"/>"#),
        ("accent3", r#"<a:srgbClr val="AA3300"/>"#),
        ("accent4", r#"<a:srgbClr val="AA4400"/>"#),
        ("accent5", r#"<a:srgbClr val="AA5500"/>"#),
        ("accent6", r#"<a:srgbClr val="AA6600"/>"#),
        ("hlink", r#"<a:srgbClr val="0000EE"/>"#),
        ("folHlink", r#"<a:srgbClr val="551A8B"/>"#),
    ]
    .iter()
    .map(|(slot, color)| format!("<a:{slot}>{color}</a:{slot}>"))
    .collect();
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#.repeat(3);
    let lines = r#"<a:ln w="12700" cap="flat"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>"#.repeat(3);
    let effects = r#"<a:effectStyle><a:effectLst/></a:effectStyle>"#.repeat(3);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" name=\"Clinic &amp; Theme\"><!-- by hand --><a:themeElements><a:clrScheme name=\"Clinic\">{colors}</a:clrScheme><a:fontScheme name=\"Clinic fonts\"><a:majorFont>{}</a:majorFont><a:minorFont>{}</a:minorFont></a:fontScheme><a:fmtScheme name=\"Clinic effects\"><a:fillStyleLst>{fill}</a:fillStyleLst><a:lnStyleLst>{lines}</a:lnStyleLst><a:effectStyleLst>{effects}</a:effectStyleLst>{FILLS}</a:fmtScheme></a:themeElements><a:objectDefaults><a:spDef><a:spPr/><a:bodyPr wrap=\"none\"/><a:lstStyle/></a:spDef></a:objectDefaults><a:extraClrSchemeLst/><a:custClrLst><a:custClr name=\"Teal\"><a:srgbClr val=\"008080\"/></a:custClr></a:custClrLst><a:extLst><a:ext uri=\"{{05A4C25C-085E-4340-85A3-A5531E510DB2}}\"><thm15:themeFamily xmlns:thm15=\"http://schemas.microsoft.com/office/thememl/2012/main\" name=\"Clinic\" id=\"{{1}}\"/></a:ext></a:extLst></a:theme>",
        fonts("Aptos Display", "02110004020202020204", "游ゴシック Light"),
        fonts("Aptos Narrow", "02110004020202020205", "游ゴシック"),
    )
}

/// What is replaced in a theme, and by what.
type Changes<'a> = Vec<(&'a str, &'a str)>;

/// A workbook with `theme` and its two pictures, the first without data when `missing`.
fn package(theme: &str, missing: bool) -> Vec<u8> {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "cell.set", json!({"cell": "A1", "input": "1"}));
    let mut parts = parts(&saved(&mut s).package);
    parts.insert(THEME.into(), theme.into());
    let rel = |id: &str, n: u8| {
        format!(
            r#"<Relationship Id="{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image{n}.png"/>"#
        )
    };
    let rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}{}</Relationships>"#,
        rel("rId1", 1),
        rel("rId7", 2)
    );
    parts.insert(RELS.into(), rels.into());
    if !missing {
        parts.insert("xl/media/image1.png".into(), PICTURE.into());
    }
    parts.insert("xl/media/image2.png".into(), FILLING.into());
    let types = String::from_utf8(parts.remove("[Content_Types].xml").unwrap()).unwrap();
    let types = types.replace("</Types>", r#"<Default Extension="png" ContentType="image/png"/></Types>"#);
    parts.insert("[Content_Types].xml".into(), types.into());
    zipped(parts)
}

/// The theme a save stores, after checking that its pictures are there.
fn kept(s: &mut Session) -> String {
    let file = saved(s);
    assert_eq!(file.told, Vec::<String>::new());
    consistent(&file.package);
    let parts = parts(&file.package);
    let rels = part(&file.package, RELS);
    for (id, data) in [("rId1", PICTURE), ("rId7", FILLING)] {
        let rel = rels.split("<Relationship ").find(|r| r.contains(&format!("Id=\"{id}\""))).unwrap_or_else(|| panic!("{id}: {rels}"));
        let target = rel.split("Target=\"").nth(1).unwrap().split('"').next().unwrap();
        let name = target.trim_start_matches('/').replace("../", "xl/");
        assert_eq!(parts[&name], data, "{id}");
    }
    part(&file.package, THEME)
}

/// `theme` with each of `changes` made once.
fn with(theme: &str, changes: &[(&str, &str)]) -> String {
    changes.iter().fold(theme.to_string(), |t, (from, to)| {
        assert_eq!(t.matches(from).count(), 1, "{from}");
        t.replace(from, to)
    })
}

fn colors(s: &Session) -> Vec<String> {
    s.doc().unwrap().wb.theme.colors.iter().map(|c| format!("#{c:06X}")).collect()
}

#[test]
fn a_theme_nobody_changed_is_stored_as_it_was() {
    let (mut s, told) = open(&package(&theme(), false));
    assert_eq!(told, Vec::<String>::new());
    assert_eq!(kept(&mut s), theme());
    let again = saved(&mut s).package;
    assert_eq!(kept(&mut open(&again).0), theme(), "saved twice");
    // Other edits, also with a picture of the theme drawn on a sheet, are no change to it.
    run(&mut s, "cell.set", json!({"cell": "B2", "input": "7"}));
    run(&mut s, "insert.shape", json!({"kind": "ellipse", "at": "D4"}));
    run(&mut s, "insert.chart", json!({"range": "A1:B2", "type": "column"}));
    run(&mut s, "home.fillColor", json!({"range": "A1", "color": "#123456"}));
    assert_eq!(kept(&mut s), theme());
    // By way of TuraExcel's own format, which recovery uses.
    let json = run(&mut s, "file.saveBytes", json!({"format": "json"}));
    let mut back = Session::new();
    run(&mut back, "file.open", json!({"name": "back.json", "base64": json["base64"]}));
    assert_eq!(kept(&mut back), theme());
}

#[test]
fn a_theme_command_changes_what_it_is_about() {
    let slate = turaexcel_engine::cmd::view::themes().into_iter().find(|(name, _)| *name == "Slate").unwrap().1.map(|c| format!("{c:06X}"));
    // The colours of a theme in the order of the file, and the changes to them.
    let order = [1, 0, 3, 2, 4, 5, 6, 7, 8, 9, 10, 11];
    let original = theme();
    let scheme = |t: &str| t.split_once("<a:clrScheme").unwrap().1.split_once("</a:clrScheme>").unwrap().0.to_string();
    let slots = |values: [String; 12]| -> String {
        let names = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
        names.iter().zip(order).map(|(slot, i)| format!(r#"<a:{slot}><a:srgbClr val="{}"/></a:{slot}>"#, values[i])).collect()
    };
    let all_slate = format!(r#" name="Slate">{}"#, slots(slate));
    // A colour that stays the same is not touched, so a white background still is the system's.
    let white = r#"<a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>"#;
    let all_slate = with(&all_slate, &[(white, r#"<a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>"#)]);

    let clinic = scheme(&original);
    let mut one = colors(&open(&package(&original, false)).0);
    one[5] = "#123ABC".into();
    let mut text = one.clone();
    text[1] = "#111111".into();
    let cases: [(&str, Json, Changes<'_>); 8] = [
        ("pageLayout.themeColors", json!({"colors": one}), vec![(r#"<a:srgbClr val="AA2200"/>"#, r#"<a:srgbClr val="123ABC"/>"#)]),
        (
            "pageLayout.themeColors",
            json!({"colors": text}),
            vec![
                (r#"<a:srgbClr val="AA2200"/>"#, r#"<a:srgbClr val="123ABC"/>"#),
                (r#"<a:sysClr val="windowText" lastClr="000000"/>"#, r#"<a:srgbClr val="111111"/>"#),
            ],
        ),
        ("pageLayout.themeColors", json!({"name": "Slate"}), vec![(&clinic, &all_slate)]),
        ("pageLayout.themeFonts", json!({"major": "Georgia"}), vec![(r#""Aptos Display""#, r#""Georgia""#)]),
        (
            "pageLayout.themeFonts",
            json!({"major": "Georgia", "minor": "A & B"}),
            vec![(r#""Aptos Display""#, r#""Georgia""#), (r#""Aptos Narrow""#, r#""A &amp; B""#)],
        ),
        ("pageLayout.theme", json!({"minorFont": "Verdana"}), vec![(r#""Aptos Narrow""#, r#""Verdana""#)]),
        ("pageLayout.theme", json!({"name": "Slate"}), vec![(r#""Clinic &amp; Theme""#, r#""Slate""#), (&clinic, &all_slate)]),
        ("pageLayout.themeColors", json!({"colors": colors(&open(&package(&original, false)).0)}), vec![]),
    ];
    for (id, params, changes) in cases {
        let mut s = open(&package(&original, false)).0;
        run(&mut s, id, params.clone());
        assert_eq!(kept(&mut s), with(&original, &changes), "{id} {params}");
        let again = saved(&mut s).package;
        assert_eq!(kept(&mut open(&again).0), with(&original, &changes), "{id} {params}, opened again");
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(kept(&mut s), original, "{id} {params} undone");
    }
}

#[test]
fn a_theme_written_another_way_is_changed_in_place() {
    // Other prefixes, quotes and spaces, and an effect that has a theme's words in it.
    let office = theme();
    let (head, body) = office.split_once("<a:themeElements>").unwrap();
    let rest = format!("<a:themeElements>{body}").replace("<a:", "<").replace("</a:", "</");
    let head = head
        .replace("<a:theme ", "<theme ")
        .replace("xmlns:a=", "xmlns=")
        .replace("name=\"Clinic &amp; Theme\"", "name = 'Clinic &amp; \"Theme\"'  ");
    let other = with(
        &format!("{head}{rest}"),
        &[(
            r#"<latin typeface="Aptos Display" panose="02110004020202020204"/>"#,
            "<latin panose='typeface=\"x\"'\n typeface='Aptos Display' ></latin>",
        )],
    );
    let mut s = open(&package(&other, false)).0;
    assert_eq!(kept(&mut s), other);
    run(&mut s, "pageLayout.themeFonts", json!({"major": "Georgia"}));
    let mut colors = colors(&s);
    colors[11] = "#0A0B0C".into();
    run(&mut s, "pageLayout.themeColors", json!({"colors": colors}));
    let want = with(&other, &[("typeface='Aptos Display'", r#"typeface="Georgia""#), (r#"<srgbClr val="551A8B"/>"#, r#"<srgbClr val="0A0B0C"/>"#)]);
    assert_eq!(kept(&mut s), want);
}

#[test]
fn odd_values_do_not_cost_the_rest_of_the_theme() {
    for (id, params, gone, now) in [
        ("pageLayout.themeFonts", json!({"major": "Geo\u{1}rgia"}), r#""Aptos Display""#, "Georgia"),
        ("pageLayout.themeFonts", json!({"major": " \t<b> \"x\""}), r#""Aptos Display""#, "&lt;b&gt;"),
    ] {
        let mut s = open(&package(&theme(), false)).0;
        run(&mut s, id, params.clone());
        let xml = kept(&mut s);
        assert!(!xml.contains(gone) && xml.contains(now) && xml.contains("thm15:themeFamily"), "{params} {xml}");
    }
    // Colors with an opacity before them.
    let mut s = open(&package(&theme(), false)).0;
    let opaque: Vec<String> = colors(&s).iter().map(|c| c.replace('#', "#FF")).collect();
    run(&mut s, "pageLayout.themeColors", json!({"colors": opaque}));
    assert_eq!(kept(&mut s), theme());
    // A byte order mark.
    let marked = format!("\u{feff}{}", theme());
    let mut s = open(&package(&marked, false)).0;
    assert_eq!(kept(&mut s), marked);
    run(&mut s, "pageLayout.theme", json!({"minorFont": "Verdana"}));
    assert_eq!(kept(&mut s), with(&marked, &[(r#""Aptos Narrow""#, r#""Verdana""#)]));
}

#[test]
fn a_new_workbook_has_the_names_of_what_was_chosen() {
    let names = |s: &mut Session| {
        let xml = part(&saved(s).package, THEME);
        ["<a:theme ", "<a:clrScheme ", "<a:fontScheme "].map(|tag| {
            let tag = xml.split_once(tag).unwrap().1.split('>').next().unwrap();
            tag.split("name=\"").nth(1).unwrap().split('"').next().unwrap().to_string()
        })
    };
    let mut s = Session::new();
    s.new_workbook();
    let [theme, _, fonts] = names(&mut s);
    run(&mut s, "pageLayout.themeColors", json!({"name": "Ocean"}));
    assert_eq!(names(&mut s), [theme.as_str(), "Ocean", &fonts]);
    run(&mut s, "pageLayout.theme", json!({"name": "Ember"}));
    assert_eq!(names(&mut s), ["Ember", "Ember", &fonts]);
    // The same theme again takes its own colours back.
    run(&mut s, "pageLayout.themeColors", json!({"name": "Ocean"}));
    let ocean = colors(&s);
    run(&mut s, "pageLayout.theme", json!({"name": "Ember"}));
    assert_eq!(names(&mut s), ["Ember", "Ember", &fonts]);
    assert_ne!(colors(&s), ocean);
}

#[test]
fn a_theme_whose_picture_is_missing_keeps_the_rest() {
    let (mut s, told) = open(&package(&theme(), true));
    assert!(told.iter().any(|t| t.contains("theme") && t.contains("picture")), "{told:?}");
    let file = saved(&mut s);
    assert!(file.told.iter().any(|t| t.contains("theme") && t.contains("picture")), "{:?}", file.told);
    consistent(&file.package);
    let plain = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    let (from, to) = (FILLS.find("<a:blipFill rot").unwrap(), FILLS.find("<a:blipFill><").unwrap());
    let want = with(&theme(), &[(&FILLS[from..to], plain)]);
    assert_eq!(part(&file.package, THEME), want);
    run(&mut s, "pageLayout.themeFonts", json!({"minor": "Verdana"}));
    assert_eq!(part(&saved(&mut s).package, THEME), with(&want, &[(r#""Aptos Narrow""#, r#""Verdana""#)]));
    // The other picture is still there.
    let rels = part(&file.package, RELS);
    assert!(rels.contains("rId7") && !rels.contains("rId1"), "{rels}");
    assert!(parts(&file.package).values().any(|data| data == FILLING));
}

#[test]
fn a_damaged_theme_is_not_stored_again() {
    let good = theme();
    let cases = [
        ("a tag closed by another", with(&good, &[("<a:lstStyle/></a:spDef>", "<a:lstStyle></a:spDef></a:lstStyle>")])),
        ("cut off", good[..good.len() - 40].to_string()),
        ("a document type", with(&good, &[("<a:theme ", "<!DOCTYPE a:theme [<!ENTITY x \"y\">]><a:theme ")])),
        ("a prefix nobody declares", with(&good, &[("<a:lstStyle/>", "<b:lstStyle/>")])),
        ("a picture no relation leads to", with(&good, &[(r#"r:embed="rId7""#, r#"r:embed="rId8""#)])),
        ("no such colour", with(&good, &[(r#"<a:hlink><a:srgbClr val="0000EE"/></a:hlink>"#, "")])),
        ("no effects", format!("{}{}", good.split_once("<a:fmtScheme").unwrap().0, good.split_once("</a:fmtScheme>").unwrap().1)),
        ("something else", "<a:theme xmlns:a=\"urn:x\"/>".to_string()),
        ("no XML", "\u{0}\u{1}".to_string()),
    ];
    for (what, xml) in cases {
        let (mut s, told) = open(&package(&xml, false));
        let file = saved(&mut s);
        consistent(&file.package);
        if what != "something else" {
            assert!(told.iter().any(|t| t.contains("theme")), "{what}: {told:?}");
        }
        let now = part(&file.package, THEME);
        assert!(!now.contains("DOCTYPE") && !now.contains("<b:") && !now.contains("rId8"), "{what}: {now}");
        for needed in ["<a:hlink>", "<a:fmtScheme ", "<a:bgFillStyleLst>", "</a:theme>"] {
            assert_eq!(now.matches(needed).count(), 1, "{what}: {needed} {now}");
        }
        run(&mut s, "pageLayout.theme", json!({"name": "Slate"}));
        consistent(&saved(&mut s).package);
    }
    // TuraExcel's own format can say anything too.
    let mut s = open(&package(&good, false)).0;
    let json = run(&mut s, "file.saveBytes", json!({"format": "json"}));
    let text = String::from_utf8(base64_decode(json["base64"].as_str().unwrap()).unwrap()).unwrap();
    let changed = text.replace("<a:lstStyle/>", "<a:lstStyle>");
    assert_ne!(changed, text, "the theme is in it");
    let mut back = Session::new();
    run(&mut back, "file.open", json!({"name": "back.json", "base64": base64_encode(changed.as_bytes())}));
    consistent(&saved(&mut back).package);
}
