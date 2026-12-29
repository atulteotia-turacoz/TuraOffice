//! The TuraExcel document model: workbooks, sheets, a copy-on-write cell store, interned
//! styles, defined names, tables, conditional formats, validation, comments, charts and print
//! settings. Pure data; calculation lives in `turaexcel-calc`.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

pub mod b64;
pub mod cell;
mod cellmap;
pub mod custom_properties;
pub mod data_table;
pub mod drawn;
pub mod features;
pub mod icon_set;
pub mod macros;
pub mod named_styles;
pub mod paper;
pub mod password;
pub mod preserved;
pub mod preset;
pub mod python;
pub mod rich;
pub mod sheet;
pub mod stacking;
pub mod store;
pub mod style;
pub mod workbook;

pub use cell::{Cell, CellPicture, Formula};
pub use custom_properties::CustomProperties;
pub use data_table::{DataTable, MAX_DATA_TABLE_CELLS, TableInput, TableStale, TableTrial};
pub use drawn::{
    ControlSource, EMU_PER_PX, FileControl, FileCorner, FileFrame, FileLook, FilePlace, FileSpot, Frame, FrameExt, Look, LookColors, LookPart,
    LookRead, LookSource, Rgba, TextCell,
};
pub use features::*;
pub use macros::*;
pub use password::PasswordHash;
pub use preserved::{
    DroppedPart, LostLink, OptionOrder, Preserved, PreservedChart, PreservedChartSource, PreservedGroup, PreservedLine, PreservedOption,
    PreservedOptions, PreservedPart, PreservedRef, PreservedRel, PreservedSheet, PreservedXml,
};
pub use preset::{PresetShape, ShapeGroup};
pub use python::{PyCode, PyOutput};
pub use rich::{EditedRuns, RichText, TextRun};
pub use sheet::{DEFAULT_COL_WIDTH, DEFAULT_ROW_HEIGHT, LineIndex, Sheet, SheetUid, SheetViewMode, SheetViewZooms, Visibility, points_to_chars};
pub use stacking::ObjAt;
pub use store::CellStore;
pub use style::{
    Alignment, Applied, BorderLine, BorderStyle, Borders, Color, FileTheme, Fill, Font, HAlign, NumFmt, PatternType, ReadingOrder, Style, StyleId,
    StyleTable, Theme, ThemeFace, ThemeSource, Underline, VAlign, VertAlign,
};
pub use workbook::{
    CalcMode, CalcSettings, DefinedName, DefinedNames, DocProps, EQUATION_BUDGET_MESSAGE, IndirectReferenceSyntax, MAX_EQUATION_LAYOUT_BYTES,
    NamesMut, PhoneticProps, PhoneticRun, PhoneticString, RefHost, ScriptDefault, ShowObjects, TextDefaults, Workbook, WorkbookView,
    WriteReservation,
};

/// Font used for new workbooks. Only a name: renderers substitute an available open font
/// (e.g. the metric-compatible Carlito) when it isn't installed.
pub const DEFAULT_FONT: &str = "Calibri";
pub const DEFAULT_FONT_SIZE: f32 = 11.0;
