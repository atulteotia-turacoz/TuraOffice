//! An unchanged chart keeps the embedded workbook its `c:externalData` points at (#335).

use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use turappt_geom::Xfrm;
use turappt_model::chart::{Chart, ChartType};
use turappt_model::{LayoutType, Shape, ShapeId, ShapeKind, defaults};

const WORKBOOK: &[u8] = b"chart-workbook-bytes-v1";
const EMBED: &str = "ppt/embeddings/Microsoft_Excel_Worksheet1.xlsx";

fn chart_pptx() -> Vec<u8> {
    let mut p = defaults::new_presentation(None);
    p.slides.clear();
    let layout = defaults::layout_of_kind(&p, LayoutType::Blank).unwrap_or_default();
    let mut slide = defaults::new_slide(&mut p, layout).expect("slide");
    let mut shape =
        Shape { id: ShapeId(p.alloc_id().expect("id")), name: "Pie".into(), xfrm: Some(Xfrm::new(40.0, 40.0, 400.0, 300.0)), ..Default::default() };
    shape.kind = ShapeKind::Chart(Box::new(Chart::sample(ChartType::Pie)));
    slide.shapes.push(shape);
    p.slides.push(Arc::new(slide));
    turappt_pptx::export(&p).expect("export")
}

/// `bytes` without the workbook the writer gives a new chart: as a file whose chart has none.
fn without_workbook(bytes: &[u8]) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).expect("entry");
        let name = f.name().to_string();
        let mut data = vec![];
        f.read_to_end(&mut data).expect("read");
        if name.starts_with("ppt/embeddings/") || name.starts_with("ppt/charts/_rels/") {
            continue;
        }
        if name.starts_with("ppt/charts/chart") {
            let xml = String::from_utf8(data).expect("chart xml");
            data = xml.replace(r#"<c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData>"#, "").into_bytes();
        }
        out.start_file(&name, opts).expect("start");
        out.write_all(&data).expect("write");
    }
    out.finish().expect("finish").into_inner()
}

/// Add an embedded workbook and point the chart part at it, the way PowerPoint writes a chart.
fn with_workbook(bytes: &[u8]) -> Vec<u8> {
    with_workbook_bytes(bytes, WORKBOOK)
}

/// [`with_workbook`] with `book` as the workbook's bytes.
fn with_workbook_bytes(bytes: &[u8], book: &[u8]) -> Vec<u8> {
    let bytes = without_workbook(bytes);
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes.as_slice())).expect("zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    let mut chart_part = None;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).expect("entry");
        let name = f.name().to_string();
        let mut data = vec![];
        f.read_to_end(&mut data).expect("read");
        if name.starts_with("ppt/charts/chart") && name.ends_with(".xml") && !name.contains("_rels") {
            let xml = String::from_utf8(data).expect("chart xml");
            assert!(xml.contains("</c:chartSpace>"), "{name}");
            data = xml
                .replacen("</c:chartSpace>", r#"<c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData></c:chartSpace>"#, 1)
                .into_bytes();
            chart_part = Some(name.clone());
        } else if name == "[Content_Types].xml" {
            let xml = String::from_utf8(data).expect("content types");
            data = xml
                .replacen(
                    "</Types>",
                    r#"<Override PartName="/ppt/embeddings/Microsoft_Excel_Worksheet1.xlsx" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"/></Types>"#,
                    1,
                )
                .into_bytes();
        }
        out.start_file(&name, opts).expect("start");
        out.write_all(&data).expect("write");
    }
    let chart_part = chart_part.expect("chart part");
    let rels = format!("ppt/charts/_rels/{}.rels", chart_part.rsplit('/').next().unwrap_or("chart1.xml"));
    let rels_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/package" Target="../embeddings/Microsoft_Excel_Worksheet1.xlsx"/><Relationship Id="rIdBad" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="../slides/slide1.xml"/></Relationships>"#;
    out.start_file(rels, opts).expect("rels");
    out.write_all(rels_xml).expect("rels bytes");
    out.start_file(EMBED, opts).expect("embed");
    out.write_all(book).expect("workbook");
    out.finish().expect("finish").into_inner()
}

fn parts(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut out = vec![];
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).expect("entry");
        let name = f.name().to_string();
        let mut data = vec![];
        f.read_to_end(&mut data).expect("read");
        out.push((name, data));
    }
    out
}

