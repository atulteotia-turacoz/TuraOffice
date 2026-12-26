use super::blocks::VmlBlocks;
use super::groups::chart_now;
use super::read::{chart_sheet_called, map_rel_ids};
use super::*;

use std::borrow::Borrow;

// ---------------------------------------------------------------- writing

/// Names given to kept parts while a package is written.
#[derive(Default)]
pub struct KeptOut {
    used: HashSet<String>,
    n: u32,
    /// Where the numbers of VML shapes go.
    pub(super) vml_blocks: VmlBlocks,
    /// Package-root relationships (type, target, external), added when `_rels/.rels` is written.
    root: Vec<(String, String, bool)>,
    /// Names of the workbook's kept parts, which sheets' kept parts can refer to (the cache of a
    /// kept PivotTable).
    pub(super) wb_names: NameMap,
    /// The `cacheId`s of the workbook's kept pivot caches: a kept PivotTable that names its cache
    /// only by id is written only when its cache is among them.
    pub(super) cache_ids: HashSet<u32>,
    patches: StylePatches,
    /// One point budget for reading back the kept charts this save changes.
    chart_cache_budget: Option<crate::chart::ChartReadBudget>,
}

impl KeptOut {
    /// Reserves a part name TuraExcel writes itself, so kept parts don't take it. False when it is
    /// taken.
    pub fn reserve(&mut self, name: &str) -> bool {
        self.used.insert(name.to_ascii_lowercase())
    }

    /// Gives every VML drawing of `wb` blocks of shape numbers of its own.
    pub fn reserve_vml_blocks(&mut self, wb: &Workbook) {
        self.vml_blocks = VmlBlocks::of(wb);
    }

    /// The block for the header and footer pictures of sheet `si`.
    pub fn hf_block(&self, si: usize) -> u64 {
        self.vml_blocks.hf(si)
    }

    /// The blocks for the notes and form controls of sheet `si`.
    pub fn own_blocks(&self, si: usize) -> std::ops::Range<u64> {
        self.vml_blocks.own(si)
    }

    /// The part `q` of sheet `si`, or of the workbook, with the shape numbers it gets if it is a
    /// VML drawing.
    pub(super) fn numbered<'a>(&self, si: Option<usize>, q: Cow<'a, PreservedPart>) -> Cow<'a, PreservedPart> {
        match self.vml_blocks.kept(si, &q).and_then(|moved| moved.vml(&q)) {
            Some(now) => Cow::Owned(now),
            None => q,
        }
    }

    /// A part name for a kept part: its original name when that can't collide with anything
    /// written, otherwise a fresh one in the same folder.
    pub(crate) fn claim(&mut self, original: &str) -> String {
        let lower = original.to_ascii_lowercase();
        let own = OWN_DIRS.iter().any(|d| lower.starts_with(d));
        if own && self.used.insert(lower) {
            return original.to_string();
        }
        let (dir, file) = package::split_dir(original);
        let (stem, ext) = match file.rsplit_once('.') {
            Some((s, e)) => (s, format!(".{e}")),
            None => (file, String::new()),
        };
        let stem = if own { format!("{stem}_") } else { "kept".to_string() };
        loop {
            self.n = self.n.saturating_add(1);
            let file = format!("{stem}{}{ext}", self.n);
            let cand = if dir.is_empty() { file } else { format!("{dir}/{file}") };
            if self.used.insert(cand.to_ascii_lowercase()) || self.n == u32::MAX {
                return cand;
            }
        }
    }
}

