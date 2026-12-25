//! What the file an object was read from says about it, beyond what TuraExcel models: the exact
//! place its anchor gives it ([`FilePlace`]), and the look of a shape or picture ([`FileLook`]) or
//! of a form control ([`FileControl`]).
//! A save writes them back, with only what was edited since written into them. They say what they
//! stand for, so an edit made by any command is found by comparing, not by being told.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use turaexcel_core::{CellRef, MAX_COLS, MAX_ROWS};

use crate::features::{Anchor, AnchorMode, FormControl, Image, ObjectLink, Shape, ShapeFormat, ShapeKind};
use crate::preserved::PreservedRel;
use crate::sheet::Sheet;
use crate::style::{Color, Theme};

/// English metric units in a pixel of the sheet.
pub const EMU_PER_PX: f64 = 9525.0;

/// The largest difference, in pixels, between two sizes taken as the same.
const SAME: f32 = 0.01;

// ---------------------------------------------------------------- place

/// A corner of an object in the file: a column and a row (from 0), and how far into them, in
/// English metric units. The offset can be larger than the column or row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileCorner {
    pub col: u32,
    pub col_off: i64,
    pub row: u32,
    pub row_off: i64,
}

/// What an object's anchor in the file says, sizes and positions in English metric units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileSpot {
    /// From one corner to another. `stated`: the anchor says `editAs="twoCell"` in so many words.
    TwoCell { from: FileCorner, to: FileCorner, stated: bool },
    /// From a corner, with a size.
    OneCell { from: FileCorner, size: [i64; 2] },
    /// At a position on the sheet, with a size.
    Absolute { at: [i64; 2], size: [i64; 2] },
}

