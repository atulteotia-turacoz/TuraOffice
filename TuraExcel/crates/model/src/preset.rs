//! PresetShape shapes: the DrawingML preset geometries (`a:prstGeom prst`, ECMA-376 Part 1, 20.1.10.56)
//! that Insert › Shapes offers beyond the first few [`crate::ShapeKind`]s, and their outlines at the
//! default adjustments. The grid, the PDF writer and the shape gallery all draw from
//! [`PresetShape::geometry`], so a shape looks the same in each. A shape read from a file keeps the
//! file's own geometry XML (its adjustments included) when it is saved again.

use serde::{Deserialize, Serialize};

/// A point, in the units the geometry was asked for (x right, y down).
pub type P = [f32; 2];

/// One piece of a shape's drawing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    /// Outlines. Filled together by the even-odd rule, so a ring inside another is a hole.
    pub rings: Vec<Vec<P>>,
    pub fill: bool,
    pub stroke: bool,
    /// Whether each ring's outline closes on itself (an open ring is a line or a curve).
    pub closed: bool,
    /// The fill made darker (above 0) or lighter (below 0) by this fraction: the faces of a cube.
    pub shade: f32,
}

/// What a preset shape draws, piece by piece, in painting order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Geometry {
    pub parts: Vec<Part>,
    /// Arrowheads in the line colour: (tip, a point the line comes from).
    pub heads: Vec<(P, P)>,
}

impl Geometry {
    fn one(ring: Vec<P>) -> Geometry {
        Geometry { parts: vec![solid(vec![ring])], heads: Vec::new() }
    }

    fn with(mut self, part: Part) -> Geometry {
        self.parts.push(part);
        self
    }

    /// The geometry with every point moved by `f`.
    fn map(self, f: impl Fn(P) -> P) -> Geometry {
        Geometry {
            parts: self
                .parts
                .into_iter()
                .map(|p| Part { rings: p.rings.into_iter().map(|r| r.into_iter().map(&f).collect()).collect(), ..p })
                .collect(),
            heads: self.heads.into_iter().map(|(a, b)| (f(a), f(b))).collect(),
        }
    }
}

/// A filled and outlined piece.
fn solid(rings: Vec<Vec<P>>) -> Part {
    Part { rings, fill: true, stroke: true, closed: true, shade: 0.0 }
}

/// A filled piece, shaded, with its outline.
fn shaded(ring: Vec<P>, shade: f32) -> Part {
    Part { shade, ..solid(vec![ring]) }
}

/// A filled piece with no outline.
fn fill_only(rings: Vec<Vec<P>>) -> Part {
    Part { stroke: false, ..solid(rings) }
}

/// Lines only.
fn lines(rings: Vec<Vec<P>>, closed: bool) -> Part {
    Part { rings, fill: false, stroke: true, closed, shade: 0.0 }
}

/// The groups of the Shapes gallery, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShapeGroup {
    Lines,
    Rectangles,
    Basic,
    BlockArrows,
    Equation,
    Flowchart,
    StarsBanners,
    Callouts,
}

impl ShapeGroup {
    pub const ALL: [ShapeGroup; 8] = [
        ShapeGroup::Lines,
        ShapeGroup::Rectangles,
        ShapeGroup::Basic,
        ShapeGroup::BlockArrows,
        ShapeGroup::Equation,
        ShapeGroup::Flowchart,
        ShapeGroup::StarsBanners,
        ShapeGroup::Callouts,
    ];

    /// The group's heading in the gallery (English; the interface translates it).
    pub fn label(self) -> &'static str {
        match self {
            ShapeGroup::Lines => "Lines",
            ShapeGroup::Rectangles => "Rectangles",
            ShapeGroup::Basic => "Basic Shapes",
            ShapeGroup::BlockArrows => "Block Arrows",
            ShapeGroup::Equation => "Equation Shapes",
            ShapeGroup::Flowchart => "Flowchart",
            ShapeGroup::StarsBanners => "Stars and Banners",
            ShapeGroup::Callouts => "Callouts",
        }
    }
}

macro_rules! presets {
    ($($v:ident = $prst:literal, $label:literal, $group:ident;)*) => {
        /// A preset shape. The name in the file is [`PresetShape::prst`].
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum PresetShape {
            $($v,)*
        }

        impl PresetShape {
            /// Every preset, in gallery order.
            pub const ALL: &'static [PresetShape] = &[$(PresetShape::$v,)*];

            /// The preset geometry's name in DrawingML (`a:prstGeom prst`).
            pub fn prst(self) -> &'static str {
                match self {
                    $(PresetShape::$v => $prst,)*
                }
            }

            /// What the gallery calls it (English; the interface translates it).
            pub fn label(self) -> &'static str {
                match self {
                    $(PresetShape::$v => $label,)*
                }
            }

            pub fn group(self) -> ShapeGroup {
                match self {
                    $(PresetShape::$v => ShapeGroup::$group,)*
                }
            }
        }
    };
}