/// Rewrites the values of `dxfId` and `numFmtId` attributes through the maps (ids not in a map
/// are kept). `None` when the XML is damaged.
fn map_style_ids(data: &[u8], dxfs: &HashMap<u32, u32>, fmts: &HashMap<u32, u32>) -> Option<Vec<u8>> {
    let text = xml::to_utf8(data);
    let mut reader = Reader::from_reader(text.as_ref());
    let mut writer = Writer::new(Vec::with_capacity(data.len()));
    let mut buf = vec![];
    let map = |e: &BytesStart<'_>| -> Option<BytesStart<'static>> {
        let name = e.name().as_ref().to_owned();
        let mut out = BytesStart::new(name);
        for a in e.attributes().with_checks(false) {
            let a = a.ok()?;
            let k = a.key.local_name();
            let table = match k.as_ref() {
                "dxfId" => Some(dxfs),
                "numFmtId" => Some(fmts),
                _ => None,
            };
            let new = table.and_then(|t| a.value.trim().parse::<u32>().ok().and_then(|id| t.get(&id)));
            match new {
                Some(n) => out.push_attribute(Attribute { key: a.key, value: Cow::Owned(n.to_string()) }),
                None => out.push_attribute(Attribute { key: a.key, value: Cow::Owned(a.value.to_string()) }),
            }
        }
        Some(out)
    };
    loop {
        match reader.read_event_into(&mut buf).ok()? {
            Event::Eof => break,
            Event::Start(e) => writer.write_event(Event::Start(map(&e)?)).ok()?,
            Event::Empty(e) => writer.write_event(Event::Empty(map(&e)?)).ok()?,
            ev => writer.write_event(ev).ok()?,
        }
        buf.clear();
    }
    Some(writer.into_inner())
}

/// Kept parts whose style ids are renumbered once the styles part is written.
#[derive(Default)]
pub struct StylePatches {
    /// (written part name, source bytes, dxf id map, source number format id → code).
    pub(super) list: Vec<StylePatch>,
}

pub(super) type StylePatch = (String, Arc<[u8]>, HashMap<u32, u32>, Vec<(u32, String)>);

impl KeptOut {
    /// Number format codes kept parts refer to (to be registered in the styles part).
    pub fn num_fmt_codes(&self) -> Vec<String> {
        let mut v: Vec<String> = vec![];
        for (_, _, _, fmts) in &self.patches.list {
            for (_, code) in fmts {
                if !v.contains(code) {
                    v.push(code.clone());
                }
            }
        }
        v
    }
}

/// Renumbers the `dxfId` and `numFmtId` attributes of kept PivotTables and pivot caches to the
/// written styles part. `fmt_id` maps a number format code to its id there.
pub fn finish_style_ids(out: &mut Out, fmt_id: &dyn Fn(&str) -> Option<u32>) {
    for (name, data, dxfs, fmts) in std::mem::take(&mut out.kept.patches.list) {
        let fmts: HashMap<u32, u32> = fmts.iter().filter_map(|(old, code)| Some((*old, fmt_id(code)?))).collect();
        if let Some(x) = map_style_ids(&data, &dxfs, &fmts) {
            out.replace(&name, x);
        }
    }
}

/// Original part name (normalized) → written part name.
pub(super) type NameMap = HashMap<String, String>;

pub(super) fn rel_target(r: &PreservedRel, names: &NameMap) -> Option<String> {
    if r.external || in_place(r) { Some(r.target.clone()) } else { names.get(&normalize(&r.target)).map(|n| format!("/{n}")) }
}

