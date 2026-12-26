//! The numbers of VML shapes. They are given out in blocks of 1024, and no block may be in two
//! drawings of a workbook, whatever the drawings are for: notes, form controls, embedded objects or
//! the pictures of headers and footers. Kept drawings stay in their blocks as far as that can be.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use turaexcel_model::{PreservedPart, Workbook};

use super::{CT_VML, normalize};

const BLOCK: u64 = 1024;
/// How the VML and the drawing name shape `n`.
const NAME: &str = "_x0000_s";

/// A kept drawing: the sheet it belongs to (`None` for one of the workbook's) and its part.
type Drawing = (Option<usize>, String);

/// What becomes of the blocks of a kept drawing.
#[derive(Clone, Default)]
pub(super) struct Moved {
    /// The new numbers of the blocks that another drawing has.
    blocks: BTreeMap<u64, u64>,
    /// The blocks the drawing lists from now on.
    listed: Vec<u64>,
}

/// Which blocks the drawings of a workbook have.
#[derive(Default)]
pub(super) struct VmlBlocks {
    kept: HashMap<Drawing, Moved>,
    /// The first block and the number of blocks for what TuraExcel draws itself on a sheet.
    own: HashMap<usize, (u64, u64)>,
    /// The block of the header and footer pictures TuraExcel writes on a sheet.
    hf: HashMap<usize, u64>,
}

/// The blocks that are in use.
struct Taken {
    blocks: BTreeSet<u64>,
    /// All from 1 up to here are.
    next: u64,
}

impl Taken {
    /// The first of `n` free blocks in a row.
    fn take(&mut self, n: u64) -> u64 {
        while self.blocks.contains(&self.next) {
            self.next = self.next.saturating_add(1);
        }
        let mut first = self.next;
        while let Some(used) = self.blocks.range(first..first.saturating_add(n)).next_back() {
            first = used.saturating_add(1);
        }
        self.blocks.extend(first..first.saturating_add(n));
        first
    }
}

/// How many blocks `shapes` shapes need.
fn needed(shapes: usize) -> u64 {
    (shapes as u64).saturating_add(1).div_ceil(BLOCK).max(1)
}