presets! {
    DoubleArrow = "straightConnector1", "Double Arrow", Lines;
    Elbow = "bentConnector3", "Elbow Connector", Lines;
    ElbowArrow = "bentConnector3", "Elbow Arrow Connector", Lines;
    ElbowDoubleArrow = "bentConnector3", "Elbow Double-Arrow Connector", Lines;
    Curved = "curvedConnector3", "Curved Connector", Lines;
    CurvedArrow = "curvedConnector3", "Curved Arrow Connector", Lines;
    CurvedDoubleArrow = "curvedConnector3", "Curved Double-Arrow Connector", Lines;

    Snip1Rect = "snip1Rect", "Rectangle, One Corner Cut", Rectangles;
    Snip2SameRect = "snip2SameRect", "Rectangle, Top Corners Cut", Rectangles;
    Snip2DiagRect = "snip2DiagRect", "Rectangle, Diagonal Corners Cut", Rectangles;
    SnipRoundRect = "snipRoundRect", "Rectangle, One Corner Cut and One Rounded", Rectangles;
    Round1Rect = "round1Rect", "Rectangle, One Corner Rounded", Rectangles;
    Round2SameRect = "round2SameRect", "Rectangle, Top Corners Rounded", Rectangles;
    Round2DiagRect = "round2DiagRect", "Rectangle, Diagonal Corners Rounded", Rectangles;

    RtTriangle = "rtTriangle", "Right Triangle", Basic;
    Parallelogram = "parallelogram", "Parallelogram", Basic;
    Trapezoid = "trapezoid", "Trapezoid", Basic;
    Diamond = "diamond", "Diamond", Basic;
    Pentagon = "pentagon", "Pentagon", Basic;
    Hexagon = "hexagon", "Hexagon", Basic;
    Heptagon = "heptagon", "Heptagon", Basic;
    Octagon = "octagon", "Octagon", Basic;
    Decagon = "decagon", "Decagon", Basic;
    Dodecagon = "dodecagon", "Dodecagon", Basic;
    Pie = "pie", "Pie", Basic;
    Chord = "chord", "Chord", Basic;
    Teardrop = "teardrop", "Teardrop", Basic;
    Frame = "frame", "Frame", Basic;
    HalfFrame = "halfFrame", "Half Frame", Basic;
    Corner = "corner", "L-Shape", Basic;
    DiagStripe = "diagStripe", "Diagonal Stripe", Basic;
    Plus = "plus", "Cross", Basic;
    Plaque = "plaque", "Plaque", Basic;
    Can = "can", "Cylinder", Basic;
    Cube = "cube", "Cube", Basic;
    Bevel = "bevel", "Bevel", Basic;
    Donut = "donut", "Ring", Basic;
    NoSmoking = "noSmoking", "Prohibited Sign", Basic;
    BlockArc = "blockArc", "Block Arc", Basic;
    FoldedCorner = "foldedCorner", "Folded Corner", Basic;
    SmileyFace = "smileyFace", "Smiling Face", Basic;
    Heart = "heart", "Heart", Basic;
    LightningBolt = "lightningBolt", "Lightning Bolt", Basic;
    Sun = "sun", "Sun", Basic;
    Moon = "moon", "Moon", Basic;
    Cloud = "cloud", "Cloud", Basic;
    Arc = "arc", "Arc", Basic;
    BracketPair = "bracketPair", "Double Bracket", Basic;
    BracePair = "bracePair", "Double Brace", Basic;
    LeftBracket = "leftBracket", "Left Bracket", Basic;
    RightBracket = "rightBracket", "Right Bracket", Basic;
    LeftBrace = "leftBrace", "Left Brace", Basic;
    RightBrace = "rightBrace", "Right Brace", Basic;

    RightArrow = "rightArrow", "Right Arrow", BlockArrows;
    LeftArrow = "leftArrow", "Left Arrow", BlockArrows;
    UpArrow = "upArrow", "Up Arrow", BlockArrows;
    DownArrow = "downArrow", "Down Arrow", BlockArrows;
    LeftRightArrow = "leftRightArrow", "Left-Right Arrow", BlockArrows;
    UpDownArrow = "upDownArrow", "Up-Down Arrow", BlockArrows;
    QuadArrow = "quadArrow", "Four-Way Arrow", BlockArrows;
    LeftRightUpArrow = "leftRightUpArrow", "Left-Right-Up Arrow", BlockArrows;
    BentArrow = "bentArrow", "Bent Arrow", BlockArrows;
    UturnArrow = "uturnArrow", "U-Turn Arrow", BlockArrows;
    LeftUpArrow = "leftUpArrow", "Left-Up Arrow", BlockArrows;
    BentUpArrow = "bentUpArrow", "Bent-Up Arrow", BlockArrows;
    CurvedRightArrow = "curvedRightArrow", "Curved Right Arrow", BlockArrows;
    CurvedLeftArrow = "curvedLeftArrow", "Curved Left Arrow", BlockArrows;
    CurvedUpArrow = "curvedUpArrow", "Curved Up Arrow", BlockArrows;
    CurvedDownArrow = "curvedDownArrow", "Curved Down Arrow", BlockArrows;
    StripedRightArrow = "stripedRightArrow", "Striped Right Arrow", BlockArrows;
    NotchedRightArrow = "notchedRightArrow", "Notched Right Arrow", BlockArrows;
    HomePlate = "homePlate", "Pentagon Arrow", BlockArrows;
    Chevron = "chevron", "Chevron", BlockArrows;
    RightArrowCallout = "rightArrowCallout", "Right Arrow Callout", BlockArrows;
    DownArrowCallout = "downArrowCallout", "Down Arrow Callout", BlockArrows;
    LeftArrowCallout = "leftArrowCallout", "Left Arrow Callout", BlockArrows;
    UpArrowCallout = "upArrowCallout", "Up Arrow Callout", BlockArrows;
    LeftRightArrowCallout = "leftRightArrowCallout", "Left-Right Arrow Callout", BlockArrows;
    QuadArrowCallout = "quadArrowCallout", "Four-Way Arrow Callout", BlockArrows;
    CircularArrow = "circularArrow", "Circular Arrow", BlockArrows;

    MathPlus = "mathPlus", "Plus Sign", Equation;
    MathMinus = "mathMinus", "Minus Sign", Equation;
    MathMultiply = "mathMultiply", "Multiplication Sign", Equation;
    MathDivide = "mathDivide", "Division Sign", Equation;
    MathEqual = "mathEqual", "Equals Sign", Equation;
    MathNotEqual = "mathNotEqual", "Not Equal Sign", Equation;

    FlowChartProcess = "flowChartProcess", "Process", Flowchart;
    FlowChartAlternateProcess = "flowChartAlternateProcess", "Alternate Process", Flowchart;
    FlowChartDecision = "flowChartDecision", "Decision", Flowchart;
    FlowChartInputOutput = "flowChartInputOutput", "Data", Flowchart;
    FlowChartPredefinedProcess = "flowChartPredefinedProcess", "Predefined Process", Flowchart;
    FlowChartInternalStorage = "flowChartInternalStorage", "Internal Storage", Flowchart;
    FlowChartDocument = "flowChartDocument", "Document", Flowchart;
    FlowChartMultidocument = "flowChartMultidocument", "Multiple Documents", Flowchart;
    FlowChartTerminator = "flowChartTerminator", "Terminator", Flowchart;
    FlowChartPreparation = "flowChartPreparation", "Preparation", Flowchart;
    FlowChartManualInput = "flowChartManualInput", "Manual Input", Flowchart;
    FlowChartManualOperation = "flowChartManualOperation", "Manual Operation", Flowchart;
    FlowChartConnector = "flowChartConnector", "Connector", Flowchart;
    FlowChartOffpageConnector = "flowChartOffpageConnector", "Off-Page Connector", Flowchart;
    FlowChartPunchedCard = "flowChartPunchedCard", "Card", Flowchart;
    FlowChartPunchedTape = "flowChartPunchedTape", "Punched Tape", Flowchart;
    FlowChartSummingJunction = "flowChartSummingJunction", "Summing Junction", Flowchart;
    FlowChartOr = "flowChartOr", "Or", Flowchart;
    FlowChartCollate = "flowChartCollate", "Collate", Flowchart;
    FlowChartSort = "flowChartSort", "Sort", Flowchart;
    FlowChartExtract = "flowChartExtract", "Extract", Flowchart;
    FlowChartMerge = "flowChartMerge", "Merge", Flowchart;
    FlowChartOnlineStorage = "flowChartOnlineStorage", "Stored Data", Flowchart;
    FlowChartDelay = "flowChartDelay", "Delay", Flowchart;
    FlowChartMagneticTape = "flowChartMagneticTape", "Sequential Access Storage", Flowchart;
    FlowChartMagneticDisk = "flowChartMagneticDisk", "Magnetic Disk", Flowchart;
    FlowChartMagneticDrum = "flowChartMagneticDrum", "Direct Access Storage", Flowchart;
    FlowChartDisplay = "flowChartDisplay", "Display", Flowchart;

    IrregularSeal1 = "irregularSeal1", "Explosion 1", StarsBanners;
    IrregularSeal2 = "irregularSeal2", "Explosion 2", StarsBanners;
    Star4 = "star4", "4-Point Star", StarsBanners;
    Star5 = "star5", "5-Point Star", StarsBanners;
    Star6 = "star6", "6-Point Star", StarsBanners;
    Star7 = "star7", "7-Point Star", StarsBanners;
    Star8 = "star8", "8-Point Star", StarsBanners;
    Star10 = "star10", "10-Point Star", StarsBanners;
    Star12 = "star12", "12-Point Star", StarsBanners;
    Star16 = "star16", "16-Point Star", StarsBanners;
    Star24 = "star24", "24-Point Star", StarsBanners;
    Star32 = "star32", "32-Point Star", StarsBanners;
    Ribbon2 = "ribbon2", "Ribbon, Ends Down", StarsBanners;
    Ribbon = "ribbon", "Ribbon, Ends Up", StarsBanners;
    EllipseRibbon2 = "ellipseRibbon2", "Curved Ribbon, Ends Down", StarsBanners;
    EllipseRibbon = "ellipseRibbon", "Curved Ribbon, Ends Up", StarsBanners;
    VerticalScroll = "verticalScroll", "Vertical Scroll", StarsBanners;
    HorizontalScroll = "horizontalScroll", "Horizontal Scroll", StarsBanners;
    Wave = "wave", "Wave", StarsBanners;
    DoubleWave = "doubleWave", "Double Wave", StarsBanners;

    WedgeRectCallout = "wedgeRectCallout", "Rectangular Callout", Callouts;
    WedgeRoundRectCallout = "wedgeRoundRectCallout", "Rounded Rectangular Callout", Callouts;
    WedgeEllipseCallout = "wedgeEllipseCallout", "Oval Callout", Callouts;
    CloudCallout = "cloudCallout", "Cloud Callout", Callouts;
    Callout1 = "callout1", "Line Callout", Callouts;
    Callout2 = "callout2", "Bent Line Callout", Callouts;
    Callout3 = "callout3", "Double Bent Line Callout", Callouts;
    AccentCallout1 = "accentCallout1", "Line Callout with Accent Bar", Callouts;
    AccentCallout2 = "accentCallout2", "Bent Line Callout with Accent Bar", Callouts;
    AccentCallout3 = "accentCallout3", "Double Bent Line Callout with Accent Bar", Callouts;
    BorderCallout1 = "borderCallout1", "Line Callout with Border", Callouts;
    BorderCallout2 = "borderCallout2", "Bent Line Callout with Border", Callouts;
    BorderCallout3 = "borderCallout3", "Double Bent Line Callout with Border", Callouts;
    AccentBorderCallout1 = "accentBorderCallout1", "Line Callout with Border and Accent Bar", Callouts;
    AccentBorderCallout2 = "accentBorderCallout2", "Bent Line Callout with Border and Accent Bar", Callouts;
    AccentBorderCallout3 = "accentBorderCallout3", "Double Bent Line Callout with Border and Accent Bar", Callouts;
}

impl PresetShape {
    /// The preset a file's shape is: its geometry name, and for lines whether the line starts
    /// (`head`) or ends (`tail`) with an arrowhead. `None` for the names [`crate::ShapeKind`]
    /// covers itself (rectangle, oval, triangle, line…) and names TuraExcel doesn't draw.
    pub fn from_file(prst: &str, head: bool, tail: bool) -> Option<PresetShape> {
        let line = |plain, one, both| {
            Some(if head && tail {
                both
            } else if head || tail {
                one
            } else {
                plain
            })
        };
        match prst {
            "line" | "straightConnector1" if head && tail => Some(PresetShape::DoubleArrow),
            "bentConnector2" | "bentConnector3" | "bentConnector4" | "bentConnector5" => {
                line(PresetShape::Elbow, PresetShape::ElbowArrow, PresetShape::ElbowDoubleArrow)
            }
            "curvedConnector2" | "curvedConnector3" | "curvedConnector4" | "curvedConnector5" => {
                line(PresetShape::Curved, PresetShape::CurvedArrow, PresetShape::CurvedDoubleArrow)
            }
            _ => PresetShape::ALL.iter().copied().find(|p| p.group() != ShapeGroup::Lines && p.prst() == prst),
        }
    }

    /// The preset a command names: its DrawingML name (`star5`, `flowChartDecision`), or for the
    /// connectors the name the gallery gives them in camel case (`elbowArrow`).
    pub fn from_name(name: &str) -> Option<PresetShape> {
        let lines = [
            ("doubleArrow", PresetShape::DoubleArrow),
            ("elbow", PresetShape::Elbow),
            ("elbowArrow", PresetShape::ElbowArrow),
            ("elbowDoubleArrow", PresetShape::ElbowDoubleArrow),
            ("curved", PresetShape::Curved),
            ("curvedArrow", PresetShape::CurvedArrow),
            ("curvedDoubleArrow", PresetShape::CurvedDoubleArrow),
        ];
        lines.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, p)| *p).or_else(|| PresetShape::from_file(name, false, false))
    }

    /// The name [`PresetShape::from_name`] reads back.
    pub fn name(self) -> &'static str {
        match self {
            PresetShape::DoubleArrow => "doubleArrow",
            PresetShape::Elbow => "elbow",
            PresetShape::ElbowArrow => "elbowArrow",
            PresetShape::ElbowDoubleArrow => "elbowDoubleArrow",
            PresetShape::Curved => "curved",
            PresetShape::CurvedArrow => "curvedArrow",
            PresetShape::CurvedDoubleArrow => "curvedDoubleArrow",
            p => p.prst(),
        }
    }

    /// Whether the shape is a line (drawn, not filled; saved with its arrowheads).
    pub fn is_line(self) -> bool {
        self.group() == ShapeGroup::Lines
    }

    /// Whether a line starts (`head`) and ends (`tail`) with an arrowhead.
    pub fn arrowheads(self) -> (bool, bool) {
        match self {
            PresetShape::DoubleArrow | PresetShape::ElbowDoubleArrow | PresetShape::CurvedDoubleArrow => (true, true),
            PresetShape::ElbowArrow | PresetShape::CurvedArrow => (false, true),
            _ => (false, false),
        }
    }

    /// The size, in points, a shape is given when it is inserted without one: most are an inch and
    /// a half by one inch; the shapes drawn for a tall box (a curved arrow coming down the side, a
    /// single bracket or brace, a vertical scroll) stand up.
    pub fn default_size(self) -> (f32, f32) {
        match self {
            PresetShape::CurvedRightArrow
            | PresetShape::CurvedLeftArrow
            | PresetShape::LeftBracket
            | PresetShape::RightBracket
            | PresetShape::LeftBrace
            | PresetShape::RightBrace
            | PresetShape::VerticalScroll => (48.0, 96.0),
            PresetShape::CurvedUpArrow | PresetShape::CurvedDownArrow => (96.0, 48.0),
            _ if self.group() == ShapeGroup::Equation => (96.0, 96.0),
            _ => (144.0, 96.0),
        }
    }

    /// The shape's drawing in a `w` × `h` box at the default adjustments. Callouts reach past the
    /// box, as their pointers do in Excel.
    pub fn geometry(self, w: f32, h: f32) -> Geometry {
        let (w, h) = (finite(w), finite(h));
        match self.group() {
            ShapeGroup::Lines => line_geometry(self, w, h),
            ShapeGroup::Rectangles => rect_geometry(self, w, h),
            ShapeGroup::Basic => basic_geometry(self, w, h),
            ShapeGroup::BlockArrows => arrow_geometry(self, w, h),
            ShapeGroup::Equation => math_geometry(self, w, h),
            ShapeGroup::Flowchart => flow_geometry(self, w, h),
            ShapeGroup::StarsBanners => star_geometry(self, w, h),
            ShapeGroup::Callouts => callout_geometry(self, w, h),
        }
    }
}

