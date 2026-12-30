//! Original starter presentations for File › New.
//!
//! Each deck is a few slides of our own text on one of our themes. Nothing here is copied from
//! another product's templates. Besides the general starters there are decks for medical and
//! pharmaceutical work (a poster slide, a clinical study summary, KOL and advisory board meetings,
//! a congress talk, training, minutes of meeting and more), with bracketed fields to fill in.

use std::sync::Arc;

use serde_json::Value;
use turappt_geom::Size;
use turappt_model::text::TextBody;
use turappt_model::{Presentation, defaults};

use crate::Result;
use crate::cmd::{bad, slide::find_layout};

/// One slide of a starter: a layout, a title, text for each non-title placeholder in order, and
/// optional speaker notes.
pub struct SlideSeed {
    pub layout: &'static str,
    pub title: &'static str,
    pub bodies: &'static [&'static str],
    pub notes: &'static str,
}

/// A starter deck shown in the template gallery.
pub struct Starter {
    pub name: &'static str,
    pub summary: &'static str,
    pub theme: &'static str,
    pub slides: &'static [SlideSeed],
}

const fn seed(layout: &'static str, title: &'static str, bodies: &'static [&'static str], notes: &'static str) -> SlideSeed {
    SlideSeed { layout, title, bodies, notes }
}

