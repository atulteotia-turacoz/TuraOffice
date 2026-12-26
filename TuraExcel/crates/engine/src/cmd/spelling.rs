//! Spelling: checks text cells against a bundled general English word list (SCOWL size 60 with
//! American and British spellings, both `-ise` and `-ize`; `assets/dictionaries/english-en.txt`),
//! a short list of Indian English words (`en-in-extra.txt`), a bundled medical word list (drug
//! names, anatomy, diseases and clinical terms; `medical-en.txt`; see `ATTRIBUTION.md`), the
//! system word list where there is one (`/usr/share/dict/words` on macOS and Linux) and a user
//! dictionary kept in the engine preferences. The bundled lists make spell check work in the
//! browser version and on systems without a word list.

use std::collections::HashSet;
use std::sync::OnceLock;

use serde_json::{Value as Json, json};
use turaexcel_core::{RangeRef, Value};

use super::{CommandSpec, EngineError, Result, Session, bad, bool_param, cell_param, cmd, has_doc, ok, str_param, target_range, target_sheet};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(query "review.spelling", "Spelling", ["Review", "Proofing"], Some("F7"), "{range?, sheet?} → misspelled words with cells and suggestions", has_doc, spelling),
        cmd!(noundo "review.addToDictionary", "Add to Dictionary", [], None, "{word}", has_doc, add_word),
        cmd!("review.changeSpelling", "Change", [], None, "{cell, word, to, all?: bool}", has_doc, change),
        cmd!(query "review.thesaurus", "Thesaurus", ["Review", "Proofing"], None, "{word} → related words (words sharing the stem in the dictionary)", has_doc, thesaurus),
    ]
}

fn dictionary() -> &'static HashSet<String> {
    static DICT: OnceLock<HashSet<String>> = OnceLock::new();
    DICT.get_or_init(|| {
        #[cfg(target_arch = "wasm32")]
        {
            HashSet::new()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut set = HashSet::new();
            for path in ["/usr/share/dict/words", "/usr/share/dict/american-english", "/usr/share/dict/british-english"] {
                if let Ok(text) = std::fs::read_to_string(path) {
                    for w in text.lines().take(2_000_000) {
                        set.insert(w.trim().to_lowercase());
                    }
                    break;
                }
            }
            set
        }
    })
}

/// The bundled medical word list: lower-case words, one per line.
const MEDICAL_WORDS: &str = include_str!("../../../../assets/dictionaries/medical-en.txt");
/// The bundled general English word list (SCOWL): lower-case words, one per line.
const ENGLISH_WORDS: &str = include_str!("../../../../assets/dictionaries/english-en.txt");
/// Indian English words the general list lacks (lakh, crore, …).
const INDIAN_WORDS: &str = include_str!("../../../../assets/dictionaries/en-in-extra.txt");

fn medical() -> &'static HashSet<&'static str> {
    static WORDS: OnceLock<HashSet<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| MEDICAL_WORDS.lines().map(str::trim).filter(|w| !w.is_empty()).collect())
}

/// The bundled general English and Indian English words.
fn english() -> &'static HashSet<&'static str> {
    static WORDS: OnceLock<HashSet<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| ENGLISH_WORDS.lines().chain(INDIAN_WORDS.lines()).map(str::trim).filter(|w| !w.is_empty()).collect())
}

/// Whether a bundled word list or the system word list has `l` (lower case).
fn listed(l: &str) -> bool {
    english().contains(l) || medical().contains(l) || dictionary().contains(l)
}

fn known(s: &Session, w: &str) -> bool {
    let l = w.to_lowercase();
    if listed(&l) || s.prefs.user_dictionary.iter().any(|u| u.eq_ignore_ascii_case(w)) {
        return true;
    }
    // Simple inflections the list doesn't spell out.
    for suf in ["s", "es", "ed", "ing", "ly", "er", "ers", "'s"] {
        if let Some(stem) = l.strip_suffix(suf)
            && stem.len() > 2
            && (listed(stem) || listed(&format!("{stem}e")))
        {
            return true;
        }
    }
    if let Some(stem) = l.strip_suffix("ies")
        && listed(&format!("{stem}y"))
    {
        return true;
    }
    false
}

