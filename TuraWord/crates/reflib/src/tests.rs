//! Reading each import format, the citation field codec, typed citations and the styles. All
//! sample records are made up.

use crate::field::{self, CiteItem};
use crate::import::{Format, read};
use crate::style::{CiteRef, citation, entry_text, find};
use crate::temp;
use crate::{Library, Record};

const RIS: &str = "TY  - JOUR\r\nAU  - Rivera, Alex B.\r\nAU  - Mei, Chris\r\nTI  - Sleep and memory in\r\n      older adults\r\nT2  - Journal of Sleep Research\r\nJ2  - J Sleep Res\r\nPY  - 2019/03/01/\r\nVL  - 28\r\nIS  - 3\r\nSP  - 112\r\nEP  - 119\r\nDO  - 10.1000/jsr.1\r\nKW  - sleep\r\nKW  - memory\r\nID  - 7\r\nER  - \r\nTY  - BOOK\r\nAU  - Lee, Dana\r\nTI  - Clinical Trials\r\nPB  - Example Press\r\nCY  - Boston\r\nPY  - 2021\r\nER  - \r\n";

const NBIB: &str = "PMID- 31234567\nTI  - Statins and the heart: a\n      randomized trial.\nAB  - We tested.\nFAU - Okafor, Ngozi\nAU  - Okafor N\nFAU - Smith, John Adam\nAU  - Smith JA\nDP  - 2020 Jan 15\nTA  - N Engl J Med\nJT  - The New England journal of medicine\nVI  - 382\nIP  - 3\nPG  - 201-210\nLID - 10.1000/nejm.5 [doi]\nMH  - *Hydroxymethylglutaryl-CoA Reductase Inhibitors\nLA  - eng\n\nPMID- 31234568\nTI  - Second record.\nAU  - Park JH\nDP  - 2018\nTA  - Lancet\n";

