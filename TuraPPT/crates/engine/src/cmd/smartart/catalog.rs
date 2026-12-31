//! The diagram gallery: every layout's id, name, category and search words, how many top-level
//! items it draws, and the outline a new diagram of it starts with.

macro_rules! catalog {
    ($($kind:literal, $label:literal, $cat:literal, $kw:literal;)*) => {
        /// Every layout, in gallery order, with its name.
        pub const LAYOUTS: &[(&str, &str)] = &[$(($kind, $label),)*];
        const INFO: &[(&str, &str, &str)] = &[$(($kind, $cat, $kw),)*];
    };
}

/// The gallery's categories, in order, with their headings (English; the interface translates
/// them).
pub const CATEGORIES: [(&str, &str); 12] = [
    ("list", "List"),
    ("process", "Process"),
    ("timeline", "Timeline"),
    ("cycle", "Cycle"),
    ("hierarchy", "Hierarchy"),
    ("relationship", "Relationship"),
    ("matrix", "Matrix"),
    ("pyramid", "Pyramid and Funnel"),
    ("comparison", "Comparison"),
    ("statistics", "Statistics"),
    ("clinical", "Clinical and Medical"),
    ("picture", "Picture"),
];

catalog! {
    "list", "Vertical Bullet List", "list", "bullets points";
    "blockList", "Basic Block List", "list", "blocks tiles boxes";
    "hBulletList", "Horizontal Bullet List", "list", "columns bullets";
    "verticalBoxList", "Vertical Box List", "list", "tabs boxes";
    "trapezoidList", "Trapezoid List", "list", "columns";
    "tableList", "Table List", "list", "header columns table";
    "numberedList", "Numbered List", "list", "numbers ordered steps";
    "iconList", "Icon List", "list", "icons symbols pictograms";
    "cardList", "Cards", "list", "cards tiles grid";
    "checklist", "Checklist", "list", "ticks checks done tasks";
    "circleList", "Circle List", "list", "circles bubbles";
    "agenda", "Agenda", "list", "agenda contents topics meeting outline";
    "agendaTabs", "Agenda Tabs", "list", "agenda contents tabs sections";
    "staggeredList", "Staggered List", "list", "zigzag alternating cards";
    "pillList", "Pill List", "list", "capsules numbered rows";
    "hexagonList", "Hexagon List", "list", "honeycomb hexagons";
    "bracketList", "Bracket List", "list", "brace grouping details";
    "accentBarList", "Accent Bar List", "list", "key points highlights";
    "twoColumnList", "Two-Column List", "list", "numbered columns";
    "process", "Basic Process", "process", "steps flow arrows";
    "chevron", "Basic Chevron Process", "process", "chevrons steps";
    "verticalProcess", "Vertical Process", "process", "steps top down";
    "stepUp", "Step Up Process", "process", "stairs rising";
    "accentProcess", "Accent Process", "process", "steps details";
    "continuousBlockProcess", "Continuous Block Process", "process", "arrow blocks";
    "bendingProcess", "Basic Bending Process", "process", "wrap rows";
    "gear", "Gear", "process", "gears cogs mechanism";
    "arrowProcess", "Arrow Process", "process", "arrows pentagon chevrons steps";
    "verticalChevronList", "Vertical Chevron List", "process", "chevrons down steps details";
    "stepDown", "Step Down Process", "process", "stairs descending cascade";
    "numberedSteps", "Numbered Steps", "process", "numbers sequence how to";
    "circleProcess", "Circle Process", "process", "circles connected";
    "verticalArrowProcess", "Vertical Arrow Process", "process", "down arrows stack";
    "alternatingFlow", "Alternating Flow", "process", "zigzag up down";
    "snakeProcess", "Snake Process", "process", "winding serpentine rows";
    "phasedProcess", "Phased Process", "process", "phases stages project plan";
    "growthSteps", "Growth Steps", "process", "rising increase progress";
    "convergingArrows", "Converging Arrows", "process", "merge combine inputs result";
    "divergingArrows", "Diverging Arrows", "process", "split branch outputs";
    "hexagonProcess", "Hexagon Process", "process", "honeycomb hexagons steps";
    "cascadeSteps", "Cascade Steps", "process", "numbered bars staircase";
    "timeline", "Basic Timeline", "timeline", "dates history arrow";
    "verticalTimeline", "Vertical Timeline", "timeline", "dates history events";
    "milestoneTimeline", "Milestone Timeline", "timeline", "milestones diamonds dates";
    "roadmap", "Roadmap", "timeline", "road plan future stops";
    "ganttPhases", "Phase Plan (Gantt)", "timeline", "gantt schedule phases bars project";
    "arrowTimeline", "Arrow Timeline", "timeline", "dates chevrons periods";
    "circleTimeline", "Circle Timeline", "timeline", "years circles dates";
    "stemTimeline", "Stem Timeline", "timeline", "events stems dates";
    "steppedTimeline", "Stepped Timeline", "timeline", "stairs progress dates";
    "alternatingTimeline", "Alternating Vertical Timeline", "timeline", "spine left right events";
    "cycle", "Basic Cycle", "cycle", "loop circle repeat";
    "blockCycle", "Block Cycle", "cycle", "loop blocks";
    "textCycle", "Text Cycle", "cycle", "loop text";
    "continuousCycle", "Continuous Cycle", "cycle", "loop ring";
    "segmentedCycle", "Segmented Cycle", "cycle", "ring segments";
    "multidirectionalCycle", "Multidirectional Cycle", "cycle", "two way arrows";
    "pie", "Basic Pie", "cycle", "wedges";
    "ringCycle", "Ring Cycle", "cycle", "ring donut segments labels";
    "hubCycle", "Cycle with Centre", "cycle", "hub centre loop center";
    "hexagonCycle", "Hexagon Cycle", "cycle", "hexagons loop";
    "petalCycle", "Petal Cycle", "cycle", "flower petals";
    "arcSteps", "Arc Steps", "cycle", "arc half circle";
    "hierarchy", "Hierarchy", "hierarchy", "tree levels";
    "horizontalHierarchy", "Horizontal Hierarchy", "hierarchy", "tree left right";
    "orgChart", "Organization Chart", "hierarchy", "org team reports organisation";
    "halfCircleOrgChart", "Half Circle Organization Chart", "hierarchy", "org team";
    "nameTitleOrgChart", "Name and Title Organization Chart", "hierarchy", "org team names roles";
    "hierarchyList", "Hierarchy List", "hierarchy", "columns groups members";
    "circleOrgChart", "Circle Organization Chart", "hierarchy", "org team circles";
    "indentedTree", "Indented Tree", "hierarchy", "outline tree folders";
    "bracketTree", "Bracket Tree", "hierarchy", "tournament decision tree";
    "tableHierarchy", "Table Hierarchy", "hierarchy", "blocks levels breakdown";
    "radial", "Basic Radial", "relationship", "centre spokes";
    "venn", "Basic Venn", "relationship", "overlap sets";
    "target", "Basic Target", "relationship", "goal rings";
    "linearVenn", "Linear Venn", "relationship", "overlap row";
    "stackedVenn", "Stacked Venn", "relationship", "nested";
    "nestedTarget", "Nested Target", "relationship", "nested boxes";
    "venn2", "Two-Set Venn", "relationship", "venn overlap intersection two";
    "venn3", "Three-Set Venn", "relationship", "venn overlap intersection three";
    "venn4", "Four-Set Venn", "relationship", "venn overlap four";
    "hubSpoke", "Hub and Spoke", "relationship", "centre network stakeholders center";
    "radialCluster", "Radial Cluster", "relationship", "cluster satellites";
    "divergingRadial", "Diverging Radial", "relationship", "outward arrows impact";
    "convergingRadial", "Converging Radial", "relationship", "inward arrows factors";
    "concentricCircles", "Concentric Circles", "relationship", "layers rings bullseye";
    "gearRow", "Gears in a Row", "relationship", "gears cogs mechanism teamwork";
    "equation", "Equation", "relationship", "plus equals sum result";
    "matrix", "Basic Matrix", "matrix", "quadrants grid";
    "titledMatrix", "Titled Matrix", "matrix", "quadrants title";
    "gridMatrix", "Grid Matrix", "matrix", "axes quadrants";
    "cycleMatrix", "Cycle Matrix", "matrix", "quadrants circle";
    "swot", "SWOT Analysis", "matrix", "strengths weaknesses opportunities threats";
    "quadrantAxes", "Quadrant with Axes", "matrix", "2x2 axes priority positioning";
    "grid3x3", "3 × 3 Grid", "matrix", "nine cells grid";
    "riskGrid", "Heat Grid", "matrix", "risk heat map likelihood impact";
    "pyramid", "Basic Pyramid", "pyramid", "levels triangle";
    "invertedPyramid", "Inverted Pyramid", "pyramid", "levels triangle";
    "segmentedPyramid", "Segmented Pyramid", "pyramid", "triangles";
    "funnel", "Funnel", "pyramid", "filter narrow";
    "pyramidList", "Pyramid List", "pyramid", "levels hierarchy needs";
    "funnelList", "Funnel List", "pyramid", "sales conversion stages";
    "layeredFunnel", "Layered Funnel", "pyramid", "conversion stages narrowing";
    "steppedPyramid", "Stepped Pyramid", "pyramid", "blocks stacked levels";
    "prosCons", "Pros and Cons", "comparison", "advantages disadvantages plus minus";
    "versus", "Versus", "comparison", "vs compare against";
    "beforeAfter", "Before and After", "comparison", "change transformation";
    "comparisonColumns", "Comparison Columns", "comparison", "options features compare";
    "balance", "Balance", "comparison", "scales weigh trade-off benefit risk";
    "opposingArrows", "Opposing Arrows", "comparison", "conflict tension opposite";
    "bigNumbers", "Big Numbers", "statistics", "figures kpi data numbers";
    "percentRings", "Percentage Rings", "statistics", "percent donut progress";
    "progressBars", "Progress Bars", "statistics", "percent bars completion";
    "peopleChart", "Pictogram (People)", "statistics", "people icons proportion patients";
    "statCards", "Stat Cards", "statistics", "figures kpi cards";
    "gauges", "Gauges", "statistics", "dial meter speedometer";
    "barInfographic", "Bar Infographic", "statistics", "columns bars values";
    "percentPie", "Percentage Pie", "statistics", "pie share proportion";
    "numberCircles", "Number Circles", "statistics", "figures circles";
    "statHighlights", "Stat Highlights", "statistics", "figures key facts";
    "patientJourney", "Patient Journey", "clinical", "patient path care pathway stages";
    "journeyMap", "Journey Map", "clinical", "patient touchpoints experience stages";
    "moaFlow", "Mechanism of Action", "clinical", "moa drug target pathway effect";
    "signalCascade", "Signalling Cascade", "clinical", "signaling pathway cascade biology";
    "parallelStudy", "Parallel-Group Study Design", "clinical", "trial randomisation randomization arms";
    "crossoverStudy", "Crossover Study Design", "clinical", "trial washout periods arms";
    "singleArmStudy", "Single-Arm Study", "clinical", "trial open label periods";
    "participantFlow", "Participant Flow", "clinical", "consort enrolment allocation analysis";
    "studyTimeline", "Clinical Study Timeline", "clinical", "visits schedule periods screening follow-up";
    "treatmentAlgorithm", "Treatment Algorithm", "clinical", "decision tree pathway guideline";
    "dosingSchedule", "Dosing Schedule", "clinical", "dose regimen administration";
    "developmentPipeline", "Development Pipeline", "clinical", "phases drug development approval";
    "pictureList", "Vertical Picture List", "picture", "photos images";
    "pictureCaption", "Picture Caption List", "picture", "photos captions";
    "pictureProcess", "Picture Accent Process", "picture", "photos steps";
    "pictureHList", "Horizontal Picture List", "picture", "photos columns";
}