impl VmlBlocks {
    pub fn of(wb: &Workbook) -> VmlBlocks {
        let mut drawings: Vec<(Drawing, BTreeSet<u64>, Vec<u64>)> = vec![];
        let mut add = |owner: Option<usize>, part: &PreservedPart, others: BTreeSet<u64>| {
            let vml = String::from_utf8_lossy(&part.data);
            let used = shape_numbers(&vml).into_iter().map(|n| n / BLOCK).chain(others).collect();
            drawings.push(((owner, normalize(&part.name)), used, listed(&vml)));
        };
        let is_vml = |q: &&PreservedPart| q.content_type.eq_ignore_ascii_case(CT_VML);
        for (si, p) in wb.sheets.iter().enumerate().filter_map(|(si, s)| Some((si, s.preserved.as_deref()?))) {
            if let Some(vml) = &p.vml {
                let listed = p.elements.iter().filter(|e| matches!(e.slot.as_str(), "controls" | "oleObjects"));
                let numbers = listed.flat_map(|e| shape_ids(&e.xml)).map(|(_, _, n)| n);
                let numbers = numbers.chain(p.groups.iter().flat_map(|g| shape_numbers(&g.xml)));
                add(Some(si), vml, numbers.map(|n| n / BLOCK).collect());
            }
            p.parts.iter().filter(is_vml).for_each(|q| add(Some(si), q, BTreeSet::new()));
        }
        let book = wb.preserved.iter().flat_map(|p| &p.parts).filter(is_vml);
        book.for_each(|q| add(None, q, BTreeSet::new()));

        let mut taken = Taken { blocks: BTreeSet::new(), next: 1 };
        // Blocks with shapes in them stay with the first drawing that has them. One that is only
        // listed goes to a drawing that needs it.
        let clashes: Vec<Vec<u64>> =
            drawings.iter().map(|(_, used, _)| used.iter().copied().filter(|b| !taken.blocks.insert(*b)).collect()).collect();
        let spare: Vec<BTreeSet<u64>> = drawings
            .iter()
            .map(|(_, used, listed)| listed.iter().copied().filter(|b| !used.contains(b) && taken.blocks.insert(*b)).collect())
            .collect();
        let mut out = VmlBlocks::default();
        for (((drawing, used, listed), clashes), spare) in drawings.iter().zip(clashes).zip(&spare) {
            let blocks: BTreeMap<u64, u64> = clashes.into_iter().map(|b| (b, taken.take(1))).collect();
            let mut now: Vec<u64> = vec![];
            let mut seen = BTreeSet::new();
            let there = listed.iter().filter(|b| used.contains(b) || spare.contains(b));
            for b in there.chain(used).map(|b| blocks.get(b).copied().unwrap_or(*b)) {
                if seen.insert(b) {
                    now.push(b);
                }
            }
            out.kept.insert(drawing.clone(), Moved { blocks, listed: now });
        }
        for (si, sheet) in wb.sheets.iter().enumerate() {
            let shapes = sheet.comments.len().saturating_add(sheet.controls.len());
            if shapes == 0 {
                continue;
            }
            let n = needed(shapes);
            let kept = sheet.preserved.as_deref().and_then(|p| p.vml.as_ref()).map(|v| (Some(si), normalize(&v.name)));
            let spare = kept.as_ref().and_then(|k| drawings.iter().zip(&spare).find(|((d, ..), _)| d == k)).map(|(_, spare)| spare);
            // What was drawn there before has left its blocks to the drawing.
            let free = spare.and_then(|s| s.iter().copied().find(|b| *b > 0 && s.range(*b..b.saturating_add(n)).count() as u64 == n));
            let first = free.unwrap_or_else(|| taken.take(n));
            out.own.insert(si, (first, n));
            if let Some(moved) = kept.and_then(|k| out.kept.get_mut(&k)) {
                let new: Vec<u64> = (first..first.saturating_add(n)).filter(|b| !moved.listed.contains(b)).collect();
                moved.listed.extend(new);
            }
        }
        for (si, _) in wb.sheets.iter().enumerate().filter(|(_, s)| !s.print.hf_pictures.is_empty()) {
            out.hf.insert(si, taken.take(1));
        }
        out
    }

    /// The block for the header and footer pictures of sheet `si`, a drawing of their own.
    pub fn hf(&self, si: usize) -> u64 {
        self.hf.get(&si).copied().unwrap_or(1)
    }

    /// The blocks for the notes and form controls of sheet `si`, which go into one drawing.
    pub fn own(&self, si: usize) -> std::ops::Range<u64> {
        let (first, n) = self.own.get(&si).copied().unwrap_or((1, 1));
        first..first.saturating_add(n)
    }

    /// The kept drawing `part` of sheet `si`, or of the workbook.
    pub fn kept(&self, si: Option<usize>, part: &PreservedPart) -> Option<&Moved> {
        self.kept.get(&(si, normalize(&part.name)))
    }
}

impl Moved {
    fn number(&self, n: u64) -> Option<u64> {
        Some(self.blocks.get(&(n / BLOCK))?.saturating_mul(BLOCK).saturating_add(n % BLOCK))
    }

    /// `x` with the new numbers of the shapes it names.
    fn names<'x>(&self, x: &'x str) -> Cow<'x, str> {
        if self.blocks.is_empty() {
            return Cow::Borrowed(x);
        }
        replaced(x, names(x).filter_map(|(a, b, n)| Some((a, b, self.number(n)?))))
    }

    /// The VML drawing as it is written.
    pub fn vml(&self, part: &PreservedPart) -> Option<PreservedPart> {
        let was = String::from_utf8_lossy(&part.data);
        let mut now = self.names(&was);
        if let Some((a, b)) = list_span(&now).filter(|_| listed(&now) != self.listed) {
            let list = self.listed.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
            now.to_mut().replace_range(a..b, &list);
        }
        match now {
            Cow::Borrowed(_) => None,
            Cow::Owned(now) => Some(PreservedPart { data: now.into_bytes().into(), ..part.clone() }),
        }
    }

    /// A list of controls or embedded objects, or a group of the drawing, as it is written.
    /// `twin`: an anchor of the drawing that stands for one shape, and can have its number too.
    pub fn element(&self, x: String, twin: bool) -> String {
        if self.blocks.is_empty() {
            return x;
        }
        let own: Vec<u64> = if twin { names(&x).map(|(_, _, n)| n).collect() } else { vec![] };
        let x = replaced(&x, shape_ids(&x).filter_map(|(a, b, n)| Some((a, b, self.number(n)?)))).into_owned();
        let x = self.names(&x).into_owned();
        let same = |x: &str, (a, b): (usize, usize)| x.get(a..b)?.parse::<u64>().ok().filter(|n| own.contains(n));
        let ids = x.match_indices("cNvPr ").filter_map(|(i, _)| {
            let tag = x.get(i..)?.split('>').next()?;
            let (a, b) = value(tag, " id=")?;
            Some((i + a, i + b, self.number(same(&x, (i + a, i + b))?)?))
        });
        replaced(&x, ids).into_owned()
    }
}