const BIB: &str = r#"@string{jsr = "Journal of Sleep Research"}
@comment{ignored}
@article{rivera2019,
  author = {Rivera, Alex B. and Chris M{\"u}ller},
  title = {{Sleep} and memory},
  journal = jsr,
  year = 2019,
  volume = {28}, number = "3",
  pages = {112--119},
  doi = {10.1000/jsr.1},
  keywords = {sleep; memory}
}
@book{lee, author = "Dana Lee", title = "Clinical Trials", publisher = {Example Press}, address = {Boston}, year = {2021}}
"#;

const ENXML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><xml><records><record><database name="Lib.enl">Lib.enl</database><rec-number>42</rec-number><foreign-keys><key app="EN" db-id="abc123">42</key></foreign-keys><ref-type name="Journal Article">17</ref-type><contributors><authors><author><style face="normal" font="default" size="100%">Rivera, Alex B.</style></author></authors></contributors><titles><title><style face="normal" font="default" size="100%">Sleep </style><style face="italic" font="default" size="100%">and</style><style face="normal" font="default" size="100%"> memory</style></title><secondary-title>Journal of Sleep Research</secondary-title></titles><periodical><full-title>Journal of Sleep Research</full-title><abbr-1>J Sleep Res</abbr-1></periodical><pages>112-119</pages><volume>28</volume><number>3</number><dates><year>2019</year></dates><electronic-resource-num>https://doi.org/10.1000/jsr.1</electronic-resource-num><abstract>Long text.</abstract></record></records></xml>"#;

#[test]
fn ris_records() {
    let (r, f) = read(RIS.as_bytes(), None).unwrap();
    assert_eq!(f, Format::Ris);
    assert_eq!(r.len(), 2);
    let a = &r[0];
    assert_eq!(a.authors, ["Rivera, Alex B.", "Mei, Chris"]);
    assert_eq!(a.title, "Sleep and memory in older adults", "a wrapped line continues the title");
    assert_eq!((a.journal.as_str(), a.journal_abbr.as_str()), ("Journal of Sleep Research", "J Sleep Res"));
    assert_eq!((a.year.as_str(), a.volume.as_str(), a.issue.as_str(), a.pages.as_str()), ("2019", "28", "3", "112-119"));
    assert_eq!(a.doi, "10.1000/jsr.1");
    assert_eq!(a.rec_number, 7);
    assert_eq!((a.ref_type.as_str(), a.ref_type_num), ("Journal Article", 17));
    assert_eq!((r[1].ref_type.as_str(), r[1].publisher.as_str(), r[1].place.as_str()), ("Book", "Example Press", "Boston"));
}

#[test]
fn medline_records() {
    let (r, f) = read(NBIB.as_bytes(), None).unwrap();
    assert_eq!(f, Format::Medline);
    assert_eq!(r.len(), 2);
    let a = &r[0];
    assert_eq!(a.accession, "31234567");
    assert_eq!(a.title, "Statins and the heart: a randomized trial.");
    assert_eq!(a.authors, ["Okafor, Ngozi", "Smith, John Adam"], "full names win over the short forms");
    assert_eq!((a.year.as_str(), a.date.as_str()), ("2020", "Jan 15"));
    assert_eq!(a.journal_abbr, "N Engl J Med");
    assert_eq!(a.doi, "10.1000/nejm.5");
    assert_eq!(a.keywords, ["Hydroxymethylglutaryl-CoA Reductase Inhibitors"]);
    assert_eq!(r[1].authors, ["Park, JH"], "short names when there are no full ones");
}

#[test]
fn bibtex_records() {
    let (r, f) = read(BIB.as_bytes(), None).unwrap();
    assert_eq!(f, Format::Bibtex);
    assert_eq!(r.len(), 2);
    let a = &r[0];
    assert_eq!(a.authors, ["Rivera, Alex B.", "Müller, Chris"]);
    assert_eq!(a.title, "Sleep and memory");
    assert_eq!(a.journal, "Journal of Sleep Research", "@string abbreviations expand");
    assert_eq!((a.year.as_str(), a.issue.as_str(), a.pages.as_str()), ("2019", "3", "112-119"));
    assert_eq!(a.keywords, ["sleep", "memory"]);
    assert_eq!((r[1].ref_type.as_str(), r[1].authors[0].as_str()), ("Book", "Lee, Dana"));
}

#[test]
fn endnote_xml_records() {
    let (r, f) = read(ENXML.as_bytes(), None).unwrap();
    assert_eq!(f, Format::EndNoteXml);
    let a = &r[0];
    assert_eq!((a.rec_number, a.db_id.as_str()), (42, "abc123"));
    assert_eq!(a.title, "Sleep and memory", "style runs join");
    assert_eq!(a.journal_abbr, "J Sleep Res");
    assert_eq!(a.doi, "10.1000/jsr.1");
    // An export carries the abstract; reading it back gives the same record.
    let again = crate::enxml::parse(crate::enxml::export(&[a]).as_bytes()).unwrap();
    assert_eq!(&again[0], a);
}

#[test]
fn hostile_input_is_refused_or_bounded() {
    for junk in ["", "TY  -", "@article{", "@article{k, title = {unclosed", "PMID-", "<xml><records><record>", "{{{{", "\u{feff}\0\0"] {
        let _ = read(junk.as_bytes(), None);
        let _ = read(junk.as_bytes(), Some(Format::Bibtex));
        let _ = read(junk.as_bytes(), Some(Format::Ris));
        let _ = read(junk.as_bytes(), Some(Format::Medline));
        let _ = temp::find(junk, '{', '}');
        let _ = field::parse(&format!("ADDIN EN.CITE {junk}"), junk);
    }
    let huge = "TY  - JOUR\nTI  - x\nER  - \n".repeat(60_000);
    let (r, _) = read(huge.as_bytes(), None).unwrap();
    assert!(r.len() <= crate::MAX_RECORDS);
}

#[test]
fn library_add_dedups_and_keeps_free_numbers() {
    let (recs, _) = read(RIS.as_bytes(), None).unwrap();
    let mut lib = Library::default();
    assert_eq!(lib.add(recs.clone()).added, 2);
    assert!(lib.get(7).is_some(), "a free record number is kept");
    let again = lib.add(recs);
    assert_eq!((again.added, again.skipped), (0, 2), "the same works are not added twice");
    let (bib, _) = read(BIB.as_bytes(), None).unwrap();
    let mut other = bib[1].clone();
    other.rec_number = 7;
    other.title = "Another book".into();
    lib.add([other]);
    let numbers: std::collections::HashSet<u32> = lib.records.iter().map(|r| r.rec_number).collect();
    assert_eq!(numbers.len(), lib.records.len(), "numbers stay unique");
    assert_eq!(lib.search("rivera 2019").len(), 1);
    assert_eq!(lib.search("author:lee").len(), 2);
    assert_eq!(lib.search("keyword:memory").len(), 1);
    assert!(lib.search("nothing-here").is_empty());
}

fn item(rec: &Record) -> CiteItem {
    CiteItem { record: rec.clone(), ..Default::default() }
}

#[test]
fn citation_field_round_trips() {
    let (recs, _) = read(RIS.as_bytes(), None).unwrap();
    let mut a = item(&recs[0]);
    a.prefix = "see ".into();
    a.pages = "113".into();
    a.exclude_year = true;
    let b = item(&recs[1]);
    let code = field::to_instr(&[a.clone(), b.clone()], "(1, 2)");
    assert!(code.starts_with("ADDIN EN.CITE <EndNote><Cite ExcludeYear=\"1\"><Author>Rivera</Author>"), "{code}");
    assert!(field::is_cite(&code));
    assert!(!field::is_cite("ADDIN EN.CITE.DATA"));
    assert!(field::is_reflist("ADDIN EN.REFLIST"));
    let back = field::parse(&code, "").unwrap();
    assert_eq!(back, vec![a, b]);
    assert_eq!(field::display_text(&code, "").as_deref(), Some("(1, 2)"));
}

#[test]
fn citation_field_reads_base64_data() {
    use base64::Engine;
    let (recs, _) = read(RIS.as_bytes(), None).unwrap();
    let code = field::to_instr(&[item(&recs[0])], "[1]");
    let xml = code.strip_prefix("ADDIN EN.CITE ").unwrap();
    let b64 = base64::engine::general_purpose::STANDARD.encode(xml);
    let data = format!(
        r#"<w:fldData xml:space="preserve">{b64}</w:fldData><w:r><w:fldChar w:fldCharType="begin"><w:fldData xml:space="preserve">{b64}</w:fldData></w:fldChar></w:r>"#
    );
    let items = field::parse("ADDIN EN.CITE", &data).unwrap();
    assert_eq!(items[0].record.title, recs[0].title);
    assert_eq!(field::parse("ADDIN EN.CITE", ""), None, "no XML anywhere");
}

#[test]
fn typed_citations_parse_and_format() {
    let t = "As shown {Jones, 1987 #84} and {see \\Smith, 1995 #98@293@author-year} but not {x} or {code}; also {Hesse, 2003 #95;Wyatt, #38} {, 2011 #2309} {#95@53}.";
    let found = temp::find(t, '{', '}');
    assert_eq!(found.len(), 5, "{found:?}");
    let j = &found[0].1[0];
    assert_eq!((j.author.as_str(), j.year.as_str(), j.rec_number), ("Jones", "1987", Some(84)));
    let s = &found[1].1[0];
    assert_eq!((s.prefix.as_str(), s.pages.as_str(), s.author_year), ("see ", "293", true));
    assert_eq!(found[2].1.len(), 2);
    assert!(found[2].1[1].exclude_year && !found[2].1[1].exclude_author);
    assert!(found[3].1[0].exclude_author && !found[3].1[0].exclude_year);
    assert!(found[4].1[0].exclude_author && found[4].1[0].exclude_year);
    assert_eq!(&t[found[0].0.clone()], "{Jones, 1987 #84}");
    // Format and read back gives the same items.
    for (_, items) in &found {
        let text = temp::format(items, '{', '}');
        assert_eq!(&temp::parse(&text[1..text.len() - 1]).unwrap(), items, "{text}");
    }
    let mut odd = found[0].1.clone();
    odd[0].suffix = " , Table 2; extra".into();
    let text = temp::format(&odd, '{', '}');
    assert_eq!(temp::parse(&text[1..text.len() - 1]).unwrap().len(), 1, "escaped separators stay in the suffix: {text}");
}

fn rec(authors: &[&str], year: &str) -> Record {
    Record {
        ref_type: "Journal Article".into(),
        authors: authors.iter().map(|a| a.to_string()).collect(),
        title: "Sleep and memory".into(),
        journal: "Journal of Sleep Research".into(),
        journal_abbr: "J Sleep Res".into(),
        year: year.into(),
        volume: "28".into(),
        issue: "3".into(),
        pages: "112-119".into(),
        doi: "10.1000/jsr.1".into(),
        ..Default::default()
    }
}

fn cref(r: &Record, n: usize) -> CiteRef<'_> {
    CiteRef { record: r, number: n, prefix: "", suffix: "", pages: "", exclude_author: false, exclude_year: false, author_year: false, hidden: false }
}

#[test]
fn medical_styles_format_entries() {
    let seven: Vec<String> = (1..=7).map(|i| format!("Author{i}, Alex B.")).collect();
    let seven: Vec<&str> = seven.iter().map(String::as_str).collect();
    let r = rec(&seven, "2019");
    let v = entry_text(find("Vancouver").unwrap(), &r);
    assert!(
        v.starts_with(
            "Author1 AB, Author2 AB, Author3 AB, Author4 AB, Author5 AB, Author6 AB, et al. Sleep and memory. J Sleep Res. 2019;28(3):112-119."
        ),
        "{v}"
    );
    let a = entry_text(find("AMA").unwrap(), &r);
    assert!(a.starts_with("Author1 AB, Author2 AB, Author3 AB, et al. Sleep"), "AMA lists three past six: {a}");
    assert!(a.ends_with("doi:10.1000/jsr.1"), "{a}");
    let two = rec(&["Rivera, Alex B.", "Mei, Chris"], "2019");
    let apa = entry_text(find("APA 7th").unwrap(), &two);
    assert_eq!(
        apa,
        "Rivera, A. B., & Mei, C. (2019). Sleep and memory. Journal of Sleep Research, 28(3), 112\u{2013}119. https://doi.org/10.1000/jsr.1"
    );
    let nature = entry_text(find("Nature").unwrap(), &two);
    assert_eq!(nature, "Rivera, A. B. & Mei, C. Sleep and memory. J Sleep Res 28, 112\u{2013}119 (2019).");
    let harvard = entry_text(find("Harvard").unwrap(), &two);
    assert!(
        harvard
            .starts_with("Rivera, A.B. and Mei, C. (2019) \u{2018}Sleep and memory\u{2019}, Journal of Sleep Research, 28(3), pp. 112\u{2013}119."),
        "{harvard}"
    );
    let chicago = entry_text(find("Chicago").unwrap(), &two);
    assert!(
        chicago
            .starts_with("Rivera, Alex B., and Chris Mei. 2019. \u{201c}Sleep and memory.\u{201d} Journal of Sleep Research 28 (3): 112\u{2013}119."),
        "{chicago}"
    );
    // Each style has a distinct name and finds itself.
    for s in &crate::style::STYLES {
        assert!(std::ptr::eq(find(s.name).unwrap(), s));
    }
    assert_eq!(find("JAMA").unwrap().name, "AMA 11th");
    assert_eq!(find("Vancouver.ens").unwrap().name, "Vancouver");
}

#[test]
fn citations_in_text() {
    let a = rec(&["Rivera, Alex"], "2019");
    let b = rec(&["Mei, Chris", "Lee, Dana", "Park, J"], "2020");
    let van = find("Vancouver").unwrap();
    let refs = [cref(&a, 1), cref(&b, 2), cref(&a, 3), cref(&a, 5)];
    assert_eq!(citation(van, &refs), "(1-3, 5)");
    assert_eq!(citation(find("AMA").unwrap(), &refs), "1-3,5");
    assert_eq!(citation(find("Numbered [brackets]").unwrap(), &refs[..2]), "[1, 2]");
    let apa = find("APA 7th").unwrap();
    assert_eq!(citation(apa, &[cref(&a, 1), cref(&b, 2)]), "(Rivera, 2019; Mei et al., 2020)");
    let mut p = cref(&a, 1);
    p.pages = "12";
    p.prefix = "see ";
    assert_eq!(citation(apa, &[p]), "(see Rivera, 2019, p. 12)");
    let mut ex = cref(&a, 1);
    ex.exclude_author = true;
    assert_eq!(citation(apa, &[ex]), "(2019)");
    let mut ay = cref(&a, 1);
    ay.author_year = true;
    assert_eq!(citation(apa, &[ay]), "Rivera (2019)");
    let mut hidden = cref(&a, 1);
    hidden.hidden = true;
    assert_eq!(citation(van, &[hidden]), "");
    assert_eq!(citation(find("Harvard").unwrap(), &[cref(&b, 1)]), "(Mei, Lee and Park 2020)");
}

/// An EndNote library's database read directly: the table spans interior pages, a long abstract
/// runs onto overflow pages, the trash is left out, lists split by line, and the type, DOI and
/// journal abbreviation map to the record. `fixtures/make-libraries.sql` builds the files.
#[test]
fn an_endnote_library_database_reads_whole() {
    let db = include_bytes!("../fixtures/library.eni");
    let refs = crate::enl::read_refs(db, None).unwrap();
    assert_eq!(refs.len(), 43, "44 references, one in the trash");
    assert!(refs.iter().all(|r| r.title != "A reference in the trash"));
    let a = &refs[0];
    assert_eq!(a.rec_number, 1);
    assert_eq!(a.authors, ["Rivera, Alex B.", "Mei, Chris"]);
    assert_eq!((a.ref_type.as_str(), a.journal.as_str(), a.journal_abbr.as_str()), ("Journal Article", "Journal of Sleep Research", "J Sleep Res"));
    assert_eq!(
        (a.year.as_str(), a.volume.as_str(), a.issue.as_str(), a.pages.as_str(), a.doi.as_str()),
        ("2019", "28", "3", "112-119", "10.1000/jsr.1")
    );
    assert_eq!(a.keywords, ["sleep", "memory"]);
    assert_eq!(a.urls.len(), 2);
    let book = refs.iter().find(|r| r.title == "Clinical Trials").unwrap();
    assert_eq!((book.ref_type.as_str(), book.publisher.as_str(), book.place.as_str()), ("Book", "Example Press", "Boston"));
    let long = refs.iter().find(|r| r.title == "A long abstract").unwrap();
    assert!(
        long.abstract_text.starts_with("Begin.") && long.abstract_text.ends_with("End.") && long.abstract_text.len() > 5000,
        "overflow pages followed"
    );
    assert_eq!(refs.last().unwrap().rec_number, 44);
    // The records go into a library and are searchable like imported ones.
    let mut lib = Library::default();
    assert_eq!(lib.add(refs).added, 43);
    assert_eq!(lib.search("rivera sleep").len(), 1);
}

/// A library open in EndNote may keep its latest changes in the write-ahead log beside the
/// database: the committed log is read too, and a log that doesn't belong is ignored.
#[test]
fn an_endnote_library_reads_its_write_ahead_log() {
    let (db, wal) = (include_bytes!("../fixtures/wal.eni"), include_bytes!("../fixtures/wal.eni-wal"));
    let titles = |wal: Option<&[u8]>| crate::enl::read_refs(db, wal).unwrap().into_iter().map(|r| r.title).collect::<Vec<_>>();
    assert_eq!(titles(Some(wal)), ["In the main file", "Only in the log"]);
    assert_eq!(titles(None), ["In the main file"]);
    assert_eq!(titles(Some(&[7u8; 100])), ["In the main file"], "a foreign log is left out");
    // Anything else is refused with a message, never a panic.
    assert!(crate::enl::read_refs(b"not a database", None).is_err());
    let mut cut = db.to_vec();
    cut.truncate(700);
    assert!(crate::enl::read_refs(&cut, None).is_err());
    for n in [100, 512, 1000, 1500] {
        let mut broken = include_bytes!("../fixtures/library.eni").to_vec();
        for b in broken.iter_mut().skip(n).take(64) {
            *b = 0xA5;
        }
        let _ = crate::enl::read_refs(&broken, None);
    }
}

#[test]
fn a_picked_library_names_its_data_folder() {
    let files = crate::enl::library_files(std::path::Path::new("/x/My Refs.enl"));
    assert_eq!(files[0].0, std::path::Path::new("/x/My Refs.Data/sdb/sdb.eni"));
    assert_eq!(files[0].1, std::path::Path::new("/x/My Refs.Data/sdb/sdb.eni-wal"));
    assert_eq!(files[1].0, std::path::Path::new("/x/My Refs.enl"));
}