/// PowerPoint's own layouts (the first ones TuraPPT drew), saved under their built-in ids.
pub fn is_classic(kind: &str) -> bool {
    matches!(
        kind,
        "list"
            | "blockList"
            | "hBulletList"
            | "process"
            | "chevron"
            | "verticalProcess"
            | "stepUp"
            | "cycle"
            | "blockCycle"
            | "radial"
            | "hierarchy"
            | "pyramid"
            | "invertedPyramid"
            | "matrix"
            | "titledMatrix"
            | "pictureList"
            | "pictureCaption"
            | "pictureProcess"
            | "pictureHList"
            | "timeline"
            | "venn"
            | "target"
            | "textCycle"
            | "continuousCycle"
            | "horizontalHierarchy"
            | "gridMatrix"
            | "gear"
            | "funnel"
            | "segmentedCycle"
            | "multidirectionalCycle"
            | "orgChart"
            | "halfCircleOrgChart"
            | "cycleMatrix"
            | "segmentedPyramid"
            | "pie"
            | "nameTitleOrgChart"
            | "verticalBoxList"
            | "trapezoidList"
            | "tableList"
            | "accentProcess"
            | "continuousBlockProcess"
            | "bendingProcess"
            | "linearVenn"
            | "stackedVenn"
            | "nestedTarget"
    )
}