fn finite(v: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.0e6) } else { 0.0 }
}

// ---------------------------------------------------------------- helpers

/// Points of an elliptical arc centred at (`cx`, `cy`), from `start` degrees through `sweep`
/// degrees (clockwise on screen when positive), both ends included.
fn arc(cx: f32, cy: f32, rx: f32, ry: f32, start: f32, sweep: f32) -> Vec<P> {
    let n = ((sweep.abs() / 5.0).ceil() as usize).clamp(2, 144);
    (0..=n)
        .map(|i| {
            let a = (start + sweep * i as f32 / n as f32).to_radians();
            [cx + rx * a.cos(), cy + ry * a.sin()]
        })
        .collect()
}

/// A whole ellipse, as a ring.
fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<P> {
    let mut pts = arc(cx, cy, rx, ry, 0.0, 360.0);
    pts.pop();
    pts
}

/// A cubic Bézier from `a` to `d`, `a` left out.
fn cubic(a: P, b: P, c: P, d: P) -> Vec<P> {
    (1..=24)
        .map(|i| {
            let t = i as f32 / 24.0;
            let u = 1.0 - t;
            let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            [k[0] * a[0] + k[1] * b[0] + k[2] * c[0] + k[3] * d[0], k[0] * a[1] + k[1] * b[1] + k[2] * c[1] + k[3] * d[1]]
        })
        .collect()
}

/// Points given as fractions of the box.
fn frac(pts: &[(f32, f32)], w: f32, h: f32) -> Vec<P> {
    pts.iter().map(|(x, y)| [x * w, y * h]).collect()
}

/// `pts` stretched to fill the box exactly (a regular polygon or star drawn in a unit circle).
fn fit(pts: Vec<P>, w: f32, h: f32) -> Vec<P> {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for [x, y] in &pts {
        x0 = x0.min(*x);
        y0 = y0.min(*y);
        x1 = x1.max(*x);
        y1 = y1.max(*y);
    }
    let (sx, sy) = ((x1 - x0).max(1e-6), (y1 - y0).max(1e-6));
    pts.into_iter().map(|[x, y]| [(x - x0) / sx * w, (y - y0) / sy * h]).collect()
}

/// A star of `n` points whose inner corners are at `inner` of the outer radius (a regular
/// polygon when `inner` is `None`), stretched to the box.
fn star(n: usize, inner: Option<f32>, w: f32, h: f32) -> Vec<P> {
    let steps = if inner.is_some() { 2 * n } else { n };
    let pts = (0..steps)
        .map(|i| {
            let a = (-90.0 + 360.0 * i as f32 / steps as f32).to_radians();
            let r = match inner {
                Some(k) if i % 2 == 1 => k,
                _ => 1.0,
            };
            [r * a.cos(), r * a.sin()]
        })
        .collect();
    fit(pts, w, h)
}

/// How a rectangle's corner is drawn.
#[derive(Clone, Copy)]
enum Corner {
    Square,
    /// Rounded, with these radii across and down.
    Round(f32, f32),
    /// Cut off this far along each side.
    Snip(f32),
    /// Rounded inwards.
    Concave(f32),
}

/// A rectangle with these corners (top left, top right, bottom right, bottom left), with `bottom`
/// put into its bottom side (a callout's pointer), right to left.
fn rect_ring(w: f32, h: f32, c: [Corner; 4], bottom: &[P]) -> Vec<P> {
    let mut out = Vec::new();
    // The corner point, and the centre angle at which its arc starts.
    let spots = [([0.0, 0.0], 180.0), ([w, 0.0], 270.0), ([w, h], 0.0), ([0.0, h], 90.0)];
    for (i, (corner, (at, start))) in c.iter().zip(spots).enumerate() {
        // Directions from the corner into the shape.
        let dx = if at[0] == 0.0 { 1.0 } else { -1.0 };
        let dy = if at[1] == 0.0 { 1.0 } else { -1.0 };
        match *corner {
            Corner::Square => out.push(at),
            Corner::Round(rx, ry) => out.extend(arc(at[0] + dx * rx, at[1] + dy * ry, rx, ry, start, 90.0)),
            Corner::Snip(d) => {
                // Clockwise: the point on the side before the corner, then the one after.
                let (a, b) = match i {
                    0 => ([0.0, d], [d, 0.0]),
                    1 => ([w - d, 0.0], [w, d]),
                    2 => ([w, h - d], [w - d, h]),
                    _ => ([d, h], [0.0, h - d]),
                };
                out.push(a);
                out.push(b);
            }
            Corner::Concave(r) => out.extend(arc(at[0], at[1], r, r, start - 90.0, -90.0)),
        }
        if i == 2 {
            out.extend_from_slice(bottom);
        }
    }
    out
}