const STARTERS: &[Starter] = &[
    Starter {
        name: "Briefing",
        summary: "A weekly check-in: what changed, what's stuck, and who does the next thing",
        theme: "Harbor",
        slides: &[
            seed("title", "Weekly briefing", &["What changed, what's stuck, and what we do next"], "Open with what changed since last week."),
            seed(
                "titleAndContent",
                "This week's agenda",
                &["Shipped since last time\n\tOne concrete change\nStill open\n\tThe decision we need\nNext\n\tWho does it, and by when"],
                "",
            ),
            seed("sectionHeader", "Where we are", &["A short picture before the details"], ""),
            seed(
                "twoContent",
                "Done and next",
                &[
                    "Done\n\tThe change is in people's hands\n\tWe wrote down what we learned",
                    "Next\n\tPick the one risk to retire\n\tSay who owns it",
                ],
                "",
            ),
            seed("title", "See you next week", &["Bring one number and one question"], ""),
        ],
    },
    Starter {
        name: "Lesson",
        summary: "A short class that ends with the learner explaining the idea",
        theme: "Meadow",
        slides: &[
            seed("title", "How a lock works", &["A short lesson for people new to the idea"], ""),
            seed(
                "titleAndContent",
                "By the end",
                &["You can say what a lock protects\n\tAnd what it does not\nYou can sketch one in three steps"],
                "",
            ),
            seed("sectionHeader", "The idea", &["One metaphor, then the real thing"], ""),
            seed(
                "titleAndContent",
                "Three steps",
                &["Name the thing being shared\nDecide who may change it\nLeave it so the next person can tell"],
                "",
            ),
            seed("title", "Try it", &["Explain a lock to someone who has never seen one"], ""),
        ],
    },
    Starter {
        name: "Pitch",
        summary: "A ten-minute conversation about one promise, not a tour of features",
        theme: "Ember",
        slides: &[
            seed("title", "A quieter inbox", &["Ten minutes. One promise."], ""),
            seed(
                "titleAndContent",
                "The mess",
                &[
                    "People miss the one message that mattered\n\tIt arrived between newsletters\nThey spend the morning sorting\n\tAnd still feel behind",
                ],
                "",
            ),
            seed("sectionHeader", "A smaller promise", &["Show the one message. Hide the rest until asked."], ""),
            seed(
                "comparison",
                "Today and after",
                &[
                    "Today",
                    "The important note is buried\nFinding it takes a search",
                    "After",
                    "It sits at the top until you deal with it\nEverything else waits",
                ],
                "",
            ),
            seed("title", "The ask", &["Twenty people, two weeks, one question: did the right note surface?"], ""),
        ],
    },
    Starter {
        name: "Field Notes",
        summary: "What an outing set out to see, and what it actually found",
        theme: "Coral Reef",
        slides: &[
            seed("title", "Saturday on the ridge", &["What we went to see, and what we found"], ""),
            seed("titleAndContent", "Plan", &["Leave at dawn\n\tCold, clear, little wind\nWalk the west path\nBe back before dusk"], ""),
            seed("sectionHeader", "What we saw", &["Notes taken on the spot"], ""),
            seed(
                "twoContent",
                "Expected and found",
                &[
                    "Expected\n\tA clear view from the ridge\n\tThe creek on the map",
                    "Found\n\tLow cloud on the ridge\n\tThe creek, and a better pencil",
                ],
                "",
            ),
            seed("title", "Pack list for next time", &["Warmer gloves. A second pencil. The map that shows the creek."], ""),
        ],
    },
    Starter {
        name: "Quarterly",
        summary: "A report meant to be read aloud in half an hour",
        theme: "Paper",
        slides: &[
            seed("title", "Spring report", &["Read aloud in thirty minutes"], ""),
            seed(
                "titleAndContent",
                "Headlines",
                &["The waiting list got shorter\n\tBy the amount we promised\nTwo things slipped\n\tBoth have a new date"],
                "",
            ),
            seed("sectionHeader", "The numbers", &["Only the ones that change a decision"], ""),
            seed("titleAndContent", "What we will stop", &["The report nobody reads\nThe meeting that repeats the report"], ""),
            seed("title", "Questions we want", &["Where should the next quarter refuse work?"], ""),
        ],
    },
    Starter {
        name: "Evening Talk",
        summary: "A public talk the audience can check on the way home",
        theme: "Nocturne",
        slides: &[
            seed("title", "Lights out", &["A talk about how cities sleep"], ""),
            seed("titleAndContent", "Road map", &["Why the sky looks orange\nWhat a dark street is for\nOne change a block can make"], ""),
            seed("sectionHeader", "Look up", &["The part you can check on the way home"], ""),
            seed(
                "titleAndContent",
                "One change",
                &["Shield the lamp so light goes down\n\tNot into bedroom windows\nLeave a path you can still walk"],
                "",
            ),
            seed("title", "Walk home", &["Count the lamps you can see from your pillow"], ""),
        ],
    },
    Starter {
        name: "Scientific Poster",
        summary: "A one-slide poster: background, methods, results and conclusions side by side",
        theme: "Clinical",
        slides: &[
            seed(
                "comparison",
                "[Study title]: [primary finding in one line]",
                &[
                    "Background and methods",
                    "Why the question matters\n\tGap in current evidence\nDesign: [design], n = [N]\nPrimary endpoint: [endpoint]\nAnalysis: [statistical method]",
                    "Results and conclusions",
                    "Primary endpoint met: [effect, 95% CI]\nKey secondary results\n\t[result]\nSafety in line with the known profile\nConclusion: [one sentence for practice]",
                ],
                "Authors, affiliations and disclosures go in the footer.",
            ),
            seed(
                "titleAndContent",
                "References and acknowledgements",
                &[
                    "1. [Author] et al. [Journal] [Year];[Vol]:[Pages]\n2. [Author] et al. [Journal] [Year]\nFunding: [sponsor]\nMedical writing support: [agency]",
                ],
                "",
            ),
        ],
    },
    Starter {
        name: "Clinical Study Summary",
        summary: "Design, population, endpoints, results and safety of one study",
        theme: "Medical Blue",
        slides: &[
            seed(
                "title",
                "[Study name]: clinical study summary",
                &["[Phase] [design] in [population]"],
                "Say the study's question in one sentence before the details.",
            ),
            seed(
                "titleAndContent",
                "Study design",
                &[
                    "Design: [randomised, double-blind, placebo-controlled]\nPopulation: [inclusion in brief]\n\tKey exclusions: [list]\nArms: [treatment] vs [comparator], [ratio]\nDuration: [weeks] treatment, [weeks] follow-up",
                ],
                "",
            ),
            seed(
                "twoContent",
                "Endpoints",
                &["Primary\n\t[Endpoint] at [time point]", "Secondary\n\t[Endpoint 1]\n\t[Endpoint 2]\n\tPatient-reported outcomes"],
                "",
            ),
            seed(
                "titleAndContent",
                "Efficacy results",
                &[
                    "Primary endpoint: [result] vs [result]\n\tDifference [x] (95% CI [a] to [b]); p = [p]\nSecondary endpoints consistent\nSubgroups: no signal of heterogeneity",
                ],
                "Insert the forest plot or bar chart on this slide.",
            ),
            seed(
                "titleAndContent",
                "Safety",
                &[
                    "Any adverse event: [%] vs [%]\nSerious adverse events: [%] vs [%]\nDiscontinuations due to AEs: [%] vs [%]\nNo new safety signals",
                ],
                "",
            ),
            seed(
                "titleAndContent",
                "Conclusions",
                &["[Treatment] improved [endpoint] in [population]\nSafety consistent with known profile\nLimitations: [list]"],
                "",
            ),
        ],
    },
    Starter {
        name: "KOL Meeting",
        summary: "A meeting with key opinion leaders: objectives, insights to gather and next steps",
        theme: "Helix",
        slides: &[
            seed("title", "KOL meeting: [therapy area]", &["[Date] · [Location or virtual]"], ""),
            seed(
                "titleAndContent",
                "Meeting objectives",
                &[
                    "Share the latest data on [product or topic]\nHear expert views on [clinical question]\nAgree on the evidence gaps that matter most",
                ],
                "",
            ),
            seed(
                "titleAndContent",
                "Agenda",
                &[
                    "Welcome and introductions (10 min)\nData update (20 min)\nDiscussion: clinical practice today (30 min)\nDiscussion: unmet needs (30 min)\nSummary and next steps (10 min)",
                ],
                "",
            ),
            seed("sectionHeader", "Discussion", &["Questions for the panel"], ""),
            seed(
                "titleAndContent",
                "Questions for discussion",
                &[
                    "How do you choose treatment for [patient type] today?\nWhat would change your practice?\nWhich outcomes matter most to your patients?",
                ],
                "Keep each question on screen while the panel talks.",
            ),
            seed("titleAndContent", "Next steps", &["Summary of insights shared with attendees\nFollow-up on [action] by [date]\nOwner: [name]"], ""),
        ],
    },
    Starter {
        name: "Advisory Board",
        summary: "An advisory board: background, questions per session and recommendations",
        theme: "Cohort",
        slides: &[
            seed("title", "Advisory board: [topic]", &["[Sponsor] · [Date]"], "Remind advisers of confidentiality and how the advice will be used."),
            seed(
                "titleAndContent",
                "Purpose of today",
                &["Seek independent expert advice on [topic]\nNo promotion; advice will inform [plan]\nHonoraria per fair market value"],
                "",
            ),
            seed(
                "titleAndContent",
                "Background",
                &["Disease burden: [prevalence, outcomes]\nCurrent standard of care\nThe evidence so far for [product]"],
                "",
            ),
            seed("sectionHeader", "Session 1", &["[Theme of session 1]"], ""),
            seed("titleAndContent", "Advisory questions", &["Q1. [Question]\nQ2. [Question]\nQ3. [Question]"], ""),
            seed("twoContent", "What we heard", &["Agreement\n\t[Point]\n\t[Point]", "Open questions\n\t[Point]\n\t[Point]"], ""),
            seed("titleAndContent", "Recommendations and next steps", &["[Recommendation 1]\n[Recommendation 2]\nReport to advisers by [date]"], ""),
        ],
    },
    Starter {
        name: "Conference Presentation",
        summary: "A scientific talk for a congress: background, methods, results and take-home messages",
        theme: "Lumen",
        slides: &[
            seed("title", "[Talk title]", &["[Presenter], [affiliation] · [Congress] [Year]"], ""),
            seed(
                "titleAndContent",
                "Disclosures",
                &["[Presenter] has received [grants, fees] from [companies]\nThis presentation may include off-label use: [specify]"],
                "",
            ),
            seed(
                "titleAndContent",
                "Background",
                &["[Condition] affects [number] people\nCurrent treatments leave [unmet need]\nObjective: [aim of the study]"],
                "",
            ),
            seed(
                "titleAndContent",
                "Methods",
                &["Design and setting\nParticipants: [criteria]\nOutcomes: [primary], [secondary]\nStatistics: [methods]"],
                "",
            ),
            seed(
                "titleAndContent",
                "Results",
                &["[N] participants, median age [x]\nPrimary outcome: [result]\nSecondary outcomes: [result]"],
                "One chart per result slide reads best from the back of the hall.",
            ),
            seed("titleAndContent", "Take-home messages", &["[Message 1]\n[Message 2]\n[Message 3]"], ""),
            seed("title", "Thank you", &["[Email] · [Study registration number]"], ""),
        ],
    },
    Starter {
        name: "Project Update",
        summary: "Status, milestones, risks and decisions needed for one project",
        theme: "Granite",
        slides: &[
            seed("title", "[Project name]: update", &["[Period] · [Project lead]"], ""),
            seed(
                "titleAndContent",
                "Status at a glance",
                &["Overall: [on track / at risk / late]\nScope: [status]\nTimeline: [status]\nBudget: [status]"],
                "",
            ),
            seed(
                "twoContent",
                "Milestones",
                &["Done\n\t[Milestone], [date]\n\t[Milestone], [date]", "Next\n\t[Milestone], [date]\n\t[Milestone], [date]"],
                "",
            ),
            seed(
                "titleAndContent",
                "Risks and issues",
                &["[Risk]: impact [high/med/low], mitigation [action]\n[Issue]: owner [name], due [date]"],
                "",
            ),
            seed("titleAndContent", "Decisions needed", &["[Decision] by [date]\n\tOptions: [A] or [B]\n\tRecommendation: [A]"], ""),
        ],
    },
    Starter {
        name: "Training Module",
        summary: "A training session with objectives, content, a knowledge check and summary",
        theme: "Vital",
        slides: &[
            seed("title", "[Training topic]", &["Training module · [Audience]"], ""),
            seed(
                "titleAndContent",
                "Learning objectives",
                &["By the end you will be able to:\n\tExplain [concept]\n\tApply [procedure]\n\tKnow where to find [resource]"],
                "",
            ),
            seed("sectionHeader", "Part 1: [topic]", &["[Duration]"], ""),
            seed("titleAndContent", "Key points", &["[Point 1]\n\t[Detail]\n[Point 2]\n[Point 3]"], ""),
            seed(
                "titleAndContent",
                "Knowledge check",
                &["1. [Question]?\n2. [Question]?\n3. [Question]?"],
                "Answers: 1. [answer] 2. [answer] 3. [answer]",
            ),
            seed("titleAndContent", "Summary and resources", &["[Summary point]\n[Summary point]\nSOP: [reference]\nContact: [name]"], ""),
        ],
    },
    Starter {
        name: "Minutes of Meeting",
        summary: "Minutes: attendees, agenda, discussion, decisions and action items",
        theme: "Paper",
        slides: &[
            seed("title", "Minutes of meeting: [subject]", &["[Date] · [Time] · [Location]"], ""),
            seed("twoContent", "Attendees", &["Present\n\t[Name], [role]\n\t[Name], [role]", "Apologies\n\t[Name]\nMinutes by\n\t[Name]"], ""),
            seed("titleAndContent", "Agenda", &["1. Review of previous actions\n2. [Item]\n3. [Item]\n4. Any other business"], ""),
            seed("titleAndContent", "Discussion", &["[Item]: [summary of discussion]\n[Item]: [summary of discussion]"], ""),
            seed("titleAndContent", "Decisions", &["[Decision 1]\n[Decision 2]"], ""),
            seed(
                "titleAndContent",
                "Action items",
                &["[Action] · Owner: [name] · Due: [date]\n[Action] · Owner: [name] · Due: [date]\nNext meeting: [date]"],
                "",
            ),
        ],
    },
    Starter {
        name: "Literature Review",
        summary: "Search strategy, included studies, findings and evidence gaps",
        theme: "Scholar",
        slides: &[
            seed("title", "Literature review: [question]", &["[Author] · [Date]"], ""),
            seed("titleAndContent", "Research question", &["Population: [P]\nIntervention: [I]\nComparator: [C]\nOutcomes: [O]"], ""),
            seed(
                "titleAndContent",
                "Search strategy",
                &[
                    "Databases: PubMed, Embase, Cochrane Library\nDates: [from] to [to]\nTerms: [key terms]\nScreened [n] records; included [n] studies",
                ],
                "",
            ),
            seed("titleAndContent", "Key findings", &["[Finding] ([n] studies, [quality])\n[Finding]\n[Finding]"], ""),
            seed("titleAndContent", "Evidence gaps", &["[Gap 1]\n[Gap 2]\nSuggested next study: [design]"], ""),
        ],
    },
    Starter {
        name: "Medical Affairs Plan",
        summary: "Situation, strategic imperatives, tactics and metrics for medical affairs",
        theme: "Evidence",
        slides: &[
            seed("title", "Medical affairs plan [Year]", &["[Product or therapy area]"], ""),
            seed("titleAndContent", "Situation analysis", &["Disease landscape\nCompetitive evidence\nStakeholder insights"], ""),
            seed("titleAndContent", "Strategic imperatives", &["1. [Imperative]\n2. [Imperative]\n3. [Imperative]"], ""),
            seed(
                "twoContent",
                "Tactics",
                &["Evidence generation\n\t[Study]\n\t[Real-world data]", "Scientific exchange\n\t[Congress]\n\t[Publications]\n\t[Education]"],
                "",
            ),
            seed("titleAndContent", "Metrics", &["[KPI]: target [value]\n[KPI]: target [value]"], ""),
        ],
    },
    Starter {
        name: "Publication Plan",
        summary: "Planned manuscripts and abstracts with targets and timelines",
        theme: "Cobalt",
        slides: &[
            seed("title", "Publication plan: [product]", &["[Period]"], ""),
            seed("titleAndContent", "Objectives", &["Communicate [study] results to [audience]\nFill evidence gaps on [topic]"], ""),
            seed(
                "titleAndContent",
                "Planned publications",
                &[
                    "[Manuscript]: target journal [journal], submit [date]\n[Abstract]: [congress], deadline [date]\n[Review article]: [journal], [date]",
                ],
                "",
            ),
            seed(
                "titleAndContent",
                "Authorship and process",
                &["Authorship per ICMJE criteria\nGood Publication Practice (GPP) followed\nReview cycle: [steps]"],
                "",
            ),
        ],
    },
    Starter {
        name: "Case Study",
        summary: "A patient case: presentation, investigations, management and learning points",
        theme: "Pulse",
        slides: &[
            seed("title", "Case study: [condition]", &["[Presenter] · [Department]"], "Remove every detail that could identify the patient."),
            seed(
                "titleAndContent",
                "Presentation",
                &["[Age]-year-old [sex] with [symptoms] for [duration]\nHistory: [relevant history]\nExamination: [findings]"],
                "",
            ),
            seed("titleAndContent", "Investigations", &["[Test]: [result]\n[Imaging]: [finding]"], ""),
            seed("titleAndContent", "Management and outcome", &["[Treatment] started on [day]\nResponse: [outcome]\nFollow-up: [plan]"], ""),
            seed("titleAndContent", "Learning points", &["[Point 1]\n[Point 2]\n[Point 3]"], ""),
        ],
    },
    Starter {
        name: "Product Launch",
        summary: "Market context, product profile, key messages and launch plan",
        theme: "Apex",
        slides: &[
            seed("title", "[Product]: launch plan", &["[Market] · [Launch date]"], ""),
            seed("titleAndContent", "Market context", &["Patients: [number]\nUnmet need: [need]\nCompetitors: [list]"], ""),
            seed("titleAndContent", "Product profile", &["Indication: [indication]\nKey data: [result]\nDosing: [regimen]"], ""),
            seed("titleAndContent", "Key messages", &["[Message 1]\n[Message 2]\n[Message 3]"], ""),
            seed("twoContent", "Launch timeline", &["Before launch\n\t[Activity]\n\t[Activity]", "After launch\n\t[Activity]\n\t[Activity]"], ""),
        ],
    },
    Starter {
        name: "Regulatory Submission",
        summary: "Dossier contents, timelines, agency questions and status",
        theme: "Glacier",
        slides: &[
            seed("title", "Regulatory submission: [product]", &["[Agency] · [Procedure]"], ""),
            seed("titleAndContent", "Dossier overview", &["Module 2: summaries\nModule 3: quality\nModule 4: non-clinical\nModule 5: clinical"], ""),
            seed(
                "titleAndContent",
                "Timeline",
                &["Submission: [date]\nValidation: [date]\nQuestions expected: [date]\nDecision expected: [date]"],
                "",
            ),
            seed("titleAndContent", "Open questions and responses", &["[Question]: response owner [name], due [date]"], ""),
        ],
    },
    Starter {
        name: "Health Economics",
        summary: "Burden of disease, model structure, cost-effectiveness and budget impact",
        theme: "Sage",
        slides: &[
            seed("title", "Health economic evaluation: [product]", &["[Country] · [Perspective]"], ""),
            seed("titleAndContent", "Burden of disease", &["Prevalence: [value]\nCosts: [direct and indirect]\nQuality of life: [utility]"], ""),
            seed("titleAndContent", "Model", &["Type: [Markov / partitioned survival]\nTime horizon: [years]\nDiscounting: [rate]"], ""),
            seed("titleAndContent", "Results", &["ICER: [value] per QALY\nBudget impact year 1–5: [value]\nSensitivity: [key drivers]"], ""),
        ],
    },
    Starter {
        name: "Patient Education",
        summary: "Plain-language slides about a condition and its treatment",
        theme: "Mint",
        slides: &[
            seed("title", "Living with [condition]", &["Information for patients and families"], ""),
            seed(
                "titleAndContent",
                "What is [condition]?",
                &["[Plain description]\nHow common it is\nWhat causes it"],
                "Use short sentences and everyday words.",
            ),
            seed(
                "titleAndContent",
                "Treatment options",
                &["[Option 1]: what it does\n[Option 2]: what it does\nTalk to your doctor about what suits you"],
                "",
            ),
            seed(
                "titleAndContent",
                "Questions to ask your doctor",
                &["What are my options?\nWhat side effects should I watch for?\nWho do I call if I have a problem?"],
                "",
            ),
        ],
    },
    Starter {
        name: "Team Meeting",
        summary: "A short team meeting: wins, priorities, blockers and help needed",
        theme: "Citrus",
        slides: &[
            seed("title", "Team meeting", &["[Date]"], ""),
            seed("titleAndContent", "Wins this week", &["[Win]\n[Win]"], ""),
            seed("twoContent", "Priorities and blockers", &["Priorities\n\t[Priority]\n\t[Priority]", "Blockers\n\t[Blocker]: help from [name]"], ""),
            seed("titleAndContent", "Actions", &["[Action] · [Owner] · [Due]"], ""),
        ],
    },
    Starter {
        name: "Grand Rounds",
        summary: "A teaching session for clinicians: topic review, evidence and practice points",
        theme: "Midnight",
        slides: &[
            seed("title", "Grand rounds: [topic]", &["[Presenter] · [Department] · [Date]"], ""),
            seed("titleAndContent", "Why this topic", &["[Clinical scenario]\nCurrent practice varies\nNew evidence: [study]"], ""),
            seed("titleAndContent", "Evidence review", &["[Study 1]: [finding]\n[Study 2]: [finding]\nGuideline: [recommendation]"], ""),
            seed("titleAndContent", "Practice points", &["[Point 1]\n[Point 2]\n[Point 3]"], ""),
            seed("title", "Questions", &["[Contact]"], ""),
        ],
    },
];