/// The gallery category a layout is shown under.
pub fn category(kind: &str) -> &'static str {
    INFO.iter().find(|(k, _, _)| *k == kind).map_or("list", |(_, c, _)| c)
}

/// The words a layout is found by besides its name.
pub fn keywords(kind: &str) -> &'static str {
    INFO.iter().find(|(k, _, _)| *k == kind).map_or("", |(_, _, w)| w)
}

/// Whether every word of `query` (case ignored) starts a word of the layout's name, category
/// heading or search words.
pub fn matches(kind: &str, query: &str) -> bool {
    let label = LAYOUTS.iter().find(|(k, _)| *k == kind).map_or("", |(_, l)| l);
    let cat = CATEGORIES.iter().find(|(c, _)| *c == category(kind)).map_or("", |(_, h)| h);
    let hay = format!("{label} {cat} {} {kind}", keywords(kind)).to_lowercase();
    query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|q| !q.is_empty())
        .map(str::to_lowercase)
        .all(|q| hay.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q)))
}

/// The most top-level items a layout draws (the others stay in the outline, undrawn).
pub fn capacity(kind: &str) -> usize {
    match kind {
        "prosCons" | "versus" | "beforeAfter" | "balance" | "opposingArrows" => 2,
        "gear" | "venn2" => 3,
        "matrix" | "gridMatrix" | "cycleMatrix" | "swot" | "venn3" | "venn4" => 4,
        "titledMatrix" | "crossoverStudy" => 5,
        "quadrantAxes" => 6,
        "grid3x3" | "riskGrid" => 9,
        _ => super::MAX_SHAPES,
    }
}