fn chart_of(bytes: &[u8]) -> turappt_model::Chart {
    let p = turappt_pptx::import(bytes).expect("import");
    p.slides
        .iter()
        .flat_map(|s| s.shapes.iter())
        .find_map(|s| match &s.kind {
            ShapeKind::Chart(c) if s.name == "Pie" => Some((**c).clone()),
            _ => None,
        })
        .expect("pie chart")
}

#[test]
fn an_unchanged_chart_keeps_its_embedded_workbook() {
    let src = with_workbook(&chart_pptx());
    let chart = chart_of(&src);
    assert_eq!(chart.kept.parts.iter().filter(|p| p.name == EMBED).count(), 1);
    assert_eq!(chart.kept.parts.iter().find(|p| p.name == EMBED).map(|p| p.bytes.as_slice()), Some(WORKBOOK));

    let saved = turappt_pptx::export(&turappt_pptx::import(&src).expect("import")).expect("export");
    let saved_parts = parts(&saved);
    // Kept parts are written under fresh names, so they can't land on a part the writer makes.
    let workbook = saved_parts.iter().find(|(n, _)| n == "ppt/embeddings/kept1.xlsx").map(|(_, d)| d.as_slice());
    assert_eq!(workbook, Some(WORKBOOK), "the embedding part is dropped on save");
    let rels = saved_parts
        .iter()
        .find(|(n, _)| n.starts_with("ppt/charts/_rels/chart") && n.ends_with(".xml.rels"))
        .map(|(_, d)| String::from_utf8_lossy(d).into_owned())
        .expect("chart relationships");
    assert!(rels.contains(r#"Id="rId1""#) && rels.contains("../embeddings/kept1.xlsx"), "{rels}");
    assert!(!rels.contains("slide1.xml"), "a chart relationship must not replace the slide: {rels}");
    let slide = saved_parts.iter().find(|(n, _)| n == "ppt/slides/slide1.xml").map(|(_, d)| String::from_utf8_lossy(d).into_owned()).expect("slide");
    assert!(slide.contains("sld"), "{slide}");
    assert!(!slide.as_bytes().windows(WORKBOOK.len()).any(|w| w == WORKBOOK));
    let xml = saved_parts
        .iter()
        .find(|(n, _)| n.starts_with("ppt/charts/chart") && n.ends_with(".xml"))
        .map(|(_, d)| String::from_utf8_lossy(d).into_owned())
        .expect("chart xml");
    assert!(xml.contains("externalData"), "{xml}");
}

/// The entries of the `.xlsx` at `name` in `parts`, by name.
fn workbook_parts(parts: &[(String, Vec<u8>)], name: &str) -> Vec<(String, String)> {
    let book = parts.iter().find(|(n, _)| n == name).map(|(_, d)| d.clone()).unwrap_or_else(|| panic!("no {name}"));
    self::parts(&book).into_iter().map(|(n, d)| (n, String::from_utf8_lossy(&d).into_owned())).collect()
}

#[test]
fn an_edited_chart_writes_a_fresh_workbook_not_the_stale_one() {
    let src = with_workbook(&chart_pptx());
    let mut p = turappt_pptx::import(&src).expect("import");
    let slide = Arc::make_mut(p.slides.get_mut(0).expect("slide"));
    let chart = slide.shapes.iter_mut().find_map(|s| match &mut s.kind {
        ShapeKind::Chart(c) if s.name == "Pie" => Some(c),
        _ => None,
    });
    let chart = chart.expect("pie");
    let value = chart.series.get_mut(0).and_then(|s| s.values.get_mut(0)).expect("value");
    *value = Some(99.0);
    chart.series[0].name = "Sales & Returns".into();
    let saved = parts(&turappt_pptx::export(&p).expect("export"));
    assert!(saved.iter().all(|(_, d)| d != WORKBOOK), "a stale workbook was written after the chart changed");
    let books: Vec<&String> = saved.iter().map(|(n, _)| n).filter(|n| n.starts_with("ppt/embeddings/")).collect();
    assert_eq!(books, ["ppt/embeddings/Microsoft_Excel_Worksheet1.xlsx"]);
    let xml = text_of(&saved, "ppt/charts/chart1.xml");
    assert!(xml.contains(r#"<c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData></c:chartSpace>"#), "{xml}");
    // The series' formulas point into the new sheet, and its caches hold the edited data.
    assert!(xml.contains("<c:f>Sheet1!$B$1</c:f>") && xml.contains("<c:f>Sheet1!$B$2:$B$5</c:f>") && xml.contains("<c:v>99</c:v>"), "{xml}");
    let rels = text_of(&saved, "ppt/charts/_rels/chart1.xml.rels");
    assert!(
        rels.contains(r#"Id="rId1""#) && rels.contains("relationships/package") && rels.contains("../embeddings/Microsoft_Excel_Worksheet1.xlsx"),
        "{rels}"
    );
    let types = text_of(&saved, "[Content_Types].xml");
    assert!(types.contains(r#"Extension="xlsx" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet""#), "{types}");

    let book = workbook_parts(&saved, "ppt/embeddings/Microsoft_Excel_Worksheet1.xlsx");
    let part = |name: &str| book.iter().find(|(n, _)| n == name).map(|(_, d)| d.clone()).unwrap_or_else(|| panic!("no {name} in the workbook"));
    assert!(part("[Content_Types].xml").contains("spreadsheetml.sheet.main+xml"));
    assert!(part("_rels/.rels").contains("xl/workbook.xml"));
    assert!(part("xl/workbook.xml").contains(r#"<sheet name="Sheet1" sheetId="1" r:id="rId1"/>"#));
    let sheet = part("xl/worksheets/sheet1.xml");
    let strings = part("xl/sharedStrings.xml");
    assert!(strings.contains("<t>Sales &amp; Returns</t>") && strings.contains("<t>Q1</t>"), "{strings}");
    assert!(
        sheet.contains(r#"<c r="B2"><v>99</v></c>"#) && sheet.contains(r#"<c r="B1" t="s">"#) && sheet.contains(r#"<c r="A5" t="s">"#),
        "{sheet}"
    );
    assert!(sheet.contains(r#"<dimension ref="A1:B5"/>"#), "{sheet}");

    // Reopened, the chart keeps the new workbook; saved again unchanged, it is carried over.
    let again = chart_of(&parts_to_zip(&saved));
    let kept = again.kept.parts.iter().find(|p| p.name.ends_with(".xlsx")).expect("workbook kept on reopen");
    let resaved = parts(&turappt_pptx::export(&turappt_pptx::import(&parts_to_zip(&saved)).expect("import")).expect("export"));
    assert!(resaved.iter().any(|(n, d)| n.starts_with("ppt/embeddings/") && *d == kept.bytes), "the fresh workbook is kept by an unchanged save");
}

#[test]
fn a_new_chart_is_saved_with_a_workbook_of_its_data() {
    let saved = parts(&chart_pptx());
    let book = workbook_parts(&saved, "ppt/embeddings/Microsoft_Excel_Worksheet1.xlsx");
    let sheet = book.iter().find(|(n, _)| n == "xl/worksheets/sheet1.xml").map(|(_, d)| d.as_str()).expect("sheet");
    // The pie sample: Q1…Q4 with one series.
    assert!(sheet.contains(r#"<c r="B2"><v>4.2</v></c>"#) && sheet.contains(r#"<c r="B5"><v>4.7</v></c>"#), "{sheet}");
    assert!(text_of(&saved, "ppt/charts/chart1.xml").contains("c:externalData"));
}

fn parts_to_zip(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (name, data) in parts {
        out.start_file(name, opts).expect("start");
        out.write_all(data).expect("write");
    }
    out.finish().expect("finish").into_inner()
}

fn png(rgb: [u8; 3]) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(4, 4, image::Rgb(rgb));
    let mut out = Cursor::new(vec![]);
    image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Png).expect("png");
    out.into_inner()
}

/// Rewrite `src`: `edit` may change any entry (name, bytes → new bytes), then `extra` entries are added.
fn rewrite(src: &[u8], edit: impl Fn(&str, Vec<u8>) -> Vec<u8>, extra: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(Cursor::new(src)).expect("zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).expect("entry");
        let name = f.name().to_string();
        let mut data = vec![];
        f.read_to_end(&mut data).expect("read");
        let data = edit(&name, data);
        out.start_file(&name, opts).expect("start");
        out.write_all(&data).expect("write");
    }
    for (name, data) in extra {
        out.start_file(*name, opts).expect("start");
        out.write_all(data).expect("write");
    }
    out.finish().expect("finish").into_inner()
}

fn unique_names(parts: &[(String, Vec<u8>)]) {
    let mut seen = std::collections::HashSet::new();
    for (n, _) in parts {
        assert!(seen.insert(n.to_ascii_lowercase()), "duplicate zip entry {n}");
    }
}

fn text_of(parts: &[(String, Vec<u8>)], name: &str) -> String {
    parts.iter().find(|(n, _)| n == name).map(|(_, d)| String::from_utf8_lossy(d).into_owned()).unwrap_or_else(|| panic!("no {name}"))
}

const RT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A chart whose relationships reach parts named like the ones the writer generates
/// (`ppt/media/image1.png`, `ppt/drawings/…`) must not collide with them on save: no duplicate
/// zip entries, and the slide's own picture keeps its bytes.
#[test]
fn kept_chart_parts_never_collide_with_written_parts() {
    let picture = png([10, 200, 30]);
    let mut p = defaults::new_presentation(None);
    p.slides.clear();
    let img = p.add_media("image1.png", "image/png", picture.clone()).expect("media");
    let layout = defaults::layout_of_kind(&p, LayoutType::Blank).unwrap_or_default();
    let mut slide = defaults::new_slide(&mut p, layout).expect("slide");
    // The chart comes first, so its kept parts are written before the picture.
    let mut chart =
        Shape { id: ShapeId(p.alloc_id().expect("id")), name: "Pie".into(), xfrm: Some(Xfrm::new(40.0, 40.0, 400.0, 300.0)), ..Default::default() };
    chart.kind = ShapeKind::Chart(Box::new(Chart::sample(ChartType::Pie)));
    slide.shapes.push(chart);
    let mut pic =
        Shape { id: ShapeId(p.alloc_id().expect("id")), name: "Pic".into(), xfrm: Some(Xfrm::new(500.0, 40.0, 80.0, 80.0)), ..Default::default() };
    pic.kind = ShapeKind::Picture { fill: turappt_model::style::PictureFill { media: img, ..Default::default() } };
    slide.shapes.push(pic);
    p.slides.push(Arc::new(slide));
    let base = without_workbook(&turappt_pptx::export(&p).expect("export"));
    assert!(parts(&base).iter().any(|(n, d)| n == "ppt/media/image1.png" && *d == picture));

    // The chart's own relationships reach the slide picture's part and a drawing whose
    // relationships reach it too (and, hostile, the slide).
    let chart_rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{RT}/package" Target="../embeddings/Microsoft_Excel_Worksheet1.xlsx"/><Relationship Id="rId2" Type="{RT}/chartUserShapes" Target="../drawings/drawing1.xml"/><Relationship Id="rId3" Type="{RT}/image" Target="../media/image1.png"/></Relationships>"#
    );
    let drawing_rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{RT}/image" Target="../media/image1.png"/><Relationship Id="rId2" Type="{RT}/slide" Target="../slides/slide1.xml"/></Relationships>"#
    );
    let drawing = br#"<c:userShapes xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"/>"#;
    let src = rewrite(
        &base,
        |name, data| {
            if name.starts_with("ppt/charts/chart") && name.ends_with(".xml") {
                String::from_utf8(data)
                    .expect("chart")
                    .replacen("</c:chartSpace>", r#"<c:externalData r:id="rId1"/><c:userShapes r:id="rId2"/></c:chartSpace>"#, 1)
                    .into_bytes()
            } else {
                data
            }
        },
        &[
            ("ppt/charts/_rels/chart1.xml.rels", chart_rels.as_bytes()),
            ("ppt/drawings/drawing1.xml", drawing),
            ("ppt/drawings/_rels/drawing1.xml.rels", drawing_rels.as_bytes()),
            (EMBED, WORKBOOK),
        ],
    );

    let saved = parts(&turappt_pptx::export(&turappt_pptx::import(&src).expect("import")).expect("export"));
    unique_names(&saved);
    let picture_parts: Vec<&String> = saved.iter().filter(|(_, d)| *d == picture).map(|(n, _)| n).collect();
    assert!(picture_parts.iter().any(|n| *n == "ppt/media/image1.png"), "{picture_parts:?}");
    let slide_rels = text_of(&saved, "ppt/slides/_rels/slide1.xml.rels");
    assert!(slide_rels.contains("../media/image1.png"), "{slide_rels}");

    // The chart's relationships point at the renamed parts, which hold the kept bytes.
    let rels = text_of(&saved, "ppt/charts/_rels/chart1.xml.rels");
    assert!(!rels.contains("image1.png") && !rels.contains("drawing1.xml") && !rels.contains("Worksheet1"), "{rels}");
    let target = |rels: &str, id: &str| -> String {
        let at = rels.find(&format!(r#"Id="{id}""#)).unwrap_or_else(|| panic!("{id} in {rels}"));
        let rest = &rels[at..];
        let t = rest.find(r#"Target=""#).expect("target") + 8;
        rest[t..].split('"').next().unwrap_or("").to_string()
    };
    let resolve = |from_dir: &str, t: &str| format!("ppt/{}", t.trim_start_matches("../").trim_start_matches(from_dir));
    let img_part = resolve("", &target(&rels, "rId3"));
    assert!(img_part.starts_with("ppt/media/kept"), "{img_part}");
    assert!(saved.iter().any(|(n, d)| *n == img_part && *d == picture), "{img_part}");
    let drawing_part = resolve("", &target(&rels, "rId2"));
    assert!(saved.iter().any(|(n, d)| *n == drawing_part && d.as_slice() == drawing.as_slice()), "{drawing_part}");
    let wb = resolve("", &target(&rels, "rId1"));
    assert!(saved.iter().any(|(n, d)| *n == wb && d.as_slice() == WORKBOOK), "{wb}");

    // The drawing's own relationships follow the rename; the one to the slide is dropped.
    let file = drawing_part.rsplit('/').next().unwrap_or("");
    let drels = text_of(&saved, &format!("ppt/drawings/_rels/{file}.rels"));
    assert_eq!(resolve("", &target(&drels, "rId1")), img_part, "{drels}");
    assert!(!drels.contains("slide"), "{drels}");

    // And the result reads back with the same kept parts.
    let again = turappt_pptx::export(&turappt_pptx::import(&saved_zip(&saved)).expect("reimport")).expect("export again");
    unique_names(&parts(&again));
}

fn saved_zip(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (n, d) in parts {
        out.start_file(n.as_str(), opts).expect("start");
        out.write_all(d).expect("write");
    }
    out.finish().expect("finish").into_inner()
}

/// An unchanged Office 2016 chart keeps its embedded workbook too; its plain-chart fallback
/// carries none.
#[test]
fn an_unchanged_chartex_keeps_its_embedded_workbook() {
    let mut p = defaults::new_presentation(None);
    p.slides.clear();
    let layout = defaults::layout_of_kind(&p, LayoutType::Blank).unwrap_or_default();
    let mut slide = defaults::new_slide(&mut p, layout).expect("slide");
    let mut shape =
        Shape { id: ShapeId(p.alloc_id().expect("id")), name: "Pie".into(), xfrm: Some(Xfrm::new(40.0, 40.0, 400.0, 300.0)), ..Default::default() };
    shape.kind = ShapeKind::Chart(Box::new(Chart::sample(ChartType::Waterfall)));
    slide.shapes.push(shape);
    p.slides.push(Arc::new(slide));
    let base = turappt_pptx::export(&p).expect("export");
    assert!(parts(&base).iter().any(|(n, _)| n == "ppt/charts/chartEx1.xml"));
    let rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{RT}/package" Target="../embeddings/Microsoft_Excel_Worksheet1.xlsx"/></Relationships>"#
    );
    let src = rewrite(
        &base,
        |name, data| {
            if name == "ppt/charts/chartEx1.xml" {
                String::from_utf8(data)
                    .expect("chartex")
                    .replacen("<cx:chartData>", r#"<cx:chartData><cx:externalData r:id="rId1" cx:autoUpdate="0"/>"#, 1)
                    .into_bytes()
            } else {
                data
            }
        },
        &[("ppt/charts/_rels/chartEx1.xml.rels", rels.as_bytes()), (EMBED, WORKBOOK)],
    );
    let chart = chart_of(&src);
    assert_eq!(chart.kind, ChartType::Waterfall);
    assert!(chart.kept.parts.iter().any(|p| p.bytes == WORKBOOK));

    let saved = parts(&turappt_pptx::export(&turappt_pptx::import(&src).expect("import")).expect("export"));
    unique_names(&saved);
    let xml = text_of(&saved, "ppt/charts/chartEx1.xml");
    assert!(xml.contains("externalData"), "{xml}");
    let rels = text_of(&saved, "ppt/charts/_rels/chartEx1.xml.rels");
    assert!(rels.contains("../embeddings/kept1.xlsx"), "{rels}");
    assert!(saved.iter().any(|(n, d)| n == "ppt/embeddings/kept1.xlsx" && d.as_slice() == WORKBOOK));
    assert!(saved.iter().all(|(n, _)| n != "ppt/charts/_rels/chart1.xml.rels"), "the fallback chart has no workbook");
    assert!(!text_of(&saved, "ppt/charts/chart1.xml").contains("externalData"));
}

/// A chart past the presentation's point budget is not modelled, but a save writes the original
/// chart part and its workbook back instead of dropping both.
#[test]
fn a_chart_past_the_point_budget_is_saved_whole() {
    let src = with_workbook(&chart_pptx());
    let p = turappt_pptx::import_with_chart_budget(&src, 0).expect("import");
    let chart = p
        .slides
        .iter()
        .flat_map(|s| s.shapes.iter())
        .find_map(|s| match &s.kind {
            ShapeKind::Chart(c) => Some(c.clone()),
            _ => None,
        })
        .expect("the chart stays a chart");
    assert!(chart.verbatim && chart.series.is_empty());
    let saved = parts(&turappt_pptx::export(&p).expect("export"));
    let workbook = saved.iter().find(|(n, _)| n == "ppt/embeddings/kept1.xlsx").map(|(_, d)| d.as_slice());
    assert_eq!(workbook, Some(WORKBOOK));
    let xml = saved
        .iter()
        .find(|(n, _)| n.starts_with("ppt/charts/chart") && n.ends_with(".xml"))
        .map(|(_, d)| String::from_utf8_lossy(d).into_owned())
        .expect("chart xml");
    assert!(xml.contains("externalData") && xml.contains("c:pie"), "{xml}");
}

/// Add Chart Element's axes and data table survive a save: hidden axes are written `c:delete`
/// (the value axis' used to be written shown), the data table `c:dTable` with its borders.
#[test]
fn hidden_axes_and_the_data_table_round_trip() {
    let mut p = defaults::new_presentation(None);
    p.slides.clear();
    let layout = defaults::layout_of_kind(&p, LayoutType::Blank).unwrap_or_default();
    let mut slide = defaults::new_slide(&mut p, layout).expect("slide");
    let mut c = Chart::sample(ChartType::Column);
    c.x_hidden = true;
    c.y_hidden = true;
    c.data_table = Some(turappt_model::chart::DataTable { show_keys: false, ..Default::default() });
    let mut shape =
        Shape { id: ShapeId(p.alloc_id().expect("id")), name: "Pie".into(), xfrm: Some(Xfrm::new(40.0, 40.0, 400.0, 300.0)), ..Default::default() };
    shape.kind = ShapeKind::Chart(Box::new(c));
    slide.shapes.push(shape);
    p.slides.push(Arc::new(slide));
    let bytes = turappt_pptx::export(&p).expect("export");
    let xml = text_of(&parts(&bytes), "ppt/charts/chart1.xml");
    assert_eq!(xml.matches(r#"<c:delete val="1"/>"#).count(), 2, "{xml}");
    assert!(xml.contains("<c:dTable><c:showHorzBorder/><c:showVertBorder/><c:showOutline/></c:dTable>"), "{xml}");
    let back = chart_of(&bytes);
    assert!(back.x_hidden && back.y_hidden);
    assert_eq!(back.data_table, Some(turappt_model::chart::DataTable { show_keys: false, ..Default::default() }));

    // Shown again, they are written shown.
    let mut shown = back.clone();
    shown.raw = None;
    (shown.x_hidden, shown.y_hidden, shown.data_table) = (false, false, None);
    let mut q = turappt_pptx::import(&bytes).expect("import");
    let slide = Arc::make_mut(q.slides.get_mut(0).expect("slide"));
    if let Some(sh) = slide.shapes.iter_mut().find(|s| s.name == "Pie") {
        sh.kind = ShapeKind::Chart(Box::new(shown));
    }
    let again = chart_of(&turappt_pptx::export(&q).expect("export"));
    assert!(!again.x_hidden && !again.y_hidden && again.data_table.is_none());
}

/// A workbook as Excel saves a chart's: the data on `Sheet1` in a table, a total beside it, a
/// second sheet whose formula reads the data, styles, and a calculation chain.
fn rich_workbook() -> Vec<u8> {
    let sheet1 = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
        r#"<dimension ref="A1:D5"/><sheetData>"#,
        r#"<row r="1" spans="1:4"><c r="B1" s="1" t="s"><v>0</v></c><c r="D1" t="s"><v>1</v></c></row>"#,
        r#"<row r="2" spans="1:4"><c r="A2" t="s"><v>2</v></c><c r="B2" s="2"><v>4.2</v></c><c r="D2"><f>SUM(B2:B5)</f><v>14.3</v></c></row>"#,
        r#"<row r="3" spans="1:4"><c r="A3" t="s"><v>3</v></c><c r="B3" s="2"><v>2.8</v></c></row>"#,
        r#"<row r="4" spans="1:4"><c r="A4" t="s"><v>4</v></c><c r="B4" s="2"><v>3.6</v></c></row>"#,
        r#"<row r="5" spans="1:4"><c r="A5" t="s"><v>5</v></c><c r="B5" s="2"><v>4.7</v></c></row>"#,
        r#"</sheetData><tableParts count="1"><tablePart r:id="rId1"/></tableParts></worksheet>"#
    );
    let sheet2 = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
        r#"<row r="1"><c r="A1"><f>Sheet1!B2*2</f><v>8.4</v></c><c r="B1" t="s"><v>6</v></c></row>"#,
        r#"</sheetData></worksheet>"#
    );
    let table = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="Table1" displayName="Table1" ref="A1:B5" totalsRowShown="0">"#,
        r#"<autoFilter ref="A1:B5"/><tableColumns count="2"><tableColumn id="1" name="Column1"/><tableColumn id="2" name="Series 1"/></tableColumns>"#,
        r#"<tableStyleInfo name="TableStyleMedium2" showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/></table>"#
    );
    let strings = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="7" uniqueCount="7">"#,
        r#"<si><t>Series 1</t></si><si><t>Total</t></si><si><t>Q1</t></si><si><t>Q2</t></si><si><t>Q3</t></si><si><t>Q4</t></si><si><t>Notes kept</t></si></sst>"#
    );
    let workbook = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
        r#"<sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/><sheet name="Summary" sheetId="2" r:id="rId2"/></sheets><calcPr calcId="191029"/></workbook>"#
    );
    let wb_rels = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
        r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>"#,
        r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>"#,
        r#"<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#,
        r#"<Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>"#,
        r#"<Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/calcChain" Target="calcChain.xml"/>"#,
        r#"</Relationships>"#
    );
    let styles = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="0.00"/></numFmts>"#,
        r#"<fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts>"#,
        r#"<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>"#,
        r#"<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>"#,
        r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#,
        r#"<cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs>"#,
        r#"</styleSheet>"#
    );
    let types = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#,
        r#"<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#,
        r#"<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#,
        r#"<Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#,
        r#"<Override PartName="/xl/tables/table1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/>"#,
        r#"<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#,
        r#"<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>"#,
        r#"<Override PartName="/xl/calcChain.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.calcChain+xml"/>"#,
        r#"</Types>"#
    );
    let root_rels = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    );
    let sheet_rels = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table1.xml"/></Relationships>"#
    );
    let chain = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><calcChain xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><c r="D2" i="1"/><c r="A1" i="2"/></calcChain>"#;
    let parts: Vec<(String, Vec<u8>)> = [
        ("[Content_Types].xml", types),
        ("_rels/.rels", root_rels),
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", wb_rels),
        ("xl/worksheets/sheet1.xml", sheet1),
        ("xl/worksheets/_rels/sheet1.xml.rels", sheet_rels),
        ("xl/worksheets/sheet2.xml", sheet2),
        ("xl/tables/table1.xml", table),
        ("xl/styles.xml", styles),
        ("xl/sharedStrings.xml", strings),
        ("xl/calcChain.xml", chain),
    ]
    .iter()
    .map(|(n, d)| (n.to_string(), d.as_bytes().to_vec()))
    .collect();
    parts_to_zip(&parts)
}

/// Edit Data on a chart with an embedded workbook updates the workbook in place: the other
/// sheet and its formula, the formula beside the data, the styles and the shared strings survive;
/// the data cells take the new values, a new series gets a column, a deleted row is emptied, the
/// table covers the new block and Excel recalculates on opening (the calculation chain goes).
#[test]
fn edit_data_updates_the_embedded_workbook_in_place() {
    let src = with_workbook_bytes(&chart_pptx(), &rich_workbook());
    let mut p = turappt_pptx::import(&src).expect("import");
    let slide = Arc::make_mut(p.slides.get_mut(0).expect("slide"));
    let chart = slide.shapes.iter_mut().find_map(|s| match &mut s.kind {
        ShapeKind::Chart(c) if s.name == "Pie" => Some(c),
        _ => None,
    });
    let chart = chart.expect("pie");
    assert_eq!(chart.data_range.as_deref(), Some("Sheet1!$A$1:$B$5"));
    // Edit Data: a new value, a series added, the last row deleted.
    chart.set_cell(1, 1, "9.5").expect("cell");
    chart.insert_series(usize::MAX, "Costs & fees").expect("series");
    chart.set_cell(2, 2, "1.25").expect("cell");
    chart.remove_category(3).expect("row");
    chart.raw = None;
    let saved = parts(&turappt_pptx::export(&p).expect("export"));
    let book = workbook_parts(&saved, "ppt/embeddings/Microsoft_Excel_Worksheet1.xlsx");
    let part = |name: &str| book.iter().find(|(n, _)| n == name).map(|(_, d)| d.clone()).unwrap_or_else(|| panic!("no {name} in the workbook"));
    // The second sheet, its formula and the shared strings are as they were.
    assert!(part("xl/worksheets/sheet2.xml").contains("<f>Sheet1!B2*2</f>"));
    assert!(part("xl/sharedStrings.xml").contains("<t>Notes kept</t>"));
    assert!(part("xl/styles.xml").contains(r#"formatCode="0.00""#));
    let workbook = part("xl/workbook.xml");
    assert!(workbook.contains(r#"<sheet name="Summary" sheetId="2" r:id="rId2"/>"#) && workbook.contains(r#"fullCalcOnLoad="1""#), "{workbook}");
    let sheet = part("xl/worksheets/sheet1.xml");
    // The formula beside the data survives; the data cells hold the new values, styles kept.
    assert!(sheet.contains("<f>SUM(B2:B5)</f>"), "{sheet}");
    assert!(sheet.contains(r#"<c r="B2" s="2"><v>9.5</v></c>"#), "{sheet}");
    assert!(sheet.contains(r#"<c r="C1" t="inlineStr"><is><t>Costs &amp; fees</t></is></c>"#), "{sheet}");
    assert!(sheet.contains(r#"<c r="C3"><v>1.25</v></c>"#), "{sheet}");
    // The deleted row's cells are emptied (styled ones keep their style).
    assert!(sheet.contains(r#"<c r="B5" s="2"/>"#) && !sheet.contains(r#"<c r="A5""#), "{sheet}");
    let table = part("xl/tables/table1.xml");
    assert!(table.contains(r#"ref="A1:C4""#) && table.contains(r#"<tableColumns count="3">"#), "{table}");
    assert!(table.contains(r#"<tableColumn id="3" name="Costs &amp; fees"/>"#) && table.contains("TableStyleMedium2"), "{table}");
    assert!(!book.iter().any(|(n, _)| n == "xl/calcChain.xml"));
    assert!(!part("[Content_Types].xml").contains("calcChain") && !part("xl/_rels/workbook.xml.rels").contains("calcChain"));
    // The chart's formulas point at the block.
    let xml = text_of(&saved, "ppt/charts/chart1.xml");
    assert!(
        xml.contains("<c:f>Sheet1!$C$1</c:f>") && xml.contains("<c:f>Sheet1!$C$2:$C$4</c:f>") && xml.contains("<c:f>Sheet1!$A$2:$A$4</c:f>"),
        "{xml}"
    );
    // Reopened, the chart reads the same data and knows the new block.
    let again = chart_of(&parts_to_zip(&saved));
    assert_eq!(again.data_range.as_deref(), Some("Sheet1!$A$1:$C$4"));
    assert_eq!(again.series.len(), 2);
    assert_eq!(again.series[0].values, [Some(9.5), Some(2.8), Some(3.6)]);
}