/// Longest word we generate suggestions for. Candidate text grows with the square of the word length, so longer
/// tokens (no real word is this long) get no suggestions instead of an unbounded allocation.
const MAX_SUGGEST_LEN: usize = 64;

fn edits1(w: &str) -> Vec<String> {
    if w.chars().count() > MAX_SUGGEST_LEN {
        return Vec::new();
    }
    let chars: Vec<char> = w.chars().collect();
    let mut out = Vec::new();
    let letters = "abcdefghijklmnopqrstuvwxyz";
    for i in 0..=chars.len() {
        if i < chars.len() {
            let mut d = chars.clone();
            d.remove(i);
            out.push(d.iter().collect());
            if i + 1 < chars.len() {
                let mut t = chars.clone();
                t.swap(i, i + 1);
                out.push(t.iter().collect());
            }
            for c in letters.chars() {
                let mut r = chars.clone();
                r[i] = c;
                out.push(r.iter().collect());
            }
        }
        for c in letters.chars() {
            let mut ins = chars.clone();
            ins.insert(i, c);
            out.push(ins.iter().collect());
        }
    }
    out
}

fn suggestions(w: &str) -> Vec<String> {
    let l = w.to_lowercase();
    let mut out: Vec<String> = edits1(&l).into_iter().filter(|c| listed(c)).collect();
    out.sort();
    out.dedup();
    out.truncate(6);
    // Keep the original capitalisation.
    let cap = w.chars().next().is_some_and(char::is_uppercase);
    out.into_iter()
        .map(|s| {
            if cap {
                let mut c = s.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or(s)
            } else {
                s
            }
        })
        .collect()
}

fn spelling(s: &mut Session, p: &Json) -> Result<Json> {
    let si = target_sheet(s, p)?;
    let d = s.doc()?;
    let sh = d.wb.sheet(si).ok_or(EngineError::NoDocument)?;
    let scope = match str_param(p, "range") {
        Some(_) => target_range(s, p)?,
        None => sh.used_range().unwrap_or(RangeRef::cell(d.selection.active)),
    };
    let mut issues = Vec::new();
    for (c, cell) in sh.cells.iter_range(scope) {
        if cell.formula.is_some() {
            continue;
        }
        let Value::Text(t) = &cell.value else { continue };
        for w in t.split(|ch: char| !(ch.is_alphabetic() || ch == '\'')) {
            let w = w.trim_matches('\'');
            if w.chars().count() < 2 || w.chars().all(char::is_uppercase) || !w.is_ascii() {
                continue;
            }
            if !known(s, w) {
                issues.push(json!({"cell": c.a1(), "word": w, "suggestions": suggestions(w)}));
            }
        }
        if issues.len() >= 500 {
            break;
        }
    }
    Ok(json!({"issues": issues, "done": issues.is_empty()}))
}

fn add_word(s: &mut Session, p: &Json) -> Result<Json> {
    let w = str_param(p, "word").ok_or_else(|| bad("review.addToDictionary", "missing `word`"))?.to_string();
    if !s.prefs.user_dictionary.iter().any(|u| u.eq_ignore_ascii_case(&w)) {
        s.prefs.user_dictionary.push(w);
    }
    ok()
}

fn change(s: &mut Session, p: &Json) -> Result<Json> {
    let word = str_param(p, "word").ok_or_else(|| bad("review.changeSpelling", "missing `word`"))?.to_string();
    let to = str_param(p, "to").ok_or_else(|| bad("review.changeSpelling", "missing `to`"))?.to_string();
    if bool_param(p, "all").unwrap_or(false) {
        return s.execute("edit.replace", json!({"what": word, "with": to, "matchCase": true, "all": true}));
    }
    let c = cell_param(s, p, "cell")?.ok_or_else(|| bad("review.changeSpelling", "missing `cell`"))?;
    let text = s.doc()?.wb.active().and_then(|sh| sh.cell(c)).map(|x| x.input_text()).unwrap_or_default();
    s.execute("cell.set", json!({"cell": c.a1(), "input": text.replacen(&word, &to, 1)}))
}