/// A rectangle with rounded corners of this radius.
fn round_rect(w: f32, h: f32, r: f32) -> Vec<P> {
    let r = r.min(w / 2.0).min(h / 2.0);
    rect_ring(w, h, [Corner::Round(r, r); 4], &[])
}

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<P> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// The points of `ring` on the side of the line through `c` with normal `n` where
/// `n · (p - c) >= off`, clipped to that line.
fn clip_half(ring: &[P], c: P, n: P, off: f32) -> Vec<P> {
    let side = |p: &P| n[0] * (p[0] - c[0]) + n[1] * (p[1] - c[1]) - off;
    let mut out = Vec::new();
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let (sa, sb) = (side(a), side(&b));
        if sa >= 0.0 {
            out.push(*a);
        }
        if (sa >= 0.0) != (sb >= 0.0) {
            let t = sa / (sa - sb);
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out
}

/// A thick band between two ellipses round (`cx`, `cy`) from angle `a0` to `a1`, ending in an
/// arrowhead whose sides stand `e` past the band and whose tip is at angle `tip` on the middle.
/// `angles` are (`a0`, `a1`, `tip`).
fn band_arrow([cx, cy]: P, outer: (f32, f32), inner: (f32, f32), (a0, a1, tip): (f32, f32, f32), e: f32) -> Vec<P> {
    let at = |r: (f32, f32), a: f32| {
        let t = a.to_radians();
        [cx + r.0 * t.cos(), cy + r.1 * t.sin()]
    };
    let normal = |a: f32| {
        let t = a.to_radians();
        let (nx, ny) = (t.cos() / outer.0.max(1e-3), t.sin() / outer.1.max(1e-3));
        let l = (nx * nx + ny * ny).sqrt().max(1e-6);
        [nx / l, ny / l]
    };
    let mid = ((outer.0 + inner.0) / 2.0, (outer.1 + inner.1) / 2.0);
    let mut ring = arc(cx, cy, outer.0, outer.1, a0, a1 - a0);
    let n = normal(a1);
    let (o, i) = (at(outer, a1), at(inner, a1));
    ring.push([o[0] + n[0] * e, o[1] + n[1] * e]);
    ring.push(at(mid, tip));
    ring.push([i[0] - n[0] * e, i[1] - n[1] * e]);
    ring.extend(arc(cx, cy, inner.0, inner.1, a1, a0 - a1));
    ring
}

// ---------------------------------------------------------------- lines

fn line_geometry(p: PresetShape, w: f32, h: f32) -> Geometry {
    let path: Vec<P> = match p {
        PresetShape::Elbow | PresetShape::ElbowArrow | PresetShape::ElbowDoubleArrow => vec![[0.0, 0.0], [w / 2.0, 0.0], [w / 2.0, h], [w, h]],
        PresetShape::Curved | PresetShape::CurvedArrow | PresetShape::CurvedDoubleArrow => {
            let mut v = vec![[0.0, 0.0]];
            v.extend(cubic([0.0, 0.0], [w / 2.0, 0.0], [w / 2.0, h], [w, h]));
            v
        }
        _ => vec![[0.0, 0.0], [w, h]],
    };
    let (head, tail) = p.arrowheads();
    let mut heads = Vec::new();
    if head && path.len() >= 2 {
        heads.push((path[0], path[1]));
    }
    if tail && path.len() >= 2 {
        heads.push((path[path.len() - 1], path[path.len() - 2]));
    }
    Geometry { parts: vec![lines(vec![path], false)], heads }
}

// ---------------------------------------------------------------- rectangles

fn rect_geometry(p: PresetShape, w: f32, h: f32) -> Geometry {
    let ss = w.min(h);
    let d = ss * 0.16667;
    let r = Corner::Round(d, d);
    let s = Corner::Snip(d);
    let q = Corner::Square;
    let corners = match p {
        PresetShape::Snip1Rect => [q, s, q, q],
        PresetShape::Snip2SameRect => [s, s, q, q],
        PresetShape::Snip2DiagRect => [q, s, q, s],
        PresetShape::SnipRoundRect => [r, s, q, q],
        PresetShape::Round1Rect => [q, r, q, q],
        PresetShape::Round2SameRect => [r, r, q, q],
        _ => [r, q, r, q],
    };
    Geometry::one(rect_ring(w, h, corners, &[]))
}

// ---------------------------------------------------------------- basic shapes

fn basic_geometry(p: PresetShape, w: f32, h: f32) -> Geometry {
    let ss = w.min(h);
    let (hc, vc) = (w / 2.0, h / 2.0);
    match p {
        PresetShape::RtTriangle => Geometry::one(vec![[0.0, 0.0], [w, h], [0.0, h]]),
        PresetShape::Parallelogram => {
            let x = ss * 0.25;
            Geometry::one(vec![[x, 0.0], [w, 0.0], [w - x, h], [0.0, h]])
        }
        PresetShape::Trapezoid => {
            let x = ss * 0.25;
            Geometry::one(vec![[x, 0.0], [w - x, 0.0], [w, h], [0.0, h]])
        }
        PresetShape::Diamond => Geometry::one(vec![[hc, 0.0], [w, vc], [hc, h], [0.0, vc]]),
        PresetShape::Pentagon => Geometry::one(star(5, None, w, h)),
        PresetShape::Hexagon => {
            let x = ss * 0.25;
            Geometry::one(vec![[x, 0.0], [w - x, 0.0], [w, vc], [w - x, h], [x, h], [0.0, vc]])
        }
        PresetShape::Heptagon => Geometry::one(star(7, None, w, h)),
        PresetShape::Octagon => {
            let x = ss * 0.29289;
            Geometry::one(vec![[x, 0.0], [w - x, 0.0], [w, x], [w, h - x], [w - x, h], [x, h], [0.0, h - x], [0.0, x]])
        }
        PresetShape::Decagon => Geometry::one(fit(star(10, None, 1.0, 1.0).into_iter().map(|[x, y]| [y, x]).collect(), w, h)),
        PresetShape::Dodecagon => Geometry::one(star(12, None, w, h)),
        PresetShape::Pie => {
            let mut ring = arc(hc, vc, hc, vc, 0.0, 270.0);
            ring.push([hc, vc]);
            Geometry::one(ring)
        }
        PresetShape::Chord => Geometry::one(arc(hc, vc, hc, vc, 45.0, 225.0)),
        PresetShape::Teardrop => {
            let mut ring = arc(hc, vc, hc, vc, 0.0, 270.0);
            ring.push([w, 0.0]);
            Geometry::one(ring)
        }
        PresetShape::Frame => {
            let d = ss * 0.125;
            Geometry { parts: vec![solid(vec![rect(0.0, 0.0, w, h), rect(d, d, w - d, h - d)])], heads: Vec::new() }
        }
        PresetShape::HalfFrame => {
            let d = ss * 0.33333;
            Geometry::one(vec![[0.0, 0.0], [w, 0.0], [w - d, d], [d, d], [d, h - d], [0.0, h]])
        }
        PresetShape::Corner => {
            let d = ss * 0.5;
            Geometry::one(vec![[0.0, 0.0], [d, 0.0], [d, h - d], [w, h - d], [w, h], [0.0, h]])
        }
        PresetShape::DiagStripe => Geometry::one(vec![[0.0, vc], [hc, 0.0], [w, 0.0], [0.0, h]]),
        PresetShape::Plus => {
            let d = ss * 0.25;
            Geometry::one(vec![
                [d, 0.0],
                [w - d, 0.0],
                [w - d, d],
                [w, d],
                [w, h - d],
                [w - d, h - d],
                [w - d, h],
                [d, h],
                [d, h - d],
                [0.0, h - d],
                [0.0, d],
                [d, d],
            ])
        }
        PresetShape::Plaque => Geometry::one(rect_ring(w, h, [Corner::Concave(ss * 0.16667); 4], &[])),
        PresetShape::Can => cylinder(w, h, ss * 0.125, -0.2),
        PresetShape::Cube => {
            let d = ss * 0.25;
            Geometry {
                parts: vec![
                    solid(vec![rect(0.0, d, w - d, h)]),
                    shaded(vec![[0.0, d], [d, 0.0], [w, 0.0], [w - d, d]], -0.2),
                    shaded(vec![[w - d, d], [w, 0.0], [w, h - d], [w - d, h]], 0.2),
                ],
                heads: Vec::new(),
            }
        }
        PresetShape::Bevel => {
            let d = ss * 0.125;
            Geometry {
                parts: vec![
                    solid(vec![rect(d, d, w - d, h - d)]),
                    shaded(vec![[0.0, 0.0], [w, 0.0], [w - d, d], [d, d]], -0.2),
                    shaded(vec![[w, 0.0], [w, h], [w - d, h - d], [w - d, d]], 0.2),
                    shaded(vec![[w, h], [0.0, h], [d, h - d], [w - d, h - d]], 0.3),
                    shaded(vec![[0.0, h], [0.0, 0.0], [d, d], [d, h - d]], -0.1),
                ],
                heads: Vec::new(),
            }
        }
        PresetShape::Donut => {
            let d = ss * 0.25;
            Geometry { parts: vec![solid(vec![ellipse(hc, vc, hc, vc), ellipse(hc, vc, (hc - d).max(0.0), (vc - d).max(0.0))])], heads: Vec::new() }
        }
        PresetShape::NoSmoking => {
            let d = ss * 0.1875;
            let hole = ellipse(hc, vc, (hc - d).max(0.0), (vc - d).max(0.0));
            // The bar runs from the top left to the bottom right.
            let l = (w * w + h * h).sqrt().max(1e-6);
            let n = [h / l, -w / l];
            let a = clip_half(&hole, [hc, vc], n, d / 2.0);
            let b = clip_half(&hole, [hc, vc], [-n[0], -n[1]], d / 2.0);
            Geometry { parts: vec![solid(vec![ellipse(hc, vc, hc, vc), a, b])], heads: Vec::new() }
        }
        PresetShape::BlockArc => {
            let d = ss * 0.25;
            let mut ring = arc(hc, vc, hc, vc, 180.0, 180.0);
            ring.extend(arc(hc, vc, (hc - d).max(0.0), (vc - d).max(0.0), 360.0, -180.0));
            Geometry::one(ring)
        }
        PresetShape::FoldedCorner => {
            let d = ss * 0.16667;
            Geometry::one(vec![[0.0, 0.0], [w, 0.0], [w, h - d], [w - d, h], [0.0, h]])
                .with(shaded(vec![[w - d, h], [w, h - d], [w - d, h - d]], 0.2))
        }
        PresetShape::SmileyFace => {
            let (ex, ey) = (w * 0.05, h * 0.05);
            let mouth: Vec<P> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    let x = 0.3 + 0.4 * t;
                    let y = 0.7 + 0.1 * (1.0 - (2.0 * t - 1.0).powi(2));
                    [x * w, y * h]
                })
                .collect();
            Geometry::one(ellipse(hc, vc, hc, vc))
                .with(Part { shade: 0.2, ..solid(vec![ellipse(w * 0.35, h * 0.38, ex, ey), ellipse(w * 0.65, h * 0.38, ex, ey)]) })
                .with(lines(vec![mouth], false))
        }
        PresetShape::Heart => {
            let start = [hc, h / 4.0];
            let mut ring = vec![start];
            ring.extend(cubic(start, [hc + w * 10.0 / 48.0, -h / 3.0], [hc + w * 49.0 / 48.0, h / 4.0], [hc, h]));
            ring.extend(cubic([hc, h], [hc - w * 49.0 / 48.0, h / 4.0], [hc - w * 10.0 / 48.0, -h / 3.0], start));
            ring.pop();
            Geometry::one(ring)
        }
        PresetShape::LightningBolt => Geometry::one(frac(
            &[
                (0.38, 0.0),
                (0.62, 0.0),
                (0.53, 0.3),
                (0.74, 0.3),
                (0.62, 0.55),
                (0.82, 0.55),
                (0.3, 1.0),
                (0.42, 0.66),
                (0.2, 0.66),
                (0.33, 0.4),
                (0.14, 0.4),
            ],
            w,
            h,
        )),
        PresetShape::Sun => {
            let mut rings = vec![ellipse(hc, vc, w * 0.25, h * 0.25)];
            for k in 0..8 {
                let a = (k as f32 * 45.0).to_radians();
                let s = 0.14f32;
                let pt = |r: f32, da: f32| [hc + hc * r * (a + da).cos(), vc + vc * r * (a + da).sin()];
                rings.push(vec![pt(1.0, 0.0), pt(0.62, s), pt(0.62, -s)]);
            }
            Geometry { parts: vec![solid(rings)], heads: Vec::new() }
        }
        PresetShape::Moon => {
            let mut ring = arc(w, vc, w, vc, 90.0, 180.0);
            ring.extend(arc(w, vc, w * 0.5, vc, 270.0, -180.0));
            Geometry::one(ring)
        }
        PresetShape::Cloud => Geometry::one(cloud(w, h)),
        PresetShape::Arc => Geometry { parts: vec![lines(vec![arc(hc, vc, hc, vc, 270.0, 90.0)], false)], heads: Vec::new() },
        PresetShape::BracketPair | PresetShape::LeftBracket | PresetShape::RightBracket => {
            let r = ss * if p == PresetShape::BracketPair { 0.16667 } else { 0.08333 };
            let left = |rx: f32| {
                let mut v = arc(rx, r, rx, r, 270.0, -90.0);
                v.extend(arc(rx, h - r, rx, r, 180.0, -90.0));
                v
            };
            let right = |rx: f32| left(rx).into_iter().map(|[x, y]| [w - x, y]).collect::<Vec<P>>();
            let rings = match p {
                PresetShape::BracketPair => vec![left(r), right(r)],
                PresetShape::LeftBracket => vec![left(w)],
                _ => vec![right(w)],
            };
            Geometry { parts: vec![lines(rings, false)], heads: Vec::new() }
        }
        _ => braces(p, w, h),
    }
}