fn replaced(x: &str, edits: impl Iterator<Item = (usize, usize, u64)>) -> Cow<'_, str> {
    let mut out = String::new();
    let mut last = 0;
    for (a, b, n) in edits {
        out.push_str(x.get(last..a).unwrap_or(""));
        out.push_str(&n.to_string());
        last = b;
    }
    if last == 0 {
        return Cow::Borrowed(x);
    }
    out.push_str(x.get(last..).unwrap_or(""));
    Cow::Owned(out)
}

/// The number at `at`, and where it ends.
fn digits(x: &str, at: usize) -> Option<(usize, u64)> {
    let digits = x.get(at..)?;
    let end = digits.bytes().take(18).take_while(u8::is_ascii_digit).count();
    Some((at + end, digits.get(..end)?.parse().ok()?))
}

/// Where `x` names shapes (`_x0000_s1025`), and their numbers.
fn names(x: &str) -> impl Iterator<Item = (usize, usize, u64)> {
    x.match_indices(NAME).filter_map(|(i, name)| {
        let at = i + name.len();
        let (end, n) = digits(x, at)?;
        Some((at, end, n))
    })
}

/// The numbers of the shapes XML names.
pub(super) fn shape_numbers(x: &str) -> Vec<u64> {
    names(x).map(|(_, _, n)| n).collect()
}

/// Where the sheet's list names shapes (`shapeId="1025"`), and their numbers.
fn shape_ids(x: &str) -> impl Iterator<Item = (usize, usize, u64)> {
    const ATTR: &str = "shapeId=";
    x.match_indices(ATTR).filter_map(|(i, _)| {
        let (a, _) = value(x.get(i..)?, ATTR)?;
        let (end, n) = digits(x, i + a)?;
        Some((i + a, end, n))
    })
}

/// Where the first attribute `name` (`id=`) of `x` has its value, in either kind of quotes.
fn value(x: &str, name: &str) -> Option<(usize, usize)> {
    let at = x.find(name)? + name.len();
    let quote = x.get(at..)?.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let end = x.get(at + 1..)?.find(quote)?;
    Some((at + 1, at + 1 + end))
}

/// Where a VML drawing lists its blocks.
fn list_span(vml: &str) -> Option<(usize, usize)> {
    let at = vml.find("<o:idmap")?;
    let (a, b) = value(vml.get(at..)?.split('>').next()?, "data=")?;
    Some((at + a, at + b))
}

fn listed(vml: &str) -> Vec<u64> {
    let list = list_span(vml).and_then(|(a, b)| vml.get(a..b)).unwrap_or("");
    // Larger ones than shapes can have are nothing that could be kept free.
    list.split(',').filter_map(|b| b.trim().parse().ok()).filter(|b| *b < u64::from(u32::MAX)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_taken_where_enough_are_free() {
        let mut taken = Taken { blocks: BTreeSet::from([1, 3, 6, u64::MAX]), next: 1 };
        let mut had = taken.blocks.clone();
        for n in [2, 1, 3] {
            let first = taken.take(n);
            for b in first..first + n {
                assert!(had.insert(b), "{b} of {first} and {n} is taken");
            }
        }
        assert_eq!(had, taken.blocks);
    }
}
