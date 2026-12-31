//! The TuraOffice icon set for Insert › Icons, beside the stroke icons of `icons.rs`: simple line
//! and solid pictures drawn in code on a 24 × 24 grid, in categories (healthcare and science among
//! them), with words to search by. It is TuraExcel's set (our own drawings) with a Healthcare
//! category added for TuraPPT. Every icon is a list of filled pieces (each piece's rings filled by
//! the even-odd rule; pieces painted over one another). `insert.icon` saves each piece as one path
//! of the shape's custom geometry, with holes wound against their outline, so PowerPoint draws the
//! same picture whichever fill rule it uses.

/// A point on the 24 × 24 grid (x right, y down).
pub type P = [f32; 2];

/// The size of the grid icons are drawn on.
pub const GRID: f32 = 24.0;

/// One filled piece: its rings, filled by the even-odd rule (a ring inside another is a hole).
pub type Piece = Vec<Vec<P>>;

/// The categories of the icon gallery, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IconCategory {
    Interface,
    Arrows,
    Business,
    Communication,
    Documents,
    Technology,
    Nature,
    Places,
    People,
    Healthcare,
    Education,
    FoodLeisure,
    Shapes,
    Anatomy,
    Conditions,
    Cells,
    Laboratory,
    Medicines,
    ClinicalTrials,
    CareSettings,
    Data,
    Regulatory,
    Meetings,
    Process,
    Geography,
    Numbers,
}

impl IconCategory {
    pub const ALL: [IconCategory; 26] = [
        IconCategory::Anatomy,
        IconCategory::Conditions,
        IconCategory::Cells,
        IconCategory::Laboratory,
        IconCategory::Medicines,
        IconCategory::ClinicalTrials,
        IconCategory::CareSettings,
        IconCategory::Healthcare,
        IconCategory::Data,
        IconCategory::Regulatory,
        IconCategory::Meetings,
        IconCategory::Process,
        IconCategory::Interface,
        IconCategory::Arrows,
        IconCategory::Business,
        IconCategory::Communication,
        IconCategory::Documents,
        IconCategory::Technology,
        IconCategory::Nature,
        IconCategory::Places,
        IconCategory::Geography,
        IconCategory::People,
        IconCategory::Education,
        IconCategory::FoodLeisure,
        IconCategory::Shapes,
        IconCategory::Numbers,
    ];

    /// The category's heading (English; the interface translates it).
    pub fn label(self) -> &'static str {
        match self {
            IconCategory::Interface => "Interface",
            IconCategory::Arrows => "Arrows",
            IconCategory::Business => "Business",
            IconCategory::Communication => "Communication",
            IconCategory::Documents => "Documents",
            IconCategory::Technology => "Technology",
            IconCategory::Nature => "Nature and Weather",
            IconCategory::Places => "Places and Travel",
            IconCategory::People => "People",
            IconCategory::Healthcare => "Healthcare and Medicine",
            IconCategory::Education => "Education and Science",
            IconCategory::FoodLeisure => "Food and Leisure",
            IconCategory::Shapes => "Signs and Shapes",
            IconCategory::Anatomy => "Anatomy and Organs",
            IconCategory::Conditions => "Diseases and Conditions",
            IconCategory::Cells => "Cells and Molecules",
            IconCategory::Laboratory => "Laboratory and Research",
            IconCategory::Medicines => "Medicines and Drug Forms",
            IconCategory::ClinicalTrials => "Clinical Trials",
            IconCategory::CareSettings => "Care Settings and People",
            IconCategory::Data => "Data and Statistics",
            IconCategory::Regulatory => "Regulatory and Quality",
            IconCategory::Meetings => "Meetings and Teams",
            IconCategory::Process => "Process and Flow",
            IconCategory::Geography => "Geography and Maps",
            IconCategory::Numbers => "Numbers and Badges",
        }
    }

    /// The category's place in the gallery.
    pub fn order(self) -> usize {
        IconCategory::ALL.iter().position(|c| *c == self).unwrap_or(usize::MAX)
    }
}

/// How an icon is drawn: a solid silhouette or an outline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IconStyle {
    Filled,
    Line,
}

impl IconStyle {
    /// The style's name in `insert.icons` (`filled` or `line`).
    pub fn id(self) -> &'static str {
        match self {
            IconStyle::Filled => "filled",
            IconStyle::Line => "line",
        }
    }
}

/// An icon: its name (what `insert.icons` and the saved file call it), category, the words it is
/// found by, and its drawing. Many drawings come twice: a filled icon `name` and its outline twin
/// `name outline`, drawn by the same code with `style` set to [`IconStyle::Line`].
#[derive(Clone, Copy)]
pub struct IconDef {
    pub name: &'static str,
    pub category: IconCategory,
    pub keywords: &'static str,
    pub style: IconStyle,
    draw: fn(&mut Pen),
}

impl IconDef {
    /// The icon's pieces on the 24 × 24 grid, in painting order.
    pub fn pieces(&self) -> Vec<Piece> {
        let mut pen = Pen { pieces: Vec::new(), w: 2.0, line: self.style == IconStyle::Line, body: None };
        (self.draw)(&mut pen);
        pen.pieces
    }

    /// Whether every word of `query` (case ignored) starts a word of the icon's name or keywords,
    /// or appears in its name.
    pub fn matches(&self, query: &str) -> bool {
        let style = if self.style == IconStyle::Line { "line outline" } else { "filled solid" };
        let hay = format!("{} {} {} {style}", self.name, self.keywords, self.category.label()).to_lowercase();
        query
            .split_whitespace()
            .map(str::to_lowercase)
            .all(|q| hay.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q)) || self.name.contains(&q))
    }
}

/// The icon called `name` (case ignored).
pub fn icon(name: &str) -> Option<&'static IconDef> {
    let name = name.trim();
    ICONS.iter().find(|i| i.name.eq_ignore_ascii_case(name))
}

/// The icons `query` finds, in gallery order; every icon for an empty query.
pub fn search(query: &str) -> impl Iterator<Item = &'static IconDef> {
    let q = query.trim().to_string();
    ICONS.iter().filter(move |i| q.is_empty() || i.matches(&q))
}

/// The pieces of `icon` placed in a `w` × `h` box at (`x`, `y`), kept square and centred.
pub fn placed(icon: &IconDef, x: f32, y: f32, w: f32, h: f32) -> Vec<Piece> {
    let side = w.min(h).max(0.0);
    let k = side / GRID;
    let (ox, oy) = (x + (w - side) / 2.0, y + (h - side) / 2.0);
    icon.pieces()
        .into_iter()
        .map(|piece| piece.into_iter().map(|ring| ring.into_iter().map(|[px, py]| [ox + px * k, oy + py * k]).collect()).collect())
        .collect()
}

/// The icon as custom-geometry paths on its 24 × 24 grid: one filled path per piece (painted in
/// order, so a piece over another adds to it), its rings wound so that holes stay open under the
/// non-zero rule as under the even-odd one.
pub fn custom_paths(icon: &IconDef) -> Vec<turappt_model::CustomPath> {
    icon.pieces()
        .iter()
        .filter_map(|piece| {
            let mut d = String::new();
            for ring in wound(piece).iter().filter(|r| r.len() >= 3) {
                for (i, [x, y]) in ring.iter().enumerate() {
                    if !(x.is_finite() && y.is_finite()) {
                        continue;
                    }
                    d.push_str(if i == 0 { "M " } else { "L " });
                    d.push_str(&format!("{} {} ", num(*x), num(*y)));
                }
                d.push_str("Z ");
            }
            let d = d.trim_end().to_string();
            (!d.is_empty()).then(|| turappt_model::CustomPath {
                w: f64::from(GRID),
                h: f64::from(GRID),
                d,
                fill: turappt_geom::preset::FillMode::Norm,
                stroke: false,
            })
        })
        .collect()
}

/// `v` with at most three decimals and no trailing zeros.
fn num(v: f32) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// The rings of `piece` turned so that, by depth, outer rings run clockwise and holes run the other
/// way: then a non-zero fill (as some readers of custom geometry use) leaves the same holes as the
/// even-odd rule.
pub fn wound(piece: &Piece) -> Piece {
    let area = |r: &Vec<P>| {
        let mut a = 0.0;
        for (i, p) in r.iter().enumerate() {
            let q = r[(i + 1) % r.len()];
            a += p[0] * q[1] - q[0] * p[1];
        }
        a / 2.0
    };
    let inside = |pt: P, ring: &Vec<P>| {
        let mut odd = false;
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + ring.len() - 1) % ring.len()];
            if (a[1] > pt[1]) != (b[1] > pt[1]) && pt[0] < (b[0] - a[0]) * (pt[1] - a[1]) / (b[1] - a[1]) + a[0] {
                odd = !odd;
            }
        }
        odd
    };
    piece
        .iter()
        .enumerate()
        .map(|(i, ring)| {
            let probe = ring.first().copied().unwrap_or_default();
            let depth = piece.iter().enumerate().filter(|(j, other)| *j != i && other.len() >= 3 && inside(probe, other)).count();
            // Clockwise on screen (y down) is a positive area.
            let want_cw = depth % 2 == 0;
            let mut r = ring.clone();
            if (area(&r) > 0.0) != want_cw {
                r.reverse();
            }
            r
        })
        .collect()
}

/// Triangles that cover `rings` by the even-odd rule, as the gallery paints them: the band between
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

/// Builds an icon's pieces. Lines are `w` wide (2 unless changed) with round ends. `line` is set
/// while drawing an outline twin: then bodies are outlined and cut-outs drawn solid (see `more`).
struct Pen {
    pieces: Vec<Piece>,
    w: f32,
    line: bool,
    /// The body piece cut-outs are added to (as holes) in the filled style.
    body: Option<usize>,
}

fn circle_pts(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<P> {
    let n = (((rx.max(ry)) * 3.0).ceil() as usize).clamp(12, 48);
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            [cx + rx * a.cos(), cy + ry * a.sin()]
        })
        .collect()
}

fn arc_pts(cx: f32, cy: f32, rx: f32, ry: f32, a0: f32, a1: f32) -> Vec<P> {
    let n = (((a1 - a0).abs() / 10.0).ceil() as usize).clamp(2, 72);
    (0..=n)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            [cx + rx * a.cos(), cy + ry * a.sin()]
        })
        .collect()
}