/// A cylinder standing up, its top an ellipse `ry` high, lightened by `top`.
fn cylinder(w: f32, h: f32, ry: f32, top: f32) -> Geometry {
    let hc = w / 2.0;
    let ry = ry.min(h / 2.0);
    let mut body = vec![[0.0, ry]];
    body.extend(arc(hc, h - ry, hc, ry, 180.0, -180.0));
    body.extend(arc(hc, ry, hc, ry, 0.0, -180.0));
    Geometry::one(body).with(shaded(ellipse(hc, ry, hc, ry), top))
}

/// A cloud: an ellipse with scalloped edges.
fn cloud(w: f32, h: f32) -> Vec<P> {
    let pts = (0..180)
        .map(|i| {
            let a = (i as f32 * 2.0).to_radians();
            let r = 0.84 + 0.16 * (a * 4.5).sin().abs().sqrt();
            [r * a.cos(), r * a.sin()]
        })
        .collect();
    fit(pts, w, h)
}

fn braces(p: PresetShape, w: f32, h: f32) -> Geometry {
    let ss = w.min(h);
    let vc = h / 2.0;
    // A left brace whose curls are `rx` wide and `ry` high, its spine at `rx`.
    let left = |rx: f32, ry: f32| {
        let x = rx;
        let mut v = arc(x + rx, ry, rx, ry, 270.0, -90.0);
        v.extend(arc(x - rx, vc - ry, rx, ry, 0.0, 90.0));
        v.extend(arc(x - rx, vc + ry, rx, ry, 270.0, 90.0));
        v.extend(arc(x + rx, h - ry, rx, ry, 180.0, -90.0));
        v
    };
    let mirror = |v: Vec<P>| v.into_iter().map(|[x, y]| [w - x, y]).collect::<Vec<P>>();
    let rings = match p {
        PresetShape::BracePair => {
            let r = ss * 0.08333;
            vec![left(r, r), mirror(left(r, r))]
        }
        PresetShape::LeftBrace => vec![left(w / 2.0, ss * 0.08333)],
        _ => vec![mirror(left(w / 2.0, ss * 0.08333))],
    };
    Geometry { parts: vec![lines(rings, false)], heads: Vec::new() }
}

// ---------------------------------------------------------------- block arrows

/// The right arrow's outline in a `w` × `h` box.
fn right_arrow(w: f32, h: f32) -> Vec<P> {
    let vc = h / 2.0;
    let dy = h / 4.0;
    let x1 = w - (w.min(h) * 0.5).min(w);
    vec![[0.0, vc - dy], [x1, vc - dy], [x1, 0.0], [w, vc], [x1, h], [x1, vc + dy], [0.0, vc + dy]]
}

/// The canonical curved arrow: a band down the left side, its head at the bottom pointing right.
fn curved_arrow(w: f32, h: f32) -> Vec<P> {
    let ss = w.min(h);
    let th = ss * 0.25;
    let e = th * 0.5;
    let cy = (h - e) / 2.0;
    let outer = (w, cy);
    let inner = ((w - th).max(0.0), (cy - th).max(0.0));
    let mid = (outer.1 + inner.1) / 2.0;
    let delta = ((ss * 0.25) / mid.max(1e-3)).to_degrees().min(60.0);
    band_arrow([w, cy], outer, inner, (270.0, 90.0 + delta, 90.0), e)
}

/// A right arrow callout: a box on the left, an arrow out of its right side.
fn right_callout(w: f32, h: f32) -> Vec<P> {
    let ss = w.min(h);
    let vc = h / 2.0;
    let (t, hw, hl) = (ss * 0.125, ss * 0.25, ss * 0.25);
    let bx = w * 0.64977;
    vec![
        [0.0, 0.0],
        [bx, 0.0],
        [bx, vc - t],
        [w - hl, vc - t],
        [w - hl, vc - hw],
        [w, vc],
        [w - hl, vc + hw],
        [w - hl, vc + t],
        [bx, vc + t],
        [bx, h],
        [0.0, h],
    ]
}

fn arrow_geometry(p: PresetShape, w: f32, h: f32) -> Geometry {
    let ss = w.min(h);
    let (hc, vc) = (w / 2.0, h / 2.0);
    let flip_x = move |[x, y]: P| [w - x, y];
    let swap = |[x, y]: P| [y, x];
    let flip_y = move |[x, y]: P| [x, h - y];
    match p {
        PresetShape::RightArrow => Geometry::one(right_arrow(w, h)),
        PresetShape::LeftArrow => Geometry::one(right_arrow(w, h)).map(flip_x),
        PresetShape::DownArrow => Geometry::one(right_arrow(h, w)).map(swap),
        PresetShape::UpArrow => Geometry::one(right_arrow(h, w)).map(swap).map(flip_y),
        PresetShape::LeftRightArrow => Geometry::one(left_right(w, h)),
        PresetShape::UpDownArrow => Geometry::one(left_right(h, w)).map(swap),
        PresetShape::QuadArrow | PresetShape::LeftRightUpArrow => {
            let (t, hw, hl) = (ss * 0.1125, ss * 0.225, ss * 0.225);
            let cy = if p == PresetShape::QuadArrow { vc } else { h - hw };
            let mut v = vec![
                [0.0, cy],
                [hl, cy - hw],
                [hl, cy - t],
                [hc - t, cy - t],
                [hc - t, hl],
                [hc - hw, hl],
                [hc, 0.0],
                [hc + hw, hl],
                [hc + t, hl],
                [hc + t, cy - t],
                [w - hl, cy - t],
                [w - hl, cy - hw],
                [w, cy],
                [w - hl, cy + hw],
                [w - hl, cy + t],
            ];
            if p == PresetShape::QuadArrow {
                v.extend([[hc + t, cy + t], [hc + t, h - hl], [hc + hw, h - hl], [hc, h], [hc - hw, h - hl], [hc - t, h - hl], [hc - t, cy + t]]);
            }
            v.extend([[hl, cy + t], [hl, cy + hw]]);
            Geometry::one(v)
        }
        PresetShape::BentArrow => {
            let (th, hw, hl) = (ss * 0.25, ss * 0.25, ss * 0.25);
            let r = ss * 0.4375;
            let top = hw - th / 2.0;
            let ri = (r - th).max(0.0);
            let mut v = vec![[0.0, h]];
            v.extend(arc(r, top + r, r, r, 180.0, 90.0));
            v.extend([[w - hl, top], [w - hl, 0.0], [w, hw], [w - hl, 2.0 * hw], [w - hl, top + th]]);
            v.extend(arc(th + ri, top + th + ri, ri, ri, 270.0, -90.0));
            v.push([th, h]);
            Geometry::one(v)
        }
        PresetShape::UturnArrow => {
            let (th, hw, hl) = (ss * 0.25, ss * 0.25, ss * 0.25);
            let end = h * 0.75;
            let (xr, xl) = (w - hw + th / 2.0, w - hw - th / 2.0);
            let r = (ss * 0.4375).min(xr / 2.0);
            let ri = (r - th).max(0.0);
            let mut v = vec![[0.0, h]];
            v.extend(arc(r, r, r, r, 180.0, 90.0));
            v.extend(arc(xr - r, r, r, r, 270.0, 90.0));
            v.extend([[xr, end - hl], [w, end - hl], [w - hw, end], [w - 2.0 * hw, end - hl], [xl, end - hl]]);
            v.extend(arc(xl - ri, th + ri, ri, ri, 0.0, -90.0));
            v.extend(arc(th + ri, th + ri, ri, ri, 270.0, -90.0));
            v.push([th, h]);
            Geometry::one(v)
        }
        PresetShape::LeftUpArrow => {
            let (t, hw, hl) = (ss * 0.125, ss * 0.25, ss * 0.25);
            let (cx, cy) = (w - hw, h - hw);
            Geometry::one(vec![
                [0.0, cy],
                [hl, cy - hw],
                [hl, cy - t],
                [cx - t, cy - t],
                [cx - t, hl],
                [cx - hw, hl],
                [cx, 0.0],
                [w, hl],
                [cx + t, hl],
                [cx + t, cy + t],
                [hl, cy + t],
                [hl, h],
            ])
        }
        PresetShape::BentUpArrow => {
            let (th, hw, hl) = (ss * 0.25, ss * 0.25, ss * 0.25);
            let cx = w - hw;
            Geometry::one(vec![
                [0.0, h - th],
                [cx - th / 2.0, h - th],
                [cx - th / 2.0, hl],
                [cx - hw, hl],
                [cx, 0.0],
                [w, hl],
                [cx + th / 2.0, hl],
                [cx + th / 2.0, h],
                [0.0, h],
            ])
        }
        PresetShape::CurvedRightArrow => Geometry::one(curved_arrow(w, h)),
        PresetShape::CurvedLeftArrow => Geometry::one(curved_arrow(w, h)).map(flip_x),
        PresetShape::CurvedDownArrow => Geometry::one(curved_arrow(h, w)).map(swap),
        PresetShape::CurvedUpArrow => Geometry::one(curved_arrow(h, w)).map(swap).map(flip_y),
        PresetShape::StripedRightArrow => {
            let x0 = ss * 5.0 / 32.0;
            let shaft: Vec<P> = right_arrow(w - x0, h).into_iter().map(|[x, y]| [x + x0, y]).collect();
            let (y0, y1) = (vc - h / 4.0, vc + h / 4.0);
            Geometry { parts: vec![solid(vec![rect(0.0, y0, ss / 32.0, y1), rect(ss / 16.0, y0, ss / 8.0, y1), shaft])], heads: Vec::new() }
        }
        PresetShape::NotchedRightArrow => {
            let mut v = right_arrow(w, h);
            v.push([(ss * 0.5).min(w) * 0.5, vc]);
            Geometry::one(v)
        }
        PresetShape::HomePlate => {
            let x1 = w - (ss * 0.5).min(w);
            Geometry::one(vec![[0.0, 0.0], [x1, 0.0], [w, vc], [x1, h], [0.0, h]])
        }
        PresetShape::Chevron => {
            let x1 = (ss * 0.5).min(w / 2.0);
            Geometry::one(vec![[0.0, 0.0], [w - x1, 0.0], [w, vc], [w - x1, h], [0.0, h], [x1, vc]])
        }
        PresetShape::RightArrowCallout => Geometry::one(right_callout(w, h)),
        PresetShape::LeftArrowCallout => Geometry::one(right_callout(w, h)).map(flip_x),
        PresetShape::DownArrowCallout => Geometry::one(right_callout(h, w)).map(swap),
        PresetShape::UpArrowCallout => Geometry::one(right_callout(h, w)).map(swap).map(flip_y),
        PresetShape::LeftRightArrowCallout => {
            let (t, hw, hl) = (ss * 0.125, ss * 0.25, ss * 0.25);
            let (b0, b1) = (w * (1.0 - 0.48123) / 2.0, w * (1.0 + 0.48123) / 2.0);
            Geometry::one(vec![
                [0.0, vc],
                [hl, vc - hw],
                [hl, vc - t],
                [b0, vc - t],
                [b0, 0.0],
                [b1, 0.0],
                [b1, vc - t],
                [w - hl, vc - t],
                [w - hl, vc - hw],
                [w, vc],
                [w - hl, vc + hw],
                [w - hl, vc + t],
                [b1, vc + t],
                [b1, h],
                [b0, h],
                [b0, vc + t],
                [hl, vc + t],
                [hl, vc + hw],
            ])
        }
        PresetShape::QuadArrowCallout => Geometry::one(quad_callout(w, h)),
        _ => {
            // Circular arrow: a ring over the top, its head pointing down on the right.
            let th = ss * 0.125;
            let e = th * 0.5;
            let outer = ((hc - e).max(0.0), (vc - e).max(0.0));
            let inner = ((outer.0 - th).max(0.0), (outer.1 - th).max(0.0));
            let mid = (outer.0 + inner.0).max(1e-3) / 2.0;
            let delta = ((ss * 0.2) / mid).to_degrees().min(40.0);
            Geometry::one(band_arrow([hc, vc], outer, inner, (180.0, 350.0 - delta, 350.0), e))
        }
    }
}