/// A kept part's relationships, ids unchanged, targets renamed.
pub(super) fn part_rels_xml(rels: &[PreservedRel], names: &NameMap) -> String {
    let mut s = format!("{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
    for r in rels {
        let Some(target) = rel_target(r, names) else { continue };
        let _ = write!(
            s,
            "<Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"{}/>",
            esc_attr(&r.id),
            esc_attr(&r.rel_type),
            esc_attr(&target),
            if r.external { " TargetMode=\"External\"" } else { "" }
        );
    }
    s.push_str("</Relationships>");
    s
}

pub(super) fn write_parts<P: Borrow<PreservedPart>>(out: &mut Out, parts: &[P]) -> NameMap {
    write_parts_named(out, parts, NameMap::new())
}

/// [`write_parts`] with some parts' new names already chosen in `names`.
fn write_parts_named<P: Borrow<PreservedPart>>(out: &mut Out, parts: &[P], mut names: NameMap) -> NameMap {
    for p in parts.iter().map(Borrow::borrow) {
        names.entry(normalize(&p.name)).or_insert_with(|| out.kept.claim(&p.name));
    }
    let own: HashSet<String> = names.values().cloned().collect();
    for (k, v) in &out.kept.wb_names {
        names.entry(k.clone()).or_insert_with(|| v.clone());
    }
    let mut written = HashSet::new();
    for p in parts.iter().map(Borrow::borrow) {
        let Some(new) = names.get(&normalize(&p.name)).cloned() else { continue };
        if !own.contains(&new) || !written.insert(new.clone()) {
            continue;
        }
        // The model database is found by extension, as Excel writes it (`Default
        // Extension="data"`). Another `.data` part with a different content type keeps its own
        // `Override`, because only one default per extension exists.
        if p.content_type.eq_ignore_ascii_case(crate::pivot_model::CT_MODEL_DATA)
            && new.to_ascii_lowercase().ends_with(".data")
            && out.default_type("data", &p.content_type)
        {
            out.part(&new, None, p.data.to_vec());
        } else {
            out.part(&new, Some(&p.content_type), p.data.to_vec());
        }
        if !p.dxfs.is_empty() || !p.num_fmts.is_empty() {
            let dxfs = p.dxfs.iter().map(|(old, s)| (*old, crate::styles::dxf_id(&mut out.dxfs, s))).collect();
            out.kept.patches.list.push((new.clone(), p.data.clone(), dxfs, p.num_fmts.clone()));
        }
        if !p.rels.is_empty() {
            out.part(&rels_part_name(&new), None, part_rels_xml(&p.rels, &names).into_bytes());
        }
    }
    names
}

/// Adds the owner's relationships; returns old id → new id.
pub(super) fn attach(rels: &mut Rels, list: &[PreservedRel], names: &NameMap) -> HashMap<String, String> {
    let mut ids = HashMap::new();
    for r in list {
        if let Some(target) = rel_target(r, names) {
            let id = rels.add_raw(&r.rel_type, &target, r.external);
            ids.insert(r.id.clone(), id);
        }
    }
    ids
}

pub(super) fn remap(x: &str, ids: &HashMap<String, String>) -> Option<String> {
    map_rel_ids(x, &mut |id| ids.get(id).cloned())
}

/// A kept chart sheet being written: its `<sheet>` entry's fields and its new relationship id.
pub struct KeptSheet {
    before: usize,
    name: String,
    visibility: Visibility,
    rid: String,
    sheet_id: u32,
}

/// The `sheetId`s of the written sheets: each keeps the one the file gave it, unless another
/// sheet took it first (a copied sheet) or it has none (a new sheet), and those get the next id
/// that no sheet asks for.
pub struct SheetIds {
    wanted: HashSet<u32>,
    given: HashSet<u32>,
    next: u32,
}

impl SheetIds {
    pub fn new(wb: &Workbook, kept: &WorkbookKept) -> SheetIds {
        let wanted: HashSet<u32> = wb.sheets.iter().map(|s| s.file_id).chain(kept.sheets.iter().map(|s| s.sheet_id)).filter(|&id| id != 0).collect();
        SheetIds { wanted, given: HashSet::new(), next: 1 }
    }

    pub fn take(&mut self, wanted: u32) -> u32 {
        if wanted != 0 && self.given.insert(wanted) {
            return wanted;
        }
        while self.wanted.contains(&self.next) || self.given.contains(&self.next) {
            self.next += 1;
        }
        self.given.insert(self.next);
        self.next
    }
}

/// The workbook's kept content as written.
#[derive(Default)]
pub struct WorkbookKept {
    /// Workbook XML elements that go right after `<sheets>` (`<externalReferences>`).
    pub elements: String,
    sheets: Vec<KeptSheet>,
    /// The imported active chart's final file index if it has survived filtering.
    pub active_chart_tab: Option<usize>,
    /// Kept pivot caches: (`cacheId`, new relationship id).
    pivot_caches: Vec<(u32, String)>,
}

impl WorkbookKept {
    /// The `cacheId`s of the kept pivot caches (written PivotTables must not reuse them).
    pub fn pivot_cache_ids(&self) -> Vec<u32> {
        self.pivot_caches.iter().map(|(id, _)| *id).collect()
    }

    /// The `<pivotCache>` entries of the kept pivot caches.
    pub fn pivot_cache_entries(&self) -> String {
        let mut x = String::new();
        for (id, rid) in &self.pivot_caches {
            let _ = write!(x, "<pivotCache cacheId=\"{id}\" r:id=\"{}\"/>", esc_attr(rid));
        }
        x
    }

    /// Where the model's sheet `i` is in the file's sheet list: chart sheets come between worksheets.
    pub fn file_index(&self, i: usize) -> usize {
        i + self.sheets.iter().filter(|s| s.before <= i).count()
    }

    /// The `<sheet>` entries of the chart sheets that go right before the model's sheet `i`
    /// (`i` = the number of sheets for those that come last), with their ids from `ids`.
    pub fn sheet_entries(&self, i: usize, last: bool, ids: &mut SheetIds) -> String {
        let mut x = String::new();
        for s in self.sheets.iter().filter(|s| if last { s.before >= i } else { s.before == i }) {
            let state = match s.visibility {
                Visibility::Visible => "",
                Visibility::Hidden => " state=\"hidden\"",
                Visibility::VeryHidden => " state=\"veryHidden\"",
            };
            let name: String = s.name.chars().take(31).collect();
            let id = ids.take(s.sheet_id);
            let _ = write!(x, "<sheet name=\"{}\" sheetId=\"{id}\"{state} r:id=\"{}\"/>", esc_attr(&name), esc_attr(&s.rid));
        }
        x
    }
}

/// The part names reachable from `root` through kept parts' relationships (normalized).
fn reachable(p: &Preserved, root: &PreservedRel) -> HashSet<String> {
    let by_name: HashMap<String, &PreservedPart> = p.parts.iter().map(|q| (normalize(&q.name), q)).collect();
    let mut seen = HashSet::new();
    let mut queue = VecDeque::from([normalize(&root.target)]);
    while let Some(n) = queue.pop_front() {
        if !seen.insert(n.clone()) {
            continue;
        }
        if let Some(q) = by_name.get(&n) {
            queue.extend(q.rels.iter().filter(|r| !r.external).map(|r| normalize(&r.target)));
        }
    }
    seen
}

/// Sheet names as Excel compares them: the first 31 characters, ignoring ASCII case.
pub(crate) fn same_sheet(a: &str, b: &str) -> bool {
    a.chars().take(31).collect::<String>().eq_ignore_ascii_case(&b.chars().take(31).collect::<String>())
}

/// Every formula (`<c:f>`) of a chart part, depth first.
fn chart_formulas(el: &xml::El, out: &mut Vec<String>) {
    if el.name == "f" && !el.text.trim().is_empty() {
        out.push(el.text.trim().to_string());
    }
    for c in &el.children {
        chart_formulas(c, out);
    }
}

/// The sheet names a formula such as `'My Sheet'!$A$1:$A$9,Data!$B$1` refers to. References to
/// other workbooks (`[1]Sheet!A1`) are not sheets of this one and are left out.
pub(crate) fn sheet_names_in(formula: &str) -> Vec<String> {
    let mut names = qualifiers_in(formula);
    names.retain(|name| !name.starts_with('['));
    names
}

/// Whether a formula refers into a linked workbook (`[1]Sheet!A1`, `[1]!Name`); `[0]` is the
/// workbook itself.
fn names_linked_workbook(formula: &str) -> bool {
    qualifiers_in(formula).iter().any(|q| q.starts_with('[') && !q.starts_with("[0]"))
}

/// What stands before each `!` of a formula, without its quotes.
fn qualifiers_in(formula: &str) -> Vec<String> {
    let mut names = vec![];
    let chars: Vec<char> = formula.chars().collect();
    let at = |i: usize| chars.get(i).copied();
    let mut i = 0;
    while let Some(c) = at(i) {
        let mut name = String::new();
        let start = i;
        if c == '\'' {
            i += 1;
            while let Some(c) = at(i) {
                if c == '\'' {
                    if at(i + 1) == Some('\'') {
                        name.push('\'');
                        i += 2;
                        continue;
                    }
                    break;
                }
                name.push(c);
                i += 1;
            }
            i += 1;
        } else {
            while let Some(c) = at(i).filter(|c| !matches!(c, '!' | ',' | '(' | ')' | '\'' | ' ')) {
                name.push(c);
                i += 1;
            }
        }
        if at(i) == Some('!') {
            // `#REF!`, not a sheet: one of that name has quotes.
            if !name.is_empty() && (c == '\'' || name != "#REF") {
                names.push(name);
            }
            i += 1;
        } else if i == start {
            i += 1;
        }
    }
    names
}

/// The chart sheets a save leaves out, as messages call them: those the reader couldn't keep and
/// those that can't be written back.
pub fn chart_sheets_lost(wb: &Workbook) -> Vec<String> {
    let Some(p) = wb.preserved.as_deref() else { return vec![] };
    let mut usable = HashMap::new();
    let dropped = p.sheets.iter().filter(|s| !chart_sheet_usable(wb, p, s, &mut usable)).map(|s| chart_sheet_called(&s.name));
    p.lost.iter().cloned().chain(dropped).collect()
}

/// Whether a kept chart sheet can be written back: the sheets its chart's formulas name, as edits
/// of the workbook left them, must exist, and no worksheet may have taken its name.
///
/// `usable` caches, by the normalized target of the chart sheet's relationship, whether its graph
/// refers only to sheets that exist (`false` when the relationship is missing): entries sharing one
/// graph, under the same or different relationship ids, are analysed once, and only the verdict is
/// kept, not the references it came from.
fn chart_sheet_usable(wb: &Workbook, p: &Preserved, s: &PreservedSheet, usable: &mut HashMap<String, bool>) -> bool {
    if wb.sheets.iter().any(|w| same_sheet(&w.name, &s.name)) {
        return false;
    }
    let Some(root) = p.rels.iter().find(|r| r.id == s.rel_id) else { return false };
    *usable.entry(normalize(&root.target)).or_insert_with(|| {
        chart_sheet_formulas(p, root).iter().flat_map(|f| sheet_names_in(f)).all(|n| wb.sheets.iter().any(|w| same_sheet(&w.name, &n)))
    })
}

/// The formulas of the chart parts a chart sheet's relationship reaches.
fn chart_sheet_formulas(p: &Preserved, root: &PreservedRel) -> Vec<String> {
    let parts = reachable(p, root);
    let mut formulas = vec![];
    for q in p.parts.iter().filter(|q| parts.contains(&normalize(&q.name)) && q.content_type.contains("chart")) {
        if let Some(k) = p.charts.iter().find(|k| same_part(&k.part, &q.name)) {
            formulas.extend(k.sources.iter().map(|s| s.formula.clone()));
        } else if let Ok(x) = xml::parse(&q.data) {
            chart_formulas(&x, &mut formulas);
        }
    }
    formulas
}

/// Whether a chart of the chart sheet plots a linked workbook. `linked` caches the verdict by the
/// normalized target of the chart sheet's relationship, as in [`chart_sheet_usable`].
fn chart_sheet_linked(p: &Preserved, s: &PreservedSheet, linked: &mut HashMap<String, bool>) -> bool {
    let Some(root) = p.rels.iter().find(|r| r.id == s.rel_id) else { return false };
    *linked.entry(normalize(&root.target)).or_insert_with(|| chart_sheet_formulas(p, root).iter().any(|f| names_linked_workbook(f)))
}

/// The chart sheets an XLSX save of `wb` keeps and a native JSON save can't: their charts plot a
/// linked workbook, and the native format doesn't keep the links their `[n]` references go through.
pub fn native_chart_sheet_omissions(wb: &Workbook) -> Vec<&PreservedSheet> {
    let Some(p) = wb.preserved.as_deref() else { return vec![] };
    let (mut usable, mut linked) = (HashMap::new(), HashMap::new());
    p.sheets.iter().filter(|s| chart_sheet_usable(wb, p, s, &mut usable) && chart_sheet_linked(p, s, &mut linked)).collect()
}

/// `wb` as a native JSON save writes it: without the chart sheets an XLSX save drops (see
/// [`chart_sheet_usable`]) and without those in [`native_chart_sheet_omissions`]. `None` when it
/// keeps them all.
pub fn native_workbook(wb: &Workbook) -> Option<Workbook> {
    let p = wb.preserved.as_deref()?;
    let (mut usable, mut linked) = (HashMap::new(), HashMap::new());
    let sheets: Vec<PreservedSheet> =
        p.sheets.iter().filter(|s| chart_sheet_usable(wb, p, s, &mut usable) && !chart_sheet_linked(p, s, &mut linked)).cloned().collect();
    if sheets.len() == p.sheets.len() {
        return None;
    }
    let mut out = wb.clone();
    out.preserved = Some(Arc::new(Preserved { sheets, ..p.clone() }));
    Some(out)
}

/// The kept original of the embedded chart `ch` of `sheet`, and its chart part when that has to
/// say something else now: the chart was edited (moving or resizing it only changes the drawing,
/// which TuraExcel writes), its cells hold other values, or its sheets have other names. `None`
/// means: write the chart from the model. The original can't be kept then: part of it no longer
/// parses, or the edit doesn't fit it.
pub fn kept_chart<'a>(wb: &Workbook, si: usize, sheet: &'a Sheet, ch: &Chart, out: &mut Out) -> Option<(&'a PreservedChart, Option<Vec<u8>>)> {
    use crate::chart::kept::{Update, update};
    let k = sheet.preserved.as_deref()?.charts.iter().find(|k| k.id == ch.id)?;
    if !k.parts.iter().all(|q| !q.content_type.contains("chart") || xml::parse(&q.data).is_ok()) {
        return None;
    }
    let budget = out.kept.chart_cache_budget.get_or_insert_with(crate::chart::ChartReadBudget::new);
    match update(wb, si, k, ch, &out.book_name, budget)? {
        Update::Same => Some((k, None)),
        Update::Changed { xml, .. } => Some((k, Some(xml))),
    }
}

