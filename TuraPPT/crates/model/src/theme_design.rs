//! The look of each built-in theme beyond its colours and fonts: a background and a few simple
//! shapes on the slide master, the Title Slide and the Section Header layouts.
//!
//! Every design here is our own: bars, bands and circles in the theme's colour slots, so a
//! colour variant or another colour scheme recolours them. Positions are on a 960 × 540 slide
//! and scale with the slide size; every shape stays inside the slide.

use turappt_color::{ColorTransform, SchemeSlot};
use turappt_geom::{Size, Xfrm};

use crate::style::{ColorRef, Gradient, GradientShape, GradientStop, Line};
use crate::{Background, Fill, LayoutType, Master, Shape, ShapeId, ShapeKind};

/// One shape of a design: a preset (`rect`, `ellipse`), its box on a 960 × 540 slide, its colour
/// slot and its opacity in thousandths of a percent (100 000 = opaque).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deco {
    pub preset: &'static str,
    pub rect: [f64; 4],
    pub slot: SchemeSlot,
    pub alpha: i32,
}

/// A background in the theme's colours: one slot, or a top-to-bottom blend of two.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BgDesign {
    pub from: SchemeSlot,
    pub to: Option<SchemeSlot>,
}

/// A built-in theme's master and layout decoration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeDesign {
    /// The slide master's background; `None` keeps the plain background (Background 1).
    pub master_bg: Option<BgDesign>,
    /// Shapes on the slide master, so on every layout that shows master graphics.
    pub master: &'static [Deco],
    /// The Title Slide layout's own background.
    pub title_bg: Option<BgDesign>,
    /// Shapes on the Title Slide layout.
    pub title: &'static [Deco],
    /// The Title Slide layout hides the master's shapes (Hide Background Graphics).
    pub title_hides_master: bool,
    /// Shapes on the Section Header layout.
    pub section: &'static [Deco],
}

const fn d(preset: &'static str, rect: [f64; 4], slot: SchemeSlot, alpha: i32) -> Deco {
    Deco { preset, rect, slot, alpha }
}

const OPAQUE: i32 = 100_000;

const fn solid(from: SchemeSlot) -> Option<BgDesign> {
    Some(BgDesign { from, to: None })
}

use SchemeSlot::{Accent1, Accent2, Accent3, Accent5, Bg2, Tx1, Tx2};