fn left_right(w: f32, h: f32) -> Vec<P> {
    let vc = h / 2.0;
    let dy = h / 4.0;
    let dx = (w.min(h) * 0.5).min(w / 2.0);
    vec![[0.0, vc], [dx, 0.0], [dx, vc - dy], [w - dx, vc - dy], [w - dx, 0.0], [w, vc], [w - dx, h], [w - dx, vc + dy], [dx, vc + dy], [dx, h]]
}

fn quad_callout(w: f32, h: f32) -> Vec<P> {
    let ss = w.min(h);
    let (hc, vc) = (w / 2.0, h / 2.0);
    let (t, hw, hl) = (ss * 0.0926, ss * 0.1852, ss * 0.1852);
    let (bx, by) = (w * 0.48123 / 2.0, h * 0.48123 / 2.0);
    let (x0, x1, y0, y1) = (hc - bx, hc + bx, vc - by, vc + by);
    vec![
        [0.0, vc],
        [hl, vc - hw],
        [hl, vc - t],
        [x0, vc - t],
        [x0, y0],
        [hc - t, y0],
        [hc - t, hl],
        [hc - hw, hl],
        [hc, 0.0],
        [hc + hw, hl],
        [hc + t, hl],
        [hc + t, y0],
        [x1, y0],
        [x1, vc - t],
        [w - hl, vc - t],
        [w - hl, vc - hw],
        [w, vc],
        [w - hl, vc + hw],
        [w - hl, vc + t],
        [x1, vc + t],
        [x1, y1],
        [hc + t, y1],
        [hc + t, h - hl],
        [hc + hw, h - hl],
        [hc, h],
        [hc - hw, h - hl],
        [hc - t, h - hl],
        [hc - t, y1],
        [x0, y1],
        [x0, vc + t],
        [hl, vc + t],
        [hl, vc + hw],
    ]
}

// ---------------------------------------------------------------- equation shapes

fn math_geometry(p: PresetShape, w: f32, h: f32) -> Geometry {
    let ss = w.min(h);
    let (hc, vc) = (w / 2.0, h / 2.0);
    let t = ss * 0.1176;
    let (hx, hy) = (w * 0.3675, h * 0.3675);
    let bars = |gap: f32| {
        vec![rect(hc - hx, vc - gap / 2.0 - 2.0 * t, hc + hx, vc - gap / 2.0), rect(hc - hx, vc + gap / 2.0, hc + hx, vc + gap / 2.0 + 2.0 * t)]
    };
    match p {
        PresetShape::MathPlus => Geometry::one(plus_ring(hc, vc, hx, hy, t)),
        PresetShape::MathMinus => Geometry::one(rect(hc - hx, vc - t, hc + hx, vc + t)),
        PresetShape::MathMultiply => {
            // A plus turned an eighth of a turn in a unit square, then stretched to the box.
            let (c, s) = (std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2);
            let ring =
                plus_ring(0.0, 0.0, 0.46, 0.46, 0.1176).into_iter().map(|[x, y]| [(0.5 + x * c - y * s) * w, (0.5 + x * s + y * c) * h]).collect();
            Geometry::one(ring)
        }
        PresetShape::MathDivide => {
            let r = t;
            let dy = t + ss * 0.0588 + r;
            Geometry {
                parts: vec![solid(vec![rect(hc - hx, vc - t, hc + hx, vc + t), ellipse(hc, vc - dy, r, r), ellipse(hc, vc + dy, r, r)])],
                heads: Vec::new(),
            }
        }
        PresetShape::MathEqual => Geometry { parts: vec![solid(bars(ss * 0.1176))], heads: Vec::new() },
        _ => {
            // Not equal: the equals bars and a slash across them.
            let (dx, dy) = (w * 0.12, h * 0.42);
            let n = {
                let l = (dx * dx + dy * dy).sqrt().max(1e-6);
                [dy / l * t * 0.8, dx / l * t * 0.8]
            };
            let slash = vec![
                [hc + dx - n[0], vc - dy - n[1]],
                [hc + dx + n[0], vc - dy + n[1]],
                [hc - dx + n[0], vc + dy + n[1]],
                [hc - dx - n[0], vc + dy - n[1]],
            ];
            Geometry { parts: vec![solid(bars(ss * 0.1176)), solid(vec![slash])], heads: Vec::new() }
        }
    }
}

/// A plus sign centred at (`cx`, `cy`), its arms reaching `hx` and `hy` and `t` thick each side.
fn plus_ring(cx: f32, cy: f32, hx: f32, hy: f32, t: f32) -> Vec<P> {
    vec![
        [cx - t, cy - hy],
        [cx + t, cy - hy],
        [cx + t, cy - t],
        [cx + hx, cy - t],
        [cx + hx, cy + t],
        [cx + t, cy + t],
        [cx + t, cy + hy],
        [cx - t, cy + hy],
        [cx - t, cy + t],
        [cx - hx, cy + t],
        [cx - hx, cy - t],
        [cx - t, cy - t],
    ]
}

// ---------------------------------------------------------------- flowchart

/// The flowchart document: a page whose bottom edge waves.
fn document(x: f32, y: f32, w: f32, h: f32) -> Vec<P> {
    let mut v = vec![[x, y], [x + w, y], [x + w, y + h * 0.802]];
    v.extend(cubic([x + w, y + h * 0.802], [x + w * 0.5, y + h * 0.802], [x + w * 0.5, y + h * 1.1075], [x, y + h * 0.9339]));
    v
}