/// Writes a kept chart (see [`kept_chart`]): the chart part, `changed` if given, as `name` (the
/// name TuraExcel's writer gives that chart), the parts behind it under fresh names. Returns the
/// id of the drawing's new relationship to it.
pub fn write_kept_chart(k: &PreservedChart, changed: Option<Vec<u8>>, name: &str, drawing_rels: &mut Rels, out: &mut Out) -> String {
    write_chart_parts(k, changed, name, out);
    drawing_rels.add("chart", &format!("/{name}"))
}

/// The parts of [`write_kept_chart`], without a relationship to them.
pub(super) fn write_chart_parts(k: &PreservedChart, changed: Option<Vec<u8>>, name: &str, out: &mut Out) {
    let names = NameMap::from([(normalize(&k.part), name.to_string())]);
    if let Some(data) = changed.map(std::sync::Arc::<[u8]>::from) {
        let with = |q: &PreservedPart| PreservedPart { data: if same_part(&q.name, &k.part) { data.clone() } else { q.data.clone() }, ..q.clone() };
        write_parts_named(out, &k.parts.iter().map(with).collect::<Vec<_>>(), names);
    } else {
        write_parts_named(out, &k.parts, names);
    }
}

/// Writes the workbook's kept parts and relationships. Chart sheets that can't be written back
/// (see [`chart_sheet_usable`]) are left out with the parts only they reach.
pub fn write_workbook(wb: &Workbook, wb_rels: &mut Rels, out: &mut Out) -> WorkbookKept {
    let Some(p) = wb.preserved.as_deref() else { return WorkbookKept::default() };
    let (live, dropped): (Vec<&PreservedSheet>, Vec<&PreservedSheet>) = {
        let mut refs = HashMap::new();
        p.sheets.iter().partition(|s| chart_sheet_usable(wb, p, s, &mut refs))
    };
    let root_of = |s: &PreservedSheet| p.rels.iter().find(|r| r.id == s.rel_id);
    // Pivot caches no kept PivotTable uses any more (their sheets were deleted). A kept PivotTable
    // is normally the sheet's, but the data-model writer keeps its definition at the workbook
    // level with a sheet relationship, so both owners count — and a workbook-level definition
    // only counts while a surviving sheet still relates to it.
    let sheet_owned = |name: &str| {
        let wanted = normalize(name);
        wb.sheets.iter().any(|sheet| {
            sheet
                .preserved
                .as_deref()
                .is_some_and(|q| q.rels.iter().any(|rel| !rel.external && rel.rel_type.ends_with("/pivotTable") && normalize(&rel.target) == wanted))
        })
    };
    let kept_parts = || {
        p.parts
            .iter()
            .filter(|part| part.content_type != CT_PIVOT_TABLE || sheet_owned(&part.name))
            .chain(wb.sheets.iter().filter_map(|s| s.preserved.as_deref()).flat_map(|q| q.parts.iter()))
    };
    let mut used_caches: HashSet<String> = kept_parts()
        .flat_map(|part| part.rels.iter())
        .filter(|r| !r.external && is_kind(r, &["pivotCacheDefinition"]))
        .map(|r| normalize(&r.target))
        .collect();
    // A PivotTable can name its cache only by the workbook's `cacheId`.
    let cache_of_id: HashMap<u32, String> = p
        .elements
        .iter()
        .filter(|e| e.slot == "pivotCache")
        .filter_map(|e| {
            let x = xml::parse(e.xml.as_bytes()).ok()?;
            let rel = p.rels.iter().find(|r| Some(r.id.as_str()) == x.attr("id"))?;
            Some((x.attr_u32("cacheId")?, normalize(&rel.target)))
        })
        .collect();
    used_caches.extend(
        kept_parts()
            .filter(|part| part.content_type == CT_PIVOT_TABLE)
            .filter_map(|part| xml::parse(&part.data).ok()?.attr_u32("cacheId"))
            .filter_map(|id| cache_of_id.get(&id).cloned()),
    );
    let unused_caches: Vec<&PreservedRel> =
        p.rels.iter().filter(|r| !r.external && is_kind(r, &["pivotCacheDefinition"]) && !used_caches.contains(&normalize(&r.target))).collect();
    let mut dropped_ids: HashSet<&str> = dropped.iter().map(|s| s.rel_id.as_str()).collect();
    dropped_ids.extend(unused_caches.iter().map(|r| r.id.as_str()));
    // Parts reached only by dropped chart sheets and pivot caches go with them.
    let mut gone: HashSet<String> =
        dropped.iter().filter_map(|s| root_of(s)).chain(unused_caches.iter().copied()).flat_map(|r| reachable(p, r)).collect();
    // A workbook-level PivotTable definition whose sheet was deleted is an orphan: it stays out
    // of the cache scans above and its parts go with it.
    for part in p.parts.iter().filter(|part| part.content_type == CT_PIVOT_TABLE && !sheet_owned(&part.name)) {
        let root = PreservedRel { id: String::new(), rel_type: String::new(), target: part.name.clone(), external: false };
        gone.extend(reachable(p, &root));
    }
    if !gone.is_empty() {
        let others = p.rels.iter().filter(|r| !dropped_ids.contains(r.id.as_str())).flat_map(|r| reachable(p, r));
        for n in others {
            gone.remove(&n);
        }
    }
    let mut parts: Vec<PreservedPart> = p.parts.iter().filter(|q| !gone.contains(&normalize(&q.name))).cloned().collect();
    let charts: HashMap<String, &PreservedChart> = p.charts.iter().map(|k| (normalize(&k.part), k)).collect();
    for q in &mut parts {
        if let Some(data) = charts.get(&normalize(&q.name)).and_then(|k| chart_now(wb, 0, k, out)) {
            q.data = data.into();
        }
    }
    let rels: Vec<PreservedRel> = p.rels.iter().filter(|r| !dropped_ids.contains(r.id.as_str())).cloned().collect();
    let parts: Vec<Cow<'_, PreservedPart>> = parts.iter().map(|q| out.kept.numbered(None, Cow::Borrowed(q))).collect();
    let names = write_parts(out, &parts);
    let ids = attach(wb_rels, &rels, &names);
    for r in &p.package_rels {
        if let Some(target) = rel_target(r, &names) {
            out.kept.root.push((r.rel_type.clone(), target, r.external));
        }
    }
    let pivot_caches: Vec<(u32, String)> = p
        .elements
        .iter()
        .filter(|e| e.slot == "pivotCache")
        .filter_map(|e| {
            let x = xml::parse(e.xml.as_bytes()).ok()?;
            Some((x.attr_u32("cacheId")?, ids.get(x.attr("id")?)?.clone()))
        })
        .collect();
    out.kept.wb_names = names;
    out.kept.cache_ids = pivot_caches.iter().map(|(id, _)| *id).collect();
    let sheets: Vec<_> = live
        .iter()
        .filter_map(|s| {
            Some(KeptSheet {
                before: s.before,
                name: s.name.clone(),
                visibility: s.visibility,
                rid: ids.get(&s.rel_id)?.clone(),
                sheet_id: s.sheet_id,
            })
        })
        .collect();
    let imported_rid = wb.active_sheet.imported_chart().and_then(|i| p.sheets.get(i)).and_then(|s| ids.get(&s.rel_id));
    let active_chart_tab = imported_rid.and_then(|rid| {
        sheets
            .iter()
            .enumerate()
            .find(|(_, sheet)| &sheet.rid == rid && sheet.visibility == Visibility::Visible)
            .map(|(i, sheet)| sheet.before.min(wb.sheets.len()) + i)
    });
    WorkbookKept {
        pivot_caches,
        elements: p.elements.iter().filter(|e| e.slot == "externalReferences").filter_map(|e| remap(&e.xml, &ids)).collect(),
        sheets,
        active_chart_tab,
    }
}

/// The workbook's kept elements of `slot` that refer to no part (`fileVersion`, `ext`).
pub fn workbook_elements(wb: &Workbook, slot: &str) -> String {
    let Some(p) = wb.preserved.as_deref() else { return String::new() };
    p.elements.iter().filter(|e| e.slot == slot).map(|e| e.xml.as_str()).collect()
}

/// Adds the kept package-root relationships (custom properties…) to `_rels/.rels`.
pub fn write_package_rels(wb: &Workbook, root: &mut Rels, out: &mut Out) {
    crate::document_properties::write(wb, root, out);
    for (ty, target, external) in std::mem::take(&mut out.kept.root) {
        root.add_raw(&ty, &target, external);
    }
}