fn thesaurus(_: &mut Session, p: &Json) -> Result<Json> {
    let w = str_param(p, "word").unwrap_or("").to_lowercase();
    if w.len() < 3 {
        return Ok(json!([]));
    }
    let stem: String = w.chars().take(w.chars().count().saturating_sub(2).max(3)).collect();
    let words = english().iter().copied().chain(dictionary().iter().map(String::as_str));
    let mut related: Vec<&str> = words.filter(|d| d.starts_with(&stem) && *d != w && d.len() <= w.len() + 4).collect();
    related.sort_unstable();
    related.dedup();
    related.truncate(20);
    Ok(json!(related))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits1_is_capped_for_very_long_words() {
        assert_eq!(edits1("helo").len(), 54 * 4 + 25);
        assert_eq!(edits1(&"a".repeat(MAX_SUGGEST_LEN)).len(), 54 * MAX_SUGGEST_LEN + 25);
        assert!(edits1(&"a".repeat(MAX_SUGGEST_LEN + 1)).is_empty());
        assert!(edits1(&"a".repeat(1_000_000)).is_empty());
    }
}

#[cfg(test)]
mod medical_tests {
    use super::*;

    /// Drug names, anatomy, diseases and clinical terms are words whatever the system word list
    /// has, with their simple inflections, and a misspelled one gets the right suggestion.
    #[test]
    fn medical_words_are_known_and_suggested() {
        let s = Session::new();
        for w in
            ["metformin", "Atorvastatin", "acetaminophen", "duodenum", "humerus", "tachycardia", "dyspnea", "hepatitis", "nephrology", "myocardial"]
        {
            assert!(known(&s, w), "{w}");
        }
        assert!(known(&s, "tachycardias"), "an inflection of a listed word");
        assert!(!known(&s, "metformni"));
        assert!(suggestions("metformni").contains(&"metformin".to_string()), "{:?}", suggestions("metformni"));
        assert!(suggestions("Tachycardai").contains(&"Tachycardia".to_string()));
        assert!(medical().len() > 15_000 && medical().iter().all(|w| w.chars().all(|c| c.is_ascii_lowercase())));
    }
}

#[cfg(test)]
mod english_tests {
    use super::*;

    /// The bundled list knows everyday words in American and British (and Indian) spelling
    /// without any system word list, so spell check also works in the browser version.
    #[test]
    fn the_bundled_english_list_knows_us_gb_and_indian_spellings() {
        let s = Session::new();
        for w in [
            "colour",
            "color",
            "organise",
            "organize",
            "centre",
            "programme",
            "analyse",
            "behaviour",
            "travelling",
            "traveling",
            "lakh",
            "crores",
            "don't",
        ] {
            assert!(known(&s, w), "{w}");
        }
        assert!(english().len() > 80_000);
        assert!(!english().contains("recieve") && !known(&s, "recieve"));
        assert!(suggestions("recieve").contains(&"receive".to_string()), "{:?}", suggestions("recieve"));
        assert!(suggestions("Colur").contains(&"Colour".to_string()));
    }

    /// Spelling on a sheet finds a misspelling even with no system word list (the old code
    /// refused to run without one).
    #[test]
    fn spelling_runs_on_a_sheet_and_reports_misspellings() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "The colour of the recieve form"})).unwrap();
        let r = s.execute("review.spelling", json!({})).unwrap();
        let words: Vec<&str> = r["issues"].as_array().unwrap().iter().filter_map(|i| i["word"].as_str()).collect();
        assert_eq!(words, ["recieve"]);
    }
}