static DESIGNS: &[(&str, ThemeDesign)] = &[
    (
        "Harbor",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 0.0, 14.0, 540.0], Accent1, OPAQUE)],
            title_bg: None,
            title: &[d("rect", [0.0, 0.0, 960.0, 64.0], Accent1, OPAQUE), d("rect", [0.0, 64.0, 960.0, 6.0], Accent2, OPAQUE)],
            title_hides_master: true,
            section: &[d("rect", [14.0, 135.0, 10.0, 345.0], Accent2, OPAQUE)],
        },
    ),
    (
        "Ember",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 532.0, 960.0, 8.0], Accent1, OPAQUE), d("rect", [0.0, 528.0, 320.0, 4.0], Accent2, OPAQUE)],
            title_bg: solid(Bg2),
            title: &[d("rect", [0.0, 0.0, 24.0, 540.0], Accent1, OPAQUE), d("rect", [24.0, 0.0, 8.0, 540.0], Accent2, OPAQUE)],
            title_hides_master: true,
            section: &[d("rect", [0.0, 135.0, 24.0, 345.0], Accent1, OPAQUE)],
        },
    ),
    (
        "Meadow",
        ThemeDesign {
            master_bg: Some(BgDesign { from: SchemeSlot::Bg1, to: Some(Bg2) }),
            master: &[d("ellipse", [884.0, 20.0, 56.0, 56.0], Accent2, 35_000)],
            title_bg: None,
            title: &[d("ellipse", [40.0, 340.0, 170.0, 170.0], Accent1, 30_000), d("ellipse", [750.0, 30.0, 170.0, 170.0], Accent2, 35_000)],
            title_hides_master: true,
            section: &[d("ellipse", [770.0, 370.0, 150.0, 150.0], Accent1, 30_000)],
        },
    ),
    (
        "Nocturne",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 0.0, 960.0, 6.0], Accent1, OPAQUE), d("rect", [0.0, 6.0, 960.0, 2.0], Accent2, OPAQUE)],
            title_bg: None,
            title: &[d("ellipse", [640.0, 200.0, 300.0, 300.0], Accent1, 25_000), d("ellipse", [760.0, 30.0, 160.0, 160.0], Accent3, 25_000)],
            title_hides_master: true,
            section: &[d("rect", [40.0, 150.0, 6.0, 210.0], Accent1, OPAQUE)],
        },
    ),
    (
        "Paper",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [60.0, 137.0, 840.0, 1.5], Tx1, 60_000)],
            title_bg: solid(Bg2),
            title: &[d("rect", [120.0, 279.0, 720.0, 1.5], Tx1, 60_000)],
            title_hides_master: true,
            section: &[],
        },
    ),
    (
        "Coral Reef",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 0.0, 960.0, 10.0], Accent1, OPAQUE)],
            title_bg: solid(Bg2),
            title: &[d("rect", [0.0, 440.0, 960.0, 100.0], Accent1, 90_000), d("rect", [0.0, 430.0, 960.0, 10.0], Accent5, OPAQUE)],
            title_hides_master: true,
            section: &[d("rect", [0.0, 480.0, 960.0, 60.0], Accent1, 90_000)],
        },
    ),
    (
        "Slate",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 0.0, 8.0, 540.0], Tx2, OPAQUE), d("rect", [8.0, 0.0, 4.0, 540.0], Accent1, OPAQUE)],
            title_bg: solid(Bg2),
            title: &[d("rect", [120.0, 277.0, 160.0, 5.0], Accent1, OPAQUE)],
            title_hides_master: false,
            section: &[d("rect", [12.0, 135.0, 6.0, 345.0], Accent2, OPAQUE)],
        },
    ),
    (
        "Clinical",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 0.0, 960.0, 8.0], SchemeSlot::Accent1, OPAQUE)],
            title_bg: None,
            title: &[
                d("rect", [0.0, 0.0, 960.0, 56.0], SchemeSlot::Accent1, OPAQUE),
                d("rect", [0.0, 56.0, 960.0, 6.0], SchemeSlot::Accent2, OPAQUE),
            ],
            title_hides_master: true,
            section: &[d("rect", [65.0, 128.0, 120.0, 6.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Pulse",
        ThemeDesign {
            master_bg: None,
            master: &[
                d("rect", [0.0, 520.0, 960.0, 20.0], SchemeSlot::Accent1, OPAQUE),
                d("rect", [0.0, 516.0, 960.0, 4.0], SchemeSlot::Accent2, OPAQUE),
            ],
            title_bg: solid(SchemeSlot::Bg2),
            title: &[
                d("rect", [0.0, 430.0, 960.0, 110.0], SchemeSlot::Accent1, 90000),
                d("rect", [0.0, 424.0, 960.0, 6.0], SchemeSlot::Accent2, OPAQUE),
            ],
            title_hides_master: true,
            section: &[d("rect", [0.0, 500.0, 960.0, 40.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Helix",
        ThemeDesign {
            master_bg: None,
            master: &[d("ellipse", [900.0, 480.0, 40.0, 40.0], SchemeSlot::Accent2, 40000)],
            title_bg: None,
            title: &[
                d("ellipse", [600.0, 120.0, 340.0, 340.0], SchemeSlot::Accent1, 25000),
                d("ellipse", [720.0, 30.0, 200.0, 200.0], SchemeSlot::Accent2, 30000),
                d("ellipse", [40.0, 400.0, 120.0, 120.0], SchemeSlot::Accent3, 30000),
            ],
            title_hides_master: true,
            section: &[d("ellipse", [760.0, 340.0, 180.0, 180.0], SchemeSlot::Accent1, 30000)],
        },
    ),
    (
        "Vital",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 0.0, 18.0, 540.0], SchemeSlot::Accent1, OPAQUE)],
            title_bg: None,
            title: &[
                d("rect", [0.0, 0.0, 96.0, 540.0], SchemeSlot::Accent1, OPAQUE),
                d("rect", [96.0, 0.0, 8.0, 540.0], SchemeSlot::Accent2, OPAQUE),
            ],
            title_hides_master: true,
            section: &[d("rect", [0.0, 135.0, 18.0, 345.0], SchemeSlot::Accent2, OPAQUE)],
        },
    ),
    (
        "Cohort",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [60.0, 137.0, 840.0, 1.5], SchemeSlot::Tx1, 60000)],
            title_bg: solid(SchemeSlot::Bg2),
            title: &[d("rect", [120.0, 279.0, 720.0, 2.0], SchemeSlot::Accent1, OPAQUE)],
            title_hides_master: true,
            section: &[d("rect", [65.0, 358.0, 200.0, 3.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Lumen",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [920.0, 0.0, 40.0, 40.0], SchemeSlot::Accent1, OPAQUE)],
            title_bg: None,
            title: &[
                d("rect", [0.0, 0.0, 110.0, 110.0], SchemeSlot::Accent1, 85000),
                d("rect", [850.0, 430.0, 110.0, 110.0], SchemeSlot::Accent2, 85000),
            ],
            title_hides_master: true,
            section: &[d("rect", [0.0, 0.0, 110.0, 110.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Apex",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 512.0, 960.0, 28.0], SchemeSlot::Tx2, OPAQUE)],
            title_bg: None,
            title: &[
                d("rect", [0.0, 420.0, 960.0, 120.0], SchemeSlot::Tx2, OPAQUE),
                d("rect", [0.0, 414.0, 960.0, 6.0], SchemeSlot::Accent1, OPAQUE),
            ],
            title_hides_master: true,
            section: &[d("rect", [0.0, 490.0, 960.0, 50.0], SchemeSlot::Tx2, OPAQUE)],
        },
    ),
    (
        "Sage",
        ThemeDesign {
            master_bg: Some(BgDesign { from: SchemeSlot::Bg1, to: Some(SchemeSlot::Bg2) }),
            master: &[d("rect", [60.0, 505.0, 120.0, 3.0], SchemeSlot::Accent1, OPAQUE)],
            title_bg: Some(BgDesign { from: SchemeSlot::Bg2, to: Some(SchemeSlot::Bg1) }),
            title: &[d("rect", [120.0, 280.0, 160.0, 4.0], SchemeSlot::Accent1, OPAQUE)],
            title_hides_master: true,
            section: &[d("rect", [65.0, 358.0, 160.0, 4.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Tidal",
        ThemeDesign {
            master_bg: None,
            master: &[d("ellipse", [840.0, 420.0, 100.0, 100.0], SchemeSlot::Accent1, 20000)],
            title_bg: None,
            title: &[
                d("rect", [0.0, 440.0, 960.0, 100.0], SchemeSlot::Accent1, 90000),
                d("ellipse", [700.0, 20.0, 240.0, 240.0], SchemeSlot::Accent2, 25000),
            ],
            title_hides_master: true,
            section: &[d("rect", [0.0, 486.0, 960.0, 54.0], SchemeSlot::Accent1, 85000)],
        },
    ),
    (
        "Aurora",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 0.0, 960.0, 4.0], SchemeSlot::Accent1, OPAQUE)],
            title_bg: None,
            title: &[
                d("ellipse", [560.0, 120.0, 400.0, 400.0], SchemeSlot::Accent2, 20000),
                d("ellipse", [700.0, 20.0, 200.0, 200.0], SchemeSlot::Accent1, 25000),
            ],
            title_hides_master: true,
            section: &[d("ellipse", [700.0, 280.0, 240.0, 240.0], SchemeSlot::Accent1, 20000)],
        },
    ),
    (
        "Granite",
        ThemeDesign {
            master_bg: None,
            master: &[
                d("rect", [20.0, 20.0, 920.0, 2.0], SchemeSlot::Accent1, 70000),
                d("rect", [20.0, 518.0, 920.0, 2.0], SchemeSlot::Accent1, 70000),
                d("rect", [20.0, 20.0, 2.0, 500.0], SchemeSlot::Accent1, 70000),
                d("rect", [938.0, 20.0, 2.0, 500.0], SchemeSlot::Accent1, 70000),
            ],
            title_bg: solid(SchemeSlot::Bg2),
            title: &[d("rect", [120.0, 277.0, 180.0, 4.0], SchemeSlot::Accent1, OPAQUE)],
            title_hides_master: false,
            section: &[d("rect", [65.0, 358.0, 140.0, 4.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Saffron",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 0.0, 960.0, 8.0], SchemeSlot::Accent1, OPAQUE)],
            title_bg: None,
            title: &[
                d("rect", [0.0, 0.0, 960.0, 56.0], SchemeSlot::Accent1, OPAQUE),
                d("rect", [0.0, 56.0, 960.0, 6.0], SchemeSlot::Accent2, OPAQUE),
            ],
            title_hides_master: true,
            section: &[d("rect", [65.0, 128.0, 120.0, 6.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Indigo",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 0.0, 18.0, 540.0], SchemeSlot::Accent1, OPAQUE)],
            title_bg: None,
            title: &[
                d("rect", [0.0, 0.0, 96.0, 540.0], SchemeSlot::Accent1, OPAQUE),
                d("rect", [96.0, 0.0, 8.0, 540.0], SchemeSlot::Accent2, OPAQUE),
            ],
            title_hides_master: true,
            section: &[d("rect", [0.0, 135.0, 18.0, 345.0], SchemeSlot::Accent2, OPAQUE)],
        },
    ),
    (
        "Orchid",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [920.0, 0.0, 40.0, 40.0], SchemeSlot::Accent1, OPAQUE)],
            title_bg: None,
            title: &[
                d("rect", [0.0, 0.0, 110.0, 110.0], SchemeSlot::Accent1, 85000),
                d("rect", [850.0, 430.0, 110.0, 110.0], SchemeSlot::Accent2, 85000),
            ],
            title_hides_master: true,
            section: &[d("rect", [0.0, 0.0, 110.0, 110.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Citrus",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 512.0, 960.0, 28.0], SchemeSlot::Tx2, OPAQUE)],
            title_bg: None,
            title: &[
                d("rect", [0.0, 420.0, 960.0, 120.0], SchemeSlot::Tx2, OPAQUE),
                d("rect", [0.0, 414.0, 960.0, 6.0], SchemeSlot::Accent1, OPAQUE),
            ],
            title_hides_master: true,
            section: &[d("rect", [0.0, 490.0, 960.0, 50.0], SchemeSlot::Tx2, OPAQUE)],
        },
    ),
    (
        "Glacier",
        ThemeDesign {
            master_bg: Some(BgDesign { from: SchemeSlot::Bg1, to: Some(SchemeSlot::Bg2) }),
            master: &[d("rect", [60.0, 505.0, 120.0, 3.0], SchemeSlot::Accent1, OPAQUE)],
            title_bg: Some(BgDesign { from: SchemeSlot::Bg2, to: Some(SchemeSlot::Bg1) }),
            title: &[d("rect", [120.0, 280.0, 160.0, 4.0], SchemeSlot::Accent1, OPAQUE)],
            title_hides_master: true,
            section: &[d("rect", [65.0, 358.0, 160.0, 4.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Terracotta",
        ThemeDesign {
            master_bg: None,
            master: &[d("ellipse", [840.0, 420.0, 100.0, 100.0], SchemeSlot::Accent1, 20000)],
            title_bg: None,
            title: &[
                d("rect", [0.0, 440.0, 960.0, 100.0], SchemeSlot::Accent1, 90000),
                d("ellipse", [700.0, 20.0, 240.0, 240.0], SchemeSlot::Accent2, 25000),
            ],
            title_hides_master: true,
            section: &[d("rect", [0.0, 486.0, 960.0, 54.0], SchemeSlot::Accent1, 85000)],
        },
    ),
    (
        "Mint",
        ThemeDesign {
            master_bg: None,
            master: &[d("ellipse", [900.0, 480.0, 40.0, 40.0], SchemeSlot::Accent2, 40000)],
            title_bg: None,
            title: &[
                d("ellipse", [600.0, 120.0, 340.0, 340.0], SchemeSlot::Accent1, 25000),
                d("ellipse", [720.0, 30.0, 200.0, 200.0], SchemeSlot::Accent2, 30000),
                d("ellipse", [40.0, 400.0, 120.0, 120.0], SchemeSlot::Accent3, 30000),
            ],
            title_hides_master: true,
            section: &[d("ellipse", [760.0, 340.0, 180.0, 180.0], SchemeSlot::Accent1, 30000)],
        },
    ),
    (
        "Midnight",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 0.0, 960.0, 6.0], SchemeSlot::Accent1, OPAQUE)],
            title_bg: None,
            title: &[d("rect", [0.0, 410.0, 960.0, 8.0], SchemeSlot::Accent1, OPAQUE), d("rect", [0.0, 418.0, 960.0, 122.0], SchemeSlot::Tx2, 12000)],
            title_hides_master: true,
            section: &[d("rect", [40.0, 150.0, 8.0, 210.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Scholar",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [60.0, 137.0, 840.0, 1.5], SchemeSlot::Tx1, 60000)],
            title_bg: solid(SchemeSlot::Bg2),
            title: &[d("rect", [120.0, 279.0, 720.0, 2.0], SchemeSlot::Accent1, OPAQUE)],
            title_hides_master: true,
            section: &[d("rect", [65.0, 358.0, 200.0, 3.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Summit",
        ThemeDesign {
            master_bg: None,
            master: &[
                d("rect", [0.0, 520.0, 960.0, 20.0], SchemeSlot::Accent1, OPAQUE),
                d("rect", [0.0, 516.0, 960.0, 4.0], SchemeSlot::Accent2, OPAQUE),
            ],
            title_bg: solid(SchemeSlot::Bg2),
            title: &[
                d("rect", [0.0, 430.0, 960.0, 110.0], SchemeSlot::Accent1, 90000),
                d("rect", [0.0, 424.0, 960.0, 6.0], SchemeSlot::Accent2, OPAQUE),
            ],
            title_hides_master: true,
            section: &[d("rect", [0.0, 500.0, 960.0, 40.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Prism",
        ThemeDesign {
            master_bg: None,
            master: &[
                d("rect", [0.0, 0.0, 240.0, 6.0], SchemeSlot::Accent1, OPAQUE),
                d("rect", [240.0, 0.0, 240.0, 6.0], SchemeSlot::Accent2, OPAQUE),
                d("rect", [480.0, 0.0, 240.0, 6.0], SchemeSlot::Accent3, OPAQUE),
                d("rect", [720.0, 0.0, 240.0, 6.0], SchemeSlot::Accent4, OPAQUE),
            ],
            title_bg: None,
            title: &[
                d("rect", [0.0, 524.0, 240.0, 16.0], SchemeSlot::Accent1, OPAQUE),
                d("rect", [240.0, 524.0, 240.0, 16.0], SchemeSlot::Accent2, OPAQUE),
                d("rect", [480.0, 524.0, 240.0, 16.0], SchemeSlot::Accent3, OPAQUE),
                d("rect", [720.0, 524.0, 240.0, 16.0], SchemeSlot::Accent4, OPAQUE),
            ],
            title_hides_master: true,
            section: &[
                d("rect", [65.0, 358.0, 60.0, 5.0], SchemeSlot::Accent1, OPAQUE),
                d("rect", [125.0, 358.0, 60.0, 5.0], SchemeSlot::Accent2, OPAQUE),
                d("rect", [185.0, 358.0, 60.0, 5.0], SchemeSlot::Accent3, OPAQUE),
                d("rect", [245.0, 358.0, 60.0, 5.0], SchemeSlot::Accent4, OPAQUE),
            ],
        },
    ),
    (
        "Cobalt",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 0.0, 960.0, 8.0], SchemeSlot::Accent1, OPAQUE)],
            title_bg: None,
            title: &[
                d("rect", [0.0, 0.0, 960.0, 56.0], SchemeSlot::Accent1, OPAQUE),
                d("rect", [0.0, 56.0, 960.0, 6.0], SchemeSlot::Accent2, OPAQUE),
            ],
            title_hides_master: true,
            section: &[d("rect", [65.0, 128.0, 120.0, 6.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Dune",
        ThemeDesign {
            master_bg: None,
            master: &[
                d("rect", [20.0, 20.0, 920.0, 2.0], SchemeSlot::Accent1, 70000),
                d("rect", [20.0, 518.0, 920.0, 2.0], SchemeSlot::Accent1, 70000),
                d("rect", [20.0, 20.0, 2.0, 500.0], SchemeSlot::Accent1, 70000),
                d("rect", [938.0, 20.0, 2.0, 500.0], SchemeSlot::Accent1, 70000),
            ],
            title_bg: solid(SchemeSlot::Bg2),
            title: &[d("rect", [120.0, 277.0, 180.0, 4.0], SchemeSlot::Accent1, OPAQUE)],
            title_hides_master: false,
            section: &[d("rect", [65.0, 358.0, 140.0, 4.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Medical Blue",
        ThemeDesign {
            master_bg: None,
            master: &[
                d("rect", [0.0, 0.0, 960.0, 8.0], SchemeSlot::Accent1, OPAQUE),
                d("rect", [916.0, 24.0, 8.0, 24.0], SchemeSlot::Accent2, OPAQUE),
                d("rect", [908.0, 32.0, 24.0, 8.0], SchemeSlot::Accent2, OPAQUE),
            ],
            title_bg: solid(SchemeSlot::Bg2),
            title: &[
                d("rect", [0.0, 0.0, 16.0, 540.0], SchemeSlot::Accent1, OPAQUE),
                d("rect", [800.0, 180.0, 40.0, 120.0], SchemeSlot::Accent1, 30000),
                d("rect", [760.0, 220.0, 120.0, 40.0], SchemeSlot::Accent1, 30000),
            ],
            title_hides_master: true,
            section: &[d("rect", [0.0, 135.0, 16.0, 345.0], SchemeSlot::Accent1, OPAQUE)],
        },
    ),
    (
        "Evidence",
        ThemeDesign {
            master_bg: None,
            master: &[d("rect", [0.0, 0.0, 18.0, 540.0], SchemeSlot::Accent1, OPAQUE)],
            title_bg: None,
            title: &[
                d("rect", [0.0, 0.0, 96.0, 540.0], SchemeSlot::Accent1, OPAQUE),
                d("rect", [96.0, 0.0, 8.0, 540.0], SchemeSlot::Accent2, OPAQUE),
            ],
            title_hides_master: true,
            section: &[d("rect", [0.0, 135.0, 18.0, 345.0], SchemeSlot::Accent2, OPAQUE)],
        },
    ),
];

/// The decoration of the built-in theme `name`, if it has one (TuraPPT, the default theme, is
/// plain).
pub fn theme_design(name: &str) -> Option<&'static ThemeDesign> {
    DESIGNS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.trim())).map(|(_, d)| d)
}

/// The colour of `deco`: its slot at its opacity.
pub fn deco_color(deco: &Deco) -> ColorRef {
    let c = ColorRef::scheme(deco.slot);
    if deco.alpha < OPAQUE { c.with(ColorTransform::Alpha(deco.alpha)) } else { c }
}

/// The background `bg` stands for.
pub fn background_of(bg: &BgDesign) -> Background {
    let fill = match bg.to {
        None => Fill::solid(ColorRef::scheme(bg.from)),
        Some(to) => Fill::Gradient(Gradient {
            stops: vec![GradientStop { pos: 0.0, color: ColorRef::scheme(bg.from) }, GradientStop { pos: 1.0, color: ColorRef::scheme(to) }],
            shape: GradientShape::Linear { angle: 90.0, scaled: false },
            flip: None,
            rotate_with_shape: true,
            tile: [0.0; 4],
        }),
    };
    Background::Fill { fill }
}

fn shapes(decos: &[Deco], size: Size, next: &mut u32) -> Vec<Shape> {
    let (sx, sy) = (size.width / 960.0, size.height / 540.0);
    decos
        .iter()
        .filter(|deco| deco.rect[2] > 0.0 && deco.rect[3] > 0.0)
        .enumerate()
        .map(|(i, deco)| {
            *next += 1;
            let [x, y, w, h] = deco.rect;
            Shape {
                id: ShapeId(*next),
                name: format!("Decoration {}", i + 1),
                xfrm: Some(Xfrm::new(x * sx, y * sy, w * sx, h * sy)),
                kind: ShapeKind::Shape,
                geom: crate::Geom::Preset { name: deco.preset.into(), adj: vec![] },
                fill: Some(Fill::solid(deco_color(deco))),
                line: Some(Line { fill: Some(Fill::None), ..Default::default() }),
                decorative: true,
                ..Default::default()
            }
        })
        .collect()
}

/// Gives `master` the design of its theme, if the theme is a built-in one with a design: the
/// background and the shapes go on the master, the Title Slide and the Section Header layouts,
/// behind their placeholders. `next` is the last object id used; ids are taken after it.
pub fn decorate(master: &mut Master, size: Size, next: &mut u32) {
    let Some(design) = theme_design(&master.theme.name) else { return };
    if let Some(bg) = &design.master_bg {
        master.background = Some(background_of(bg));
    }
    let mut on_master = shapes(design.master, size, next);
    on_master.append(&mut master.shapes);
    master.shapes = on_master;
    for layout in &mut master.layouts {
        let (decos, bg, hides) = match layout.kind {
            LayoutType::Title => (design.title, design.title_bg.as_ref(), design.title_hides_master),
            LayoutType::SectionHeader => (design.section, None, false),
            _ => continue,
        };
        if let Some(bg) = bg {
            layout.background = Some(background_of(bg));
        }
        if hides {
            layout.show_master_shapes = false;
        }
        let mut own = shapes(decos, size, next);
        own.append(&mut layout.shapes);
        layout.shapes = own;
    }
}

#[cfg(test)]
mod tests {
    use super::DESIGNS;

    /// Master and layout graphics stay on the slide: the editor would draw them on the pasteboard.
    #[test]
    fn every_shape_is_inside_the_slide() {
        for (name, d) in DESIGNS {
            for deco in d.master.iter().chain(d.title).chain(d.section) {
                let [x, y, w, h] = deco.rect;
                assert!(x >= 0.0 && y >= 0.0 && x + w <= 960.0 && y + h <= 540.0, "{name}: {:?}", deco.rect);
            }
        }
    }
}
