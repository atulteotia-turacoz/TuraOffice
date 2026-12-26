//! OpenFormula (OASIS ODF 1.3 part 4) to and from TuraExcel's A1 formulas.
//!
//! Reading tokenizes the OpenFormula text into the A1 grammar's tokens (references in brackets
//! become [`Tok::Ref`]) and parses them with that grammar, so the formula is the tree the A1 text
//! would give. Writing prints the tree with OpenFormula's syntax: bracketed references, `;`
//! between arguments, `~` for a union and `!` for an intersection.

use turaexcel_core::CellError;
use turaexcel_formula::ast::{Anchor, BinOp, Expr, RefKind, Reference, SheetSel, UnOp};
use turaexcel_formula::lexer::{Tok, Token};

/// The A1 formula text (without `=`) of an OpenFormula `table:formula` attribute, `None` when it
/// is in another syntax or doesn't read.
pub fn from_ods(text: &str) -> Option<String> {
    let body = match text.split_once(':') {
        Some(("of" | "oooc" | "msoxl", rest)) => rest,
        Some((ns, _)) if ns.chars().all(|c| c.is_ascii_alphanumeric()) && !ns.is_empty() => return None,
        _ => text,
    };
    let body = body.trim_start().strip_prefix('=').unwrap_or(body);
    let toks = tokenize(body)?;
    let expr = turaexcel_formula::parse_tokens(toks).ok()?;
    Some(turaexcel_formula::print(&expr))
}

/// The OpenFormula `table:formula` text of an A1 formula (without `=`), `None` when it has
/// something OpenFormula can't say (a structured reference, a 3-D range of sheets).
pub fn to_ods(text: &str) -> Option<String> {
    let expr = turaexcel_formula::parse(text).ok()?;
    let mut s = String::from("of:=");
    write(&mut s, &expr)?;
    Some(s)
}

fn tok(tok: Tok, at: usize) -> Token {
    Token { tok, start: at, end: at }
}

const ERRORS: [(&str, CellError); 7] = [
    ("#DIV/0!", CellError::Div0),
    ("#N/A", CellError::NA),
    ("#NAME?", CellError::Name),
    ("#NULL!", CellError::Null),
    ("#NUM!", CellError::Num),
    ("#REF!", CellError::Ref),
    ("#VALUE!", CellError::Value),
];

fn tokenize(src: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut braces = 0usize;
    while let Some(&c) = chars.get(i) {
        let at = i;
        let (t, next) = match c {
            ' ' | '\t' | '\n' | '\r' => (Tok::Space, i + 1),
            '"' => string(&chars, i)?,
            '[' => {
                let end = (i + 1..chars.len()).find(|j| chars.get(*j) == Some(&']') && !in_quotes(&chars[i + 1..*j]))?;
                let inner: String = chars.get(i + 1..end)?.iter().collect();
                (reference(&inner)?, end + 1)
            }
            '{' => {
                braces += 1;
                (Tok::LBrace, i + 1)
            }
            '}' => {
                braces = braces.checked_sub(1)?;
                (Tok::RBrace, i + 1)
            }
            ';' => (Tok::Comma, i + 1),
            '|' if braces > 0 => (Tok::Semicolon, i + 1),
            // Union: a comma inside parentheses in the A1 grammar.
            '~' => (Tok::Comma, i + 1),
            // Intersection: a space between references.
            '!' => (Tok::Space, i + 1),
            '(' => (Tok::LParen, i + 1),
            ')' => (Tok::RParen, i + 1),
            '#' => {
                let rest: String = chars.get(i..)?.iter().take(8).collect();
                let (name, e) = ERRORS.iter().find(|(n, _)| rest.to_ascii_uppercase().starts_with(n))?;
                (Tok::Error(*e), i + name.chars().count())
            }
            '0'..='9' => number(&chars, i)?,
            '.' if chars.get(i + 1).is_some_and(char::is_ascii_digit) => number(&chars, i)?,
            _ if c.is_alphabetic() || c == '_' => word(&chars, i),
            _ => op(&chars, i)?,
        };
        out.push(tok(t, at));
        i = next;
    }
    Some(out)
}

fn in_quotes(s: &[char]) -> bool {
    s.iter().filter(|c| **c == '\'').count() % 2 == 1
}