fn flow_geometry(p: PresetShape, w: f32, h: f32) -> Geometry {
    let ss = w.min(h);
    let (hc, vc) = (w / 2.0, h / 2.0);
    let none = Vec::new;
    match p {
        PresetShape::FlowChartProcess => Geometry::one(rect(0.0, 0.0, w, h)),
        PresetShape::FlowChartAlternateProcess => Geometry::one(round_rect(w, h, ss * 0.16667)),
        PresetShape::FlowChartDecision => Geometry::one(vec![[hc, 0.0], [w, vc], [hc, h], [0.0, vc]]),
        PresetShape::FlowChartInputOutput => Geometry::one(vec![[w / 5.0, 0.0], [w, 0.0], [w * 0.8, h], [0.0, h]]),
        PresetShape::FlowChartPredefinedProcess => Geometry::one(rect(0.0, 0.0, w, h))
            .with(lines(vec![vec![[w / 8.0, 0.0], [w / 8.0, h]], vec![[w * 7.0 / 8.0, 0.0], [w * 7.0 / 8.0, h]]], false)),
        PresetShape::FlowChartInternalStorage => {
            Geometry::one(rect(0.0, 0.0, w, h)).with(lines(vec![vec![[w / 8.0, 0.0], [w / 8.0, h]], vec![[0.0, h / 8.0], [w, h / 8.0]]], false))
        }
        PresetShape::FlowChartDocument => Geometry::one(document(0.0, 0.0, w, h)),
        PresetShape::FlowChartMultidocument => {
            let (dw, dh) = (w * 0.8, h * 0.8);
            Geometry {
                parts: vec![
                    solid(vec![document(w * 0.2, 0.0, dw, dh)]),
                    solid(vec![document(w * 0.1, h * 0.1, dw, dh)]),
                    solid(vec![document(0.0, h * 0.2, dw, dh)]),
                ],
                heads: none(),
            }
        }
        PresetShape::FlowChartTerminator => {
            let (rx, ry) = ((w * 0.161).min(hc), vc);
            Geometry::one(rect_ring(w, h, [Corner::Round(rx, ry); 4], &[]))
        }
        PresetShape::FlowChartPreparation => Geometry::one(vec![[w / 5.0, 0.0], [w * 0.8, 0.0], [w, vc], [w * 0.8, h], [w / 5.0, h], [0.0, vc]]),
        PresetShape::FlowChartManualInput => Geometry::one(vec![[0.0, h / 5.0], [w, 0.0], [w, h], [0.0, h]]),
        PresetShape::FlowChartManualOperation => Geometry::one(vec![[0.0, 0.0], [w, 0.0], [w * 0.8, h], [w / 5.0, h]]),
        PresetShape::FlowChartConnector => Geometry::one(ellipse(hc, vc, hc, vc)),
        PresetShape::FlowChartOffpageConnector => Geometry::one(vec![[0.0, 0.0], [w, 0.0], [w, h * 0.8], [hc, h], [0.0, h * 0.8]]),
        PresetShape::FlowChartPunchedCard => Geometry::one(vec![[w / 5.0, 0.0], [w, 0.0], [w, h], [0.0, h], [0.0, h / 5.0]]),
        PresetShape::FlowChartPunchedTape => {
            let wave = |y: f32, rev: bool| {
                let mut v: Vec<P> = (0..=24)
                    .map(|i| {
                        let t = i as f32 / 24.0;
                        [t * w, y - h * 0.1 * (t * std::f32::consts::TAU).sin()]
                    })
                    .collect();
                if rev {
                    v.reverse();
                }
                v
            };
            let mut v = wave(h * 0.1, false);
            v.extend(wave(h * 0.9, true));
            Geometry::one(v)
        }
        PresetShape::FlowChartSummingJunction | PresetShape::FlowChartOr => {
            let at = |deg: f32| {
                let a = deg.to_radians();
                [hc + hc * a.cos(), vc + vc * a.sin()]
            };
            let cross = if p == PresetShape::FlowChartOr {
                vec![vec![at(270.0), at(90.0)], vec![at(180.0), at(0.0)]]
            } else {
                vec![vec![at(225.0), at(45.0)], vec![at(135.0), at(315.0)]]
            };
            Geometry::one(ellipse(hc, vc, hc, vc)).with(lines(cross, false))
        }
        PresetShape::FlowChartCollate => {
            Geometry { parts: vec![solid(vec![vec![[0.0, 0.0], [w, 0.0], [hc, vc]], vec![[hc, vc], [w, h], [0.0, h]]])], heads: none() }
        }
        PresetShape::FlowChartSort => Geometry::one(vec![[hc, 0.0], [w, vc], [hc, h], [0.0, vc]]).with(lines(vec![vec![[0.0, vc], [w, vc]]], false)),
        PresetShape::FlowChartExtract => Geometry::one(vec![[hc, 0.0], [w, h], [0.0, h]]),
        PresetShape::FlowChartMerge => Geometry::one(vec![[0.0, 0.0], [w, 0.0], [hc, h]]),
        PresetShape::FlowChartOnlineStorage => {
            let rx = w / 6.0;
            let mut v = vec![[rx, 0.0], [w, 0.0]];
            v.extend(arc(w, vc, rx, vc, 270.0, -180.0));
            v.push([rx, h]);
            v.extend(arc(rx, vc, rx, vc, 90.0, 180.0));
            Geometry::one(v)
        }
        PresetShape::FlowChartDelay => {
            let mut v = vec![[0.0, 0.0]];
            v.extend(arc(hc, vc, hc, vc, 270.0, 180.0));
            v.push([0.0, h]);
            Geometry::one(v)
        }
        PresetShape::FlowChartMagneticTape => {
            let mut v = arc(hc, vc, hc, vc, 90.0, 315.0);
            v.extend([[w, h * 0.854], [w, h]]);
            Geometry::one(v)
        }
        PresetShape::FlowChartMagneticDisk => cylinder(w, h, h / 6.0, 0.0),
        PresetShape::FlowChartMagneticDrum => {
            let rx = w / 6.0;
            let mut v = vec![[rx, 0.0], [w - rx, 0.0]];
            v.extend(arc(w - rx, vc, rx, vc, 270.0, 180.0));
            v.push([rx, h]);
            v.extend(arc(rx, vc, rx, vc, 90.0, 180.0));
            Geometry::one(v).with(lines(vec![arc(w - rx, vc, rx, vc, 90.0, 180.0)], false))
        }
        _ => {
            // Display.
            let rx = w / 6.0;
            let mut v = vec![[0.0, vc], [rx, 0.0], [w - rx, 0.0]];
            v.extend(arc(w - rx, vc, rx, vc, 270.0, 180.0));
            v.push([rx, h]);
            Geometry::one(v)
        }
    }
}

// ---------------------------------------------------------------- stars and banners

/// An explosion: a jagged star whose points vary in length and spacing (TuraExcel's own drawing).
fn explosion(outer: &[f32], inner: &[f32], skew: &[f32], w: f32, h: f32) -> Vec<P> {
    let n = outer.len();
    let mut pts = Vec::with_capacity(2 * n);
    for i in 0..n {
        let base = 360.0 * i as f32 / n as f32 - 90.0;
        for (r, a) in [(outer[i], base + skew[i]), (inner[i], base + 180.0 / n as f32)] {
            let t = a.to_radians();
            pts.push([r * t.cos(), r * t.sin()]);
        }
    }
    fit(pts, w, h)
}

/// A banner: a raised middle panel with its ends behind, notched (`up`: the ends hang down when
/// false).
fn ribbon(w: f32, h: f32) -> Geometry {
    let left = frac(&[(0.0, 0.25), (0.25, 0.25), (0.25, 1.0), (0.0, 1.0), (0.1, 0.625)], w, h);
    let right: Vec<P> = left.iter().map(|[x, y]| [w - x, *y]).collect();
    let fold_l = frac(&[(0.18, 0.75), (0.25, 1.0), (0.25, 0.75)], w, h);
    let fold_r: Vec<P> = fold_l.iter().map(|[x, y]| [w - x, *y]).collect();
    Geometry {
        parts: vec![
            solid(vec![left]),
            solid(vec![right]),
            shaded(fold_l, 0.3),
            shaded(fold_r, 0.3),
            solid(vec![frac(&[(0.18, 0.0), (0.82, 0.0), (0.82, 0.75), (0.18, 0.75)], w, h)]),
        ],
        heads: Vec::new(),
    }
}