/// The outline (level, text) a new diagram of `kind` starts with: words that show what the
/// layout is for, "Text" where any words do.
pub fn sample(kind: &str) -> Vec<(u8, &'static str)> {
    let t = |n: usize| -> Vec<(u8, &'static str)> { vec![(0, "Text"); n] };
    let with_subs = |heads: &[&'static str]| -> Vec<(u8, &'static str)> { heads.iter().flat_map(|h| [(0, *h), (1, "Text")]).collect() };
    match kind {
        "swot" => with_subs(&["Strengths", "Weaknesses", "Opportunities", "Threats"]),
        "prosCons" => vec![(0, "Pros"), (1, "Text"), (1, "Text"), (0, "Cons"), (1, "Text"), (1, "Text")],
        "versus" => with_subs(&["Option A", "Option B"]),
        "beforeAfter" => with_subs(&["Before", "After"]),
        "balance" => with_subs(&["Benefits", "Risks"]),
        "opposingArrows" | "comparisonColumns" => with_subs(&["Text", "Text", "Text"][..if kind == "opposingArrows" { 2 } else { 3 }]),
        "bigNumbers" | "statCards" | "numberCircles" | "statHighlights" => with_subs(&["85%", "1,200", "3.5x"]),
        "percentRings" | "gauges" | "barInfographic" => with_subs(&["75%", "50%", "25%"]),
        "progressBars" | "peopleChart" => vec![(0, "Text 80%"), (0, "Text 60%"), (0, "Text 30%")],
        "percentPie" => vec![(0, "Text 50%"), (0, "Text 30%"), (0, "Text 20%")],
        "patientJourney" | "journeyMap" => with_subs(&["Awareness", "Diagnosis", "Treatment", "Follow-up"]),
        "moaFlow" => with_subs(&["Drug", "Target", "Pathway", "Effect"]),
        "signalCascade" => t(4),
        "parallelStudy" => with_subs(&["Screening", "R", "Treatment", "Placebo", "Follow-up"]),
        "crossoverStudy" => vec![(0, "Screening"), (0, "Treatment A"), (0, "Treatment B"), (0, "Washout"), (0, "Follow-up")],
        "singleArmStudy" => with_subs(&["Population", "Screening", "Treatment", "Follow-up"]),
        "participantFlow" => vec![
            (0, "Assessed for eligibility (n = )"),
            (0, "Excluded (n = )"),
            (0, "Randomised (n = )"),
            (0, "Group A (n = )"),
            (1, "Followed up (n = )"),
            (1, "Analysed (n = )"),
            (0, "Group B (n = )"),
            (1, "Followed up (n = )"),
            (1, "Analysed (n = )"),
        ],
        "studyTimeline" => {
            vec![(0, "Screening"), (1, "Visit 1"), (0, "Treatment"), (1, "Week 4"), (1, "Week 8"), (1, "Week 12"), (0, "Follow-up"), (1, "Week 24")]
        }
        "treatmentAlgorithm" => vec![(0, "Text"), (1, "Text"), (2, "Text"), (2, "Text"), (1, "Text")],
        "dosingSchedule" => vec![(0, "Text"), (1, "Day 1"), (1, "Day 8"), (1, "Day 15"), (0, "Text"), (1, "Day 1"), (1, "Day 15")],
        "developmentPipeline" => with_subs(&["Discovery", "Preclinical", "Phase I", "Phase II", "Phase III", "Approval"]),
        "milestoneTimeline"
        | "verticalTimeline"
        | "circleTimeline"
        | "arrowTimeline"
        | "stemTimeline"
        | "steppedTimeline"
        | "alternatingTimeline"
        | "roadmap" => with_subs(&["2024", "2025", "2026", "2027"]),
        "ganttPhases" | "phasedProcess" => with_subs(&["Phase 1", "Phase 2", "Phase 3"]),
        "hubSpoke" | "radialCluster" | "divergingRadial" | "convergingRadial" | "hubCycle" | "petalCycle" => t(5),
        "venn3" | "equation" => t(3),
        "venn2" | "venn4" => t(if kind == "venn2" { 2 } else { 4 }),
        "quadrantAxes" => t(4),
        "grid3x3" | "riskGrid" => t(9),
        "hierarchyList" | "verticalChevronList" | "arrowProcess" | "agendaTabs" | "bracketList" | "circleList" | "circleProcess" => {
            with_subs(&["Text", "Text", "Text"])
        }
        "agenda" | "numberedList" | "iconList" | "checklist" | "cardList" | "accentBarList" | "pillList" | "twoColumnList" | "hexagonList" => t(4),
        "circleOrgChart" | "indentedTree" | "bracketTree" | "tableHierarchy" => vec![(0, "Text"), (1, "Text"), (2, "Text"), (2, "Text"), (1, "Text")],
        _ => t(3),
    }
}