fn string(chars: &[char], start: usize) -> Option<(Tok, usize)> {
    let mut s = String::new();
    let mut i = start + 1;
    loop {
        match chars.get(i)? {
            '"' if chars.get(i + 1) == Some(&'"') => {
                s.push('"');
                i += 2;
            }
            '"' => return Some((Tok::Text(s), i + 1)),
            c => {
                s.push(*c);
                i += 1;
            }
        }
    }
}

fn number(chars: &[char], start: usize) -> Option<(Tok, usize)> {
    let mut i = start;
    while chars.get(i).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
        i += 1;
    }
    if chars.get(i).is_some_and(|c| *c == 'e' || *c == 'E') {
        let mut j = i + 1;
        if chars.get(j).is_some_and(|c| *c == '+' || *c == '-') {
            j += 1;
        }
        if chars.get(j).is_some_and(char::is_ascii_digit) {
            i = j;
            while chars.get(i).is_some_and(char::is_ascii_digit) {
                i += 1;
            }
        }
    }
    let text: String = chars.get(start..i)?.iter().collect();
    let n: f64 = text.parse().ok()?;
    n.is_finite().then_some((Tok::Number(n), i))
}

fn word(chars: &[char], start: usize) -> (Tok, usize) {
    let mut i = start;
    while chars.get(i).is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.')) {
        i += 1;
    }
    let w: String = chars.get(start..i).unwrap_or_default().iter().collect();
    // A function name runs to its `(`, spaces between allowed.
    let mut j = i;
    while chars.get(j).is_some_and(|c| *c == ' ') {
        j += 1;
    }
    if chars.get(j) == Some(&'(') {
        let upper = w.to_ascii_uppercase();
        let name = upper.strip_prefix("COM.MICROSOFT.").or_else(|| upper.strip_prefix("_XLFN.")).unwrap_or(&upper).to_string();
        return (Tok::Func(name), j + 1);
    }
    match w.to_ascii_uppercase().as_str() {
        "TRUE" => (Tok::Bool(true), i),
        "FALSE" => (Tok::Bool(false), i),
        _ => (Tok::Word(w), i),
    }
}

fn op(chars: &[char], i: usize) -> Option<(Tok, usize)> {
    let next = chars.get(i + 1).copied();
    let (o, len): (&'static str, usize) = match (chars.get(i)?, next) {
        ('<', Some('>')) => ("<>", 2),
        ('<', Some('=')) => ("<=", 2),
        ('>', Some('=')) => (">=", 2),
        ('<', _) => ("<", 1),
        ('>', _) => (">", 1),
        ('=', _) => ("=", 1),
        ('+', _) => ("+", 1),
        ('-', _) => ("-", 1),
        ('*', _) => ("*", 1),
        ('/', _) => ("/", 1),
        ('^', _) => ("^", 1),
        ('&', _) => ("&", 1),
        ('%', _) => ("%", 1),
        _ => return None,
    };
    Some((Tok::Op(o), i + len))
}

/// The inside of `[...]`: `.A1`, `$Sheet1.$A$1:.$B$5`, `'My sheet'.A1`, `.A:.C`, `.1:.3`.
fn reference(inner: &str) -> Option<Tok> {
    if inner.eq_ignore_ascii_case("#REF!") || inner.contains("#REF!") {
        return Some(Tok::Error(CellError::Ref));
    }
    let parts = split_outside_quotes(inner, ':');
    let (first, second) = match parts.as_slice() {
        [a] => (a.as_str(), None),
        [a, b] => (a.as_str(), Some(b.as_str())),
        _ => return None,
    };
    let (sheet, a) = endpoint(first)?;
    let sheet = match sheet {
        Some(s) => SheetSel::Named(s),
        None => SheetSel::Current,
    };
    let kind = match second {
        None => match a {
            End::Cell(x) => RefKind::Cell(x),
            _ => return None,
        },
        Some(b) => {
            let (_, b) = endpoint(b)?;
            match (a, b) {
                (End::Cell(x), End::Cell(y)) => RefKind::Range(x, y),
                (End::Col(c0, a0), End::Col(c1, a1)) => RefKind::Cols(c0, a0, c1, a1),
                (End::Row(r0, a0), End::Row(r1, a1)) => RefKind::Rows(r0, a0, r1, a1),
                _ => return None,
            }
        }
    };
    Some(Tok::Ref(Reference { sheet, kind }))
}