/// The place an object has in the file it was read from, if it was. Objects are equal whatever
/// this says: it repeats what the [`Anchor`] it belongs to says, as the file says it.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FilePlace(Option<Placed>);

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Placed {
    /// The object's id in its drawing, 0 for none: connectors name the shapes they are attached
    /// to by it.
    #[serde(default)]
    id: u32,
    spot: FileSpot,
    /// The anchor `spot` was last seen to stand for. An anchor that says something else now was
    /// edited since.
    seen: Seen,
    /// What was edited since the file was read: left, top, width, height.
    #[serde(default)]
    edited: [bool; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Seen {
    cell: CellRef,
    /// The offsets, the width and the height.
    at: [f32; 4],
    mode: AnchorMode,
}

impl PartialEq for FilePlace {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

fn to_px(emu: i64) -> f32 {
    (emu as f64 / EMU_PER_PX).clamp(0.0, 1e7) as f32
}

fn to_emu(px: f64) -> i64 {
    (px.max(0.0) * EMU_PER_PX).round() as i64
}

impl FilePlace {
    pub fn is_none(&self) -> bool {
        self.0.is_none()
    }
}

impl FileCorner {
    /// The cell, and the offsets in pixels.
    fn raw(self) -> (CellRef, [f32; 2]) {
        (CellRef::new(self.row.min(MAX_ROWS - 1), self.col.min(MAX_COLS - 1)), [to_px(self.col_off), to_px(self.row_off)])
    }

    /// [`FileCorner::raw`] on `sheet`: an offset larger than its column or row reaches to the end
    /// of it. One into a hidden column or row stays, for when it is shown.
    fn first(self, sheet: &Sheet) -> (CellRef, [f32; 2]) {
        let (cell, [dx, dy]) = self.raw();
        let inside = |offset: f32, size: f32| if size > 0.0 { offset.min(size) } else { offset };
        (cell, [inside(dx, sheet.col_width(cell.col)), inside(dy, sheet.row_height(cell.row))])
    }

    /// Where a far corner is, in pixels from the top left of `sheet`.
    fn last(self, sheet: &Sheet) -> [f64; 2] {
        let (cell, [dx, dy]) = self.raw();
        let (dx, dy) = (dx.min(sheet.col_width(cell.col)), dy.min(sheet.row_height(cell.row)));
        [sheet.col_left(cell.col) + f64::from(dx), sheet.row_top(cell.row) + f64::from(dy)]
    }

    /// The corner `[x, y]` pixels from the top left of `sheet`.
    fn at([x, y]: [f64; 2], sheet: &Sheet) -> FileCorner {
        let (col, row) = (sheet.col_at(x), sheet.row_at(y));
        FileCorner { col, col_off: to_emu(x - sheet.col_left(col)), row, row_off: to_emu(y - sheet.row_top(row)) }
    }

    /// Where it is after lines were inserted or deleted ([`Anchor::move_lines`]), and whether its
    /// own line is gone.
    fn moved(mut self, rows: bool, at: u32, map: &impl Fn(u32) -> Option<u32>) -> FileCorner {
        let (line, offset, end) = if rows { (&mut self.row, &mut self.row_off, MAX_ROWS) } else { (&mut self.col, &mut self.col_off, MAX_COLS) };
        match map(*line) {
            Some(now) => *line = now.min(end - 1),
            None => (*line, *offset) = (at, 0),
        }
        self
    }
}

impl FileSpot {
    /// The anchor an object with this spot has on `sheet`.
    fn fit(&self, sheet: &Sheet, mode: AnchorMode) -> Anchor {
        let (cell, [dx, dy], [width, height]) = match *self {
            FileSpot::TwoCell { from, to, .. } => {
                let (cell, [dx, dy]) = from.first(sheet);
                let [x2, y2] = to.last(sheet);
                let (x1, y1) = (sheet.col_left(cell.col) + f64::from(dx), sheet.row_top(cell.row) + f64::from(dy));
                (cell, [dx, dy], [(x2 - x1).max(0.0) as f32, (y2 - y1).max(0.0) as f32])
            }
            FileSpot::OneCell { from, size } => {
                let (cell, offsets) = from.raw();
                (cell, offsets, size.map(to_px))
            }
            FileSpot::Absolute { at, size } => {
                let [x, y] = at.map(|v| f64::from(to_px(v)));
                let cell = CellRef::new(sheet.row_at(y), sheet.col_at(x));
                let offsets = [(x - sheet.col_left(cell.col)).max(0.0) as f32, (y - sheet.row_top(cell.row)).max(0.0) as f32];
                (cell, offsets, size.map(to_px))
            }
        };
        Anchor { cell, dx, dy, width, height, mode, file: FilePlace(None) }
    }
}

impl Anchor {
    fn seen(&self) -> Seen {
        Seen { cell: self.cell, at: [self.dx, self.dy, self.width, self.height], mode: self.mode }
    }

    /// The anchor of the object that a file puts at `spot` of `sheet`, under `id` in its drawing.
    pub fn from_file(sheet: &Sheet, id: u32, spot: FileSpot, mode: AnchorMode) -> Anchor {
        let mut a = spot.fit(sheet, mode);
        a.file = FilePlace(Some(Placed { id, spot, seen: a.seen(), edited: [false; 4] }));
        a
    }

    /// Keeps the width and the height from `min` to `max`, which says nothing of the place in the
    /// file: that stays as it is.
    #[must_use]
    pub fn sized_within(mut self, min: f32, max: f32) -> Anchor {
        (self.width, self.height) = (self.width.clamp(min, max), self.height.clamp(min, max));
        let seen = self.seen();
        if let Some(p) = &mut self.file.0 {
            p.seen = seen;
        }
        self
    }

    /// The place in the file as it was last brought together with the anchor.
    pub fn file_spot(&self) -> Option<FileSpot> {
        self.file.0.map(|p| p.spot)
    }

    /// The id the object had in its drawing.
    pub fn file_id(&self) -> Option<u32> {
        self.file.0.map(|p| p.id).filter(|id| *id != 0)
    }

    /// Forgets the id the object had in its drawing, which another drawing can use for another.
    pub fn forget_file_id(&mut self) {
        if let Some(p) = &mut self.file.0 {
            p.id = 0;
        }
    }

    /// What was edited since the file was read: the left, the top, the width and the height.
    pub fn edited(&self) -> [bool; 4] {
        let Some(p) = &self.file.0 else { return [true; 4] };
        let ([left, top, width, height], was) = (p.edited, p.seen);
        let [dx, dy, w, h] = was.at;
        [
            left || was.cell.col != self.cell.col || dx != self.dx,
            top || was.cell.row != self.cell.row || dy != self.dy,
            width || w != self.width,
            height || h != self.height,
        ]
    }

    /// The spot a file says the object is at: as it was read, but for what was edited since and
    /// for a far corner that the object's size no longer reaches.
    pub fn spot(&self, sheet: &Sheet) -> FileSpot {
        let start = [sheet.col_left(self.cell.col) + f64::from(self.dx), sheet.row_top(self.cell.row) + f64::from(self.dy)];
        let end = [start[0] + f64::from(self.width.max(0.0)), start[1] + f64::from(self.height.max(0.0))];
        let Some(p) = &self.file.0 else {
            // An offset past the end of its column or row would be cut off there.
            let reaches = |offset: f32, size: f32| size <= 0.0 || offset <= size;
            let inside = reaches(self.dx, sheet.col_width(self.cell.col)) && reaches(self.dy, sheet.row_height(self.cell.row));
            let from = FileCorner { col: self.cell.col, col_off: to_emu(self.dx.into()), row: self.cell.row, row_off: to_emu(self.dy.into()) };
            let from = if inside { from } else { FileCorner::at(start, sheet) };
            return FileSpot::TwoCell { from, to: FileCorner::at(end, sheet), stated: false };
        };
        let (was, [dx, dy, width, height]) = (p.seen, p.seen.at);
        // An offset stays as the file has it, unless the column or row cut it off there.
        let offset = |px: f32, seen: f32, emu: i64| if px == seen && (to_px(emu) - px).abs() < SAME { emu } else { to_emu(px.into()) };
        let from = |file: FileCorner| FileCorner {
            col: self.cell.col,
            col_off: if was.cell.col == self.cell.col && dx == self.dx { file.col_off } else { offset(self.dx, dx, file.col_off) },
            row: self.cell.row,
            row_off: if was.cell.row == self.cell.row && dy == self.dy { file.row_off } else { offset(self.dy, dy, file.row_off) },
        };
        let size = |file: [i64; 2]| {
            [
                if width == self.width { file[0] } else { to_emu(self.width.into()) },
                if height == self.height { file[1] } else { to_emu(self.height.into()) },
            ]
        };
        let fit = p.spot.fit(sheet, self.mode);
        match p.spot {
            FileSpot::TwoCell { from: first, to, stated } => {
                let from = from(first);
                let mut far = FileCorner::at(end, sheet);
                let follows = self.mode == AnchorMode::MoveAndSize && was.mode == AnchorMode::MoveAndSize;
                if was.cell.col == self.cell.col && dx == self.dx && width == self.width && (follows || (fit.width - width).abs() < SAME) {
                    (far.col, far.col_off) = (to.col, to.col_off);
                }
                if was.cell.row == self.cell.row && dy == self.dy && height == self.height && (follows || (fit.height - height).abs() < SAME) {
                    (far.row, far.row_off) = (to.row, to.row_off);
                }
                FileSpot::TwoCell { from, to: far, stated }
            }
            FileSpot::OneCell { from: first, size: file } if self.mode == AnchorMode::MoveOnly => {
                FileSpot::OneCell { from: from(first), size: size(file) }
            }
            FileSpot::Absolute { at, size: file } if self.mode == AnchorMode::Absolute => {
                let same = |px: f64, emu: i64| if (px - f64::from(to_px(emu))).abs() < f64::from(SAME) { emu } else { to_emu(px) };
                FileSpot::Absolute { at: [same(start[0], at[0]), same(start[1], at[1])], size: size(file) }
            }
            _ => FileSpot::TwoCell { from: FileCorner::at(start, sheet), to: FileCorner::at(end, sheet), stated: false },
        }
    }

    /// Brings the anchor and the place in the file together after an edit of the sheet. An object
    /// that moves and sizes with the cells has the size they give it now, unless it was itself
    /// moved or resized. Says whether anything changed.
    pub fn settle(&mut self, sheet: &Sheet) -> bool {
        let Some(p) = self.file.0 else { return false };
        if p.seen != self.seen() {
            let (spot, edited) = (self.spot(sheet), self.edited());
            self.file = FilePlace(Some(Placed { spot, edited, seen: self.seen(), ..p }));
            return true;
        }
        match p.spot {
            FileSpot::TwoCell { .. } if self.mode != AnchorMode::MoveAndSize => return false,
            FileSpot::OneCell { .. } => return false,
            _ => {}
        }
        let fit = p.spot.fit(sheet, self.mode);
        let [a, b] = [self.seen(), fit.seen()];
        if a.cell == b.cell && a.at.iter().zip(b.at).all(|(a, b)| (a - b).abs() < SAME) {
            return false;
        }
        *self = Anchor { file: FilePlace(Some(Placed { seen: fit.seen(), ..p })), ..fit };
        true
    }

    /// Moves the place in the file when lines (rows, or else columns) are inserted or deleted at
    /// `at` (`map` says where a line goes, `None` for a deleted one), and the anchor with it.
    /// `sheet` already has its new lines. `None` for an object that has no place in a file, or was
    /// moved from it since.
    #[must_use]
    pub fn move_lines(&self, sheet: &Sheet, rows: bool, at: u32, map: &impl Fn(u32) -> Option<u32>) -> Option<Anchor> {
        let p = self.file.0.filter(|p| p.seen == self.seen())?;
        let moved = |from: FileCorner| from.moved(rows, at, map);
        let spot = match p.spot {
            FileSpot::TwoCell { from, to, stated } if self.mode == AnchorMode::MoveAndSize => {
                FileSpot::TwoCell { from: moved(from), to: moved(to), stated }
            }
            FileSpot::TwoCell { from, to, stated } if self.mode == AnchorMode::MoveOnly => {
                let start = moved(from);
                let shift = |line: u32, was: u32, now: u32, end: u32| line.saturating_add(now).saturating_sub(was).min(end - 1);
                let to = FileCorner { col: shift(to.col, from.col, start.col, MAX_COLS), row: shift(to.row, from.row, start.row, MAX_ROWS), ..to };
                FileSpot::TwoCell { from: start, to, stated }
            }
            FileSpot::OneCell { from, size } => FileSpot::OneCell { from: moved(from), size },
            FileSpot::TwoCell { .. } => return Some(*self),
            FileSpot::Absolute { .. } => p.spot,
        };
        let fit = spot.fit(sheet, self.mode);
        // One that only moves keeps its size, whatever its far corner says.
        let fit = if self.mode == AnchorMode::MoveOnly { Anchor { width: self.width, height: self.height, ..fit } } else { fit };
        Some(Anchor { file: FilePlace(Some(Placed { spot, seen: fit.seen(), ..p })), ..fit })
    }
}

// ---------------------------------------------------------------- look

/// What the file a chart or slicer was read from says of its frame, if it was read from one. They
/// are equal whatever this says, like [`FileLook`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FileFrame(Option<Box<Frame>>);

/// The frame of a chart or slicer in a drawing. Attributes are as the file has them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Frame {
    pub name: String,
    pub descr: String,
    pub title: String,
    pub hidden: bool,
    /// The attributes of `xdr:graphicFrame`: the macro a click runs, which TuraExcel never does.
    pub attrs: Vec<(String, String)>,
    /// What can't be done to it (`a:graphicFrameLocks`).
    pub locks: Vec<(String, String)>,
    /// The attributes of the anchor's `xdr:clientData`.
    pub client: Vec<(String, String)>,
    /// The extensions of its properties, and of its locks.
    pub ext: Vec<FrameExt>,
    pub lock_ext: Vec<FrameExt>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FrameExt {
    pub uri: String,
    /// The element in it, with the namespace declarations it needs.
    pub xml: String,
}

impl PartialEq for FileFrame {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl From<Frame> for FileFrame {
    fn from(frame: Frame) -> FileFrame {
        FileFrame((frame != Frame::default()).then(|| Box::new(frame)))
    }
}

impl FileFrame {
    pub fn is_none(&self) -> bool {
        self.0.is_none()
    }

    pub fn get(&self) -> Option<&Frame> {
        self.0.as_deref()
    }

    /// The name the file gives the object.
    pub fn name(&self) -> Option<&str> {
        self.get().map(|f| f.name.as_str()).filter(|n| !n.is_empty())
    }

    /// The file says not to show the object.
    pub fn hidden(&self) -> bool {
        self.get().is_some_and(|f| f.hidden)
    }

    /// The object is there on paper: it isn't hidden, and the file doesn't say not to print it.
    pub fn prints(&self) -> bool {
        self.get().is_none_or(|f| !f.hidden && prints(&f.client))
    }
}

/// Whether an object with these attributes of `xdr:clientData` is printed with its sheet.
fn prints(client: &[(String, String)]) -> bool {
    !client.iter().any(|(k, v)| k == "fPrintsWithSheet" && matches!(v.trim(), "0" | "false"))
}

/// The look of a shape or picture in the file it was read from, if it was. Objects are equal
/// whatever this says, like [`crate::features::EquationCache`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FileLook(Option<Box<Look>>);

impl PartialEq for FileLook {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl From<Look> for FileLook {
    fn from(look: Look) -> FileLook {
        FileLook(Some(Box::new(look)))
    }
}

impl FileLook {
    pub fn is_none(&self) -> bool {
        self.0.is_none()
    }

    pub fn get(&self) -> Option<&Look> {
        self.0.as_deref()
    }

    pub fn get_mut(&mut self) -> Option<&mut Look> {
        self.0.as_deref_mut()
    }

    /// The name the file gives the object.
    pub fn name(&self) -> Option<&str> {
        self.get().map(|l| l.source.name.as_str()).filter(|n| !n.is_empty())
    }

    /// The file says not to show the object.
    pub fn hidden(&self) -> bool {
        self.get().is_some_and(|l| l.source.hidden)
    }

    /// The object is there on paper: it isn't hidden, and the file doesn't say not to print it.
    pub fn prints(&self) -> bool {
        self.get().is_none_or(|l| !l.source.hidden && prints(&l.source.client))
    }

    pub fn byte_len(&self) -> usize {
        let parts = self.get().map(|l| l.source.parts.iter().map(|p| p.data.len()).fold(l.source.xml.len(), usize::saturating_add));
        parts.unwrap_or(0)
    }
}

/// A form control as the file it was read from has it, if it was. Controls are equal whatever this
/// says, like [`FileLook`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FileControl(Option<Arc<ControlSource>>);

/// The XML of a form control in each place a file has it in, empty where that has nothing that
/// could be kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControlSource {
    /// Its shape in the sheet's VML drawing.
    pub vml: String,
    /// Its properties part.
    pub properties: String,
    /// The `<control>` in the sheet's list.
    pub entry: String,
    /// The anchor of the hidden shape that stands for it in the drawing.
    pub twin: String,
    /// The control as TuraExcel read it. A save writes what differs from it.
    pub read: FormControl,
}

impl PartialEq for FileControl {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl From<ControlSource> for FileControl {
    fn from(source: ControlSource) -> FileControl {
        FileControl(Some(Arc::new(source)))
    }
}

impl FileControl {
    pub fn is_none(&self) -> bool {
        self.0.is_none()
    }

    pub fn get(&self) -> Option<&ControlSource> {
        self.0.as_deref()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub source: Arc<LookSource>,
    /// The cell whose text the object shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell: Option<TextCell>,
    /// The colours the object had in the file.
    pub colors: LookColors,
}

/// An object as the file has it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LookSource {
    /// The object's XML, with the namespace declarations it needs. Empty when it couldn't be kept:
    /// only the name and the colours are known then.
    pub xml: String,
    pub name: String,
    pub title: String,
    pub descr: String,
    pub hidden: bool,
    /// The attributes of the anchor's `xdr:clientData`.
    pub client: Vec<(String, String)>,
    /// The attributes of the `mc:Choice` the whole anchor is in, if it is in one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choice: Option<Vec<(String, String)>>,
    /// The relationships the XML refers to.
    pub rels: Vec<PreservedRel>,
    /// The one of them that leads to a picture's own image, which the [`Image`] holds.
    pub picture: Option<String>,
    /// The parts the others lead to.
    pub parts: Vec<LookPart>,
    /// What TuraExcel read from the XML. A save writes what differs from it.
    pub read: LookRead,
}

/// A part an object needs (the picture that fills a shape).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookPart {
    pub name: String,
    pub content_type: String,
    #[serde(with = "crate::b64::shared")]
    pub data: Arc<Vec<u8>>,
}

/// The properties of a [`Shape`] or an [`Image`] as they were read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LookRead {
    pub kind: ShapeKind,
    pub fill: Color,
    pub line: Color,
    pub text: String,
    pub format: ShapeFormat,
    pub rotation: f32,
    pub link: Option<ObjectLink>,
    pub alt: String,
}

/// The cell a shape shows the text of (`textlink` in the file).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextCell {
    /// The reference, which follows edits of the workbook as a formula on the sheet does.
    pub formula: String,
    /// What the cell showed when it was last looked at; `None` before that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<String>,
    /// The text of the shape that came from the cell. A shape with another text was given one.
    pub text: String,
}

/// Red, green, blue and opacity.
pub type Rgba = [u8; 4];

/// The colours an object has in the file, its style and the theme taken into account. `None` is
/// no fill, no line, and the usual colour of text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LookColors {
    pub fill: Option<Rgba>,
    pub line: Option<Rgba>,
    pub text: Option<Rgba>,
}

impl LookRead {
    pub fn of_shape(s: &Shape) -> LookRead {
        LookRead {
            kind: s.kind,
            fill: s.fill,
            line: s.line,
            text: s.text.clone(),
            format: s.format.clone(),
            rotation: s.rotation,
            link: s.link.clone(),
            alt: String::new(),
        }
    }

    pub fn of_image(i: &Image) -> LookRead {
        LookRead { link: i.link.clone(), alt: i.alt.clone(), ..Default::default() }
    }

    pub fn same_fill(&self, s: &Shape) -> bool {
        self.fill == s.fill && self.format.no_fill == s.format.no_fill
    }

    pub fn same_line_color(&self, s: &Shape) -> bool {
        self.line == s.line && self.format.no_line == s.format.no_line
    }
}

impl Shape {
    /// Whether a shape without a line colour has an outline all the same, in the usual colour: not
    /// one whose file says what it has.
    pub fn implied_line(&self) -> bool {
        self.file.is_none() || matches!(self.kind, ShapeKind::Line | ShapeKind::Arrow) || self.format.line_width_pt.is_some()
    }

    /// The colours to draw the shape with: those it was given, else those it had in the file. Ink
    /// is TuraExcel's own: its width says how transparent it is.
    pub fn colors(&self, theme: &Theme) -> LookColors {
        let given = |c: Color, a: u8| c.resolve(theme).map(|[r, g, b]| [r, g, b, a]);
        let text = self.format.text_color.and_then(|c| given(c, 255));
        let line = |a| given(self.line, a).filter(|_| !self.format.no_line);
        let Some(look) = self.file.get().filter(|_| self.kind != ShapeKind::Ink) else {
            return LookColors { fill: given(self.fill, 255), line: line(255), text };
        };
        let (read, was) = (&look.source.read, look.colors);
        LookColors {
            // A new colour keeps the transparency.
            fill: if read.same_fill(self) { was.fill } else { given(self.fill, was.fill.map_or(255, |[.., a]| a)) },
            line: if read.same_line_color(self) { was.line } else { line(was.line.map_or(255, |[.., a]| a)) },
            text: if read.format.text_color == self.format.text_color { was.text } else { text },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FROM: FileCorner = FileCorner { col: 1, col_off: 9_186_333, row: 3, row_off: 12_345 };
    const TO: FileCorner = FileCorner { col: 5, col_off: 123_456, row: 9, row_off: 7 };
    const SPOT: FileSpot = FileSpot::TwoCell { from: FROM, to: TO, stated: false };

    fn wide(col: u32, width: f32) -> Sheet {
        let mut s = Sheet::new("S");
        s.cols.insert(col, crate::LineInfo { size: Some(width), ..Default::default() });
        s
    }

    #[test]
    fn an_offset_past_its_column_ends_with_it_and_no_size_is_negative() {
        let s = Sheet::new("S");
        let a = Anchor::from_file(&s, 2, SPOT, AnchorMode::MoveAndSize);
        assert_eq!(a.dx, s.col_width(1));
        assert_eq!(a.spot(&s), SPOT);
        let back = FileSpot::TwoCell { from: FROM, to: FileCorner { col_off: 100, ..FROM }, stated: false };
        let a = Anchor::from_file(&s, 2, back, AnchorMode::MoveAndSize);
        assert_eq!((a.width, a.spot(&s)), (0.0, back));
    }

    #[test]
    fn a_moved_object_still_follows_the_width_of_its_columns() {
        let mut a = Anchor::from_file(&Sheet::new("S"), 2, SPOT, AnchorMode::MoveAndSize);
        a.cell.row = 20;
        let was = a.width;
        assert!(a.settle(&Sheet::new("S")));
        assert!(a.settle(&wide(3, 300.0)) && a.width > was);
        assert_eq!(a.edited(), [false, true, false, false]);
        let FileSpot::TwoCell { from, to, .. } = a.spot(&wide(3, 300.0)) else { panic!("{a:?}") };
        assert_eq!((from.col_off, from.row, to.col, to.col_off), (FROM.col_off, 20, TO.col, TO.col_off));
    }

    #[test]
    fn an_object_of_turaexcel_is_placed_inside_the_cell_it_starts_in() {
        let s = Sheet::new("S");
        let a = Anchor { dx: s.col_width(0) * 2.5, width: 10.0, ..Default::default() };
        let FileSpot::TwoCell { from, .. } = a.spot(&s) else { panic!() };
        assert_eq!(from.col, 2);
        assert!((from.last(&s)[0] - f64::from(a.dx)).abs() < 0.001);
    }
}