/// The starter gallery, in the order File › New shows it.
pub fn starters() -> &'static [Starter] {
    STARTERS
}

/// Starters whose name, summary, theme or a slide title contains `query` (empty matches all).
pub fn matching(query: &str) -> Vec<&'static Starter> {
    let q = query.trim().to_lowercase();
    let hit = |text: &str| text.to_lowercase().contains(&q);
    starters()
        .iter()
        .filter(|t| q.is_empty() || hit(t.name) || hit(t.summary) || hit(t.theme) || t.slides.iter().any(|slide| hit(slide.title)))
        .collect()
}

pub fn find(name: &str) -> Option<&'static Starter> {
    let name = name.trim();
    starters().iter().find(|t| t.name.eq_ignore_ascii_case(name))
}

fn text_with_levels(text: &str) -> TextBody {
    let mut body = TextBody::from_text(text);
    for para in &mut body.paragraphs {
        let tabs = para.runs.first().map(|r| r.text.chars().take_while(|c| *c == '\t').count()).unwrap_or(0);
        if tabs > 0
            && let Some(run) = para.runs.first_mut()
        {
            run.text = run.text.trim_start_matches('\t').to_string();
            para.level = tabs.min(8) as u8;
        }
    }
    body
}

/// A new presentation filled with `name`'s slides. `size` is the slide size in points.
pub fn build(name: &str, size: Size) -> Result<Presentation> {
    let starter = find(name).ok_or_else(|| {
        let names = starters().iter().map(|t| t.name).collect::<Vec<_>>().join(", ");
        bad("file.new", format!("no template `{name}`; use {names}"))
    })?;
    let theme = turappt_model::theme::builtin_themes()
        .into_iter()
        .find(|t| t.name.eq_ignore_ascii_case(starter.theme))
        .ok_or_else(|| bad("file.new", format!("template `{}` names a missing theme `{}`", starter.name, starter.theme)))?;
    let mut doc = defaults::blank_presentation(size, theme, false);
    for seed in starter.slides {
        let key = Value::String(seed.layout.to_string());
        let layout = find_layout(&doc, &key, 0)
            .ok_or_else(|| bad("file.new", format!("template `{}` uses an unknown layout `{}`", starter.name, seed.layout)))?;
        let mut slide = defaults::new_slide(&mut doc, layout).ok_or_else(|| bad("file.new", crate::cmd::NO_ID_SPACE))?;
        if !seed.title.is_empty()
            && let Some(sh) = slide.shapes.iter_mut().find(|sh| sh.ph_type().is_some_and(|k| k.is_title()))
        {
            sh.text = Some(text_with_levels(seed.title));
        }
        let mut bodies = seed.bodies.iter();
        for sh in slide.shapes.iter_mut().filter(|sh| sh.ph_type().is_some_and(|k| !k.is_title())) {
            let Some(text) = bodies.next() else { break };
            if !text.is_empty() {
                sh.text = Some(text_with_levels(text));
            }
        }
        if bodies.next().is_some() {
            return Err(bad("file.new", format!("template `{}` has more text than the `{}` layout holds", starter.name, seed.layout)));
        }
        if !seed.notes.is_empty() {
            slide.notes = text_with_levels(seed.notes);
        }
        doc.slides.push(Arc::new(slide));
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::Session;

    fn body(doc: &Presentation, slide: usize, n: usize) -> (String, u8) {
        let para_slide = &doc.slides[slide];
        let text = para_slide
            .shapes
            .iter()
            .filter(|sh| sh.ph_type().is_some_and(|k| !k.is_title()))
            .nth(n)
            .and_then(|sh| sh.text.as_ref())
            .cloned()
            .unwrap_or_default();
        let level = text.paragraphs.get(1).map(|p| p.level).unwrap_or(0);
        (text.text(), level)
    }

    #[test]
    fn every_starter_opens_on_its_theme_and_is_a_clean_document() {
        let mut s = Session::new();
        for starter in starters() {
            s.execute("file.new", &json!({"template": starter.name.to_lowercase()})).unwrap();
            let st = s.active().unwrap();
            assert_eq!(st.doc.masters[0].theme.name, starter.theme, "{}", starter.name);
            assert_eq!(st.doc.slides.len(), starter.slides.len(), "{}", starter.name);
            assert_eq!(st.doc.slides[0].title(), starter.slides[0].title, "{}", starter.name);
            assert!(!st.is_dirty(), "{}", starter.name);
            assert!(st.history.undo.is_empty(), "{}", starter.name);
            assert_eq!(st.selection.slide, 0);
        }
        let listed = s.execute("file.templates", &json!({})).unwrap();
        assert_eq!(listed["templates"].as_array().map(Vec::len), Some(starters().len()));
    }

    #[test]
    fn there_are_twenty_starters_including_the_medical_ones() {
        assert!(starters().len() >= 20, "{} starters", starters().len());
        for name in [
            "Scientific Poster",
            "Clinical Study Summary",
            "KOL Meeting",
            "Advisory Board",
            "Conference Presentation",
            "Project Update",
            "Training Module",
            "Minutes of Meeting",
        ] {
            let doc = build(name, defaults::WIDE).unwrap();
            assert!(!doc.slides.is_empty(), "{name}");
            // Each opens on its theme's design, and saves to .pptx with every slide's title.
            assert!(
                doc.masters[0].shapes.iter().chain(doc.masters[0].layouts.iter().flat_map(|l| l.shapes.iter())).any(|sh| sh.ph.is_none()),
                "{name}"
            );
            let back = turappt_pptx::import(&turappt_pptx::export(&doc).unwrap()).unwrap();
            assert_eq!(back.slides.iter().map(|s| s.title()).collect::<Vec<_>>(), doc.slides.iter().map(|s| s.title()).collect::<Vec<_>>(), "{name}");
        }
        let mut names: Vec<_> = starters().iter().map(|s| s.name.to_lowercase()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), starters().len(), "names are unique");
    }

    #[test]
    fn briefing_keeps_notes_columns_and_outline_levels() {
        let mut s = Session::new();
        s.execute("file.new", &json!({"template": "Briefing", "size": [800.0, 450.0]})).unwrap();
        let doc = &s.active().unwrap().doc;
        assert_eq!(doc.slide_size.width, 800.0);
        assert_eq!(doc.slides[0].notes_text(), "Open with what changed since last week.");
        let (agenda, level) = body(doc, 1, 0);
        assert!(agenda.contains("One concrete change"), "{agenda}");
        assert_eq!(level, 1);
        let (done, _) = body(doc, 3, 0);
        let (next, _) = body(doc, 3, 1);
        assert!(done.starts_with("Done"), "{done}");
        assert!(next.starts_with("Next"), "{next}");
    }

    #[test]
    fn pitch_comparison_fills_both_columns() {
        let doc = build("Pitch", defaults::WIDE).unwrap();
        assert_eq!(body(&doc, 3, 0).0, "Today");
        assert!(body(&doc, 3, 1).0.contains("buried"));
        assert_eq!(body(&doc, 3, 2).0, "After");
        assert!(body(&doc, 3, 3).0.contains("top"));
    }

    #[test]
    fn search_matches_name_summary_and_theme() {
        assert_eq!(matching("ridge").iter().map(|t| t.name).collect::<Vec<_>>(), vec!["Field Notes"]);
        assert_eq!(matching("nocturne").iter().map(|t| t.name).collect::<Vec<_>>(), vec!["Evening Talk"]);
        assert_eq!(matching("").len(), starters().len());
        assert!(matching("facet").is_empty());
    }

    #[test]
    fn unknown_blank_and_theme_are_refused() {
        let mut s = Session::new();
        let unknown = s.execute("file.new", &json!({"template": "Ion"})).unwrap_err();
        assert!(unknown.to_string().contains("Briefing"), "{unknown}");
        let both = s.execute("file.new", &json!({"template": "Lesson", "theme": "Harbor"})).unwrap_err();
        assert!(both.to_string().contains("not both"), "{both}");
        let blank = s.execute("file.new", &json!({"template": "Lesson", "blank": true})).unwrap_err();
        assert!(blank.to_string().contains("blank"), "{blank}");
        assert!(s.active().is_none());
    }

    #[test]
    fn a_starter_round_trips_through_pptx() {
        let doc = build("Evening Talk", defaults::WIDE).unwrap();
        let bytes = turappt_pptx::export(&doc).unwrap();
        let back = turappt_pptx::import(&bytes).unwrap();
        assert_eq!(back.slides.len(), doc.slides.len());
        for (before, after) in doc.slides.iter().zip(back.slides.iter()) {
            assert_eq!(after.title(), before.title());
        }
        assert!(back.slides[3].shapes.iter().any(|sh| sh.text.as_ref().is_some_and(|t| t.text().contains("bedroom"))));
    }
}