enum End {
    Cell(Anchor),
    Col(u32, bool),
    Row(u32, bool),
}

fn split_outside_quotes(s: &str, sep: char) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut quoted = false;
    for c in s.chars() {
        if c == '\'' {
            quoted = !quoted;
        }
        if c == sep && !quoted {
            parts.push(String::new());
        } else if let Some(last) = parts.last_mut() {
            last.push(c);
        }
    }
    parts
}

/// One end of a reference: its sheet (when named) and its cell, column or row.
fn endpoint(s: &str) -> Option<(Option<String>, End)> {
    // The sheet ends at the last `.` outside quotes.
    let mut quoted = false;
    let mut dot = None;
    for (i, c) in s.char_indices() {
        match c {
            '\'' => quoted = !quoted,
            '.' if !quoted => dot = Some(i),
            _ => {}
        }
    }
    let dot = dot?;
    let (sheet, cell) = (s.get(..dot)?, s.get(dot + 1..)?);
    let sheet = sheet.strip_prefix('$').unwrap_or(sheet);
    let sheet = if sheet.is_empty() {
        None
    } else if let Some(q) = sheet.strip_prefix('\'').and_then(|q| q.strip_suffix('\'')) {
        Some(q.replace("''", "'"))
    } else {
        Some(sheet.to_string())
    };
    Some((sheet, cell_part(cell)?))
}

fn cell_part(s: &str) -> Option<End> {
    let col_abs = s.starts_with('$');
    let s = s.strip_prefix('$').unwrap_or(s);
    let letters: String = s.chars().take_while(char::is_ascii_alphabetic).collect();
    let rest = s.get(letters.len()..)?;
    let row_abs = rest.starts_with('$');
    let digits = rest.strip_prefix('$').unwrap_or(rest);
    let col = (!letters.is_empty()).then(|| col_number(&letters)).flatten();
    let row = (!digits.is_empty()).then(|| digits.parse::<u32>().ok().and_then(|r| r.checked_sub(1))).flatten();
    if !digits.is_empty() && (row.is_none() || !digits.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    match (col, row) {
        (Some(col), Some(row)) => Some(End::Cell(Anchor { row, col, row_abs, col_abs })),
        (Some(col), None) if digits.is_empty() => Some(End::Col(col, col_abs)),
        (None, Some(row)) if letters.is_empty() => Some(End::Row(row, row_abs || col_abs)),
        _ => None,
    }
}

fn col_number(letters: &str) -> Option<u32> {
    if letters.len() > 3 {
        return None;
    }
    letters.bytes().try_fold(0u32, |n, b| Some(n * 26 + u32::from(b.to_ascii_uppercase() - b'A' + 1))).and_then(|n| n.checked_sub(1))
}

// ---------------------------------------------------------------- writing

fn write(s: &mut String, e: &Expr) -> Option<()> {
    match e {
        Expr::Number(n) => s.push_str(&crate::xml::num(*n)),
        Expr::Text(t) => {
            s.push('"');
            s.push_str(&t.replace('"', "\"\""));
            s.push('"');
        }
        Expr::Bool(b) => s.push_str(if *b { "TRUE()" } else { "FALSE()" }),
        Expr::Error(err) => s.push_str(ERRORS.iter().find(|(_, x)| x == err).map_or("#VALUE!", |(n, _)| n)),
        Expr::Array(rows) => {
            s.push('{');
            for (r, row) in rows.iter().enumerate() {
                if r > 0 {
                    s.push('|');
                }
                for (c, x) in row.iter().enumerate() {
                    if c > 0 {
                        s.push(';');
                    }
                    write(s, x)?;
                }
            }
            s.push('}');
        }
        Expr::Ref(r) => write_ref(s, r)?,
        Expr::Name(n) => s.push_str(n),
        Expr::Unary(op, x) => match op {
            UnOp::Neg => {
                s.push('-');
                write(s, x)?;
            }
            UnOp::Plus => {
                s.push('+');
                write(s, x)?;
            }
            UnOp::Percent => {
                write(s, x)?;
                s.push('%');
            }
            // Implicit intersection is what OpenFormula does anyway.
            UnOp::At => write(s, x)?,
            _ => return None,
        },
        Expr::Binary(op, a, b) => {
            write(s, a)?;
            s.push_str(match op {
                BinOp::Union => "~",
                BinOp::Intersect => "!",
                other => other.symbol(),
            });
            write(s, b)?;
        }
        Expr::Call(name, args) => {
            s.push_str(name);
            s.push('(');
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    s.push(';');
                }
                if !matches!(a, Expr::Missing) {
                    write(s, a)?;
                }
            }
            s.push(')');
        }
        Expr::Missing => {}
        Expr::Paren(x) => {
            s.push('(');
            write(s, x)?;
            s.push(')');
        }
        _ => return None,
    }
    Some(())
}