fn round_rect_pts(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Vec<P> {
    let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
    if r <= 0.01 {
        return vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    }
    let mut v = arc_pts(x1 - r, y0 + r, r, r, 270.0, 360.0);
    v.extend(arc_pts(x1 - r, y1 - r, r, r, 0.0, 90.0));
    v.extend(arc_pts(x0 + r, y1 - r, r, r, 90.0, 180.0));
    v.extend(arc_pts(x0 + r, y0 + r, r, r, 180.0, 270.0));
    v
}

impl Pen {
    fn width(&mut self, w: f32) -> &mut Self {
        self.w = w;
        self
    }
    /// A filled polygon.
    fn poly(&mut self, pts: &[(f32, f32)]) -> &mut Self {
        self.pieces.push(vec![pts.iter().map(|&(x, y)| [x, y]).collect()]);
        self
    }
    /// A filled disc.
    fn disc(&mut self, cx: f32, cy: f32, r: f32) -> &mut Self {
        self.pieces.push(vec![circle_pts(cx, cy, r, r)]);
        self
    }
    /// A filled ellipse.
    fn ell(&mut self, cx: f32, cy: f32, rx: f32, ry: f32) -> &mut Self {
        self.pieces.push(vec![circle_pts(cx, cy, rx, ry)]);
        self
    }
    /// A circle's outline.
    fn o(&mut self, cx: f32, cy: f32, r: f32) -> &mut Self {
        let h = self.w / 2.0;
        self.pieces.push(vec![circle_pts(cx, cy, r + h, r + h), circle_pts(cx, cy, (r - h).max(0.0), (r - h).max(0.0))]);
        self
    }
    /// An ellipse's outline.
    fn eo(&mut self, cx: f32, cy: f32, rx: f32, ry: f32) -> &mut Self {
        let h = self.w / 2.0;
        self.pieces.push(vec![circle_pts(cx, cy, rx + h, ry + h), circle_pts(cx, cy, (rx - h).max(0.0), (ry - h).max(0.0))]);
        self
    }
    /// A filled rectangle.
    fn fr(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) -> &mut Self {
        self.pieces.push(vec![round_rect_pts(x0, y0, x1, y1, 0.0)]);
        self
    }
    /// A filled rectangle with rounded corners.
    fn frr(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> &mut Self {
        self.pieces.push(vec![round_rect_pts(x0, y0, x1, y1, r)]);
        self
    }
    /// A rectangle's outline with corners rounded by `r`.
    fn bx(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> &mut Self {
        let h = self.w / 2.0;
        self.pieces
            .push(vec![round_rect_pts(x0 - h, y0 - h, x1 + h, y1 + h, r + h), round_rect_pts(x0 + h, y0 + h, x1 - h, y1 - h, (r - h).max(0.0))]);
        self
    }
    /// A line with round ends.
    fn l(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) -> &mut Self {
        let h = self.w / 2.0;
        let a = (y1 - y0).atan2(x1 - x0).to_degrees();
        let mut ring = arc_pts(x1, y1, h, h, a - 90.0, a + 90.0);
        ring.extend(arc_pts(x0, y0, h, h, a + 90.0, a + 270.0));
        self.pieces.push(vec![ring]);
        self
    }
    /// Lines through `pts`, joined round.
    fn pl(&mut self, pts: &[(f32, f32)]) -> &mut Self {
        for pair in pts.windows(2) {
            self.l(pair[0].0, pair[0].1, pair[1].0, pair[1].1);
        }
        self
    }
    /// A closed outline through `pts`.
    fn pg(&mut self, pts: &[(f32, f32)]) -> &mut Self {
        self.pl(pts);
        if let (Some(a), Some(b)) = (pts.last(), pts.first()) {
            self.l(a.0, a.1, b.0, b.1);
        }
        self
    }
    /// An arc of a circle's outline from `a0` to `a1` degrees (0 is right, angles turn clockwise).
    fn arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> &mut Self {
        let h = self.w / 2.0;
        let mut ring = arc_pts(cx, cy, r + h, r + h, a0, a1);
        let mut inner = arc_pts(cx, cy, (r - h).max(0.0), (r - h).max(0.0), a0, a1);
        inner.reverse();
        ring.extend(inner);
        self.pieces.push(vec![ring]);
        // Round ends.
        for a in [a0, a1] {
            let t = a.to_radians();
            self.disc(cx + r * t.cos(), cy + r * t.sin(), h);
        }
        self
    }
    /// A filled sector from `a0` to `a1` degrees.
    fn pie(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> &mut Self {
        let mut ring = vec![[cx, cy]];
        ring.extend(arc_pts(cx, cy, r, r, a0, a1));
        self.pieces.push(vec![ring]);
        self
    }
    /// A filled piece of several rings (holes by the even-odd rule).
    fn rings(&mut self, rings: Vec<Vec<P>>) -> &mut Self {
        self.pieces.push(rings);
        self
    }
    /// A filled star of `n` points.
    fn star(&mut self, cx: f32, cy: f32, r: f32, inner: f32, n: usize) -> &mut Self {
        let pts = (0..2 * n)
            .map(|i| {
                let a = (-90.0 + 180.0 * i as f32 / n as f32).to_radians();
                let rr = if i % 2 == 0 { r } else { r * inner };
                [cx + rr * a.cos(), cy + rr * a.sin()]
            })
            .collect();
        self.pieces.push(vec![pts]);
        self
    }
    /// An arrowhead pointing at (`x`, `y`) from the direction `deg` (0: coming from the left).
    fn head(&mut self, x: f32, y: f32, deg: f32, size: f32) -> &mut Self {
        let t = deg.to_radians();
        let (dx, dy) = (t.cos(), t.sin());
        let (nx, ny) = (-dy, dx);
        let bx = x - dx * size;
        let by = y - dy * size;
        self.poly(&[(x, y), (bx + nx * size * 0.75, by + ny * size * 0.75), (bx - nx * size * 0.75, by - ny * size * 0.75)])
    }
}

macro_rules! icons {
    ($($name:literal, $cat:ident, $kw:literal, $draw:expr;)*) => {
        /// The first icons of the set (filled, no outline twins).
        static BASE: &[IconDef] = &[$(IconDef { name: $name, category: IconCategory::$cat, keywords: $kw, style: IconStyle::Filled, draw: $draw },)*];
    };
}

mod more;

/// Every icon, in gallery order: by category, then as drawn.
pub static ICONS: std::sync::LazyLock<Vec<IconDef>> = std::sync::LazyLock::new(|| {
    let mut all: Vec<IconDef> = BASE.iter().copied().chain(more::icons()).collect();
    all.sort_by_key(|i| i.category.order());
    all
});

icons! {
    // ---------------------------------------------------------------- interface
    "check", Interface, "tick done yes ok correct", |p| { p.width(2.5).pl(&[(4.0, 12.5), (9.5, 18.0), (20.0, 6.5)]); };
    "close", Interface, "x cross cancel delete no", |p| { p.width(2.5).l(5.0, 5.0, 19.0, 19.0).l(19.0, 5.0, 5.0, 19.0); };
    "plus", Interface, "add new more", |p| { p.width(2.5).l(12.0, 4.0, 12.0, 20.0).l(4.0, 12.0, 20.0, 12.0); };
    "minus", Interface, "remove less subtract", |p| { p.width(2.5).l(4.0, 12.0, 20.0, 12.0); };
    "search", Interface, "find magnifier look zoom", |p| { p.o(10.0, 10.0, 6.0).width(2.5).l(14.5, 14.5, 20.0, 20.0); };
    "settings", Interface, "gear cog options preferences", |p| {
        let mut teeth = Vec::new();
        for i in 0..16 {
            let a = (i as f32 * 22.5 - 11.25).to_radians();
            let r = if i % 2 == 0 { 10.0 } else { 7.6 };
            teeth.push([12.0 + r * a.cos(), 12.0 + r * a.sin()]);
        }
        p.rings(vec![teeth, circle_pts(12.0, 12.0, 3.2, 3.2)]);
    };
    "home", Interface, "house start main", |p| { p.pg(&[(4.0, 11.0), (12.0, 4.0), (20.0, 11.0)]).pl(&[(6.0, 10.0), (6.0, 20.0), (18.0, 20.0), (18.0, 10.0)]).fr(10.0, 14.0, 14.0, 20.0); };
    "menu", Interface, "hamburger list lines", |p| { p.l(4.0, 6.0, 20.0, 6.0).l(4.0, 12.0, 20.0, 12.0).l(4.0, 18.0, 20.0, 18.0); };
    "more", Interface, "dots ellipsis options", |p| { p.disc(5.0, 12.0, 2.0).disc(12.0, 12.0, 2.0).disc(19.0, 12.0, 2.0); };
    "star", Interface, "favourite favorite rating", |p| { p.star(12.0, 12.6, 10.0, 0.42, 5); };
    "heart", Interface, "love like favourite", |p| {
        let mut ring = arc_pts(8.0, 9.0, 4.5, 4.5, 135.0, 315.0);
        ring.extend(arc_pts(16.0, 9.0, 4.5, 4.5, 225.0, 405.0));
        ring.push([12.0, 20.5]);
        p.rings(vec![ring]);
    };
    "bell", Interface, "notification alert alarm", |p| {
        let mut ring = arc_pts(12.0, 10.0, 6.0, 6.0, 180.0, 360.0);
        ring.extend([[18.0, 16.0], [20.0, 18.0], [4.0, 18.0], [6.0, 16.0]]);
        p.rings(vec![ring]).disc(12.0, 20.0, 2.0).disc(12.0, 3.5, 1.5);
    };
    "lock", Interface, "secure password protect closed", |p| { p.frr(5.0, 11.0, 19.0, 21.0, 1.5).arc(12.0, 9.0, 4.0, 180.0, 360.0).l(8.0, 9.0, 8.0, 11.0).l(16.0, 9.0, 16.0, 11.0); };
    "unlock", Interface, "open padlock unprotect", |p| { p.frr(5.0, 11.0, 19.0, 21.0, 1.5).arc(12.0, 7.0, 4.0, 180.0, 360.0).l(16.0, 7.0, 16.0, 11.0); };
    "key", Interface, "password access", |p| { p.o(7.5, 12.0, 3.5).l(11.0, 12.0, 21.0, 12.0).l(18.0, 12.0, 18.0, 16.0).l(21.0, 12.0, 21.0, 15.0); };
    "user", Interface, "person account profile", |p| { p.disc(12.0, 8.0, 4.0).rings(vec![{ let mut r = arc_pts(12.0, 20.0, 8.0, 7.0, 180.0, 360.0); r.push([20.0, 21.0]); r.push([4.0, 21.0]); r }]); };
    "bookmark", Interface, "save mark ribbon", |p| { p.poly(&[(6.0, 3.0), (18.0, 3.0), (18.0, 21.0), (12.0, 16.0), (6.0, 21.0)]); };
    "flag", Interface, "mark report goal", |p| { p.l(5.0, 3.0, 5.0, 21.0).poly(&[(5.0, 4.0), (19.0, 4.0), (16.0, 8.5), (19.0, 13.0), (5.0, 13.0)]); };
    "tag", Interface, "label price", |p| { p.rings(vec![vec![[3.0, 3.0], [12.0, 3.0], [21.0, 12.0], [12.0, 21.0], [3.0, 12.0]], circle_pts(7.5, 7.5, 1.6, 1.6)]); };
    "pin", Interface, "location map marker place", |p| {
        let mut ring = arc_pts(12.0, 9.0, 6.5, 6.5, 150.0, 390.0);
        ring.push([12.0, 22.0]);
        p.rings(vec![ring, circle_pts(12.0, 9.0, 2.5, 2.5)]);
    };
    "link", Interface, "chain url hyperlink", |p| { p.bx(3.0, 9.0, 12.0, 15.0, 3.0).bx(12.0, 9.0, 21.0, 15.0, 3.0).l(8.0, 12.0, 16.0, 12.0); };
    "share", Interface, "send network", |p| { p.disc(18.0, 5.5, 2.8).disc(6.0, 12.0, 2.8).disc(18.0, 18.5, 2.8).l(6.0, 12.0, 18.0, 5.5).l(6.0, 12.0, 18.0, 18.5); };
    "download", Interface, "save get arrow down", |p| { p.l(12.0, 3.0, 12.0, 14.0).head(12.0, 16.0, 90.0, 5.0).pl(&[(4.0, 16.0), (4.0, 20.0), (20.0, 20.0), (20.0, 16.0)]); };
    "upload", Interface, "send arrow up", |p| { p.l(12.0, 7.0, 12.0, 16.0).head(12.0, 3.0, -90.0, 5.0).pl(&[(4.0, 16.0), (4.0, 20.0), (20.0, 20.0), (20.0, 16.0)]); };
    "refresh", Interface, "reload sync update repeat", |p| { p.arc(12.0, 12.0, 7.5, 30.0, 320.0).head(19.5, 3.0, -60.0, 5.0); };
    "trash", Interface, "delete bin remove garbage", |p| { p.l(4.0, 6.0, 20.0, 6.0).pl(&[(10.0, 6.0), (10.0, 3.0), (14.0, 3.0), (14.0, 6.0)]).pl(&[(6.0, 6.0), (7.0, 21.0), (17.0, 21.0), (18.0, 6.0)]).l(10.0, 10.0, 10.0, 17.0).l(14.0, 10.0, 14.0, 17.0); };
    "pen", Interface, "edit pencil write", |p| { p.poly(&[(16.0, 3.0), (21.0, 8.0), (9.0, 20.0), (3.0, 21.0), (4.0, 15.0)]); };
    "eye", Interface, "view see show visible", |p| {
        let mut ring = arc_pts(12.0, 19.0, 11.0, 11.0, 220.0, 320.0);
        ring.extend(arc_pts(12.0, 5.0, 11.0, 11.0, 40.0, 140.0));
        p.rings(vec![ring, circle_pts(12.0, 12.0, 3.5, 3.5)]).disc(12.0, 12.0, 1.8);
    };
    "info", Interface, "information about help", |p| { p.o(12.0, 12.0, 9.0).width(2.5).l(12.0, 11.0, 12.0, 17.0).disc(12.0, 7.5, 1.5); };
    "warning", Interface, "alert caution danger attention", |p| { p.rings(vec![vec![[12.0, 2.5], [22.5, 20.5], [1.5, 20.5]], vec![[12.0, 6.5], [19.0, 18.5], [5.0, 18.5]]]).width(2.4).l(12.0, 10.0, 12.0, 14.0).disc(12.0, 16.5, 1.3); };
    "help", Interface, "question support", |p| { p.o(12.0, 12.0, 9.0).arc(12.0, 9.5, 3.0, 180.0, 400.0).l(12.0, 12.5, 12.0, 14.0).disc(12.0, 17.0, 1.4); };
    "filter", Interface, "funnel sort narrow", |p| { p.poly(&[(3.0, 4.0), (21.0, 4.0), (14.0, 12.0), (14.0, 20.0), (10.0, 18.0), (10.0, 12.0)]); };
    "sort", Interface, "order arrange ascending descending", |p| { p.l(7.0, 5.0, 7.0, 19.0).head(7.0, 3.0, -90.0, 4.0).l(17.0, 5.0, 17.0, 19.0).head(17.0, 21.0, 90.0, 4.0); };
    "grid", Interface, "apps tiles layout", |p| { p.frr(4.0, 4.0, 11.0, 11.0, 1.0).frr(13.0, 4.0, 20.0, 11.0, 1.0).frr(4.0, 13.0, 11.0, 20.0, 1.0).frr(13.0, 13.0, 20.0, 20.0, 1.0); };
    "list", Interface, "items bullets", |p| { p.disc(5.0, 6.0, 1.5).disc(5.0, 12.0, 1.5).disc(5.0, 18.0, 1.5).l(9.0, 6.0, 20.0, 6.0).l(9.0, 12.0, 20.0, 12.0).l(9.0, 18.0, 20.0, 18.0); };
    "power", Interface, "on off shutdown", |p| { p.arc(12.0, 13.0, 8.0, -50.0, 230.0).l(12.0, 3.0, 12.0, 12.0); };
    "calendar", Interface, "date schedule day month", |p| { p.bx(4.0, 5.0, 20.0, 20.0, 1.5).fr(4.0, 5.0, 20.0, 9.0).l(8.0, 3.0, 8.0, 7.0).l(16.0, 3.0, 16.0, 7.0).fr(7.0, 12.0, 10.0, 15.0).fr(14.0, 12.0, 17.0, 15.0); };
    "clock", Interface, "time hour watch", |p| { p.o(12.0, 12.0, 9.0).pl(&[(12.0, 6.5), (12.0, 12.0), (16.0, 14.0)]); };
    "hourglass", Interface, "wait time timer", |p| { p.l(5.0, 3.0, 19.0, 3.0).l(5.0, 21.0, 19.0, 21.0).poly(&[(7.0, 4.0), (17.0, 4.0), (12.0, 12.0)]).pg(&[(12.0, 12.0), (17.0, 20.0), (7.0, 20.0)]); };
    "thumbs up", Interface, "like approve good", |p| { p.fr(3.0, 10.0, 7.0, 20.0).poly(&[(8.0, 10.0), (12.0, 3.0), (14.0, 4.0), (13.0, 9.0), (20.0, 9.0), (21.0, 11.0), (19.0, 20.0), (8.0, 20.0)]); };
    "thumbs down", Interface, "dislike reject bad", |p| { p.fr(3.0, 4.0, 7.0, 14.0).poly(&[(8.0, 14.0), (12.0, 21.0), (14.0, 20.0), (13.0, 15.0), (20.0, 15.0), (21.0, 13.0), (19.0, 4.0), (8.0, 4.0)]); };
    "zoom in", Interface, "magnify enlarge plus", |p| { p.o(10.0, 10.0, 6.0).width(2.5).l(14.5, 14.5, 20.0, 20.0).width(2.0).l(7.0, 10.0, 13.0, 10.0).l(10.0, 7.0, 10.0, 13.0); };
    "zoom out", Interface, "magnify reduce minus", |p| { p.o(10.0, 10.0, 6.0).width(2.5).l(14.5, 14.5, 20.0, 20.0).width(2.0).l(7.0, 10.0, 13.0, 10.0); };
    "toggle", Interface, "switch on off setting", |p| { p.rings(vec![round_rect_pts(2.0, 7.0, 22.0, 17.0, 5.0), circle_pts(17.0, 12.0, 3.5, 3.5)]); };
    // ---------------------------------------------------------------- healthcare (TuraPPT)
    "syringe", Healthcare, "injection vaccine needle dose", |p| { p.rings(vec![vec![[13.0, 4.0], [20.0, 11.0], [10.0, 21.0], [3.0, 14.0]], vec![[13.0, 7.0], [17.0, 11.0], [10.0, 18.0], [6.0, 14.0]]]).fr(5.0, 15.5, 10.5, 17.0).width(2.0).l(16.5, 7.5, 20.5, 3.5).l(18.5, 1.5, 22.5, 5.5).l(5.0, 19.0, 2.0, 22.0); };
    "capsule", Healthcare, "pill medicine drug tablet", |p| { let tilt = |pts: Vec<P>| -> Vec<P> { pts.into_iter().map(|[x, y]| { let (dx, dy) = (x - 12.0, y - 12.0); let (c, s) = (std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2); [12.0 + dx * c - dy * s, 12.0 + dx * s + dy * c] }).collect() }; p.rings(vec![tilt(round_rect_pts(2.0, 8.0, 12.0, 16.0, 4.0))]).rings(vec![tilt(round_rect_pts(12.0, 8.0, 22.0, 16.0, 4.0)), tilt(round_rect_pts(12.0, 10.0, 20.0, 14.0, 2.0))]); };
    "tablets", Healthcare, "pills medicine round dose", |p| { p.disc(8.0, 9.0, 5.0).o(16.5, 15.5, 4.5).width(1.5).l(5.0, 12.0, 11.0, 6.0); };
    "pill bottle", Healthcare, "medicine prescription pharmacy jar", |p| { p.frr(6.0, 2.0, 18.0, 6.0, 1.0).rings(vec![round_rect_pts(7.0, 7.0, 17.0, 22.0, 2.0), round_rect_pts(9.0, 11.0, 15.0, 18.0, 0.5)]).fr(11.25, 12.0, 12.75, 17.0).fr(9.5, 13.75, 14.5, 15.25); };
    "vial", Healthcare, "vaccine ampoule bottle sample", |p| { p.frr(8.0, 2.0, 16.0, 5.0, 1.0).rings(vec![round_rect_pts(9.0, 6.0, 15.0, 22.0, 2.0), round_rect_pts(10.5, 7.5, 13.5, 13.0, 0.5)]); };
    "test tube", Healthcare, "lab sample blood laboratory", |p| { p.rings(vec![{ let mut r = vec![[8.0, 2.0], [16.0, 2.0], [16.0, 4.0], [15.0, 4.0], [15.0, 18.0]]; r.extend(arc_pts(12.0, 18.0, 3.0, 3.0, 0.0, 180.0)); r.extend([[9.0, 18.0], [9.0, 4.0], [8.0, 4.0]]); r }, vec![[10.5, 5.0], [13.5, 5.0], [13.5, 12.0], [10.5, 12.0]]]); };
    "petri dish", Healthcare, "culture lab bacteria laboratory", |p| { p.width(2.0).eo(12.0, 12.0, 9.0, 9.0).disc(9.0, 10.0, 1.6).disc(14.0, 9.0, 1.2).disc(13.0, 14.5, 2.0).disc(8.5, 15.0, 1.0); };
    "virus", Healthcare, "germ infection bacteria pathogen covid", |p| { p.disc(12.0, 12.0, 6.0); for k in 0..8 { let a = (k as f32 * 45.0).to_radians(); let (c, s) = (a.cos(), a.sin()); p.width(1.6).l(12.0 + 6.0 * c, 12.0 + 6.0 * s, 12.0 + 9.0 * c, 12.0 + 9.0 * s).disc(12.0 + 9.8 * c, 12.0 + 9.8 * s, 1.6); } };
    "bacteria", Healthcare, "microbe germ infection bacillus", |p| { p.rings(vec![round_rect_pts(3.0, 8.0, 21.0, 16.0, 4.0), round_rect_pts(5.0, 10.0, 19.0, 14.0, 2.0)]).disc(8.0, 12.0, 1.0).disc(12.0, 12.0, 1.0).disc(16.0, 12.0, 1.0).width(1.4).pl(&[(3.0, 12.0), (1.5, 10.0)]).pl(&[(21.0, 12.0), (22.5, 14.0)]); };
    "molecule", Healthcare, "chemistry compound structure drug", |p| { p.width(1.6).l(6.0, 7.0, 12.0, 12.0).l(12.0, 12.0, 18.0, 7.0).l(12.0, 12.0, 12.0, 19.0).disc(6.0, 7.0, 3.0).disc(18.0, 7.0, 2.5).disc(12.0, 12.0, 2.5).disc(12.0, 19.5, 2.5); };
    "blood drop", Healthcare, "blood donation haematology plasma", |p| { p.rings(vec![{ let mut r = vec![[12.0, 2.0]]; r.extend(arc_pts(12.0, 15.0, 6.5, 6.5, -30.0, 210.0)); r }]).width(1.5).arc(12.0, 15.0, 3.5, 90.0, 180.0); };
    "thermometer medical", Healthcare, "fever temperature clinical", |p| { p.rings(vec![vec![[14.5, 2.5], [21.5, 9.5], [10.0, 21.0], [3.0, 21.0], [3.0, 14.0]], vec![[14.5, 5.3], [18.7, 9.5], [9.2, 19.0], [5.0, 19.0], [5.0, 14.8]]]).width(1.4).l(13.0, 8.0, 15.0, 10.0).l(11.0, 10.0, 13.0, 12.0).l(9.0, 12.0, 11.0, 14.0); };
    "bandage", Healthcare, "plaster wound first aid adhesive", |p| { let tilt = |pts: Vec<P>| -> Vec<P> { pts.into_iter().map(|[x, y]| { let (dx, dy) = (x - 12.0, y - 12.0); let (c, s) = (std::f32::consts::FRAC_1_SQRT_2, -std::f32::consts::FRAC_1_SQRT_2); [12.0 + dx * c - dy * s, 12.0 + dx * s + dy * c] }).collect() }; p.rings(vec![tilt(round_rect_pts(1.0, 8.0, 23.0, 16.0, 4.0)), tilt(round_rect_pts(8.5, 9.5, 15.5, 14.5, 0.5))]).disc(11.0, 11.0, 0.7).disc(13.0, 13.0, 0.7).disc(13.0, 11.0, 0.7).disc(11.0, 13.0, 0.7); };
    "first aid kit", Healthcare, "emergency box medical supplies", |p| { p.bx(9.0, 3.0, 15.0, 6.0, 1.0).rings(vec![round_rect_pts(2.0, 6.0, 22.0, 21.0, 2.0), vec![[10.5, 9.0], [13.5, 9.0], [13.5, 12.0], [16.5, 12.0], [16.5, 15.0], [13.5, 15.0], [13.5, 18.0], [10.5, 18.0], [10.5, 15.0], [7.5, 15.0], [7.5, 12.0], [10.5, 12.0]]]); };
    "ambulance", Healthcare, "emergency vehicle transport paramedic", |p| { p.rings(vec![vec![[1.0, 6.0], [15.0, 6.0], [15.0, 9.0], [19.0, 9.0], [23.0, 13.0], [23.0, 18.0], [1.0, 18.0]], vec![[5.5, 9.0], [7.0, 9.0], [7.0, 10.5], [8.5, 10.5], [8.5, 12.0], [7.0, 12.0], [7.0, 13.5], [5.5, 13.5], [5.5, 12.0], [4.0, 12.0], [4.0, 10.5], [5.5, 10.5]], vec![[16.5, 10.5], [18.5, 10.5], [21.0, 13.0], [16.5, 13.0]]]).disc(6.0, 19.0, 2.5).disc(18.0, 19.0, 2.5); };
    "wheelchair", Healthcare, "disability access patient mobility", |p| { p.disc(10.0, 3.5, 2.0).width(2.0).arc(10.0, 15.0, 6.0, 60.0, 330.0).pl(&[(9.0, 7.0), (10.0, 13.0), (16.0, 13.0), (18.0, 19.0), (20.5, 18.0)]); };
    "lungs", Healthcare, "respiratory breathing pulmonary chest", |p| { p.width(2.0).l(12.0, 2.0, 12.0, 10.0).pl(&[(12.0, 9.0), (9.5, 11.0)]).pl(&[(12.0, 9.0), (14.5, 11.0)]).rings(vec![{ let mut r = vec![[9.5, 7.0], [9.5, 20.0]]; r.extend(arc_pts(6.0, 19.0, 3.5, 2.0, 0.0, 180.0)); r.extend([[2.5, 19.0], [2.5, 13.0], [7.0, 7.0]]); r }]).rings(vec![{ let mut r = vec![[14.5, 7.0], [17.0, 7.0], [21.5, 13.0], [21.5, 19.0]]; r.extend(arc_pts(18.0, 19.0, 3.5, 2.0, 0.0, 180.0)); r.push([14.5, 20.0]); r }]); };
    "heart organ", Healthcare, "cardiology cardiac cardiovascular", |p| { p.rings(vec![{ let mut r = arc_pts(8.0, 9.0, 5.0, 5.0, 150.0, 330.0); r.extend(arc_pts(16.0, 9.0, 5.0, 5.0, 210.0, 390.0)); r.push([12.0, 21.0]); r }, vec![[11.0, 8.0], [13.0, 8.0], [13.0, 10.0], [15.0, 10.0], [15.0, 12.0], [13.0, 12.0], [13.0, 14.0], [11.0, 14.0], [11.0, 12.0], [9.0, 12.0], [9.0, 10.0], [11.0, 10.0]]]); };
    "kidney", Healthcare, "renal nephrology urology organ", |p| { p.rings(vec![{ let mut r = arc_pts(10.0, 12.0, 7.0, 9.0, 90.0, 270.0); r.extend(arc_pts(10.0, 4.5, 4.0, 1.5, 270.0, 450.0)); r.extend([[14.0, 9.0], [11.5, 11.0], [11.5, 13.0], [14.0, 15.0]]); r.extend(arc_pts(10.0, 19.5, 4.0, 1.5, 270.0, 450.0)); r }]).width(1.6).pl(&[(13.0, 12.0), (18.0, 12.0), (20.0, 16.0)]); };
    "bone", Healthcare, "orthopaedic skeleton fracture", |p| { p.disc(5.0, 6.5, 2.5).disc(6.5, 5.0, 2.5).disc(17.5, 19.0, 2.5).disc(19.0, 17.5, 2.5).width(3.5).l(6.0, 6.0, 18.0, 18.0); };
    "eye care", Healthcare, "ophthalmology vision optometry", |p| { p.rings(vec![{ let mut r = arc_pts(12.0, 20.0, 12.0, 12.0, 215.0, 325.0); r.extend(arc_pts(12.0, 4.0, 12.0, 12.0, 35.0, 145.0)); r }, circle_pts(12.0, 12.0, 4.5, 4.5)]).disc(12.0, 12.0, 2.5); };
    "doctor", Healthcare, "physician clinician medic staff", |p| { p.disc(12.0, 6.0, 4.0).rings(vec![{ let mut r = vec![[3.0, 22.0]]; r.extend(arc_pts(12.0, 22.0, 9.0, 9.0, 180.0, 360.0)); r }, vec![[11.0, 15.0], [13.0, 15.0], [13.0, 16.5], [14.5, 16.5], [14.5, 18.5], [13.0, 18.5], [13.0, 20.0], [11.0, 20.0], [11.0, 18.5], [9.5, 18.5], [9.5, 16.5], [11.0, 16.5]]]); };
    "nurse", Healthcare, "nursing care staff carer", |p| { p.poly(&[(7.0, 4.5), (12.0, 2.0), (17.0, 4.5), (16.0, 7.0), (8.0, 7.0)]).disc(12.0, 9.5, 3.5).rings(vec![{ let mut r = vec![[3.0, 22.0]]; r.extend(arc_pts(12.0, 22.0, 9.0, 8.0, 180.0, 360.0)); r }]); };
    "patient", Healthcare, "bed hospital ward care", |p| { p.disc(6.0, 10.0, 2.5).frr(9.0, 8.5, 21.0, 12.5, 1.5).fr(2.0, 13.0, 22.0, 15.0).fr(2.0, 6.0, 4.0, 20.0).fr(20.0, 15.0, 22.0, 20.0); };
    "heart monitor", Healthcare, "ecg ekg vital signs screen", |p| { p.bx(2.0, 4.0, 22.0, 18.0, 2.0).l(8.0, 21.0, 16.0, 21.0).width(1.6).pl(&[(4.5, 11.0), (8.0, 11.0), (9.5, 8.0), (11.5, 14.5), (13.5, 7.5), (15.0, 11.0), (19.5, 11.0)]); };
    "iv drip", Healthcare, "infusion fluid saline drip bag", |p| { p.width(1.6).l(12.0, 1.5, 12.0, 3.5).rings(vec![round_rect_pts(7.0, 3.0, 17.0, 13.0, 2.5), round_rect_pts(9.0, 7.0, 15.0, 11.0, 1.0)]).l(12.0, 13.0, 12.0, 16.0).frr(10.5, 15.5, 13.5, 18.5, 0.8).pl(&[(12.0, 18.5), (12.0, 22.0), (17.0, 22.0)]); };
    "inhaler", Healthcare, "asthma respiratory puffer copd", |p| { p.rings(vec![vec![[9.0, 2.0], [15.0, 2.0], [15.0, 14.0], [9.0, 14.0]]]).rings(vec![vec![[5.0, 14.0], [16.0, 14.0], [16.0, 20.0], [5.0, 20.0]], vec![[7.0, 16.0], [14.0, 16.0], [14.0, 18.0], [7.0, 18.0]]]).disc(19.5, 15.0, 1.0).disc(21.0, 17.5, 0.8).disc(19.5, 20.0, 1.0); };
    "face mask", Healthcare, "surgical mask protection hygiene", |p| { p.rings(vec![{ let mut r = vec![[6.0, 8.0], [12.0, 6.5], [18.0, 8.0], [18.0, 15.0]]; r.extend(arc_pts(12.0, 15.0, 6.0, 3.0, 0.0, 180.0)); r.push([6.0, 15.0]); r }]).width(1.4).arc(4.5, 11.5, 2.5, 90.0, 270.0).arc(19.5, 11.5, 2.5, -90.0, 90.0); };
    "medical report", Healthcare, "clinical record chart file case notes", |p| { p.bx(5.0, 4.0, 19.0, 21.0, 1.5).frr(8.5, 2.0, 15.5, 6.0, 1.0).poly(&[(11.0, 8.5), (13.0, 8.5), (13.0, 10.5), (15.0, 10.5), (15.0, 12.5), (13.0, 12.5), (13.0, 14.5), (11.0, 14.5), (11.0, 12.5), (9.0, 12.5), (9.0, 10.5), (11.0, 10.5)]).width(1.4).l(8.5, 17.5, 15.5, 17.5); };
    "prescription", Healthcare, "rx medicine order pharmacy", |p| { p.bx(4.0, 2.5, 20.0, 21.5, 1.5).width(1.8).pl(&[(8.0, 15.0), (8.0, 6.5), (11.0, 6.5)]).arc(11.0, 8.75, 2.25, -90.0, 90.0).pl(&[(8.0, 11.0), (11.0, 11.0), (16.0, 17.0)]).l(16.0, 12.5, 11.5, 17.5); };
    "clinical trial", Healthcare, "study research protocol evidence", |p| { p.rings(vec![vec![[9.0, 2.0], [15.0, 2.0], [15.0, 4.0], [14.0, 4.0], [14.0, 9.0], [21.0, 20.0], [20.0, 22.0], [4.0, 22.0], [3.0, 20.0], [10.0, 9.0], [10.0, 4.0], [9.0, 4.0]], vec![[11.5, 4.0], [12.5, 4.0], [12.5, 9.5], [16.5, 16.0], [7.5, 16.0], [11.5, 9.5]]]).width(1.6).pl(&[(8.5, 19.0), (10.5, 20.5), (15.5, 17.5)]); };
    "scalpel", Healthcare, "surgery operation surgeon incision", |p| { p.poly(&[(14.0, 10.0), (21.0, 3.0), (22.0, 4.0), (17.0, 12.5), (15.5, 11.5)]).width(3.0).l(13.0, 11.0, 3.5, 20.5); };
    "dna strand", Healthcare, "genetics genome gene therapy biomarker", |p| { p.width(1.8); let a: Vec<(f32, f32)> = (0..=10).map(|i| (6.0 + i as f32 * 1.2, 12.0 + 7.0 * ((i as f32) * 0.62).sin())).collect(); p.pl(&a); let b: Vec<(f32, f32)> = (0..=10).map(|i| (6.0 + i as f32 * 1.2, 12.0 - 7.0 * ((i as f32) * 0.62).sin())).collect(); p.pl(&b); for i in [1, 3, 7, 9] { let x = 6.0 + i as f32 * 1.2; let y = 7.0 * ((i as f32) * 0.62).sin(); p.width(1.2).l(x, 12.0 - y, x, 12.0 + y); } };
    "vaccine", Healthcare, "immunisation shot jab protection", |p| { p.rings(vec![vec![[13.0, 4.0], [20.0, 11.0], [10.0, 21.0], [3.0, 14.0]], vec![[13.0, 7.0], [17.0, 11.0], [10.0, 18.0], [6.0, 14.0]]]).width(2.0).l(16.5, 7.5, 20.5, 3.5).l(18.5, 1.5, 22.5, 5.5).l(5.0, 19.0, 2.0, 22.0).poly(&[(17.5, 15.0), (22.0, 16.5), (22.0, 20.0), (17.5, 22.5), (13.0, 20.0), (13.0, 16.5)]); };
    "stopwatch health", Healthcare, "time dose schedule reminder", |p| { p.fr(10.0, 1.0, 14.0, 3.0).width(2.0).o(12.0, 13.5, 8.0).l(12.0, 13.5, 12.0, 8.5).l(12.0, 13.5, 15.5, 15.5).l(18.5, 5.5, 20.0, 4.0); };
    // ---------------------------------------------------------------- arrows
    "arrow right", Arrows, "next forward direction", |p| { p.width(2.5).l(4.0, 12.0, 17.0, 12.0).head(21.0, 12.0, 0.0, 6.0); };
    "arrow left", Arrows, "back previous direction", |p| { p.width(2.5).l(7.0, 12.0, 20.0, 12.0).head(3.0, 12.0, 180.0, 6.0); };
    "arrow up", Arrows, "increase rise direction", |p| { p.width(2.5).l(12.0, 7.0, 12.0, 20.0).head(12.0, 3.0, -90.0, 6.0); };
    "arrow down", Arrows, "decrease fall direction", |p| { p.width(2.5).l(12.0, 4.0, 12.0, 17.0).head(12.0, 21.0, 90.0, 6.0); };
    "arrow up right", Arrows, "diagonal growth external", |p| { p.width(2.5).l(5.0, 19.0, 16.0, 8.0).head(19.0, 5.0, -45.0, 6.0); };
    "arrow down right", Arrows, "diagonal decline", |p| { p.width(2.5).l(5.0, 5.0, 16.0, 16.0).head(19.0, 19.0, 45.0, 6.0); };
    "arrows left right", Arrows, "swap exchange both", |p| { p.width(2.5).l(7.0, 12.0, 17.0, 12.0).head(21.0, 12.0, 0.0, 5.5).head(3.0, 12.0, 180.0, 5.5); };
    "arrows up down", Arrows, "vertical both resize", |p| { p.width(2.5).l(12.0, 7.0, 12.0, 17.0).head(12.0, 3.0, -90.0, 5.5).head(12.0, 21.0, 90.0, 5.5); };
    "swap", Arrows, "exchange transfer switch", |p| { p.l(4.0, 8.0, 17.0, 8.0).head(21.0, 8.0, 0.0, 4.5).l(7.0, 16.0, 20.0, 16.0).head(3.0, 16.0, 180.0, 4.5); };
    "chevron right", Arrows, "next caret angle", |p| { p.width(2.5).pl(&[(9.0, 5.0), (16.0, 12.0), (9.0, 19.0)]); };
    "chevron left", Arrows, "back caret angle", |p| { p.width(2.5).pl(&[(15.0, 5.0), (8.0, 12.0), (15.0, 19.0)]); };
    "chevron up", Arrows, "collapse caret angle", |p| { p.width(2.5).pl(&[(5.0, 15.0), (12.0, 8.0), (19.0, 15.0)]); };
    "chevron down", Arrows, "expand caret angle", |p| { p.width(2.5).pl(&[(5.0, 9.0), (12.0, 16.0), (19.0, 9.0)]); };
    "double chevron right", Arrows, "fast forward skip", |p| { p.width(2.5).pl(&[(5.0, 5.0), (12.0, 12.0), (5.0, 19.0)]).pl(&[(12.0, 5.0), (19.0, 12.0), (12.0, 19.0)]); };
    "undo", Arrows, "back revert", |p| { p.arc(13.0, 14.0, 7.0, 200.0, 380.0).head(4.0, 13.0, 110.0, 5.0); };
    "redo", Arrows, "again repeat forward", |p| { p.arc(11.0, 14.0, 7.0, 160.0, 340.0).head(20.0, 13.0, 70.0, 5.0); };
    "circular arrows", Arrows, "cycle recycle loop sync", |p| { p.arc(12.0, 12.0, 8.0, 200.0, 340.0).head(19.0, 9.0, 80.0, 4.5).arc(12.0, 12.0, 8.0, 20.0, 160.0).head(5.0, 15.0, 260.0, 4.5); };
    "turn right", Arrows, "bend direction route", |p| { p.width(2.5).pl(&[(6.0, 21.0), (6.0, 11.0), (16.0, 11.0)]).head(20.0, 11.0, 0.0, 5.5); };
    "expand", Arrows, "fullscreen maximize enlarge", |p| { p.pl(&[(4.0, 9.0), (4.0, 4.0), (9.0, 4.0)]).pl(&[(15.0, 4.0), (20.0, 4.0), (20.0, 9.0)]).pl(&[(20.0, 15.0), (20.0, 20.0), (15.0, 20.0)]).pl(&[(9.0, 20.0), (4.0, 20.0), (4.0, 15.0)]); };
    "collapse", Arrows, "minimize shrink exit fullscreen", |p| { p.pl(&[(4.0, 9.0), (9.0, 9.0), (9.0, 4.0)]).pl(&[(15.0, 4.0), (15.0, 9.0), (20.0, 9.0)]).pl(&[(20.0, 15.0), (15.0, 15.0), (15.0, 20.0)]).pl(&[(9.0, 20.0), (9.0, 15.0), (4.0, 15.0)]); };
    "move", Arrows, "drag four ways pan", |p| { p.l(12.0, 5.0, 12.0, 19.0).l(5.0, 12.0, 19.0, 12.0).head(12.0, 2.0, -90.0, 4.0).head(12.0, 22.0, 90.0, 4.0).head(2.0, 12.0, 180.0, 4.0).head(22.0, 12.0, 0.0, 4.0); };
    "block arrow right", Arrows, "solid next", |p| { p.poly(&[(3.0, 9.0), (13.0, 9.0), (13.0, 4.0), (21.0, 12.0), (13.0, 20.0), (13.0, 15.0), (3.0, 15.0)]); };
    "block arrow up", Arrows, "solid increase", |p| { p.poly(&[(9.0, 21.0), (9.0, 11.0), (4.0, 11.0), (12.0, 3.0), (20.0, 11.0), (15.0, 11.0), (15.0, 21.0)]); };
    "trend up", Arrows, "growth increase chart rise", |p| { p.pl(&[(3.0, 18.0), (9.0, 12.0), (13.0, 15.0), (19.0, 8.0)]).head(21.5, 5.0, -50.0, 5.0); };
    "trend down", Arrows, "decline decrease chart fall", |p| { p.pl(&[(3.0, 6.0), (9.0, 12.0), (13.0, 9.0), (19.0, 16.0)]).head(21.5, 19.0, 50.0, 5.0); };
    // ---------------------------------------------------------------- business
    "chart", Business, "bar column graph statistics", |p| { p.fr(4.0, 12.0, 8.0, 20.0).fr(10.0, 6.0, 14.0, 20.0).fr(16.0, 9.0, 20.0, 20.0).l(3.0, 21.0, 21.0, 21.0); };
    "line chart", Business, "graph trend statistics", |p| { p.pl(&[(3.0, 3.0), (3.0, 21.0), (21.0, 21.0)]).pl(&[(6.0, 16.0), (10.0, 10.0), (14.0, 13.0), (20.0, 5.0)]); };
    "pie chart", Business, "graph share proportion", |p| { p.pie(11.0, 13.0, 8.5, -90.0, 200.0).pie(13.0, 11.0, 8.5, 200.0, 270.0); };
    "scatter", Business, "chart points xy plot", |p| { p.pl(&[(3.0, 3.0), (3.0, 21.0), (21.0, 21.0)]).disc(8.0, 15.0, 1.6).disc(11.0, 10.0, 1.6).disc(15.0, 13.0, 1.6).disc(18.0, 6.0, 1.6).disc(16.0, 17.0, 1.6); };
    "area chart", Business, "graph filled mountain", |p| { p.poly(&[(3.0, 21.0), (3.0, 15.0), (8.0, 9.0), (13.0, 13.0), (21.0, 5.0), (21.0, 21.0)]); };
    "briefcase", Business, "work job business bag", |p| { p.frr(3.0, 7.0, 21.0, 20.0, 2.0).bx(9.0, 4.0, 15.0, 7.0, 1.0); };
    "money", Business, "cash bill banknote payment", |p| { p.rings(vec![round_rect_pts(2.0, 6.0, 22.0, 18.0, 1.5), circle_pts(12.0, 12.0, 3.5, 3.5)]); };
    "coins", Business, "money stack savings", |p| { p.ell(12.0, 6.0, 7.0, 2.5).fr(5.0, 8.0, 19.0, 10.0).fr(5.0, 12.0, 19.0, 14.0).fr(5.0, 16.0, 19.0, 18.0).ell(12.0, 19.0, 7.0, 2.0); };
    "wallet", Business, "money purse payment", |p| { p.rings(vec![round_rect_pts(3.0, 6.0, 21.0, 20.0, 2.0), round_rect_pts(14.0, 11.0, 22.0, 15.0, 1.0)]).l(5.0, 6.0, 16.0, 3.0); };
    "credit card", Business, "payment bank debit", |p| { p.rings(vec![round_rect_pts(2.0, 5.0, 22.0, 19.0, 2.0), round_rect_pts(4.0, 11.0, 20.0, 17.0, 0.5)]).fr(5.0, 14.0, 10.0, 15.5); };
    "bank", Business, "finance building money", |p| { p.poly(&[(2.0, 9.0), (12.0, 3.0), (22.0, 9.0)]).fr(4.0, 10.0, 6.5, 18.0).fr(9.0, 10.0, 11.5, 18.0).fr(12.5, 10.0, 15.0, 18.0).fr(17.5, 10.0, 20.0, 18.0).fr(2.0, 19.0, 22.0, 21.0); };
    "shopping cart", Business, "buy shop store basket", |p| { p.pl(&[(2.0, 4.0), (5.0, 4.0), (8.0, 15.0), (19.0, 15.0), (21.0, 7.0), (6.0, 7.0)]).disc(9.0, 19.0, 1.8).disc(18.0, 19.0, 1.8); };
    "shopping bag", Business, "buy shop store", |p| { p.poly(&[(4.0, 8.0), (20.0, 8.0), (21.0, 21.0), (3.0, 21.0)]).arc(12.0, 8.0, 4.0, 180.0, 360.0); };
    "receipt", Business, "bill invoice purchase", |p| { p.rings(vec![vec![[5.0, 2.0], [19.0, 2.0], [19.0, 22.0], [16.5, 20.0], [14.0, 22.0], [12.0, 20.0], [10.0, 22.0], [7.5, 20.0], [5.0, 22.0]], round_rect_pts(8.0, 6.0, 16.0, 7.5, 0.0), round_rect_pts(8.0, 10.0, 16.0, 11.5, 0.0), round_rect_pts(8.0, 14.0, 13.0, 15.5, 0.0)]); };
    "target", Business, "goal aim objective bullseye", |p| { p.o(12.0, 12.0, 9.0).o(12.0, 12.0, 5.0).disc(12.0, 12.0, 1.8); };
    "trophy", Business, "award winner prize cup", |p| { p.rings(vec![{ let mut r = vec![[6.0, 3.0], [18.0, 3.0]]; r.extend(arc_pts(12.0, 9.0, 6.0, 6.0, 0.0, 180.0)); r }]).arc(5.5, 8.0, 2.5, 90.0, 270.0).arc(18.5, 8.0, 2.5, -90.0, 90.0).fr(11.0, 14.0, 13.0, 18.0).frr(7.0, 18.0, 17.0, 21.0, 1.0); };
    "rocket", Business, "launch start fast growth", |p| { p.rings(vec![vec![[12.0, 2.0], [15.5, 7.0], [15.5, 16.0], [8.5, 16.0], [8.5, 7.0]], circle_pts(12.0, 9.5, 1.8, 1.8)]).poly(&[(8.5, 11.0), (5.0, 15.0), (5.0, 18.0), (8.5, 16.0)]).poly(&[(15.5, 11.0), (19.0, 15.0), (19.0, 18.0), (15.5, 16.0)]).poly(&[(10.0, 17.0), (14.0, 17.0), (12.0, 22.0)]); };
    "lightbulb", Business, "idea innovation light think", |p| { p.rings(vec![{ let mut r = arc_pts(12.0, 9.0, 6.5, 6.5, 145.0, 395.0); r.extend([[14.5, 16.0], [9.5, 16.0]]); r }]).fr(9.5, 17.0, 14.5, 18.5).frr(10.0, 19.5, 14.0, 21.5, 1.0); };
    "presentation", Business, "board screen meeting slides", |p| { p.l(2.0, 4.0, 22.0, 4.0).bx(4.0, 4.0, 20.0, 15.0, 0.0).l(12.0, 15.0, 12.0, 18.0).l(12.0, 18.0, 8.0, 22.0).l(12.0, 18.0, 16.0, 22.0).pl(&[(7.0, 12.0), (10.0, 9.0), (13.0, 11.0), (17.0, 7.0)]); };
    "handshake", Business, "deal agreement partner", |p| { p.poly(&[(1.0, 9.0), (6.0, 7.0), (12.0, 9.0), (9.0, 12.0), (11.0, 13.0), (15.0, 10.0), (19.0, 13.0), (13.0, 19.0), (10.0, 18.0), (4.0, 13.0), (1.0, 13.0)]).poly(&[(23.0, 9.0), (18.0, 7.0), (14.0, 8.0), (20.0, 13.0), (23.0, 13.0)]); };
    "percent", Business, "discount rate ratio", |p| { p.width(2.5).l(5.0, 19.0, 19.0, 5.0).width(2.0).o(7.0, 7.0, 2.5).o(17.0, 17.0, 2.5); };
    "calculator", Business, "math sum compute", |p| { p.rings(vec![round_rect_pts(5.0, 2.0, 19.0, 22.0, 2.0), round_rect_pts(7.5, 4.5, 16.5, 8.5, 0.5), circle_pts(9.0, 12.0, 1.2, 1.2), circle_pts(12.0, 12.0, 1.2, 1.2), circle_pts(15.0, 12.0, 1.2, 1.2), circle_pts(9.0, 15.5, 1.2, 1.2), circle_pts(12.0, 15.5, 1.2, 1.2), circle_pts(15.0, 15.5, 1.2, 1.2), circle_pts(9.0, 19.0, 1.2, 1.2), circle_pts(12.0, 19.0, 1.2, 1.2), circle_pts(15.0, 19.0, 1.2, 1.2)]); };
    "table", Business, "grid spreadsheet rows columns", |p| { p.bx(3.0, 4.0, 21.0, 20.0, 1.0).fr(3.0, 4.0, 21.0, 8.5).l(3.0, 14.0, 21.0, 14.0).l(9.0, 8.0, 9.0, 20.0).l(15.0, 8.0, 15.0, 20.0); };
    "sum", Business, "total sigma add", |p| { p.width(2.5).pl(&[(18.0, 5.0), (6.0, 5.0), (12.0, 12.0), (6.0, 19.0), (18.0, 19.0)]); };
    "organization", Business, "hierarchy team structure chart", |p| { p.frr(9.0, 2.0, 15.0, 7.0, 1.0).frr(2.0, 16.0, 8.0, 21.0, 1.0).frr(9.0, 16.0, 15.0, 21.0, 1.0).frr(16.0, 16.0, 22.0, 21.0, 1.0).width(1.5).l(12.0, 7.0, 12.0, 16.0).pl(&[(5.0, 16.0), (5.0, 11.5), (19.0, 11.5), (19.0, 16.0)]); };
    "scales", Business, "balance justice law compare", |p| { p.l(12.0, 3.0, 12.0, 20.0).l(7.0, 21.0, 17.0, 21.0).l(4.0, 6.0, 20.0, 6.0).pie(5.0, 12.0, 3.5, 0.0, 180.0).pie(19.0, 12.0, 3.5, 0.0, 180.0).width(1.2).pl(&[(1.5, 12.0), (4.0, 6.0), (8.5, 12.0)]).pl(&[(15.5, 12.0), (20.0, 6.0), (22.5, 12.0)]); };
    // ---------------------------------------------------------------- communication
    "comment", Communication, "chat message speech bubble talk", |p| { p.poly(&[(3.0, 4.0), (21.0, 4.0), (21.0, 16.0), (11.0, 16.0), (6.0, 21.0), (6.0, 16.0), (3.0, 16.0)]); };
    "chat", Communication, "conversation messages talk", |p| { p.rings(vec![vec![[2.0, 3.0], [16.0, 3.0], [16.0, 13.0], [8.0, 13.0], [4.0, 17.0], [4.0, 13.0], [2.0, 13.0]]]).pg(&[(18.0, 8.0), (22.0, 8.0), (22.0, 18.0), (20.0, 18.0), (20.0, 21.0), (17.0, 18.0), (10.0, 18.0), (10.0, 15.0)]); };
    "mail", Communication, "email envelope letter message", |p| { p.bx(3.0, 5.0, 21.0, 19.0, 1.5).pl(&[(3.5, 6.0), (12.0, 13.0), (20.5, 6.0)]); };
    "send", Communication, "paper plane message submit", |p| { p.poly(&[(2.0, 11.0), (22.0, 3.0), (15.0, 21.0), (11.5, 13.0)]); };
    "phone", Communication, "call telephone contact", |p| { p.poly(&[(5.0, 2.5), (9.0, 2.5), (10.5, 7.5), (8.0, 9.5), (14.5, 16.0), (16.5, 13.5), (21.5, 15.0), (21.5, 19.0), (18.5, 21.5), (12.0, 19.0), (5.0, 12.0), (2.5, 5.5)]); };
    "megaphone", Communication, "announce marketing loud speaker", |p| { p.poly(&[(3.0, 9.0), (8.0, 9.0), (19.0, 3.0), (19.0, 21.0), (8.0, 15.0), (3.0, 15.0)]).poly(&[(7.0, 15.0), (10.0, 15.0), (11.0, 21.0), (8.0, 21.0)]); };
    "wifi", Communication, "wireless internet signal network", |p| { p.arc(12.0, 20.0, 15.0, 225.0, 315.0).arc(12.0, 20.0, 10.0, 225.0, 315.0).arc(12.0, 20.0, 5.0, 225.0, 315.0).disc(12.0, 20.0, 1.8); };
    "signal", Communication, "bars reception strength", |p| { p.fr(3.0, 16.0, 6.0, 21.0).fr(8.0, 12.0, 11.0, 21.0).fr(13.0, 8.0, 16.0, 21.0).fr(18.0, 3.0, 21.0, 21.0); };
    "inbox", Communication, "tray mail receive", |p| { p.pg(&[(3.0, 13.0), (6.0, 4.0), (18.0, 4.0), (21.0, 13.0), (21.0, 20.0), (3.0, 20.0)]).pl(&[(3.0, 13.0), (8.0, 13.0), (9.5, 16.0), (14.5, 16.0), (16.0, 13.0), (21.0, 13.0)]); };
    "at", Communication, "email address", |p| { p.o(12.0, 12.0, 4.0).arc(12.0, 12.0, 9.0, 30.0, 360.0).l(16.0, 9.0, 16.0, 14.0).arc(18.5, 14.0, 2.5, 0.0, 180.0); };
    "video call", Communication, "camera meeting conference", |p| { p.frr(2.0, 6.0, 15.0, 18.0, 2.0).poly(&[(16.0, 10.0), (22.0, 6.5), (22.0, 17.5), (16.0, 14.0)]); };
    "microphone", Communication, "audio record voice", |p| { p.frr(9.0, 2.0, 15.0, 14.0, 3.0).arc(12.0, 11.0, 6.0, 0.0, 180.0).l(12.0, 17.0, 12.0, 21.0).l(8.0, 21.0, 16.0, 21.0); };
    "broadcast", Communication, "radio antenna transmit", |p| { p.disc(12.0, 10.0, 2.0).arc(12.0, 10.0, 5.0, 135.0, 225.0).arc(12.0, 10.0, 5.0, -45.0, 45.0).arc(12.0, 10.0, 9.0, 135.0, 225.0).arc(12.0, 10.0, 9.0, -45.0, 45.0).l(12.0, 12.0, 9.0, 21.0).l(12.0, 12.0, 15.0, 21.0); };
    "rss", Communication, "feed news subscribe", |p| { p.disc(5.0, 19.0, 2.0).arc(4.0, 20.0, 8.0, 270.0, 360.0).arc(4.0, 20.0, 14.0, 270.0, 360.0); };
    "network", Communication, "connection nodes share", |p| { p.disc(12.0, 4.5, 2.5).disc(4.5, 19.0, 2.5).disc(19.5, 19.0, 2.5).disc(12.0, 13.0, 2.0).l(12.0, 4.5, 12.0, 13.0).l(12.0, 13.0, 4.5, 19.0).l(12.0, 13.0, 19.5, 19.0); };
    // ---------------------------------------------------------------- documents
    "document", Documents, "file page paper", |p| { p.rings(vec![vec![[5.0, 2.0], [14.0, 2.0], [19.0, 7.0], [19.0, 22.0], [5.0, 22.0]], vec![[7.0, 4.0], [13.0, 4.0], [13.0, 8.0], [17.0, 8.0], [17.0, 20.0], [7.0, 20.0]]]); };
    "document text", Documents, "file page lines report", |p| { p.rings(vec![vec![[5.0, 2.0], [14.0, 2.0], [19.0, 7.0], [19.0, 22.0], [5.0, 22.0]], vec![[7.0, 4.0], [13.0, 4.0], [13.0, 8.0], [17.0, 8.0], [17.0, 20.0], [7.0, 20.0]]]).width(1.5).l(9.0, 11.0, 15.0, 11.0).l(9.0, 14.0, 15.0, 14.0).l(9.0, 17.0, 13.0, 17.0); };
    "folder", Documents, "directory files storage", |p| { p.poly(&[(2.0, 5.0), (9.0, 5.0), (11.0, 7.0), (22.0, 7.0), (22.0, 20.0), (2.0, 20.0)]); };
    "folder open", Documents, "directory browse", |p| { p.pl(&[(3.0, 18.0), (3.0, 5.0), (9.0, 5.0), (11.0, 7.0), (19.0, 7.0), (19.0, 10.0)]).poly(&[(3.0, 20.0), (7.0, 10.0), (22.5, 10.0), (18.5, 20.0)]); };
    "clipboard", Documents, "paste tasks checklist", |p| { p.bx(5.0, 4.0, 19.0, 21.0, 1.5).frr(8.5, 2.0, 15.5, 6.0, 1.0).width(1.5).l(8.0, 11.0, 16.0, 11.0).l(8.0, 14.5, 16.0, 14.5).l(8.0, 18.0, 13.0, 18.0); };
    "book", Documents, "read library manual", |p| { p.poly(&[(2.0, 4.0), (8.0, 4.0), (11.0, 6.0), (11.0, 20.0), (8.0, 18.5), (2.0, 18.5)]).poly(&[(22.0, 4.0), (16.0, 4.0), (13.0, 6.0), (13.0, 20.0), (16.0, 18.5), (22.0, 18.5)]); };
    "notebook", Documents, "journal notes diary", |p| { p.bx(6.0, 3.0, 19.0, 21.0, 1.0).l(4.0, 7.0, 8.0, 7.0).l(4.0, 12.0, 8.0, 12.0).l(4.0, 17.0, 8.0, 17.0).width(1.5).l(11.0, 8.0, 16.0, 8.0); };
    "note", Documents, "sticky memo reminder", |p| { p.rings(vec![vec![[3.0, 3.0], [21.0, 3.0], [21.0, 15.0], [15.0, 21.0], [3.0, 21.0]]]).poly(&[(15.0, 21.0), (15.0, 15.0), (21.0, 15.0)]); };
    "printer", Documents, "print paper output", |p| { p.bx(7.0, 3.0, 17.0, 8.0, 0.0).frr(2.0, 8.0, 22.0, 17.0, 2.0).rings(vec![round_rect_pts(6.0, 13.0, 18.0, 21.0, 0.0), round_rect_pts(8.0, 15.0, 16.0, 19.0, 0.0)]); };
    "archive", Documents, "box storage store", |p| { p.frr(2.0, 3.0, 22.0, 8.0, 1.0).rings(vec![round_rect_pts(3.5, 9.0, 20.5, 21.0, 1.0), round_rect_pts(9.0, 11.0, 15.0, 13.0, 1.0)]); };
    "paperclip", Documents, "attachment attach", |p| { p.width(1.8).pl(&[(16.0, 7.0), (16.0, 17.0)]).arc(12.0, 17.0, 4.0, 0.0, 180.0).pl(&[(8.0, 17.0), (8.0, 6.0)]).arc(11.0, 6.0, 3.0, 180.0, 360.0).pl(&[(14.0, 6.0), (14.0, 16.0)]).arc(12.5, 16.0, 1.5, 0.0, 180.0).l(11.0, 16.0, 11.0, 8.0); };
    "save", Documents, "disk floppy store", |p| { p.rings(vec![vec![[3.0, 3.0], [17.0, 3.0], [21.0, 7.0], [21.0, 21.0], [3.0, 21.0]], round_rect_pts(7.0, 3.0, 15.0, 8.0, 0.0), round_rect_pts(6.0, 12.0, 18.0, 21.0, 0.5)]); };
    "copy", Documents, "duplicate clone", |p| { p.bx(8.0, 8.0, 20.0, 20.0, 1.5).pl(&[(16.0, 5.0), (16.0, 4.0), (4.0, 4.0), (4.0, 16.0), (5.0, 16.0)]); };
    "picture", Documents, "image photo landscape", |p| { p.bx(3.0, 4.0, 21.0, 20.0, 1.5).poly(&[(4.0, 19.0), (10.0, 11.0), (14.0, 16.0), (16.0, 13.5), (20.0, 19.0)]).disc(16.0, 8.5, 2.0); };
    "calendar check", Documents, "event done date", |p| { p.bx(4.0, 5.0, 20.0, 20.0, 1.5).fr(4.0, 5.0, 20.0, 9.0).l(8.0, 3.0, 8.0, 7.0).l(16.0, 3.0, 16.0, 7.0).pl(&[(8.0, 14.5), (11.0, 17.0), (16.0, 12.0)]); };
    "text", Documents, "letter type font", |p| { p.width(2.5).l(5.0, 5.0, 19.0, 5.0).l(12.0, 5.0, 12.0, 20.0).l(9.0, 20.0, 15.0, 20.0); };
    "quote", Documents, "citation speech marks", |p| { p.disc(7.0, 9.0, 3.5).poly(&[(3.5, 9.0), (6.0, 18.0), (8.0, 18.0), (7.0, 11.0)]).disc(17.0, 9.0, 3.5).poly(&[(13.5, 9.0), (16.0, 18.0), (18.0, 18.0), (17.0, 11.0)]); };
    // ---------------------------------------------------------------- technology
    "laptop", Technology, "computer notebook pc", |p| { p.bx(5.0, 5.0, 19.0, 15.0, 1.0).frr(2.0, 17.0, 22.0, 20.0, 1.0); };
    "monitor", Technology, "screen display desktop computer", |p| { p.bx(3.0, 4.0, 21.0, 16.0, 1.0).l(12.0, 16.0, 12.0, 20.0).l(8.0, 20.0, 16.0, 20.0); };
    "mobile", Technology, "phone smartphone cell device", |p| { p.bx(7.0, 2.0, 17.0, 22.0, 2.0).disc(12.0, 18.5, 1.2); };
    "tablet", Technology, "ipad device screen", |p| { p.bx(4.0, 2.0, 20.0, 22.0, 2.0).disc(12.0, 19.0, 1.2); };
    "keyboard", Technology, "type keys input", |p| { p.rings(vec![round_rect_pts(1.0, 6.0, 23.0, 18.0, 1.5), round_rect_pts(3.0, 8.0, 5.0, 10.0, 0.0), round_rect_pts(7.0, 8.0, 9.0, 10.0, 0.0), round_rect_pts(11.0, 8.0, 13.0, 10.0, 0.0), round_rect_pts(15.0, 8.0, 17.0, 10.0, 0.0), round_rect_pts(19.0, 8.0, 21.0, 10.0, 0.0), round_rect_pts(6.0, 14.0, 18.0, 16.0, 0.0)]); };
    "mouse", Technology, "pointer click computer", |p| { p.bx(6.0, 3.0, 18.0, 21.0, 6.0).l(12.0, 6.0, 12.0, 10.0); };
    "cloud", Technology, "storage online weather sky", |p| { p.disc(8.0, 14.0, 4.5).disc(13.0, 10.0, 5.5).disc(17.5, 14.5, 4.0).fr(8.0, 13.0, 17.5, 18.5); };
    "cloud upload", Technology, "backup sync storage", |p| { p.disc(8.0, 9.0, 4.0).disc(13.0, 6.0, 5.0).disc(17.5, 9.5, 3.5).fr(8.0, 8.0, 17.5, 13.0).width(2.0).l(12.5, 22.0, 12.5, 18.5).head(12.5, 14.5, -90.0, 4.0); };
    "database", Technology, "data storage server records", |p| { p.ell(12.0, 5.0, 8.0, 3.0).rings(vec![{ let mut r = arc_pts(12.0, 9.0, 8.0, 3.0, 0.0, 180.0); r.extend(arc_pts(12.0, 6.5, 8.0, 3.0, 180.0, 0.0)); r }]).rings(vec![{ let mut r = arc_pts(12.0, 14.0, 8.0, 3.0, 0.0, 180.0); r.extend(arc_pts(12.0, 11.5, 8.0, 3.0, 180.0, 0.0)); r }]).rings(vec![{ let mut r = arc_pts(12.0, 19.0, 8.0, 3.0, 0.0, 180.0); r.extend(arc_pts(12.0, 16.5, 8.0, 3.0, 180.0, 0.0)); r }]); };
    "server", Technology, "rack hosting data center", |p| { p.rings(vec![round_rect_pts(3.0, 3.0, 21.0, 10.0, 1.5), circle_pts(7.0, 6.5, 1.2, 1.2)]).rings(vec![round_rect_pts(3.0, 13.0, 21.0, 20.0, 1.5), circle_pts(7.0, 16.5, 1.2, 1.2)]); };
    "battery", Technology, "power charge energy", |p| { p.bx(2.0, 7.0, 19.0, 17.0, 1.5).fr(20.0, 10.0, 22.0, 14.0).fr(4.5, 9.5, 13.0, 14.5); };
    "plug", Technology, "power electric socket connect", |p| { p.l(9.0, 2.0, 9.0, 7.0).l(15.0, 2.0, 15.0, 7.0).poly(&[(5.0, 7.0), (19.0, 7.0), (19.0, 10.0), (15.0, 16.0), (9.0, 16.0), (5.0, 10.0)]).l(12.0, 16.0, 12.0, 22.0); };
    "chip", Technology, "processor cpu hardware", |p| { p.rings(vec![round_rect_pts(6.0, 6.0, 18.0, 18.0, 1.0), round_rect_pts(9.0, 9.0, 15.0, 15.0, 0.0)]).width(1.5).l(9.0, 2.0, 9.0, 6.0).l(15.0, 2.0, 15.0, 6.0).l(9.0, 18.0, 9.0, 22.0).l(15.0, 18.0, 15.0, 22.0).l(2.0, 9.0, 6.0, 9.0).l(2.0, 15.0, 6.0, 15.0).l(18.0, 9.0, 22.0, 9.0).l(18.0, 15.0, 22.0, 15.0); };
    "code", Technology, "programming brackets developer", |p| { p.width(2.5).pl(&[(8.0, 6.0), (2.5, 12.0), (8.0, 18.0)]).pl(&[(16.0, 6.0), (21.5, 12.0), (16.0, 18.0)]).width(2.0).l(14.0, 4.0, 10.0, 20.0); };
    "bug", Technology, "error insect debug", |p| { p.ell(12.0, 14.0, 5.0, 6.5).disc(12.0, 6.5, 3.0).width(1.5).l(7.0, 11.0, 3.0, 9.0).l(17.0, 11.0, 21.0, 9.0).l(7.0, 15.0, 3.0, 15.0).l(17.0, 15.0, 21.0, 15.0).l(7.5, 18.5, 4.0, 21.0).l(16.5, 18.5, 20.0, 21.0); };
    "robot", Technology, "ai bot automation machine", |p| { p.rings(vec![round_rect_pts(4.0, 7.0, 20.0, 19.0, 2.5), circle_pts(9.0, 12.0, 1.8, 1.8), circle_pts(15.0, 12.0, 1.8, 1.8), round_rect_pts(9.0, 15.0, 15.0, 16.5, 0.5)]).l(12.0, 3.5, 12.0, 7.0).disc(12.0, 3.0, 1.5).fr(1.5, 11.0, 4.0, 15.0).fr(20.0, 11.0, 22.5, 15.0); };
    "camera", Technology, "photo picture snapshot", |p| { p.rings(vec![{ let mut r = round_rect_pts(2.0, 7.0, 22.0, 20.0, 2.0); r.reverse(); let mut v = vec![[8.0, 7.0], [9.5, 4.0], [14.5, 4.0], [16.0, 7.0]]; v.extend(r); v }, circle_pts(12.0, 13.5, 3.8, 3.8)]); };
    "headphones", Technology, "music audio listen", |p| { p.arc(12.0, 13.0, 8.5, 180.0, 360.0).frr(2.5, 13.0, 7.0, 21.0, 1.5).frr(17.0, 13.0, 21.5, 21.0, 1.5); };
    "speaker", Technology, "sound volume audio", |p| { p.poly(&[(3.0, 9.0), (7.0, 9.0), (12.0, 4.0), (12.0, 20.0), (7.0, 15.0), (3.0, 15.0)]).arc(12.0, 12.0, 4.0, -50.0, 50.0).arc(12.0, 12.0, 8.0, -50.0, 50.0); };
    "game controller", Technology, "gaming play joystick", |p| { p.rings(vec![round_rect_pts(2.0, 7.0, 22.0, 17.0, 5.0), round_rect_pts(5.5, 11.0, 9.5, 13.0, 0.0), round_rect_pts(6.5, 10.0, 8.5, 14.0, 0.0), circle_pts(16.0, 10.8, 1.1, 1.1), circle_pts(18.0, 13.2, 1.1, 1.1)]); };
    "gauge", Technology, "speed dashboard performance meter", |p| { p.arc(12.0, 15.0, 9.0, 180.0, 360.0).l(12.0, 15.0, 17.0, 9.0).disc(12.0, 15.0, 2.0); };
    "qr code", Technology, "scan barcode", |p| { p.rings(vec![round_rect_pts(3.0, 3.0, 10.0, 10.0, 0.0), round_rect_pts(5.0, 5.0, 8.0, 8.0, 0.0)]).rings(vec![round_rect_pts(14.0, 3.0, 21.0, 10.0, 0.0), round_rect_pts(16.0, 5.0, 19.0, 8.0, 0.0)]).rings(vec![round_rect_pts(3.0, 14.0, 10.0, 21.0, 0.0), round_rect_pts(5.0, 16.0, 8.0, 19.0, 0.0)]).fr(14.0, 14.0, 17.0, 17.0).fr(18.0, 18.0, 21.0, 21.0).fr(14.0, 19.0, 16.0, 21.0).fr(19.0, 14.0, 21.0, 16.0); };
    // ---------------------------------------------------------------- nature and weather
    "sun", Nature, "weather sunny day bright", |p| { p.disc(12.0, 12.0, 4.5); for i in 0..8 { let a = (i as f32 * 45.0).to_radians(); p.l(12.0 + 7.0 * a.cos(), 12.0 + 7.0 * a.sin(), 12.0 + 10.0 * a.cos(), 12.0 + 10.0 * a.sin()); } };
    "moon", Nature, "night dark sleep", |p| { p.rings(vec![{ let mut r = arc_pts(12.0, 12.0, 9.0, 9.0, 300.0, 600.0); r.extend(arc_pts(16.0, 8.0, 7.0, 7.0, 150.0, -10.0)); r }]); };
    "rain", Nature, "weather cloud showers", |p| { p.disc(8.0, 10.0, 4.0).disc(13.0, 7.0, 5.0).disc(17.0, 10.5, 3.5).fr(8.0, 9.0, 17.0, 14.0).l(8.0, 17.0, 7.0, 21.0).l(12.0, 17.0, 11.0, 21.0).l(16.0, 17.0, 15.0, 21.0); };
    "snowflake", Nature, "winter cold snow ice", |p| { for i in 0..3 { let a = (i as f32 * 60.0 + 90.0).to_radians(); p.l(12.0 - 9.0 * a.cos(), 12.0 - 9.0 * a.sin(), 12.0 + 9.0 * a.cos(), 12.0 + 9.0 * a.sin()); } for i in 0..6 { let a = (i as f32 * 60.0 + 90.0).to_radians(); let (x, y) = (12.0 + 6.0 * a.cos(), 12.0 + 6.0 * a.sin()); for d in [-40.0f32, 40.0] { let b = a + d.to_radians(); p.l(x, y, x + 3.0 * b.cos(), y + 3.0 * b.sin()); } } };
    "lightning", Nature, "storm thunder bolt energy", |p| { p.poly(&[(13.0, 2.0), (5.0, 13.0), (11.0, 13.0), (9.0, 22.0), (19.0, 10.0), (13.0, 10.0)]); };
    "drop", Nature, "water liquid rain", |p| { p.rings(vec![{ let mut r = vec![[12.0, 2.0]]; r.extend(arc_pts(12.0, 15.0, 6.5, 6.5, -30.0, 210.0)); r }]); };
    "fire", Nature, "flame hot burn", |p| { p.rings(vec![{ let mut r = vec![[12.0, 2.0], [16.0, 8.0], [17.5, 5.5]]; r.extend(arc_pts(12.0, 15.0, 7.0, 7.0, -30.0, 210.0)); r.extend([[6.0, 9.0], [9.0, 11.0]]); r }, { let mut r = vec![[12.0, 11.0]]; r.extend(arc_pts(12.0, 17.0, 3.0, 3.0, -20.0, 200.0)); r }]); };
    "leaf", Nature, "plant eco green environment", |p| { p.rings(vec![{ let mut r = arc_pts(16.0, 16.0, 13.0, 13.0, 180.0, 270.0); r.extend(arc_pts(4.0, 4.0, 13.0, 13.0, 0.0, 90.0)); r }]).width(1.5).l(5.0, 19.0, 3.0, 21.0); };
    "tree", Nature, "forest nature park", |p| { p.disc(12.0, 8.0, 6.0).disc(8.0, 12.0, 4.5).disc(16.0, 12.0, 4.5).fr(10.8, 14.0, 13.2, 22.0); };
    "flower", Nature, "plant blossom garden", |p| { for i in 0..5 { let a = (i as f32 * 72.0 - 90.0).to_radians(); p.disc(12.0 + 4.0 * a.cos(), 9.0 + 4.0 * a.sin(), 3.0); } p.l(12.0, 13.0, 12.0, 22.0).poly(&[(12.0, 19.0), (7.0, 15.0), (6.0, 18.0)]); };
    "mountain", Nature, "landscape hill peak", |p| { p.poly(&[(1.0, 20.0), (9.0, 6.0), (13.0, 13.0), (16.0, 9.0), (23.0, 20.0)]); };
    "wave", Nature, "water sea ocean", |p| { p.arc(6.0, 12.0, 3.0, 180.0, 360.0).arc(12.0, 12.0, 3.0, 0.0, 180.0).arc(18.0, 12.0, 3.0, 180.0, 360.0).arc(6.0, 18.0, 3.0, 180.0, 360.0).arc(12.0, 18.0, 3.0, 0.0, 180.0).arc(18.0, 18.0, 3.0, 180.0, 360.0); };
    "umbrella", Nature, "rain protection insurance", |p| { p.pie(12.0, 12.0, 10.0, 180.0, 360.0).l(12.0, 12.0, 12.0, 19.0).arc(14.0, 19.0, 2.0, 0.0, 180.0); };
    "thermometer", Nature, "temperature heat weather", |p| { p.rings(vec![{ let mut r = vec![[10.0, 14.0], [10.0, 4.0]]; r.extend(arc_pts(12.0, 4.0, 2.0, 2.0, 180.0, 360.0)); r.push([14.0, 14.0]); r.extend(arc_pts(12.0, 17.5, 4.0, 4.0, -60.0, 240.0)); r }]); };
    "globe", Nature, "world earth international web", |p| { p.o(12.0, 12.0, 9.0).eo(12.0, 12.0, 4.0, 9.0).l(3.0, 12.0, 21.0, 12.0).width(1.5).l(5.0, 7.5, 19.0, 7.5).l(5.0, 16.5, 19.0, 16.5); };
    "recycle", Nature, "eco environment reuse", |p| { p.width(2.2).arc(12.0, 13.0, 7.5, 200.0, 300.0).head(17.0, 6.0, -10.0, 4.0).arc(12.0, 13.0, 7.5, 320.0, 420.0).head(15.0, 20.5, 120.0, 4.0).arc(12.0, 13.0, 7.5, 80.0, 180.0).head(4.0, 13.0, 250.0, 4.0); };
    "paw", Nature, "pet animal dog cat", |p| { p.ell(12.0, 16.0, 5.0, 4.0).disc(6.0, 10.0, 2.0).disc(10.0, 6.5, 2.0).disc(14.0, 6.5, 2.0).disc(18.0, 10.0, 2.0); };
    // ---------------------------------------------------------------- places and travel
    "building", Places, "office company city", |p| { p.rings(vec![round_rect_pts(5.0, 2.0, 19.0, 22.0, 0.0), round_rect_pts(8.0, 5.0, 10.5, 7.5, 0.0), round_rect_pts(13.5, 5.0, 16.0, 7.5, 0.0), round_rect_pts(8.0, 10.0, 10.5, 12.5, 0.0), round_rect_pts(13.5, 10.0, 16.0, 12.5, 0.0), round_rect_pts(10.5, 17.0, 13.5, 22.0, 0.0)]); };
    "factory", Places, "industry manufacturing plant", |p| { p.poly(&[(2.0, 21.0), (2.0, 10.0), (8.0, 14.0), (8.0, 10.0), (14.0, 14.0), (14.0, 4.0), (18.0, 4.0), (18.0, 3.0), (21.0, 3.0), (21.0, 21.0)]); };
    "store", Places, "shop retail market", |p| { p.poly(&[(3.0, 4.0), (21.0, 4.0), (22.0, 10.0), (2.0, 10.0)]).rings(vec![round_rect_pts(4.0, 11.0, 20.0, 21.0, 0.0), round_rect_pts(6.0, 13.0, 11.0, 21.0, 0.0)]); };
    "hospital", Healthcare, "medical health clinic", |p| { p.rings(vec![round_rect_pts(3.0, 3.0, 21.0, 21.0, 2.0), vec![[10.5, 7.0], [13.5, 7.0], [13.5, 10.5], [17.0, 10.5], [17.0, 13.5], [13.5, 13.5], [13.5, 17.0], [10.5, 17.0], [10.5, 13.5], [7.0, 13.5], [7.0, 10.5], [10.5, 10.5]]]); };
    "school", Places, "education building university", |p| { p.poly(&[(2.0, 10.0), (12.0, 4.0), (22.0, 10.0)]).rings(vec![round_rect_pts(4.0, 10.0, 20.0, 21.0, 0.0), round_rect_pts(10.0, 14.0, 14.0, 21.0, 0.0)]).fr(11.5, 1.0, 12.5, 4.0); };
    "map", Places, "directions navigation route", |p| { p.pg(&[(3.0, 5.0), (9.0, 3.0), (15.0, 5.0), (21.0, 3.0), (21.0, 19.0), (15.0, 21.0), (9.0, 19.0), (3.0, 21.0)]).l(9.0, 3.0, 9.0, 19.0).l(15.0, 5.0, 15.0, 21.0); };
    "compass", Places, "direction navigation explore", |p| { p.o(12.0, 12.0, 9.0).poly(&[(15.5, 8.5), (13.5, 13.5), (8.5, 15.5), (10.5, 10.5)]); };
    "car", Places, "vehicle drive auto transport", |p| { p.poly(&[(2.0, 17.0), (2.0, 12.0), (5.0, 11.0), (8.0, 6.0), (16.0, 6.0), (19.0, 11.0), (22.0, 12.0), (22.0, 17.0)]).disc(7.0, 17.5, 2.5).disc(17.0, 17.5, 2.5); };
    "truck", Places, "delivery shipping transport lorry", |p| { p.fr(1.0, 5.0, 14.0, 16.0).poly(&[(15.0, 8.0), (19.0, 8.0), (23.0, 12.0), (23.0, 16.0), (15.0, 16.0)]).disc(6.0, 17.5, 2.5).disc(18.0, 17.5, 2.5); };
    "bus", Places, "transport public travel", |p| { p.rings(vec![round_rect_pts(4.0, 2.0, 20.0, 19.0, 2.5), round_rect_pts(6.0, 5.0, 18.0, 11.0, 0.5), circle_pts(8.0, 15.0, 1.3, 1.3), circle_pts(16.0, 15.0, 1.3, 1.3)]).fr(5.5, 19.0, 8.5, 22.0).fr(15.5, 19.0, 18.5, 22.0); };
    "bicycle", Places, "bike cycle ride", |p| { p.o(6.0, 16.0, 4.0).o(18.0, 16.0, 4.0).pl(&[(6.0, 16.0), (10.0, 8.0), (16.0, 8.0), (18.0, 16.0)]).pl(&[(10.0, 8.0), (12.5, 16.0), (16.0, 8.0)]).l(9.0, 6.0, 12.0, 6.0); };
    "airplane", Places, "flight travel plane", |p| { p.poly(&[(12.0, 2.0), (13.5, 4.0), (13.5, 9.0), (22.0, 14.0), (22.0, 16.0), (13.5, 13.0), (13.5, 18.0), (16.0, 20.0), (16.0, 22.0), (12.0, 21.0), (8.0, 22.0), (8.0, 20.0), (10.5, 18.0), (10.5, 13.0), (2.0, 16.0), (2.0, 14.0), (10.5, 9.0), (10.5, 4.0)]); };
    "ship", Places, "boat sea cargo", |p| { p.poly(&[(2.0, 14.0), (22.0, 14.0), (19.0, 20.0), (5.0, 20.0)]).fr(7.0, 8.0, 17.0, 13.0).fr(11.0, 3.0, 13.0, 8.0); };
    "train", Places, "rail railway transport", |p| { p.rings(vec![round_rect_pts(5.0, 2.0, 19.0, 18.0, 3.0), round_rect_pts(7.0, 5.0, 17.0, 10.0, 0.5), circle_pts(9.0, 14.0, 1.3, 1.3), circle_pts(15.0, 14.0, 1.3, 1.3)]).l(8.0, 19.0, 5.0, 22.0).l(16.0, 19.0, 19.0, 22.0); };
    "anchor", Places, "marine harbour ship", |p| { p.o(12.0, 5.0, 2.0).l(12.0, 7.0, 12.0, 21.0).l(8.0, 10.0, 16.0, 10.0).arc(12.0, 13.0, 8.0, 10.0, 170.0); };
    "suitcase", Places, "luggage travel trip", |p| { p.frr(4.0, 7.0, 20.0, 20.0, 2.0).bx(9.0, 4.0, 15.0, 7.0, 1.0).fr(6.5, 20.0, 8.5, 22.0).fr(15.5, 20.0, 17.5, 22.0); };
    "tent", Places, "camping outdoor", |p| { p.rings(vec![vec![[12.0, 3.0], [22.0, 21.0], [2.0, 21.0]], vec![[12.0, 12.0], [15.0, 21.0], [9.0, 21.0]]]); };
    // ---------------------------------------------------------------- people and health
    "person", People, "man woman human individual", |p| { p.disc(12.0, 5.0, 2.8).frr(8.0, 9.0, 16.0, 16.0, 2.0).fr(9.0, 15.0, 11.3, 22.0).fr(12.7, 15.0, 15.0, 22.0); };
    "people", People, "group team users community", |p| { p.disc(8.0, 7.0, 3.0).disc(16.0, 7.0, 3.0).pie(8.0, 20.0, 6.0, 180.0, 360.0).pie(16.0, 20.0, 6.0, 180.0, 360.0); };
    "add user", People, "person invite new member", |p| { p.disc(9.0, 8.0, 4.0).pie(9.0, 21.0, 7.5, 180.0, 360.0).l(19.0, 6.0, 19.0, 12.0).l(16.0, 9.0, 22.0, 9.0); };
    "child", People, "kid baby family", |p| { p.disc(12.0, 6.0, 3.5).frr(8.5, 11.0, 15.5, 17.0, 2.0).fr(9.5, 16.0, 11.5, 21.0).fr(12.5, 16.0, 14.5, 21.0); };
    "family", People, "parents children home", |p| { p.disc(6.0, 5.0, 2.3).disc(18.0, 5.0, 2.3).disc(12.0, 11.0, 1.8).frr(3.5, 8.5, 8.5, 21.0, 1.5).frr(15.5, 8.5, 20.5, 21.0, 1.5).frr(10.0, 13.5, 14.0, 21.0, 1.5); };
    "heart pulse", Healthcare, "health heartbeat cardio medical", |p| { p.width(2.0).pl(&[(2.0, 12.0), (7.0, 12.0), (9.0, 7.0), (12.0, 18.0), (15.0, 9.0), (16.5, 12.0), (22.0, 12.0)]); };
    "medical", Healthcare, "health cross first aid", |p| { p.poly(&[(9.0, 3.0), (15.0, 3.0), (15.0, 9.0), (21.0, 9.0), (21.0, 15.0), (15.0, 15.0), (15.0, 21.0), (9.0, 21.0), (9.0, 15.0), (3.0, 15.0), (3.0, 9.0), (9.0, 9.0)]); };
    "pill", Healthcare, "medicine drug pharmacy capsule", |p| { p.rings(vec![round_rect_pts(2.0, 8.0, 12.0, 16.0, 4.0)]).rings(vec![round_rect_pts(12.0, 8.0, 22.0, 16.0, 4.0), round_rect_pts(12.0, 10.0, 20.0, 14.0, 2.0)]); };
    "stethoscope", Healthcare, "doctor medical health", |p| { p.pl(&[(5.0, 3.0), (5.0, 9.0)]).pl(&[(11.0, 3.0), (11.0, 9.0)]).arc(8.0, 9.0, 3.0, 0.0, 180.0).l(8.0, 12.0, 8.0, 16.0).arc(13.0, 16.0, 5.0, 0.0, 180.0).l(18.0, 16.0, 18.0, 12.0).o(18.0, 10.0, 2.0); };
    "tooth", Healthcare, "dental dentist", |p| { p.poly(&[(5.0, 4.0), (9.0, 3.0), (12.0, 5.0), (15.0, 3.0), (19.0, 4.0), (20.0, 9.0), (17.0, 21.0), (15.0, 21.0), (13.0, 14.0), (11.0, 14.0), (9.0, 21.0), (7.0, 21.0), (4.0, 9.0)]); };
    "accessibility", People, "person access universal disability", |p| { p.disc(12.0, 4.0, 2.0).l(5.0, 8.0, 19.0, 8.0).l(12.0, 8.0, 12.0, 14.0).l(12.0, 14.0, 8.0, 21.0).l(12.0, 14.0, 16.0, 21.0); };
    "running", People, "sport exercise run fitness", |p| { p.disc(15.0, 4.0, 2.2).pl(&[(6.0, 11.0), (10.0, 8.0), (14.0, 9.0), (12.0, 14.0), (15.0, 17.0), (14.0, 22.0)]).pl(&[(12.0, 14.0), (9.0, 17.0), (5.0, 17.0)]).pl(&[(14.0, 9.0), (17.0, 12.0), (20.0, 11.0)]); };
    "presenter", People, "speaker talk lecture presentation board", |p| { p.disc(6.0, 6.0, 2.5).frr(3.0, 10.0, 9.0, 21.0, 1.5).frr(11.0, 3.0, 22.0, 12.0, 1.0).l(9.0, 12.0, 13.0, 9.0); };
    "podium speaker", People, "lectern conference keynote talk", |p| { p.disc(12.0, 4.5, 2.5).frr(8.5, 8.0, 15.5, 13.0, 1.5).fr(6.0, 13.0, 18.0, 15.0).fr(8.0, 15.0, 16.0, 22.0); };
    "meeting", People, "round table board group discussion advisory", |p| { p.disc(5.0, 6.0, 2.2).disc(12.0, 4.0, 2.2).disc(19.0, 6.0, 2.2).frr(3.0, 11.0, 21.0, 14.0, 1.5).fr(5.0, 14.0, 7.0, 21.0).fr(17.0, 14.0, 19.0, 21.0); };
    "brain", Healthcare, "mind think intelligence", |p| { p.disc(9.0, 8.0, 4.0).disc(15.0, 8.0, 4.0).disc(7.0, 13.0, 4.0).disc(17.0, 13.0, 4.0).disc(12.0, 15.0, 4.0).fr(11.0, 17.0, 13.0, 21.0); };
    // ---------------------------------------------------------------- education and science
    "graduation cap", Education, "degree school university education", |p| { p.poly(&[(12.0, 4.0), (23.0, 9.0), (12.0, 14.0), (1.0, 9.0)]).poly(&[(6.0, 12.0), (6.0, 17.0), (12.0, 20.0), (18.0, 17.0), (18.0, 12.0), (12.0, 15.0)]).l(21.0, 10.0, 21.0, 16.0); };
    "pencil", Education, "write draw edit", |p| { p.poly(&[(3.0, 21.0), (4.0, 16.0), (15.0, 5.0), (19.0, 9.0), (8.0, 20.0)]).poly(&[(16.0, 4.0), (18.0, 2.0), (22.0, 6.0), (20.0, 8.0)]); };
    "ruler", Education, "measure length", |p| { p.rings(vec![vec![[2.0, 17.0], [17.0, 2.0], [22.0, 7.0], [7.0, 22.0]]]).width(1.5).l(7.0, 12.0, 9.0, 14.0).l(10.0, 9.0, 12.0, 11.0).l(13.0, 6.0, 15.0, 8.0); };
    "flask", Education, "chemistry science lab experiment", |p| { p.rings(vec![vec![[9.0, 2.0], [15.0, 2.0], [15.0, 4.0], [14.0, 4.0], [14.0, 9.0], [21.0, 20.0], [20.0, 22.0], [4.0, 22.0], [3.0, 20.0], [10.0, 9.0], [10.0, 4.0], [9.0, 4.0]]]); };
    "atom", Education, "science physics nuclear", |p| { p.width(1.5).eo(12.0, 12.0, 10.0, 4.0).disc(12.0, 12.0, 2.0); let ring = |deg: f32| { let t = deg.to_radians(); let (c, s) = (t.cos(), t.sin()); let outer: Vec<P> = circle_pts(0.0, 0.0, 10.75, 4.75).into_iter().map(|[x, y]| [12.0 + x * c - y * s, 12.0 + x * s + y * c]).collect(); let inner: Vec<P> = circle_pts(0.0, 0.0, 9.25, 3.25).into_iter().map(|[x, y]| [12.0 + x * c - y * s, 12.0 + x * s + y * c]).collect(); vec![outer, inner] }; p.rings(ring(60.0)).rings(ring(-60.0)); };
    "microscope", Education, "science biology lab", |p| { p.poly(&[(9.0, 2.0), (13.0, 2.0), (14.0, 12.0), (10.0, 12.0)]).arc(12.0, 13.0, 6.0, -60.0, 90.0).fr(4.0, 19.0, 20.0, 21.0).fr(9.0, 13.0, 15.0, 15.0); };
    "dna", Education, "genetics biology science", |p| { for i in 0..9 { let y = 2.0 + i as f32 * 2.5; let x = 6.0 * (i as f32 * 0.75).sin(); p.width(1.2).l(12.0 - x, y, 12.0 + x, y); } p.width(1.8); let a: Vec<(f32, f32)> = (0..=20).map(|i| { let y = 2.0 + i as f32; (12.0 + 6.0 * (i as f32 * 0.3).sin(), y) }).collect(); p.pl(&a); let b: Vec<(f32, f32)> = (0..=20).map(|i| { let y = 2.0 + i as f32; (12.0 - 6.0 * (i as f32 * 0.3).sin(), y) }).collect(); p.pl(&b); };
    "puzzle", Education, "piece solution problem", |p| { p.rings(vec![{ let mut r = vec![[3.0, 7.0], [9.0, 7.0]]; r.extend(arc_pts(11.5, 5.5, 2.5, 2.5, 150.0, 390.0)); r.extend([[14.0, 7.0], [20.0, 7.0], [20.0, 12.0]]); r.extend(arc_pts(21.5, 14.5, 2.5, 2.5, 240.0, 480.0)); r.extend([[20.0, 17.0], [20.0, 21.0], [3.0, 21.0]]); r }]); };
    "chess", Education, "strategy game knight plan", |p| { p.poly(&[(7.0, 21.0), (17.0, 21.0), (17.0, 18.0), (15.0, 17.0), (15.0, 12.0), (18.0, 13.0), (18.0, 9.0), (13.0, 3.0), (10.0, 3.0), (6.0, 8.0), (8.0, 10.0), (11.0, 9.0), (9.0, 17.0), (7.0, 18.0)]); };
    "globe stand", Education, "geography world school", |p| { p.disc(12.0, 9.0, 6.5).arc(12.0, 9.0, 8.5, 20.0, 160.0).l(12.0, 17.5, 12.0, 21.0).l(8.0, 21.0, 16.0, 21.0); };
    // ---------------------------------------------------------------- food and leisure
    "coffee", FoodLeisure, "cup drink tea cafe break", |p| { p.poly(&[(3.0, 8.0), (17.0, 8.0), (16.0, 19.0), (4.0, 19.0)]).arc(17.0, 12.0, 3.0, -90.0, 90.0).l(2.0, 21.0, 18.0, 21.0); };
    "restaurant", FoodLeisure, "food fork knife dining eat", |p| { p.l(6.0, 2.0, 6.0, 9.0).l(9.0, 2.0, 9.0, 9.0).l(12.0, 2.0, 12.0, 9.0).arc(9.0, 9.0, 3.0, 0.0, 180.0).l(9.0, 12.0, 9.0, 22.0).poly(&[(17.0, 2.0), (19.0, 2.0), (19.0, 22.0), (17.0, 22.0), (17.0, 14.0), (15.0, 13.0), (15.0, 6.0)]); };
    "apple", FoodLeisure, "fruit food healthy", |p| { p.disc(8.5, 13.0, 6.0).disc(15.5, 13.0, 6.0).fr(8.5, 9.0, 15.5, 18.0).poly(&[(12.0, 7.0), (13.0, 2.0), (17.0, 3.0)]); };
    "cake", FoodLeisure, "birthday celebration party", |p| { p.frr(3.0, 12.0, 21.0, 21.0, 1.0).fr(5.0, 9.0, 19.0, 12.0).l(12.0, 4.0, 12.0, 8.0).disc(12.0, 3.0, 1.2); };
    "pizza", FoodLeisure, "food slice", |p| { p.rings(vec![{ let mut r = vec![[12.0, 22.0]]; r.extend(arc_pts(12.0, 22.0, 19.0, 19.0, 245.0, 295.0)); r }, circle_pts(11.0, 9.0, 1.5, 1.5), circle_pts(14.0, 14.0, 1.5, 1.5), circle_pts(10.0, 16.0, 1.2, 1.2)]); };
    "wine glass", FoodLeisure, "drink party celebration", |p| { p.rings(vec![{ let mut r = vec![[6.0, 2.0], [18.0, 2.0]]; r.extend(arc_pts(12.0, 8.0, 6.0, 6.0, 0.0, 180.0)); r }]).l(12.0, 14.0, 12.0, 21.0).l(8.0, 21.0, 16.0, 21.0); };
    "gift", FoodLeisure, "present birthday reward", |p| { p.fr(3.0, 8.0, 21.0, 12.0).fr(4.5, 13.0, 19.5, 21.0).fr(11.0, 8.0, 13.0, 21.0).arc(9.0, 6.0, 2.5, 90.0, 360.0).arc(15.0, 6.0, 2.5, 180.0, 450.0); };
    "music", FoodLeisure, "note song audio", |p| { p.ell(7.0, 18.0, 3.0, 2.5).ell(17.0, 16.0, 3.0, 2.5).fr(9.0, 5.0, 10.8, 18.0).fr(19.0, 3.0, 20.8, 16.0).poly(&[(9.0, 5.0), (20.8, 2.0), (20.8, 6.0), (9.0, 9.0)]); };
    "film", FoodLeisure, "movie video cinema", |p| { p.rings(vec![round_rect_pts(3.0, 2.0, 21.0, 22.0, 1.0), round_rect_pts(7.0, 4.0, 17.0, 20.0, 0.0), round_rect_pts(4.0, 4.0, 6.0, 6.0, 0.0), round_rect_pts(4.0, 9.0, 6.0, 11.0, 0.0), round_rect_pts(4.0, 14.0, 6.0, 16.0, 0.0), round_rect_pts(4.0, 18.0, 6.0, 20.0, 0.0), round_rect_pts(18.0, 4.0, 20.0, 6.0, 0.0), round_rect_pts(18.0, 9.0, 20.0, 11.0, 0.0), round_rect_pts(18.0, 14.0, 20.0, 16.0, 0.0), round_rect_pts(18.0, 18.0, 20.0, 20.0, 0.0)]); };
    "play", FoodLeisure, "start video media", |p| { p.poly(&[(6.0, 3.0), (20.0, 12.0), (6.0, 21.0)]); };
    "pause", FoodLeisure, "stop wait media", |p| { p.frr(5.0, 4.0, 10.0, 20.0, 1.0).frr(14.0, 4.0, 19.0, 20.0, 1.0); };
    "ball", FoodLeisure, "sport football soccer game", |p| { p.o(12.0, 12.0, 9.0).poly(&[(12.0, 8.0), (15.8, 10.8), (14.4, 15.2), (9.6, 15.2), (8.2, 10.8)]).width(1.5).l(12.0, 8.0, 12.0, 3.0).l(15.8, 10.8, 20.5, 9.0).l(14.4, 15.2, 17.0, 19.5).l(9.6, 15.2, 7.0, 19.5).l(8.2, 10.8, 3.5, 9.0); };
    "dice", FoodLeisure, "game chance random luck", |p| { p.rings(vec![round_rect_pts(3.0, 3.0, 21.0, 21.0, 3.0), circle_pts(8.0, 8.0, 1.7, 1.7), circle_pts(16.0, 8.0, 1.7, 1.7), circle_pts(12.0, 12.0, 1.7, 1.7), circle_pts(8.0, 16.0, 1.7, 1.7), circle_pts(16.0, 16.0, 1.7, 1.7)]); };
    "palette", FoodLeisure, "paint art colour color design", |p| { p.rings(vec![{ let mut r = arc_pts(12.0, 12.0, 10.0, 10.0, 60.0, 360.0); r.extend(arc_pts(17.0, 16.0, 3.0, 3.0, 0.0, -150.0)); r }, circle_pts(7.0, 11.0, 1.6, 1.6), circle_pts(10.0, 6.5, 1.6, 1.6), circle_pts(15.5, 7.0, 1.6, 1.6)]); };
    "theme", FoodLeisure, "palette colours design", |p| { p.disc(12.0, 8.0, 5.0).disc(8.0, 15.0, 5.0).disc(16.0, 15.0, 5.0); };
    "ticket", FoodLeisure, "event admission pass", |p| { p.rings(vec![{ let mut r = vec![[2.0, 6.0], [22.0, 6.0], [22.0, 10.0]]; r.extend(arc_pts(22.0, 12.0, 2.0, 2.0, 270.0, 90.0)); r.extend([[22.0, 18.0], [2.0, 18.0], [2.0, 14.0]]); r.extend(arc_pts(2.0, 12.0, 2.0, 2.0, 90.0, -90.0)); r }]); };
    // ---------------------------------------------------------------- signs and shapes
    "circle", Shapes, "round dot shape", |p| { p.disc(12.0, 12.0, 9.0); };
    "square", Shapes, "box shape", |p| { p.fr(3.0, 3.0, 21.0, 21.0); };
    "triangle", Shapes, "shape delta", |p| { p.poly(&[(12.0, 3.0), (21.5, 20.0), (2.5, 20.0)]); };
    "diamond", Shapes, "rhombus shape", |p| { p.poly(&[(12.0, 2.0), (22.0, 12.0), (12.0, 22.0), (2.0, 12.0)]); };
    "hexagon", Shapes, "shape six", |p| { p.poly(&[(7.0, 3.0), (17.0, 3.0), (22.0, 12.0), (17.0, 21.0), (7.0, 21.0), (2.0, 12.0)]); };
    "check circle", Shapes, "done success complete ok", |p| { p.rings(vec![circle_pts(12.0, 12.0, 10.0, 10.0), vec![[6.0, 12.5], [7.8, 10.7], [10.5, 13.4], [16.2, 7.7], [18.0, 9.5], [10.5, 17.0]]]); };
    "x circle", Shapes, "error cancel close fail", |p| { p.rings(vec![circle_pts(12.0, 12.0, 10.0, 10.0), vec![[7.5, 9.3], [9.3, 7.5], [12.0, 10.2], [14.7, 7.5], [16.5, 9.3], [13.8, 12.0], [16.5, 14.7], [14.7, 16.5], [12.0, 13.8], [9.3, 16.5], [7.5, 14.7], [10.2, 12.0]]]); };
    "plus circle", Shapes, "add new create", |p| { p.rings(vec![circle_pts(12.0, 12.0, 10.0, 10.0), vec![[10.8, 6.5], [13.2, 6.5], [13.2, 10.8], [17.5, 10.8], [17.5, 13.2], [13.2, 13.2], [13.2, 17.5], [10.8, 17.5], [10.8, 13.2], [6.5, 13.2], [6.5, 10.8], [10.8, 10.8]]]); };
    "stop", Shapes, "sign halt octagon", |p| { p.poly(&[(8.0, 2.0), (16.0, 2.0), (22.0, 8.0), (22.0, 16.0), (16.0, 22.0), (8.0, 22.0), (2.0, 16.0), (2.0, 8.0)]); };
    "no entry", Shapes, "forbidden prohibited ban", |p| { p.width(2.5).o(12.0, 12.0, 9.0).l(5.8, 5.8, 18.2, 18.2); };
    "exclamation", Shapes, "important alert attention", |p| { p.width(3.0).l(12.0, 3.0, 12.0, 14.0).disc(12.0, 19.5, 2.0); };
    "question", Shapes, "ask unknown query", |p| { p.width(2.5).arc(12.0, 8.0, 4.5, 180.0, 420.0).l(12.0, 12.5, 12.0, 15.0).disc(12.0, 19.5, 1.7); };
    "shield", Shapes, "security protect safe", |p| { p.rings(vec![{ let mut r = vec![[12.0, 2.0], [20.0, 5.0], [20.0, 11.0]]; r.extend(arc_pts(12.0, 11.0, 8.0, 11.0, 0.0, 180.0)); r.push([4.0, 5.0]); r }]); };
    "crown", Shapes, "king premium royal best", |p| { p.poly(&[(3.0, 18.0), (2.0, 6.0), (8.0, 11.0), (12.0, 4.0), (16.0, 11.0), (22.0, 6.0), (21.0, 18.0)]).fr(3.0, 19.0, 21.0, 21.0); };
    "award", Shapes, "badge medal ribbon achievement", |p| { p.disc(12.0, 9.0, 6.5).poly(&[(8.0, 14.0), (6.0, 22.0), (9.5, 20.0), (11.0, 16.0)]).poly(&[(16.0, 14.0), (18.0, 22.0), (14.5, 20.0), (13.0, 16.0)]); };
    "infinity", Shapes, "loop forever endless", |p| { p.eo(7.0, 12.0, 4.5, 4.0).eo(17.0, 12.0, 4.5, 4.0); };
    "yes no", Shapes, "toggle choice decision", |p| { p.width(2.2).pl(&[(2.0, 12.0), (5.0, 15.0), (10.0, 9.0)]).l(14.0, 9.0, 20.0, 15.0).l(20.0, 9.0, 14.0, 15.0); };
    "shapes", Shapes, "geometry circle square triangle", |p| { p.disc(7.5, 7.5, 4.5).fr(13.0, 13.0, 21.0, 21.0).poly(&[(17.0, 2.0), (22.0, 10.0), (12.0, 10.0)]).poly(&[(2.0, 21.0), (7.0, 13.0), (12.0, 21.0)]); };
    "trace", Shapes, "precedents arrows dots audit", |p| { p.disc(5.0, 6.0, 2.0).disc(5.0, 18.0, 2.0).l(6.5, 7.0, 16.0, 11.0).l(6.5, 17.0, 16.0, 13.0).head(20.0, 12.0, 0.0, 5.0); };
    "validation", Shapes, "check list rules data", |p| { p.bx(3.0, 3.0, 21.0, 21.0, 2.0).pl(&[(7.0, 12.5), (10.5, 16.0), (17.0, 8.5)]); };
    "number one", Shapes, "first rank winner", |p| { p.width(2.5).o(12.0, 12.0, 9.0).pl(&[(9.5, 9.0), (12.5, 7.0), (12.5, 17.0)]).l(9.5, 17.0, 15.5, 17.0); };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_set_is_large_named_once_and_draws_inside_its_grid() {
        assert!(ICONS.len() >= 200, "{} icons", ICONS.len());
        let mut names = std::collections::HashSet::new();
        for i in ICONS.iter() {
            assert!(names.insert(i.name), "{} is named once", i.name);
            assert_eq!(i.name, i.name.to_lowercase());
            let pieces = i.pieces();
            assert!(!pieces.is_empty(), "{} draws", i.name);
            for ring in pieces.iter().flatten() {
                assert!(ring.len() >= 3, "{}: every ring encloses something", i.name);
                for [x, y] in ring {
                    assert!((-1.5..=25.5).contains(x) && (-1.5..=25.5).contains(y), "{} at {x},{y}", i.name);
                }
            }
        }
        for c in IconCategory::ALL {
            assert!(ICONS.iter().filter(|i| i.category == c).count() >= 8, "{c:?} has a fair number of icons");
        }
    }

    #[test]
    fn icons_are_found_by_name_and_keyword() {
        assert_eq!(icon("Heart").map(|i| i.name), Some("heart"));
        assert!(icon("dragon").is_none());
        let found: Vec<&str> = search("money").map(|i| i.name).collect();
        assert!(found.contains(&"money") && found.contains(&"wallet") && found.contains(&"coins"), "{found:?}");
        let found: Vec<&str> = search("arr up").map(|i| i.name).collect();
        assert!(found.contains(&"arrow up"), "{found:?}");
        assert_eq!(search("").count(), ICONS.len());
        assert_eq!(search("zzzz").count(), 0);
    }

    #[test]
    fn placing_keeps_icons_square_and_winding_keeps_holes() {
        let target = icon("target").unwrap();
        let placed = placed(target, 10.0, 20.0, 96.0, 48.0);
        let xs: Vec<f32> = placed.iter().flatten().flatten().map(|p| p[0]).collect();
        let min = xs.iter().copied().fold(f32::MAX, f32::min);
        let max = xs.iter().copied().fold(f32::MIN, f32::max);
        assert!(min >= 10.0 + 24.0 - 1.0 && max <= 10.0 + 72.0 + 1.0, "centred in the box: {min}..{max}");
        // An outline circle: its hole runs the other way round from its outside.
        let o = &icon("target").unwrap().pieces()[0];
        let w = wound(o);
        let area = |r: &Vec<P>| {
            r.iter()
                .enumerate()
                .map(|(i, p)| {
                    let q = r[(i + 1) % r.len()];
                    p[0] * q[1] - q[0] * p[1]
                })
                .sum::<f32>()
        };
        assert!(area(&w[0]) > 0.0 && area(&w[1]) < 0.0);
    }

    #[test]
    fn there_are_two_hundred_icons_with_a_healthcare_category() {
        let all = crate::icons::icons().len() + ICONS.len();
        assert!(all >= 300, "{all} icons in the gallery");
        let health: Vec<&str> = ICONS.iter().filter(|i| i.category == IconCategory::Healthcare).map(|i| i.name).collect();
        assert!(health.len() >= 30, "{} healthcare icons", health.len());
        for name in ["syringe", "capsule", "stethoscope", "virus", "dna strand", "lungs", "microscope", "clinical trial", "ambulance"] {
            assert!(icon(name).is_some(), "{name}");
        }
        let found: Vec<&str> = search("vaccine").map(|i| i.name).collect();
        assert!(found.contains(&"vaccine") && found.contains(&"syringe") && found.contains(&"vial"), "{found:?}");
    }

    #[test]
    fn a_filled_icon_inserts_as_custom_geometry_that_powerpoint_reads() {
        use crate::Session;
        use serde_json::json;
        let mut s = Session::with_new();
        let listed = s.execute("insert.icons", &json!({"search": "syringe"})).unwrap();
        assert!(
            listed.as_array().unwrap().iter().any(|i| i["name"] == "syringe" && i["set"] == "tura" && i["category"] == "Healthcare and Medicine")
        );
        let listed = s.execute("insert.icons", &json!({"search": "heart anatomy"})).unwrap();
        let styles: Vec<(&str, &str)> = listed.as_array().unwrap().iter().filter_map(|i| Some((i["name"].as_str()?, i["style"].as_str()?))).collect();
        assert!(styles.contains(&("heart anatomy", "filled")) && styles.contains(&("heart anatomy outline", "line")), "{styles:?}");
        let id = s.execute("insert.icon", &json!({"name": "heart anatomy outline", "set": "tura"})).unwrap()["id"].as_u64().unwrap();
        let back = turappt_pptx::import(&turappt_pptx::export(&s.doc().unwrap().doc).unwrap()).unwrap();
        let saved = back.slides[0].shapes.iter().find(|sh| sh.name == "Heart anatomy outline").expect("saved by name");
        let turappt_model::Geom::Custom { paths } = &saved.geom else { panic!("{:?}", saved.geom) };
        assert_eq!(paths.len(), icon("heart anatomy outline").unwrap().pieces().len(), "vector paths, one per piece ({id})");
        assert!(s.execute("insert.icon", &json!({"name": "syringe", "set": "nope"})).is_err());
        assert!(s.execute("insert.icon", &json!({"name": "syringe", "set": "line"})).is_err(), "the stroke set has no syringe");
        let id = s.execute("insert.icon", &json!({"name": "first aid kit", "set": "tura", "rect": [100.0, 80.0, 96.0, 96.0]})).unwrap()["id"]
            .as_u64()
            .unwrap();
        let st = s.doc().unwrap();
        let sh = st.shape(turappt_model::ShapeId(id as u32)).unwrap();
        assert_eq!(sh.name, "First aid kit");
        let turappt_model::Geom::Custom { paths } = &sh.geom else { panic!("{:?}", sh.geom) };
        assert_eq!(paths.len(), icon("first aid kit").unwrap().pieces().len(), "a path per piece");
        assert!(paths.iter().all(|p| !p.stroke && p.fill == turappt_geom::preset::FillMode::Norm && p.d.starts_with('M')));
        // Drawn: the box is dark, its cross (a hole) is not.
        let img = turappt_render::render_slide(&st.doc, st.selection.slide, &turappt_render::RenderOpts { scale: 2.0, ..Default::default() });
        let dark = |x: f64, y: f64| {
            let p = img.pixel((x * 2.0) as u32, (y * 2.0) as u32);
            u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2]) < 300
        };
        // Grid (4, 18) is in the box; grid (12, 13.5) is the cross's centre.
        assert!(dark(100.0 + 4.0 * 4.0, 80.0 + 18.0 * 4.0), "the box is filled");
        assert!(!dark(100.0 + 12.0 * 4.0, 80.0 + 13.5 * 4.0), "the cross stays open");
        // PowerPoint gets the same paths.
        let back = turappt_pptx::import(&turappt_pptx::export(&st.doc).unwrap()).unwrap();
        let sh = back.slides[0].shapes.iter().find(|s| s.name == "First aid kit").unwrap();
        let turappt_model::Geom::Custom { paths: read } = &sh.geom else { panic!("{:?}", sh.geom) };
        assert_eq!(read.len(), paths.len());
        assert!(read.iter().all(|p| !p.stroke));
    }

    #[test]
    fn every_icon_becomes_paths() {
        for i in ICONS.iter() {
            let paths = custom_paths(i);
            assert_eq!(paths.len(), i.pieces().len(), "{}", i.name);
            assert!(paths.iter().all(|p| p.d.starts_with("M ") && p.d.ends_with('Z')), "{}", i.name);
        }
    }

    #[test]
    fn eight_hundred_icons_for_medical_writing_in_both_styles() {
        let all = crate::icons::icons().len() + ICONS.len();
        assert!(all >= 800, "{all} icons in the gallery");
        let count = |c: IconCategory| ICONS.iter().filter(|i| i.category == c).count();
        for c in [
            IconCategory::Anatomy,
            IconCategory::Conditions,
            IconCategory::Cells,
            IconCategory::Laboratory,
            IconCategory::Medicines,
            IconCategory::ClinicalTrials,
            IconCategory::CareSettings,
            IconCategory::Data,
            IconCategory::Regulatory,
            IconCategory::Meetings,
            IconCategory::Process,
            IconCategory::Geography,
        ] {
            assert!(count(c) >= 20, "{c:?}: {}", count(c));
        }
        // Every outline twin has its filled icon, and the two draw differently.
        let twins: Vec<&IconDef> = ICONS.iter().filter(|i| i.name.ends_with(" outline")).collect();
        assert!(twins.len() >= 250, "{} outline icons", twins.len());
        for t in twins {
            assert_eq!(t.style, IconStyle::Line, "{}", t.name);
            let filled = icon(t.name.trim_end_matches(" outline")).unwrap_or_else(|| panic!("{} has a filled icon", t.name));
            assert_eq!(filled.style, IconStyle::Filled);
            assert_eq!(filled.category, t.category);
            assert_ne!(filled.pieces(), t.pieces(), "{} differs from its filled icon", t.name);
        }
        for name in [
            "heart anatomy",
            "lungs anatomy outline",
            "red blood cell",
            "antibody",
            "round tablet",
            "capsule pill",
            "auto-injector",
            "skin patch",
            "infusion bag",
            "randomisation",
            "patient cohort",
            "key opinion leader",
            "advisory board",
            "survival curve",
            "forest plot",
            "submission",
            "world map",
            "circled 12",
            "squared 3 outline",
        ] {
            assert!(icon(name).is_some(), "{name}");
        }
    }

    #[test]
    fn outline_icons_are_found_by_style_words() {
        let found: Vec<&str> = search("lungs outline").map(|i| i.name).collect();
        assert!(found.contains(&"lungs anatomy outline") && !found.contains(&"lungs anatomy"), "{found:?}");
        let found: Vec<&str> = search("kidney solid").map(|i| i.name).collect();
        assert!(found.contains(&"kidneys") && !found.contains(&"kidneys outline"), "{found:?}");
        let found: Vec<&str> = search("kol").map(|i| i.name).collect();
        assert!(found.contains(&"key opinion leader"), "{found:?}");
    }

    #[test]
    fn the_gallery_runs_category_by_category() {
        let orders: Vec<usize> = ICONS.iter().map(|i| i.category.order()).collect();
        assert!(orders.windows(2).all(|w| w[0] <= w[1]));
        assert!(IconCategory::ALL.iter().all(|c| c.order() < IconCategory::ALL.len()));
    }

    #[test]
    fn a_filled_icon_has_holes_where_its_outline_twin_has_solid_details() {
        // The cross of the medical bag: a hole in the filled icon, painted in the outline icon.
        let filled = icon("medical bag").unwrap().pieces();
        let line = icon("medical bag outline").unwrap().pieces();
        assert!(filled.iter().any(|piece| piece.len() >= 2), "the body carries the cross as a hole");
        assert!(line.len() > filled.len(), "outline: band, cross and handle are pieces of their own");
        // A slash drawn over a filled body cuts a gap that stays inside the body.
        let eye = icon("vision loss").unwrap().pieces();
        let body = &eye[0];
        assert!(body.len() >= 3, "lens, pupil and the gap round the slash");
        for [x, y] in body.iter().skip(1).flatten() {
            assert!((-0.5..=24.5).contains(x) && (2.0..=22.0).contains(y), "gap at {x},{y}");
        }
    }
}