/// `pts` with extra points along each side, so a warp bends straight sides.
fn densify(ring: &[P]) -> Vec<P> {
    let mut out = Vec::new();
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        for k in 0..12 {
            let t = k as f32 / 12.0;
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out
}

fn star_geometry(p: PresetShape, w: f32, h: f32) -> Geometry {
    let flip_y = move |[x, y]: P| [x, h - y];
    match p {
        PresetShape::IrregularSeal1 => Geometry::one(explosion(
            &[1.0, 0.84, 0.96, 0.8, 1.0, 0.9, 0.78, 0.97, 0.86, 1.0, 0.82, 0.92],
            &[0.56, 0.6, 0.52, 0.58, 0.62, 0.5, 0.57, 0.6, 0.54, 0.61, 0.53, 0.59],
            &[0.0, 6.0, -4.0, 8.0, -6.0, 3.0, 9.0, -3.0, 5.0, -7.0, 4.0, -2.0],
            w,
            h,
        )),
        PresetShape::IrregularSeal2 => Geometry::one(explosion(
            &[0.95, 1.0, 0.78, 0.9, 1.0, 0.74, 0.93, 0.85, 1.0, 0.8, 0.97, 0.76, 0.9, 0.88],
            &[0.5, 0.58, 0.46, 0.55, 0.6, 0.48, 0.52, 0.57, 0.5, 0.45, 0.56, 0.51, 0.47, 0.54],
            &[4.0, -5.0, 7.0, 0.0, -8.0, 5.0, -3.0, 9.0, -6.0, 2.0, -4.0, 6.0, -2.0, 3.0],
            w,
            h,
        )),
        PresetShape::Star4 => Geometry::one(star(4, Some(0.25), w, h)),
        PresetShape::Star5 => Geometry::one(star(5, Some(0.38197), w, h)),
        PresetShape::Star6 => Geometry::one(star(6, Some(0.57735), w, h)),
        PresetShape::Star7 => Geometry::one(star(7, Some(0.69202), w, h)),
        PresetShape::Star8 => Geometry::one(star(8, Some(0.76537), w, h)),
        PresetShape::Star10 => Geometry::one(star(10, Some(0.85065), w, h)),
        PresetShape::Star12 => Geometry::one(star(12, Some(0.75), w, h)),
        PresetShape::Star16 => Geometry::one(star(16, Some(0.75), w, h)),
        PresetShape::Star24 => Geometry::one(star(24, Some(0.75), w, h)),
        PresetShape::Star32 => Geometry::one(star(32, Some(0.75), w, h)),
        PresetShape::Ribbon => ribbon(w, h),
        PresetShape::Ribbon2 => ribbon(w, h).map(flip_y),
        PresetShape::EllipseRibbon | PresetShape::EllipseRibbon2 => {
            // The banner bent into an arc that sags in the middle.
            let bent = Geometry {
                parts: ribbon(w, h)
                    .parts
                    .into_iter()
                    .map(|part| Part {
                        rings: part
                            .rings
                            .iter()
                            .map(|r| {
                                densify(r)
                                    .into_iter()
                                    .map(|[x, y]| {
                                        let u = if w > 0.0 { 2.0 * x / w - 1.0 } else { 0.0 };
                                        [x, y * 0.8 + h * 0.2 * (1.0 - u * u)]
                                    })
                                    .collect()
                            })
                            .collect(),
                        ..part
                    })
                    .collect(),
                heads: Vec::new(),
            };
            if p == PresetShape::EllipseRibbon { bent } else { bent.map(flip_y) }
        }
        PresetShape::HorizontalScroll => scroll(w, h),
        PresetShape::VerticalScroll => scroll(h, w).map(|[x, y]| [y, x]),
        _ => {
            let (a, periods) = if p == PresetShape::Wave { (h * 0.125, 1.0) } else { (h * 0.0625, 2.0) };
            let edge = |y: f32, rev: bool| {
                let mut v: Vec<P> = (0..=32)
                    .map(|i| {
                        let t = i as f32 / 32.0;
                        [t * w, y - a * (t * std::f32::consts::TAU * periods).sin()]
                    })
                    .collect();
                if rev {
                    v.reverse();
                }
                v
            };
            let mut v = edge(a, false);
            v.extend(edge(h - a, true));
            Geometry::one(v)
        }
    }
}

/// A scroll lying across the box: the sheet, its roll along the top right and along the bottom
/// left.
fn scroll(w: f32, h: f32) -> Geometry {
    let r = (h * 0.125).min(w / 4.0);
    let roll = |x0: f32, y0: f32, x1: f32, y1: f32| {
        rect_ring(x1 - x0, y1 - y0, [Corner::Round(r, r); 4], &[]).into_iter().map(|[x, y]| [x + x0, y + y0]).collect::<Vec<P>>()
    };
    Geometry {
        parts: vec![shaded(roll(0.0, h - 2.0 * r, w - r, h), 0.15), solid(vec![rect(r, r, w - r, h - r)]), shaded(roll(r, 0.0, w, 2.0 * r), -0.1)],
        heads: Vec::new(),
    }
}

// ---------------------------------------------------------------- callouts

fn callout_geometry(p: PresetShape, w: f32, h: f32) -> Geometry {
    let ss = w.min(h);
    let (hc, vc) = (w / 2.0, h / 2.0);
    let tip = [hc - w * 0.20833, vc + h * 0.625];
    match p {
        PresetShape::WedgeRectCallout | PresetShape::WedgeRoundRectCallout => {
            let wedge = [[w * 0.4167, h], tip, [w * 0.1667, h]];
            let c = if p == PresetShape::WedgeRectCallout { Corner::Square } else { Corner::Round(ss * 0.16667, ss * 0.16667) };
            Geometry::one(rect_ring(w, h, [c; 4], &wedge))
        }
        PresetShape::WedgeEllipseCallout => {
            let to = ((tip[1] - vc) / vc.max(1e-3)).atan2((tip[0] - hc) / hc.max(1e-3)).to_degrees();
            let mut v = arc(hc, vc, hc, vc, to + 12.0, 336.0);
            v.push(tip);
            Geometry::one(v)
        }
        PresetShape::CloudCallout => {
            let mut g = Geometry::one(cloud(w, h));
            for (k, r) in [(0.45f32, 0.09f32), (0.7, 0.06), (0.92, 0.035)] {
                let c = [hc + (tip[0] - hc) * k, vc + (tip[1] - vc) * k + h * 0.15 * (1.0 - k)];
                g = g.with(solid(vec![ellipse(c[0], c[1], ss * r * 1.3, ss * r)]));
            }
            g
        }
        _ => line_callout(p, w, h),
    }
}

fn line_callout(p: PresetShape, w: f32, h: f32) -> Geometry {
    use PresetShape::*;
    let leader = match p {
        Callout1 | AccentCallout1 | BorderCallout1 | AccentBorderCallout1 => frac(&[(-0.08333, 0.1875), (-0.38333, 1.125)], w, h),
        Callout2 | AccentCallout2 | BorderCallout2 | AccentBorderCallout2 => frac(&[(-0.08333, 0.1875), (-0.16667, 0.1875), (-0.46667, 1.125)], w, h),
        _ => frac(&[(-0.08333, 0.1875), (-0.16667, 0.1875), (-0.16667, 1.0), (-0.08333, 1.12963)], w, h),
    };
    let border = matches!(p, BorderCallout1 | BorderCallout2 | BorderCallout3 | AccentBorderCallout1 | AccentBorderCallout2 | AccentBorderCallout3);
    let accent = matches!(p, AccentCallout1 | AccentCallout2 | AccentCallout3 | AccentBorderCallout1 | AccentBorderCallout2 | AccentBorderCallout3);
    let body = rect(0.0, 0.0, w, h);
    let mut g = Geometry { parts: vec![if border { solid(vec![body]) } else { fill_only(vec![body]) }], heads: Vec::new() };
    if accent {
        let x = leader[0][0];
        g = g.with(lines(vec![vec![[x, 0.0], [x, h]]], false));
    }
    g.with(lines(vec![leader], false))
}

// ---------------------------------------------------------------- filling

/// Triangles that cover `rings` by the even-odd rule, as the painters fill them: the band between
/// each pair of neighbouring corner heights splits into trapezoids between crossing edges.
pub fn fill_triangles(rings: &[Vec<P>]) -> Vec<[P; 3]> {
    let mut edges: Vec<(P, P)> = Vec::new();
    for ring in rings.iter().filter(|r| r.len() >= 3) {
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            if (a[1] - b[1]).abs() > 1e-6 && a.iter().chain(&b).all(|v| v.is_finite()) {
                edges.push(if a[1] < b[1] { (*a, b) } else { (b, *a) });
            }
        }
    }
    let mut ys: Vec<f32> = edges.iter().flat_map(|(a, b)| [a[1], b[1]]).collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    let x_at = |(a, b): &(P, P), y: f32| a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]);
    let mut out = Vec::new();
    let mut across: Vec<(f32, f32, f32)> = Vec::new();
    for band in ys.windows(2) {
        let (y0, y1) = (band[0], band[1]);
        let ym = (y0 + y1) / 2.0;
        across.clear();
        across.extend(edges.iter().filter(|(a, b)| a[1] <= ym && b[1] >= ym).map(|e| (x_at(e, ym), x_at(e, y0), x_at(e, y1))));
        across.sort_by(|a, b| a.0.total_cmp(&b.0));
        for [l, r] in across.as_chunks::<2>().0.iter().copied() {
            out.push([[l.1, y0], [r.1, y0], [r.2, y1]]);
            out.push([[l.1, y0], [r.2, y1], [l.2, y1]]);
        }
    }
    out
}

/// `rgb` made darker (`shade` above 0) or lighter (below 0) by that fraction: the faces of a
/// cube or a bevel ([`Part::shade`]).
pub fn shade_rgb(rgb: [u8; 3], shade: f32) -> [u8; 3] {
    let k = if shade.is_finite() { shade.clamp(-1.0, 1.0) } else { 0.0 };
    rgb.map(|c| {
        let c = f32::from(c);
        let v = if k >= 0.0 { c * (1.0 - k) } else { c + (255.0 - c) * -k };
        v.round().clamp(0.0, 255.0) as u8
    })
}

/// An arrowhead at `tip` for a line coming from `from`, `len` long: its three corners.
pub fn arrowhead(tip: P, from: P, len: f32) -> [P; 3] {
    let (dx, dy) = (tip[0] - from[0], tip[1] - from[1]);
    let l = (dx * dx + dy * dy).sqrt();
    let (ux, uy) = if l > 1e-6 { (dx / l, dy / l) } else { (1.0, 0.0) };
    let (nx, ny) = (-uy, ux);
    let back = [tip[0] - ux * len, tip[1] - uy * len];
    [tip, [back[0] + nx * len * 0.5, back[1] + ny * len * 0.5], [back[0] - nx * len * 0.5, back[1] - ny * len * 0.5]]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(tris: &[[P; 3]]) -> f32 {
        tris.iter().map(|[a, b, c]| ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0).sum()
    }

    #[test]
    fn every_preset_draws_inside_reason_and_names_round_trip() {
        for p in PresetShape::ALL {
            let g = p.geometry(120.0, 80.0);
            assert!(!g.parts.is_empty(), "{p:?} draws");
            for part in &g.parts {
                for ring in &part.rings {
                    assert!(ring.len() >= 2, "{p:?}");
                    for [x, y] in ring {
                        assert!(x.is_finite() && y.is_finite(), "{p:?}");
                        // Callouts point past the box; nothing goes far.
                        assert!((-80.0..=200.0).contains(x) && (-80.0..=200.0).contains(y), "{p:?} at {x},{y}");
                    }
                }
            }
            let (head, tail) = p.arrowheads();
            assert_eq!(PresetShape::from_file(p.prst(), head, tail), Some(*p), "{p:?} reads back from its file name");
            assert_eq!(PresetShape::from_name(p.name()), Some(*p), "{p:?} reads back from its command name");
            // Nothing is drawn at a zero size, but nothing breaks either.
            let _ = p.geometry(0.0, 0.0);
            let _ = p.geometry(f32::NAN, 10.0);
        }
    }

    #[test]
    fn shades_darken_and_lighten() {
        assert_eq!(shade_rgb([200, 100, 0], 0.0), [200, 100, 0]);
        assert_eq!(shade_rgb([200, 100, 0], 0.5), [100, 50, 0]);
        assert_eq!(shade_rgb([0, 255, 55], -0.5), [128, 255, 155]);
        assert_eq!(shade_rgb([10, 20, 30], f32::NAN), [10, 20, 30]);
    }

    #[test]
    fn fills_follow_the_even_odd_rule() {
        let square = rect(0.0, 0.0, 10.0, 10.0);
        assert!((area(&fill_triangles(std::slice::from_ref(&square))) - 100.0).abs() < 1e-3);
        // A hole leaves its area out.
        let hole = rect(2.0, 2.0, 8.0, 8.0);
        assert!((area(&fill_triangles(&[square, hole])) - 64.0).abs() < 1e-3);
        // A concave L fills only itself.
        let l = PresetShape::Corner.geometry(10.0, 10.0);
        assert!((area(&fill_triangles(&l.parts[0].rings)) - 75.0).abs() < 1e-3);
        // A ring is the outer ellipse less the inner one.
        let ring = PresetShape::Donut.geometry(100.0, 100.0);
        let a = area(&fill_triangles(&ring.parts[0].rings));
        let want = std::f32::consts::PI * (50.0f32.powi(2) - 25.0f32.powi(2));
        assert!((a - want).abs() / want < 0.02, "{a} vs {want}");
    }

    #[test]
    fn lines_carry_their_arrowheads_and_only_lines_have_them() {
        assert_eq!(PresetShape::ElbowDoubleArrow.geometry(100.0, 50.0).heads.len(), 2);
        assert_eq!(PresetShape::CurvedArrow.geometry(100.0, 50.0).heads.len(), 1);
        assert!(PresetShape::Elbow.geometry(100.0, 50.0).heads.is_empty());
        assert!(PresetShape::ALL.iter().filter(|p| !p.is_line()).all(|p| p.geometry(10.0, 10.0).heads.is_empty()));
        // The plain names stay with the shapes TuraExcel had before presets.
        assert_eq!(PresetShape::from_file("rect", false, false), None);
        assert_eq!(PresetShape::from_file("line", false, true), None);
        assert_eq!(PresetShape::from_file("line", true, true), Some(PresetShape::DoubleArrow));
        assert_eq!(PresetShape::from_file("bentConnector2", false, false), Some(PresetShape::Elbow));
    }
}