fn write_ref(s: &mut String, r: &Reference) -> Option<()> {
    let sheet = match &r.sheet {
        SheetSel::Current => String::new(),
        SheetSel::Named(n) => format!("$'{}'", n.replace('\'', "''")),
        SheetSel::Span(..) => return None,
    };
    s.push('[');
    let cell = |a: &Anchor| format!("{}{}{}{}", if a.col_abs { "$" } else { "" }, col_letters(a.col), if a.row_abs { "$" } else { "" }, a.row + 1);
    match &r.kind {
        RefKind::Cell(a) => s.push_str(&format!("{sheet}.{}", cell(a))),
        RefKind::Range(a, b) => s.push_str(&format!("{sheet}.{}:{sheet}.{}", cell(a), cell(b))),
        RefKind::Cols(c0, a0, c1, a1) => {
            let d = |abs: bool| if abs { "$" } else { "" };
            s.push_str(&format!("{sheet}.{}{}:{sheet}.{}{}", d(*a0), col_letters(*c0), d(*a1), col_letters(*c1)));
        }
        RefKind::Rows(r0, a0, r1, a1) => {
            let d = |abs: bool| if abs { "$" } else { "" };
            s.push_str(&format!("{sheet}.{}{}:{sheet}.{}{}", d(*a0), r0 + 1, d(*a1), r1 + 1));
        }
    }
    s.push(']');
    Some(())
}

fn col_letters(col: u32) -> String {
    let mut n = col + 1;
    let mut out = Vec::new();
    while n > 0 {
        let r = ((n - 1) % 26) as u8;
        out.push(char::from(b'A' + r));
        n = (n - 1) / 26;
    }
    out.iter().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::{from_ods, to_ods};

    #[test]
    fn open_formula_reads_as_a1_formulas() {
        for (ods, a1) in [
            ("of:=SUM([.A1:.B2])", "SUM(A1:B2)"),
            ("of:=[$Sheet2.$A$1]*2", "Sheet2!$A$1*2"),
            ("of:=['My sheet'.A1]+[.C3]", "'My sheet'!A1+C3"),
            ("of:=IF([.A1]>=10;\"big \"\"one\"\"\";\"small\")", "IF(A1>=10,\"big \"\"one\"\"\",\"small\")"),
            ("of:=SUM([.A:.A])", "SUM(A:A)"),
            ("of:=SUM([.1:.3])", "SUM(1:3)"),
            ("of:=SUM({1;2|3;4})", "SUM({1,2;3,4})"),
            ("of:=COM.MICROSOFT.CONCAT([.A1];[.B1])", "CONCAT(A1,B1)"),
            ("of:=[.A1]%", "A1%"),
            ("of:=TRUE()", "TRUE()"),
            ("of:=[#REF!]+1", "#REF!+1"),
        ] {
            assert_eq!(from_ods(ods).as_deref(), Some(a1), "{ods}");
        }
        assert_eq!(from_ods("ooow:=Something"), None, "another syntax");
    }

    #[test]
    fn a1_formulas_write_as_open_formula_and_read_back() {
        for a1 in ["SUM(A1:B2)", "Sheet2!$A$1*2", "'My sheet'!A1+C3", "IF(A1>=10,\"a\",\"b\")", "SUM(A:A)", "SUM({1,2;3,4})", "ROUND(A1,)", "-A1%"] {
            let ods = to_ods(a1).unwrap();
            assert!(ods.starts_with("of:="), "{ods}");
            assert_eq!(from_ods(&ods).as_deref(), Some(a1), "{a1} → {ods}");
        }
        assert_eq!(to_ods("SUM(Sheet1:Sheet3!A1)"), None, "3-D ranges aren't written");
    }
}
