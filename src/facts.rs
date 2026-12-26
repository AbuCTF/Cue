//! Facts taken from the user's documents, and the check every answer passes before it is shown.
//! The model never types a number. It writes a placeholder and this file puts the number in.

use crate::document::Part;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};

mod cases;
mod tiers;

const MONTHS: [&str; 24] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
    "Jan", "Feb", "Mar", "Apr", "Jun", "Jul", "Aug", "Sept", "Sep", "Oct", "Nov", "Dec",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Fact {
    pub id: String,
    pub says: String,
    pub quote: String,
    #[serde(default)]
    pub file: String,
    /// "page 4", or empty
    #[serde(default)]
    pub place: String,
    /// Everyday ways to ask for it. Only the model sees them.
    #[serde(default)]
    pub asked: Option<String>,
}

impl Fact {
    /// As the panel shows it: "Rollout plan, page 4"
    pub fn source(&self) -> String {
        let name = self.file.rsplit_once('.').map_or(self.file.as_str(), |(name, _)| name);
        if self.place.is_empty() { name.to_string() } else { format!("{name}, {}", self.place) }
    }
}

#[derive(Debug, PartialEq)]
pub struct Dropped {
    pub line: String,
    pub why: String,
    /// Its quote or one of its numbers isn't in the file as Cue read it. Many of these mean that the file was read badly.
    pub lost: bool,
}

/// One point of the longer answer.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Point {
    pub id: String,
    pub text: String,
    pub source: String,
}

/// The second half of an answer. Without a source it says what the files don't have.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Also {
    pub id: String,
    pub line: String,
    pub source: String,
}

/// What the panel may show for one thing the other side said.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Reply {
    Skip,
    None { line: String },
    /// `also` is the second line, if two things were asked at once.
    Answer { id: String, line: String, source: String, fact: String, also: Option<Also> },
}

/// Lower case, single spaces, no Markdown emphasis, so a quote can be compared with its document.
fn plain(s: &str) -> String {
    s.replace("**", "").replace('`', "").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// A PDF can break a line inside "new-to-bank", and the model writes the word in one. Only between letters, so no number and no minus sign is touched.
fn whole_words(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for part in s.split_inclusive("- ") {
        if part.starts_with(char::is_alphabetic) && out.strip_suffix("- ").is_some_and(|o| o.ends_with(char::is_alphabetic)) {
            out.pop();
        }
        out += part;
    }
    out
}

/// Every run of digits, with the commas and points inside it.
fn digits(s: &str) -> Vec<String> {
    let c: Vec<char> = s.chars().collect();
    let (mut out, mut i) = (vec![], 0);
    while i < c.len() {
        if !c[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < c.len() && (c[i].is_ascii_digit() || (matches!(c[i], ',' | '.') && c.get(i + 1).is_some_and(char::is_ascii_digit))) {
            i += 1;
        }
        out.push(c[start..i].iter().collect());
    }
    out
}

/// Reads the model's facts for one document. A fact stays only if its quote is in the document
/// and every number in it is there too.
pub fn read_facts(reply: &str, file: &str, document: &[Part]) -> (Vec<Fact>, Vec<Dropped>) {
    let parts: Vec<String> = document.iter().map(|p| whole_words(&plain(&p.text))).collect();
    let text = parts.join(" "); // a quote may run on to the next page
    let known = digits(&text);
    let (mut kept, mut dropped) = (vec![], vec![]);
    for line in reply.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut drop = |why: String, lost| dropped.push(Dropped { line: line.into(), why, lost });
        let Ok(mut fact) = serde_json::from_str::<Fact>(line) else {
            drop("not a fact".into(), false);
            continue;
        };
        let quote = whole_words(&plain(&fact.quote));
        // "The document states that there is no trial" is about the file. The panel speaks for the company, so the sentence itself is the fact.
        if about_the_file(&fact.says) && !about_the_file(&fact.quote) {
            fact.says = fact.quote.trim().trim_start_matches(['-', '*', '•', '#', ' ']).replace("**", "");
        }
        if quote.is_empty() || !text.contains(&quote) {
            drop("the quote isn't in the document".into(), !quote.is_empty());
        } else if !labelled(&fact.says, &fact.quote) {
            drop("the quote is only a number, and doesn't say of what or when".into(), false);
        } else if let Some(n) = digits(&fact.says).into_iter().find(|n| !known.contains(n)) {
            drop(format!("{n} isn't in the document"), true);
        } else if let Some(n) = unit_missing(&fact.says, parts.iter().find(|p| p.contains(&quote)).unwrap_or(&text)) {
            drop(format!("{n} has no unit, and the table's heading has one"), false);
        } else if let Some(y) = far_year(&fact.says, &quote, &parts) {
            drop(format!("{y} isn't near the quote"), false);
        } else if fact.id.is_empty() || !fact.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            drop("unusable id".into(), false);
        } else {
            fact.asked = fact.asked.filter(|a| digits(a).is_empty() && !a.contains(['{', '\n']) && a.len() < 300);
            fact.file = file.into();
            fact.place = parts.iter().position(|p| p.contains(&quote)).map(|i| document[i].place.clone()).unwrap_or_default();
            kept.push(fact);
        }
    }
    (kept, dropped)
}

/// Where the chart in a PDF loses its labels, only "461" is left, and the model guesses the year: one reading of a report said 2026, the next one 2022.
/// A quote without any word counts only if it names each year itself, "(2025: £65.7m)", or if it is an amount and the fact has no year.
fn labelled(says: &str, quote: &str) -> bool {
    let years = |s: &str| digits(s).into_iter().filter(|d| is_year(d)).collect::<HashSet<_>>();
    if quote.split(|c: char| !c.is_alphabetic()).any(|w| w.chars().count() > 1) {
        return true;
    }
    // Our own lines and tables: "Q1: 37" and "2025 | 12".
    if let Some((label, _)) = quote.split_once(['|', ':']).filter(|(l, _)| l.contains(char::is_alphabetic) || !years(l).is_empty()) {
        return label.contains(char::is_alphabetic) || years(says).is_subset(&years(quote));
    }
    // "in 26" next to "22 23 24 25 26"
    let words: Vec<&str> = says.split_whitespace().collect();
    let short = words.windows(2).any(|w| matches!(w[0], "in" | "In" | "FY") && matches!(w[1].trim_end_matches([',', '.']).as_bytes(), [a, b] if a.is_ascii_digit() && b.is_ascii_digit()));
    let named = years(says);
    if named.is_empty() { !short && quote.contains(['£', '$', '€', '%']) } else { !short && named.is_subset(&years(quote)) }
}

fn about_the_file(s: &str) -> bool {
    let words = plain(s);
    ["the document", "this document", "the file", "this file", "the text", "the subject", "the note"].iter().any(|w| ends_or_holds(&words, w))
}

/// A year that the fact has and its quote doesn't, if it stands neither on that page, nor on the one before, nor on the first one with the title.
fn far_year(says: &str, quote: &str, parts: &[String]) -> Option<String> {
    let at = parts.iter().position(|p| p.contains(quote))?;
    let near = [at, at.saturating_sub(1), 0].map(|i| digits(&parts[i]));
    let own = digits(quote);
    digits(says).into_iter().find(|n| is_year(n) && !own.contains(n) && !near.iter().any(|p| p.contains(n)))
}

/// A number from a table whose heading says "£m" or "in thousands", if the fact doesn't say it: "Net revenue was 69.7 in 2026" would be wrong.
/// Only numbers with a point, a comma or brackets, because whole ones such as 32 contracts are mostly counts and stand in the same tables.
fn unit_missing(says: &str, page: &str) -> Option<String> {
    let signs = ["£", "$", "€"].iter().any(|c| ["m", "k", "bn", "'m", "’m", "'000", "’000", "000", " m", " million", "million"].iter().any(|u| {
        page.match_indices(&format!("{c}{u}")).any(|(i, m)| !page[i + m.len()..].starts_with(char::is_alphanumeric))
    }));
    if !signs && !["in thousands", "in millions", "in billions"].iter().any(|w| page.contains(w)) {
        return None;
    }
    let lower = says.to_lowercase();
    if ["employee", "headcount", "number of", "people", "fte", "staff"].iter().any(|w| lower.contains(w)) {
        return None;
    }
    let counts = |rest: &str| {
        let word: String = rest.trim_start().chars().take_while(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
        !matches!(word.as_str(), "" | "in" | "and" | "or" | "compared" | "versus" | "vs" | "at" | "for" | "during" | "as" | "with" | "to" | "from" | "on" | "by" | "after" | "before" | "while" | "up" | "down" | "of" | "than" | "was" | "were" | "is" | "are" | "respectively")
    };
    written(says).into_iter().map(|(a, z)| (&says[a..z], &says[z..])).find(|(v, rest)| v.contains(['.', ',', '(']) && v.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '(' | ')')) && !counts(rest)).map(|(v, _)| v.to_string())
}

/// Money, a percentage or a count, with what it counts. Dates and 24/7 are none.
struct Amount {
    value: f64,
    /// 10 for 120, 0.1 for 6.2: as exact as the number is written.
    step: f64,
    /// Everything that has to be the same before two values can be: "£ million", "% more", "customers".
    unit: String,
    /// "about 140", "almost 120%".
    rounded: bool,
}

fn amounts(f: &Fact) -> Vec<Amount> {
    let mut found = vec![];
    for (a, z) in numbers(&f.says) {
        let (v, before) = (&f.says[a..z], &f.says[..a]);
        let word: String = f.says[z..].trim_start().chars().take_while(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
        let word = if matches!(word.as_str(), "a" | "an" | "per" | "each" | "every") { "per".to_string() } else { word.chars().take(3).collect() };
        let number: String = v.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
        if !is_money(v) && (is_date(v) || word.len() < 3 || before.ends_with('/')) {
            continue;
        }
        let Ok(value) = number.parse::<f64>() else { continue };
        let places = number.split_once('.').map_or(0, |(_, d)| d.len() as i32);
        let zeros = if places > 0 { 0 } else { number.len() as i32 - number.trim_end_matches('0').len() as i32 };
        let kind: String = v.chars().filter(|c| !c.is_ascii_digit() && !matches!(c, '.' | ',')).collect();
        let last = before.split_whitespace().next_back().unwrap_or("").to_lowercase();
        let rounded = matches!(last.as_str(), "about" | "almost" | "around" | "nearly" | "over" | "roughly" | "approximately" | "circa") || before.ends_with(['~', '≈']);
        found.push(Amount { value, step: 10f64.powi(zeros - places), unit: format!("{kind} {word}"), rounded });
    }
    found
}

fn is_money(v: &str) -> bool {
    v.starts_with(['$', '£', '€']) || v.ends_with('%')
}

fn is_year(n: &str) -> bool {
    n.len() == 4 && (n.starts_with("19") || n.starts_with("20"))
}

fn is_date(v: &str) -> bool {
    !is_money(v) && digits(v).iter().any(|n| is_year(n))
}

/// Every amount that is directly followed by its year, as in "£9.7m in 2025": the year, the kind and the value. The others have no year.
fn by_year(f: &Fact) -> Vec<(Option<String>, String, String)> {
    let s = &f.says;
    let amounts = numbers(s).into_iter().filter(|&(a, z)| !is_date(&s[a..z]));
    amounts
        .map(|(a, z)| {
            let sign = |c: &char| matches!(c, '$' | '£' | '€' | '%');
            let size: String = s[z..].chars().take_while(|c| c.is_alphabetic()).collect(); // the m in £9.7m
            let year = s[z + size.len()..].strip_prefix(" in ").and_then(|t| t.get(..4).filter(|y| is_year(y) && y.bytes().all(|b| b.is_ascii_digit()) && !t[4..].starts_with(|c: char| c.is_alphanumeric())));
            (year.map(str::to_string), s[a..z].chars().filter(sign).collect(), format!("{}{size}", &s[a..z]))
        })
        .collect()
}

/// Whether two facts can contradict each other. It rules out only what is certain, because a pair that is ruled out is never asked about:
/// the same amounts for the same time, or different amounts for different years. If one of them says "not", or the words are all there is, they can.
pub fn can_differ(a: &Fact, b: &Fact) -> bool {
    let lower = |f: &Fact| -> BTreeSet<String> { f.says.to_lowercase().split(|c: char| !c.is_alphabetic()).map(str::to_string).collect() };
    let (words, others) = (lower(a), lower(b));
    let denies = |w: &BTreeSet<String>| ["not", "no", "never", "none", "nil", "without", "cannot", "t"].iter().any(|n| w.contains(*n));
    if denies(&words) != denies(&others) {
        return true;
    }
    let values = |f: &Fact, which: fn(&str) -> bool| -> BTreeSet<String> { numbers(&f.says).into_iter().map(|(a, z)| f.says[a..z].to_string()).filter(|v| which(v)).collect() };
    let years = |f: &Fact| -> BTreeSet<String> { digits(&f.says).into_iter().filter(|n| is_year(n)).collect() };
    let apart = |a: BTreeSet<String>, b: BTreeSet<String>| !a.is_empty() && !b.is_empty() && a.is_disjoint(&b);
    if apart(years(a), years(b)) && apart(values(a, is_money), values(b, is_money)) {
        return false;
    }
    // If every amount has its own year, only amounts for the same year can disagree. One without a year can be about any, so then this can't be told.
    let (one, two) = (by_year(a), by_year(b));
    let certain = |a: &[(Option<String>, String, String)], b: &[(Option<String>, String, String)]| a.iter().all(|x| x.0.is_some() || b.iter().all(|y| y.1 != x.1));
    let agree = |a: &[(Option<String>, String, String)], b: &[(Option<String>, String, String)]| {
        a.iter().all(|x| {
            let mut same = b.iter().filter(|y| y.0 == x.0 && y.1 == x.1).peekable();
            x.0.is_none() || same.peek().is_none() || same.any(|y| y.2 == x.2)
        })
    };
    let kinds = one.iter().any(|x| x.0.is_some() && two.iter().any(|y| y.0.is_some() && y.1 == x.1));
    if kinds && certain(&one, &two) && certain(&two, &one) && agree(&one, &two) && agree(&two, &one) {
        return false;
    }
    // "$2,100 per month" and "$2,100 per year" are not the same.
    let spans = |w: &BTreeSet<String>| -> BTreeSet<String> {
        let span = |x: &String| ["hour", "day", "week", "month", "quarter", "year"].iter().find(|s| x.starts_with(*s)).map(|s| s.to_string());
        w.iter().filter_map(span).collect()
    };
    let within = |a: &BTreeSet<String>, b: &BTreeSet<String>| a.is_subset(b) || b.is_subset(a);
    let near = |r: &Amount, x: &Amount| r.rounded && (r.value - x.value).abs() <= (r.step / 2.0).min(r.value * 0.05) + 1e-9;
    let equal = |x: &Amount, y: &Amount| x.unit == y.unit && (x.value == y.value || near(x, y) || near(y, x));
    let covers = |a: &[Amount], b: &[Amount]| b.iter().all(|x| a.iter().any(|y| equal(x, y)));
    let (one, two) = (amounts(a), amounts(b));
    let same = !one.is_empty() && !two.is_empty() && (covers(&one, &two) || covers(&two, &one));
    !(same && within(&spans(&words), &spans(&others)) && within(&values(a, is_date), &values(b, is_date)))
}

/// Byte ranges of the numbers, prices and dates in a sentence. Names such as SOC 2 are left alone.
pub fn numbers(s: &str) -> Vec<(usize, usize)> {
    let b = s.as_bytes();
    let (mut out, mut i): (Vec<(usize, usize)>, usize) = (vec![], 0);
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let mut start = i;
        while i < b.len() && (b[i].is_ascii_digit() || (matches!(b[i], b',' | b'.') && b.get(i + 1).is_some_and(u8::is_ascii_digit))) {
            i += 1;
        }
        let mut end = i;
        if in_name(s, start) {
            continue;
        }
        if start > 0 && matches!(b[start - 1], b'$') {
            start -= 1;
        } else if let Some(c) = s[..start].chars().next_back().filter(|c| matches!(c, '£' | '€')) {
            start -= c.len_utf8();
        }
        if b.get(end) == Some(&b'%') {
            end += 1;
        }
        for unit in [" million", " billion"] {
            if s[end..].starts_with(unit) {
                end += unit.len();
            }
        }
        // "14 May 2026" and "May 2026" are one value each.
        let before = s[..start].trim_end();
        if let Some(m) = MONTHS.iter().find(|m| before.ends_with(*m) && !before[..before.len() - m.len()].ends_with(char::is_alphanumeric)) {
            start = before.len() - m.len();
            if let Some(&(a, z)) = out.last() {
                if z <= start && s[z..start].trim().is_empty() && s[a..z].len() <= 2 {
                    start = a;
                    out.pop();
                }
            }
        }
        out.push((start, end));
        i = end;
    }
    out
}

/// Short words for a size or a unit that can stand behind a number with a space: "£65.7 m", "4.2 mn", "€1.2 Mio".
const UNITS: [&str; 28] = [
    "million", "billion", "trillion", "thousand", "hundred", "percent", "per cent", "mio", "mrd", "mln", "mn", "bn", "tn", "m", "k", "pp", "bps", "kb", "mb", "gb", "tb", "ms", "h", "£m", "£'m", "£’m", "$m", "€m",
];

/// Words that limit the number behind them. Without them it would say something else.
const LIMITS: [&str; 27] = [
    "no more than", "not more than", "no less than", "no fewer than", "more than", "less than", "fewer than", "greater than", "higher than", "lower than", "as much as", "as many as", "as little as", "at least", "at most", "up to",
    "approximately", "roughly", "around", "almost", "nearly", "about", "circa", "above", "below", "under", "over",
];

/// The numbers as the document writes them, with everything that belongs to them, before and after: £69.7m, 461k, 50+, <1%, £(2.5)m, about 40, 10–12, 140/90.
/// This is what a placeholder holds. The model leaves such a thing out if it has to write it itself, and "461 members" for 461k would be wrong.
pub fn written(s: &str) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    for (a, z) in numbers(s) {
        let (a, z) = whole(s, a, z);
        // Two numbers with nothing, a dash or a slash between them are one: 1H26, a range, a date, 24/7.
        if let Some(last) = out.last_mut().filter(|l| l.1 <= a) {
            let gap = &s[last.1..a];
            let dash = matches!(gap.trim(), "-" | "–" | "—" | "‑") && (gap.trim() == gap || is_date(&s[last.0..last.1]) == is_date(&s[a..z]));
            let quarter = gap == "'" && s[last.0..last.1].starts_with(char::is_alphabetic); // Q4'26
            if gap.is_empty() || gap.trim() == "/" || dash || quarter {
                last.1 = z;
                continue;
            }
            if let Some(start) = in_words(s, *last, (a, z)) {
                *last = (start, z);
                continue;
            }
        }
        out.push((a, z));
    }
    out
}

/// Where a range in words begins: "10 to 12 weeks", "between $4 and $5 million". Not "from 10 to 12" or "rose 10% to 12%", which are changes.
fn in_words(s: &str, one: (usize, usize), two: (usize, usize)) -> Option<usize> {
    let (low, gap, high) = (&s[one.0..one.1], &s[one.1..two.0], &s[two.0..two.1]);
    let kind = |v: &str| v.chars().filter(|c| !c.is_ascii_digit() && !matches!(c, '.' | ',' | ' ')).collect::<String>().to_lowercase();
    let size = |v: &str| v.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse::<f64>().ok();
    let (first, second) = (kind(low), kind(high));
    if is_date(low) != is_date(high) || !(first == second || first.is_empty() || second.starts_with(&first)) || size(low)? >= size(high)? {
        return None;
    }
    let before = s[..one.0].trim_end();
    if gap == " and " && ends_with_word(before, "between") {
        return Some(before.len() - "between".len());
    }
    let changes = ["from", "rose", "up", "grew", "increased", "improved", "moved", "went", "expanded", "extended", "raised", "climbed", "by"];
    let near: Vec<String> = before.split_whitespace().rev().take(3).map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).collect();
    (gap == " to " && !near.iter().any(|w| changes.contains(&w.as_str()))).then_some(one.0)
}

fn whole(s: &str, mut a: usize, mut z: usize) -> (usize, usize) {
    let year = is_date(&s[a..z]);
    let money = |at: usize| s[..at].chars().next_back().filter(|c| matches!(c, '$' | '£' | '€')).map_or(at, |c| at - c.len_utf8());
    // A loss in brackets: (4.2), £(2.5)m. Not a year.
    if !year {
        let end = letters(s, z);
        if s[..a].ends_with('(') && s[end..].starts_with(')') {
            (a, z) = (money(a - 1), end + 1);
        }
    }
    z = letters(s, z);
    if let Some(gap) = s[z..].chars().next().filter(|c| c.is_whitespace()) {
        let rest = &s[z + gap.len_utf8()..];
        let fits = |u: &&&str| rest.get(..u.len()).is_some_and(|r| r.eq_ignore_ascii_case(u)) && !rest[u.len()..].starts_with(char::is_alphanumeric);
        z += UNITS.iter().find(fits).map_or(0, |u| gap.len_utf8() + u.len());
    }
    z += usize::from(s[z..].starts_with('+'));
    // "$25/user/month"
    while let Some(end) = s[z..].strip_prefix('/').map(|_| letters(s, z + 1)).filter(|&end| end > z + 1) {
        z = end;
    }
    let next: String = s[z..].trim_start().chars().take_while(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
    let time = ["year", "month", "week", "day", "hour", "minute", "quarter", "decade"].iter().any(|t| next.starts_with(t));
    loop {
        let (before, open) = (&s[..a], s[..a].trim_end());
        let last = open.chars().next_back().unwrap_or(' ');
        let alone = |at: usize| s[..at].chars().next_back().is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '$' | '£' | '€'));
        if matches!(last, '<' | '>' | '~' | '≈' | '≤' | '≥' | '±') {
            a = open.len() - last.len_utf8();
        } else if before == open && last.is_alphabetic() {
            a = open.trim_end_matches(char::is_alphabetic).len(); // Q4, v2
        } else if before == open && matches!(last, '-' | '−' | '–' | '+') && alone(a - last.len_utf8()) {
            a = money(a - last.len_utf8());
        } else if let Some(word) = CODES.iter().filter(|w| open.ends_with(**w)).chain(&["c.", "ca.", "approx."]).find(|w| ends_with_word(open, w)) {
            a = open.len() - word.len();
        } else if let Some(word) = LIMITS.iter().find(|w| before != open && ends_with_word(open, w)).filter(|w| !year && !(time && **w == "over")) {
            a = open.len() - word.len(); // "over 10 years" is mostly how long something takes, and "over 2025" is a comparison
        } else {
            return (a, z);
        }
    }
}

/// Where the letters right behind a number end. In 1H26 there are none: the H belongs to the next one.
fn letters(s: &str, z: usize) -> usize {
    let rest = s[z..].trim_start_matches(char::is_alphabetic);
    if rest.starts_with(|c: char| c.is_ascii_digit()) { z } else { s.len() - rest.len() }
}

fn ends_with_word(s: &str, word: &str) -> bool {
    let Some(at) = s.len().checked_sub(word.len()).filter(|&at| s.is_char_boundary(at)) else { return false };
    s[at..].eq_ignore_ascii_case(word) && !s[..at].ends_with(char::is_alphanumeric)
}

/// Which year belongs to which amount: "£9.7m in 2025" and "2025: £9.7m". Both as `written` gives them.
fn owners(s: &str) -> Vec<(&str, &str)> {
    let all = written(s);
    let is_when = |v: &str| is_date(v) && !v.contains(['/', '+']);
    let next = all.windows(2).filter_map(|w| {
        let (one, gap, two) = (&s[w[0].0..w[0].1], &s[w[0].1..w[1].0], &s[w[1].0..w[1].1]);
        match gap {
            " in " | " for " | " (" | " at " | " on " if !is_when(one) && is_when(two) => Some((two, one)),
            ": " | " - " | " – " if is_when(one) && !is_when(two) => Some((one, two)),
            _ => None,
        }
    });
    next.collect()
}

/// The spans in "per month", "a year", "/week" and "annually", in the order they are written. True for those that say per what.
fn rates(s: &str) -> Vec<(&'static str, bool)> {
    let text = s.to_lowercase().replace('/', " per ");
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let mut found = vec![];
    for (i, w) in words.iter().enumerate() {
        let alone = [("hourly", "hour"), ("daily", "day"), ("weekly", "week"), ("monthly", "month"), ("quarterly", "quarter"), ("yearly", "year"), ("annually", "year"), ("annual", "year")];
        if let Some((_, span)) = alone.iter().find(|(a, _)| a == w) {
            found.push((*span, false));
        } else if i > 0 && matches!(words[i - 1], "per" | "a" | "an" | "each" | "every") {
            found.extend(["hour", "day", "week", "month", "quarter", "year"].iter().find(|x| *x == w).map(|x| (*x, true)));
        }
    }
    found
}

/// "$185,000 per month" keeps its month, and no other span comes in.
fn keeps_rate(line: &str, says: &str) -> bool {
    let (shown, known, values) = (rates(line), rates(says), written(says));
    let mine: Vec<&str> = written(line).into_iter().map(|(a, z)| &line[a..z]).collect();
    shown.iter().all(|r| known.iter().any(|k| k.0 == r.0))
        && values.iter().enumerate().all(|(i, &(a, z))| {
            let until = values.get(i + 1).map_or(says.len(), |n| n.0);
            let own = says[z..until].split(['.', ',', ';']).next().and_then(|t| rates(t).into_iter().find(|r| r.1)); // "50% of the monthly fee" is no rate
            own.is_none_or(|r| shown.iter().any(|x| x.0 == r.0)) || !mine.iter().any(|m| m.eq_ignore_ascii_case(&says[a..z]))
        })
}

/// "30 minutes" keeps its minutes, also as "30-minute". The model sometimes thinks they are in the placeholder. "2 working days" are more than 2 days.
fn keeps_unit(line: &str, says: &str) -> bool {
    let unit = |s: &str, z: usize| {
        let next = |s: &str| s.trim_start_matches([' ', '-']).chars().take_while(|c| c.is_alphabetic()).collect::<String>();
        let first = next(&s[z..]);
        let working = matches!(first.to_lowercase().as_str(), "working" | "business");
        let word = if working { next(&s[z..].trim_start_matches([' ', '-'])[first.len()..]) } else { first }.to_lowercase();
        ["second", "minute", "hour", "day", "night", "week", "month", "quarter", "year"].into_iter().find(|u| word.strip_prefix(u).is_some_and(|r| r.is_empty() || r == "s")).map(|u| (u, working))
    };
    let known: Vec<(&str, Option<(&str, bool)>)> = written(says).into_iter().map(|(a, z)| (&says[a..z], unit(says, z))).collect();
    written(line).into_iter().all(|(a, z)| {
        let mut same = known.iter().filter(|k| k.0.eq_ignore_ascii_case(&line[a..z])).peekable();
        same.peek().is_none() || same.any(|k| k.1.is_none() || k.1 == unit(line, z))
    })
}

fn ends_or_holds(s: &str, words: &str) -> bool {
    s.match_indices(words).any(|(i, w)| !s[..i].ends_with(char::is_alphanumeric) && !s[i + w.len()..].starts_with(char::is_alphanumeric))
}

/// What a word says about the number next to it: that something changed by so much, and which way. Better and faster are ways of their own:
/// a cost that improved by 15% is not up, and what takes 40% less time is not 40% faster.
fn way(word: &str, behind: bool) -> Option<char> {
    const NOUNS: &[(&str, char)] = &[
        ("more", '+'), ("higher", '+'), ("up", '+'), ("extra", '+'), ("additional", '+'), ("larger", '+'), ("bigger", '+'), ("greater", '+'), ("growth", '+'), ("increase", '+'), ("rise", '+'), ("gain", '+'), ("jump", '+'), ("uplift", '+'), ("expansion", '+'),
        ("less", '-'), ("lower", '-'), ("down", '-'), ("fewer", '-'), ("smaller", '-'), ("cheaper", '-'), ("decrease", '-'), ("decline", '-'), ("fall", '-'), ("drop", '-'), ("cut", '-'), ("reduction", '-'), ("off", '-'), ("saving", '-'), ("savings", '-'), ("discount", '-'), ("discounts", '-'),
        ("better", 'b'), ("improvement", 'b'), ("worse", 'w'), ("faster", 'f'), ("quicker", 'f'), ("slower", 's'),
    ];
    const VERBS: &[(&str, char)] = &[
        ("grow", '+'), ("grew", '+'), ("increas", '+'), ("rises", '+'), ("rose", '+'), ("risen", '+'), ("rising", '+'), ("gain", '+'), ("jump", '+'), ("climb", '+'), ("expand", '+'), ("adds", '+'), ("added", '+'), ("adding", '+'),
        ("decreas", '-'), ("declin", '-'), ("fall", '-'), ("fell", '-'), ("drop", '-'), ("reduc", '-'), ("shr", '-'), ("save", '-'), ("improv", 'b'),
    ];
    NOUNS.iter().find(|n| n.0 == word).or_else(|| VERBS.iter().find(|v| !behind && word.starts_with(v.0))).map(|n| n.1)
}

/// Every amount with the ways it is said to have changed by that much. "Grew 23% to 461k" is a change by 23%, and 461k is where it stands.
fn changes(s: &str) -> Vec<(String, Option<char>)> {
    const HARD: &[&str] = &[
        "to", "from", "than", "and", "or", "but", "if", "for", "with", "that", "which", "into", "in", "on", "per", "by", "as", "a", "the", "over", "after", "each", "every", "under", "above", "below", "between", "who", "while", "during", "because", "so", "via", "when", "until", "compared", "against", "out", "we", "you",
    ];
    const SOFT: &[&str] = &["is", "was", "are", "were", "of", "at", "reached", "hit", "been"];
    let text = s.to_lowercase();
    let words = |t: &str| -> Vec<String> { t.split(|c: char| c.is_whitespace() || c == '-').map(|w| w.trim_matches(['"', '\'', '’', '*']).to_string()).filter(|w| !w.is_empty()).collect() };
    let mark = [',', '.', ';', ':', '(', ')', '!', '?', '–', '—'];
    written(s).into_iter().filter(|&(a, z)| !is_date(&s[a..z])).map(|(a, z)| {
        // Lowercase can have another length, so such a text is searched as it is.
        let t = if text.len() == s.len() { text.as_str() } else { s };
        let near = |t: &str| words(t).into_iter();
        let after: Vec<String> = near(t[z..].split(mark).next().unwrap_or("")).take(3).collect();
        let time = after.first().is_some_and(|w| ["second", "minute", "hour", "day", "night", "week", "month", "quarter", "year"].iter().any(|u| w.starts_with(u)));
        let behind = after.iter().take_while(|w| !HARD.contains(&w.as_str()) && !SOFT.contains(&w.as_str())).find_map(|w| way(w, true));
        let before: Vec<String> = near(t[..a].rsplit(mark).next().unwrap_or("")).rev().take(5).collect();
        let mut found = None;
        for (i, w) in before.iter().enumerate() {
            found = way(w, false).filter(|_| !(time && matches!(w.as_str(), "up" | "down"))); // "down 48 minutes" is an outage
            let next = before.get(i + 1).and_then(|n| way(n, false));
            let small = ["a", "by", "over", "the"].contains(&w.as_str()); // "grew revenue by 12%", "an increase of over 10%"
            if found.is_some() || HARD.contains(&w.as_str()) && !small || SOFT.contains(&w.as_str()) && next.is_none() {
                break;
            }
        }
        (s[a..z].to_lowercase(), behind.or(found))
    }).collect()
}

/// "118% more" or "grow 118%" is false if the fact only says "Net revenue retention is 118%". And "up 40%" is not "40% of". The same for twice and half.
fn keeps_change(line: &str, says: &str) -> bool {
    let (known, (low, own)) = (changes(says), (line.to_lowercase(), says.to_lowercase()));
    let of = |v: &str| known.iter().filter(|k| k.0 == v).map(|k| k.1).collect::<Vec<_>>();
    let times: [&[&str]; 4] = [&["doubl", "twice", "twofold", "2x"], &["tripl", "threefold", "3x"], &["quadrupl", "fourfold", "4x"], &["half", "halv"]];
    let has = |s: &str, stems: &[&str]| s.split(|c: char| !c.is_alphanumeric()).any(|w| stems.iter().any(|t| w.starts_with(t)));
    changes(line).iter().all(|(v, way)| {
        let ways = of(v);
        ways.is_empty() || ways.contains(way) || v.ends_with('%') && own.contains("discount") && (*way == Some('-') || way.is_none() && low.contains("discount")) // "15% off"
    }) && times.iter().all(|t| !has(&low, t) || has(&own, t))
}

/// The condition a fact holds under: "72 hours unless the police ask", "6 years at one reading every ten minutes". Without it the answer says more than the document.
/// An "if" at the start of the fact doesn't count, because then the question was about exactly that case.
fn keeps_condition(line: &str, says: &str) -> bool {
    const MARKS: [&str; 15] = ["capped", "only", "up to", "unless", "except", "excluding", "not counted", "not included", "measured on", "before", "at most", "at one", "with the", "without", "if"];
    let plain = |s: &str| format!(" {} ", s.to_lowercase().split(|c: char| !(c.is_alphanumeric() || c == '-')).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let (shown, own) = (plain(line), plain(says));
    let own = own.strip_prefix(" if ").unwrap_or(&own);
    MARKS.iter().map(|m| format!(" {m} ")).all(|m| !own.contains(&m) || shown.contains(&m))
}

/// Whether a limit is reached is not for the model to say. "From ten sites on, so not yet" once stood there for seventeen sites, and "yes" can be as false.
/// The fact's own sentence names the limit and leaves the rest to them. This holds for every limit: a discount, a minimum order, a notice period.
fn keeps_limit(line: &str, says: &str) -> bool {
    const LIMITS: [&str; 24] = ["at least", "at most", "or more", "or fewer", "or less", "or over", "or above", "and up", "and above", "and more", "more than", "less than", "fewer than", "over", "above", "under", "below", "up to", "from", "minimum", "maximum", "start at", "starts at", "within"];
    const VERDICTS: [&str; 32] = ["yes", "no", "not", "cannot", "yet", "so", "enough", "qualify", "qualifies", "already", "still", "too", "need", "needs", "only", "short", "reach", "reached", "eligible", "start", "starts", "over", "above", "under", "below", "past", "until", "once", "sure", "right", "correct", "unfortunately"];
    let plain = |s: &str| format!(" {} ", s.to_lowercase().replace('’', "'").replace("n't", " not").split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let (shown, own) = (plain(line), plain(says));
    let marks = own.replace(" over the ", " in the "); // "over the last twelve months" is no limit
    let limit = !digits(says).is_empty() && LIMITS.iter().any(|m| marks.contains(&format!(" {m} ")));
    !limit || VERDICTS.iter().map(|v| format!(" {v} ")).all(|v| own.contains(&v) || !shown.contains(&v))
}

/// "You get a service credit" says too little if the fact has "a 10% service credit", and so does "a flat fee" for "a flat fee of $5,000".
/// A line without any number may still answer: "Fenwick Ventures led the last round" needs no amount.
fn keeps_figure(line: &str, says: &str) -> bool {
    let words = |s: &str| -> Vec<String> { s.to_lowercase().split(|c: char| !(c.is_alphanumeric() || c == '-')).filter(|w| !w.is_empty()).map(str::to_string).collect() };
    let shown = words(line);
    !digits(line).is_empty() || written(says).into_iter().filter(|&(a, z)| is_money(&says[a..z])).all(|(a, z)| {
        let after: Vec<String> = words(says[z..].split([',', '.', ';']).next().unwrap_or("")).into_iter().take_while(|w| !matches!(w.as_str(), "of" | "in" | "for" | "per" | "on" | "a" | "and" | "to" | "off" | "each")).take(2).collect();
        let before = words(says[..a].trim_end().strip_suffix(" of").unwrap_or("")).pop();
        !after.iter().chain(&before).any(|w| w.len() > 2 && shown.contains(w))
    })
}

/// What a number is a number of. All of these were on the panel once: "80% of members" for registered members, "revenue" for recurring revenue, "margin" for gross margin,
/// "full-time employees" for equivalents, 71% "after costs" for a gross margin, "$5,000 weeks", "£9.0m in 13%", "thirty or more" for above thirty.
fn keeps_meaning(line: &str, says: &str) -> bool {
    let words = |s: &str| -> Vec<String> { s.to_lowercase().split(|c: char| !(c.is_alphanumeric() || matches!(c, '%' | '-'))).filter(|w| !w.is_empty()).map(str::to_string).collect() };
    let (shown, own) = (words(line), words(says));
    let low = line.to_lowercase();
    let said = says.to_lowercase();
    // The words behind "80% of", without "the" and the like.
    let of = |s: &str, z: usize| -> Vec<String> {
        let rest = s[z..].trim_start().strip_prefix("of ").unwrap_or("").split([',', '.', ';', ':']).next().unwrap_or("");
        words(rest).into_iter().skip_while(|w| matches!(w.as_str(), "the" | "our" | "your" | "their" | "its" | "all")).collect()
    };
    let known = written(says);
    let whole = written(line).into_iter().all(|(a, z)| {
        let v = &line[a..z];
        let mine = of(line, z);
        let part = known.iter().filter(|k| says[k.0..k.1].eq_ignore_ascii_case(v)).any(|k| matches!((&of(says, k.1)[..], mine.first()), ([_, noun, ..], Some(m)) if noun == m));
        let next = words(&line[z..]).into_iter().next().unwrap_or_default();
        let weeks = is_money(v) && !v.ends_with('%') && ["day", "week", "month", "year", "hour", "minute"].iter().any(|u| next.strip_prefix(u).is_some_and(|r| r.is_empty() || r == "s"));
        let inside = v.ends_with('%') && ends_with_word(line[..a].trim_end(), "in") && next != "of" && !ends_with_word(says[..known.iter().find(|k| says[k.0..k.1] == *v).map_or(0, |k| k.0)].trim_end(), "in");
        !part && !weeks && !inside
    });
    // Which revenue, margin or profit it is, unless the word belongs to "net revenue retention".
    let named: [(&str, &[&str]); 4] = [("revenue", &["recurring", "net", "gross", "corporate", "supplier", "deferred"]), ("margin", &["gross", "operating", "net", "ebitda"]), ("profit", &["net", "gross", "operating"]), ("ebitda", &["adjusted"])];
    let exact = named.iter().all(|(what, kinds)| {
        let of = |w: &[String]| -> Vec<bool> { (0..w.len()).filter(|&i| w[i].trim_end_matches('s') == *what && w.get(i + 1).is_none_or(|n| n != "retention")).map(|i| i > 0 && kinds.contains(&w[i - 1].as_str())).collect() };
        let theirs = of(&own);
        theirs.is_empty() || theirs.contains(&false) || !of(&shown).contains(&false)
    });
    // "Ten or more" is a limit of its own, so the document has to have it for the same number.
    let more = |w: &[String]| -> Vec<String> { (1..w.len()).filter(|&i| w[i] == "or" && w.get(i + 1).is_some_and(|n| n == "more")).flat_map(|i| w[i.saturating_sub(2)..i].to_vec()).collect() };
    let (limits, stated) = (more(&shown), more(&own));
    let above = |w: &String| own.windows(2).any(|p| matches!(p[0].as_str(), "above" | "over") && p[1] == *w || p[0] == "than" && p[1] == *w);
    whole && exact
        && !limits.iter().any(|w| above(w) && !stated.contains(w))
        && !(said.contains("full-time equivalent") && low.contains("full-time") && !low.contains("equivalent"))
        && !(said.contains("before tax") && shown.iter().any(|w| w == "profit" || w == "profits") && !low.contains("before tax") && !low.contains("pre-tax"))
        && !(low.contains("after costs") && !said.contains("after costs"))
}

/// "Last year" is the model's own word if the fact doesn't say it, and depends on when it is said.
fn keeps_time(line: &str, says: &str) -> bool {
    let (line, says) = (line.to_lowercase(), says.to_lowercase());
    // "Twelve months back we had 47 people", when 47 is today's number. Two facts with two years are a comparison.
    let compares = written(&says).into_iter().filter(|&(a, z)| is_date(&says[a..z])).count() > 1;
    if !compares && ["ago", "months back", "month back", "years back", "year back", "back then", "at the time", "year earlier", "year before", "months earlier", "used to"].iter().any(|w| ends_or_holds(&line, w) && !says.contains(w)) {
        return false;
    }
    ["last", "this", "next", "past", "previous", "current"].iter().all(|w| ["year", "quarter", "month", "week"].iter().all(|t| {
        let phrase = format!("{w} {t}");
        let whole = *t == "year" && ["last twelve months", "last 12 months", "past twelve months", "past 12 months"].iter().any(|m| says.contains(m));
        !line.contains(&phrase) || says.contains(&phrase) || whole && ["over", "in", "during", "for"].iter().any(|p| line.contains(&format!("{p} the {phrase}")))
    }))
}

/// The one date of a fact, as year and month. None if it has several, or none.
fn when(says: &str) -> Option<(u32, u32)> {
    let mut dates = written(says).into_iter().filter(|&(a, z)| is_date(&says[a..z])).map(|(a, z)| &says[a..z]);
    let (one, more) = (dates.next()?, dates.next());
    let year: Vec<String> = digits(one).into_iter().filter(|n| is_year(n)).collect();
    if more.is_some() || year.len() != 1 {
        return None;
    }
    let quarter = one.find(['Q', 'q']).and_then(|i| one[i + 1..].chars().next()?.to_digit(10)).map(|q| q * 3);
    let month = MONTHS.iter().position(|m| one.split(|c: char| !c.is_alphabetic()).any(|w| w == *m)).map(|i| if i < 12 { i } else { ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|m| MONTHS[i].starts_with(m)).unwrap_or(0) } as u32 + 1);
    Some((year[0].parse().ok()?, month.or(quarter).unwrap_or(0)))
}

/// True for "Gross margin was 64% in Sep 2025." and the same for 2026: only the numbers and the date differ, in the sentence or in the id.
fn same_figure(a: &Fact, b: &Fact) -> bool {
    let bare = |s: &str| {
        let cut = written(s).iter().rev().fold(s.to_string(), |t, &(a, z)| format!("{} {}", &t[..a], &t[z..]));
        // "at the end of 2025" and "in August 2026" are both just when.
        cut.to_lowercase().split_whitespace().filter(|w| !["at", "the", "end", "of", "in", "on", "by"].contains(w)).collect::<Vec<_>>().join(" ")
    };
    let name = |s: &str| s.split('_').filter(|w| !w.chars().all(|c| c.is_ascii_digit()) && !MONTHS.iter().any(|m| m.eq_ignore_ascii_case(w))).collect::<Vec<_>>().join("_");
    bare(&a.says) == bare(&b.says) || name(&a.id) == name(&b.id)
}

/// The later value may not stand where the earlier one belongs: "from $2.6 million to $4.2 million", "$4.2 million, up from $2.6 million". And "up" has to be true.
fn right_way(line: &str, old: &str, new: &str) -> bool {
    let of = |s: &str| written(s).into_iter().map(|(a, z)| s[a..z].to_string()).filter(|v| !is_date(v)).collect::<Vec<_>>();
    let (before, after, lower) = (of(old), of(new), line.to_lowercase());
    let shown: Vec<(usize, usize)> = written(line).into_iter().filter(|&(a, z)| !is_date(&line[a..z])).collect();
    let is = |set: &[String], (a, z): (usize, usize)| set.iter().any(|v| v.eq_ignore_ascii_case(&line[a..z]));
    let [one, two] = shown[..] else { return false };
    let from = |v: (usize, usize)| lower[..v.0].trim_end().ends_with("from");
    let (first, last) = if from(one) { (one, two) } else if from(two) { (two, one) } else { return false };
    if !is(&before, first) || !is(&after, last) {
        return false;
    }
    let size = |(a, z): (usize, usize)| line[a..z].chars().filter(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse::<f64>().ok();
    let kind = |(a, z): (usize, usize)| line[a..z].chars().filter(|c| !c.is_ascii_digit() && !matches!(c, '.' | ',')).collect::<String>().to_lowercase();
    let says = |words: &[&str]| lower.split(|c: char| !c.is_alphanumeric()).any(|w| words.contains(&w));
    let up = says(&["up", "grew", "grown", "rose", "risen", "increased", "improved", "climbed", "gained", "jumped", "doubled", "tripled", "more", "higher", "better"]);
    let down = says(&["down", "fell", "fallen", "dropped", "declined", "decreased", "shrank", "slipped", "cut", "less", "lower", "worse", "halved"]);
    let (Some(x), Some(y)) = (size(first), size(last)) else { return false };
    let same = kind(first) == kind(last);
    (!up || same && y > x) && (!down || same && y < x) && !says(&["doubled", "tripled", "halved"])
}

/// Words that promise, offer or widen something. The person would be held to them, so they count only if the document says them.
fn promises(s: &str) -> Vec<&'static str> {
    const STEMS: [&str; 17] = ["includ", "guarant", "promis", "ensur", "unlimited", "always", "never", "free", "waive", "offer", "send", "commit", "negotia", "refund", "exclusiv", "sign", "throw"];
    let words = s.to_lowercase();
    let words: Vec<&str> = words.split(|c: char| !c.is_alphanumeric()).collect();
    STEMS.into_iter().filter(|p| words.iter().any(|w| if matches!(*p, "free" | "sign") { w == p } else { w.starts_with(p) })).collect()
}

/// When the files have no answer, the line may only say that it will be checked. "I'll send it over" would be a promise.
fn only_checks(line: &str) -> bool {
    let lower = line.to_lowercase().replace('’', "'");
    let Some(rest) = ["i'll check", "i will check", "let me check", "let me confirm"].iter().find_map(|w| lower.strip_prefix(w)) else { return false };
    let rest = rest.trim_end_matches(['.', ' ']);
    let what = rest.strip_suffix("and get back to you").unwrap_or(rest);
    promises(what).iter().all(|p| *p == "includ") && !what.contains([',', ';', '.', '!']) && ![" i ", " we'll ", " we will ", " i'll "].iter().any(|w| what.contains(w)) && line.split_whitespace().count() <= 14
}

/// The last check before something is shown: every number in it is in the fact exactly like that, and no amount gets the year of another one.
fn faithful(line: &str, says: &str) -> bool {
    let has = |v: &str| written(says).iter().any(|&(a, z)| says[a..z].eq_ignore_ascii_case(v));
    let mine: Vec<&str> = written(line).into_iter().map(|(a, z)| &line[a..z]).collect();
    let (own, shown) = (owners(says), owners(line));
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    mine.iter().all(|v| has(v))
        && keeps_rate(line, says)
        && keeps_unit(line, says)
        && keeps_time(line, says)
        && keeps_change(line, says)
        && keeps_meaning(line, says)
        // "461k in 2025": in the fact the year belongs to another amount, or the amount to another year.
        && shown.iter().all(|(year, amount)| {
            let fits = own.iter().any(|(y, a)| same(y, year) && same(a, amount));
            fits || !own.iter().any(|(y, a)| same(y, year) || same(a, amount))
        })
        // A year that belongs to an amount isn't shown without it.
        && mine.iter().all(|v| {
            let mut of = own.iter().filter(|(y, _)| same(y, v)).peekable();
            of.peek().is_none() || !mine.iter().any(|m| !is_date(m)) || of.any(|(_, a)| mine.iter().any(|m| same(m, a)))
        })
}

/// Only in capitals: "gives us 21 months" is no currency.
const CODES: [&str; 14] = ["US", "USD", "EUR", "GBP", "CHF", "INR", "JPY", "AUD", "CAD", "SEK", "NOK", "DKK", "SGD", "AED"];

/// True for the digits of a name in capitals: SOC 2, ISO 27001, AES-256, TLS 1.3. An amount is none: USD 5, ARR 4.2m, CAGR 12%.
fn in_name(s: &str, at: usize) -> bool {
    let before = s[..at].strip_suffix([' ', '-']).unwrap_or(&s[..at]);
    let word = before.rsplit(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
    let after = s[at..].trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ','));
    let size = after.starts_with('%') || ["m", "k", "bn", "mn"].iter().any(|u| after.get(..u.len()).is_some_and(|r| r.eq_ignore_ascii_case(u)) && !after[u.len()..].starts_with(char::is_alphanumeric));
    word.len() >= 2 && word.chars().take(2).all(|c| c.is_ascii_uppercase()) && !CODES.contains(&word) && !size
}

/// Two documents can use the same id. The second one gets a number, and doing this twice changes nothing.
pub fn unique(mut facts: Vec<Fact>) -> Vec<Fact> {
    let mut taken = HashSet::new();
    for fact in &mut facts {
        let (base, mut n) = (fact.id.clone(), 1);
        while !taken.insert(fact.id.clone()) {
            n += 1;
            fact.id = format!("{base}_{n}");
        }
    }
    facts
}

/// All facts for one meeting, ready to send with every question.
pub struct Sheet {
    facts: HashMap<String, Fact>,
    values: HashMap<String, String>,
    pub text: String,
}

impl Sheet {
    pub fn new(mut facts: Vec<Fact>) -> Self {
        facts = unique(facts);
        let (mut values, mut lines) = (HashMap::new(), vec![]);
        for fact in &facts {
            let (mut line, mut from) = (format!("[{}] ", fact.id), 0);
            for (k, (a, z)) in written(&fact.says).into_iter().enumerate() {
                let key = format!("{}.{}", fact.id, k + 1);
                line += &format!("{}{{{key}={}}}", &fact.says[from..a], &fact.says[a..z]);
                values.insert(key, fact.says[a..z].to_string());
                from = z;
            }
            line += &fact.says[from..];
            if let Some(asked) = &fact.asked {
                line += &format!(" (asked as: {asked})");
            }
            lines.push(line);
        }
        Self { facts: facts.into_iter().map(|f| (f.id.clone(), f)).collect(), values, text: lines.join("\n") }
    }

    /// Puts the numbers into a line. None if it uses a number that doesn't belong to this fact.
    fn fill(&self, ids: &[&str], line: &str) -> Option<String> {
        let (mut shown, mut typed, mut rest) = (String::new(), String::new(), line);
        while let Some(open) = rest.find('{') {
            let close = open + rest[open..].find('}')?;
            let key = rest[open + 1..close].split('=').next()?.trim();
            if !ids.contains(&key.rsplit_once('.')?.0) {
                return None;
            }
            shown += &rest[..open];
            typed += &rest[..open];
            typed.push(' ');
            let value = self.values.get(key)?;
            rest = &rest[close + 1..];
            // The model sometimes writes a part of the value too: "${arr.1}", "about {users.1}", "{arr.1}m", "{arr.1} million".
            let first = value.find(|c: char| c.is_ascii_digit()).unwrap_or(0);
            let unit = value.rfind(|c: char| c.is_ascii_digit()).map_or("", |i| &value[i + 1..]);
            let sign = value[..first].trim();
            if !sign.is_empty() && shown.trim_end().to_lowercase().ends_with(&sign.to_lowercase()) {
                shown.truncate(shown.trim_end().len() - sign.len());
            } else if let Some(word) = ["about", "around", "roughly", "approximately"].iter().find(|w| shown.ends_with(' ') && ends_with_word(shown.trim_end(), w)) {
                shown.truncate(shown.trim_end().len() - word.len()); // the document is exact here, so the answer is too
            }
            if let Some(after) = rest.strip_prefix(unit).filter(|r| !unit.is_empty() && !r.starts_with(char::is_alphanumeric)) {
                rest = after;
            }
            if shown.is_empty() {
                shown.extend(value.chars().next().into_iter().flat_map(char::to_uppercase)); // "More than 40 people"
                shown += value.chars().next().map_or("", |c| &value[c.len_utf8()..]);
            } else {
                shown += value;
            }
        }
        shown += rest;
        typed += rest;
        // Digits the model typed itself are fine only inside a name the fact uses, such as SOC 2.
        let says = &ids.iter().map(|i| Some(self.facts.get(*i)?.says.as_str())).collect::<Option<Vec<_>>>()?.join(" ");
        let slots = written(says);
        let names: Vec<String> = digits(&slots.iter().rev().fold(says.clone(), |s, &(a, z)| format!("{} {}", &s[..a], &s[z..])));
        (self.is_speech(&shown) && digits(&typed).iter().all(|n| names.contains(n)) && faithful(&shown, says) && keeps_limit(&shown, says) && (ids.len() > 1 || keeps_condition(&shown, says) && keeps_figure(&shown, says)) && promises(&shown).iter().all(|p| promises(says).contains(p))).then_some(shown)
    }

    /// Turns the model's reply into something safe to show.
    /// If its line fails the check, the fact's own sentence is shown, because that one was checked against the document.
    pub fn read(&self, reply: &str) -> Reply {
        const HOLD: &str = "I'll check that and get back to you.";
        let lines: Vec<&str> = reply.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let ids = |l: &str| l.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
        let known = |ids: &[String]| ids.len() <= 2 && !ids.is_empty() && ids.iter().all(|i| self.facts.contains_key(i));
        let none = |ids: &[String]| matches!(ids, [one] if one.eq_ignore_ascii_case("none"));
        let first = ids(lines.first().unwrap_or(&""));
        if matches!(&first[..], [one] if one.eq_ignore_ascii_case("skip")) {
            return Reply::Skip;
        }
        // One thing: the ids and the line that belongs to them.
        let one = |at: usize| {
            let (ids, line) = (ids(lines.get(at)?), lines.get(at + 1).unwrap_or(&"").trim_matches('"'));
            if known(&ids) {
                return Some(self.answer(&ids, line));
            }
            let safe = only_checks(line) && !line.contains('{') && digits(line).is_empty();
            none(&ids).then(|| Also { id: "NONE".into(), line: if safe { line } else { HOLD }.into(), source: String::new() })
        };
        let Some(mut main) = one(0) else { return Reply::None { line: HOLD.into() } };
        // Two facts that aren't one figure at two dates: each with its own sentence.
        let second = first.get(1).filter(|_| known(&first) && !main.id.contains('&')).map(|i| self.answer(std::slice::from_ref(i), ""));
        let mut also = one(2).or(second).filter(|b| b.id != main.id && b.line != main.line && b.line != HOLD);
        if main.source.is_empty() {
            // What the files do say comes first.
            let Some(found) = also.take_if(|b| !b.source.is_empty()) else { return Reply::None { line: main.line } };
            also = Some(std::mem::replace(&mut main, found)).filter(|b| b.line != HOLD);
        }
        let fact = main.id.split('&').filter_map(|i| Some(self.facts.get(i)?.says.as_str())).collect::<Vec<_>>().join(" ");
        Reply::Answer { id: main.id, line: main.line, source: main.source, fact, also }
    }

    /// Something to say, and nothing from the format: no NONE or SKIP, no id, no rest of a placeholder. The model once wrote an id and then "NONE" as its line.
    fn is_speech(&self, line: &str) -> bool {
        let bare = line.trim_matches(|c: char| !c.is_alphanumeric());
        !line.contains(['{', '}', '[', ']', '|', '`'])
            && !line.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "NONE" | "SKIP"))
            && !matches!(bare.to_lowercase().as_str(), "" | "none" | "skip" | "n/a")
            && !self.facts.keys().any(|id| bare == id || id.contains('_') && line.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == id))
    }

    /// `read`, and then the quantity they named is held against the prices. `before` is what they asked just before, for "And what would that cost us?".
    pub fn read_for(&self, said: &str, before: &str, reply: &str) -> Reply {
        let asked = said;
        let said = tiers::meant(said, before);
        let all: Vec<&Fact> = self.facts.values().collect();
        let own = |f: &Fact| Also { id: f.id.clone(), line: f.says.clone(), source: f.source() };
        let (id, line, source, fact, also) = match self.read(reply) {
            Reply::Answer { id, line, source, fact, also } => (id, line, source, fact, also),
            Reply::None { line } => {
                // "What comes off for forty?" is settled if one discount in the files is for forty.
                let Some(f) = tiers::asks_discount(said).then(|| tiers::discount(said, None, &all)).flatten() else { return Reply::None { line } };
                return Reply::Answer { id: f.id.clone(), line: f.says.clone(), source: f.source(), fact: f.says.clone(), also: None };
            }
            Reply::Skip => return Reply::Skip,
        };
        let settle = |a: Also| match self.facts.get(&a.id).map(|f| tiers::fit(said, f, &a.line, &all)) {
            Some(tiers::Fit::Rather(right)) => right.into_iter().map(own).collect(),
            Some(tiers::Fit::Beside(one)) => vec![a, own(one)],
            _ => vec![a],
        };
        let was = id.clone();
        let mut parts = settle(Also { id, line, source });
        parts.extend(also.into_iter().flat_map(settle));
        // The list price alone is too much if their number earns a discount.
        if let [only] = &parts[..] && let Some(f) = self.facts.get(&only.id).and_then(|f| tiers::discount(said, Some(f), &all)) {
            parts.push(own(f));
        }
        // Two facts can differ only by the case they hold for. The line says which case it is. Whether they named theirs can't be told from the words
        // ("on a Saturday", "month by month"), so the other case is never added here.
        for p in &mut parts {
            if let Some(f) = self.facts.get(&p.id).filter(|f| cases::half(asked, f, &p.line, &all)) {
                p.line = f.says.clone();
            }
        }
        let mut seen = HashSet::new();
        parts.retain(|p| seen.insert(p.id.clone()));
        let mut parts = parts.into_iter();
        let Some(main) = parts.next() else { return Reply::Skip }; // never empty
        let fact = if main.id == was { fact } else { self.facts.get(&main.id).map(|f| f.says.clone()).unwrap_or_default() };
        Reply::Answer { id: main.id, line: main.line, source: main.source, fact, also: parts.next() }
    }

    /// One fact with its line, or two that give the same figure at two dates, the earlier one first.
    fn answer(&self, ids: &[String], line: &str) -> Also {
        let fact = &self.facts[&ids[0]];
        let own = |f: &Fact| Also { id: f.id.clone(), line: f.says.clone(), source: f.source() };
        let Some(other) = ids.get(1).map(|i| &self.facts[i]).filter(|o| o.id != fact.id) else {
            return Also { line: Some(line).filter(|l| !l.is_empty()).and_then(|l| self.fill(&[&fact.id], l)).unwrap_or_else(|| fact.says.clone()), ..own(fact) };
        };
        let (Some(a), Some(b)) = (when(&fact.says), when(&other.says)) else { return own(fact) };
        if a == b || !same_figure(fact, other) {
            return own(fact);
        }
        let (old, new) = if a < b { (fact, other) } else { (other, fact) };
        let source = if old.source() == new.source() { new.source() } else { format!("{}, {}", old.source(), new.source()) };
        let both = |line: String| Also { id: format!("{}&{}", old.id, new.id), line, source: source.clone() };
        match self.fill(&[&old.id, &new.id], line).filter(|l| right_way(l, &old.says, &new.says)) {
            Some(line) => both(line),
            None => both(format!("{} {}", old.says, new.says)),
        }
    }

    /// The longer answer: one "fact id | point" per line, or "[fact id] point", which the model also writes.
    /// A point that fails the check is replaced by the fact's own sentence, as in `read`, unless that is too long to talk from.
    pub fn read_points(&self, reply: &str) -> Vec<Point> {
        const LONG: usize = 14; // words
        let mut points: Vec<Point> = vec![];
        for l in reply.lines() {
            let l = l.trim().trim_start_matches("- ");
            let Some((id, point)) = l.split_once('|').or_else(|| l.strip_prefix('[')?.split_once(']')) else { continue };
            let id = id.trim().trim_matches(['[', ']']);
            let Some(fact) = self.facts.get(id) else { continue };
            let own = || Some(fact.says.clone()).filter(|s| s.split_whitespace().count() <= LONG);
            let Some(text) = self.fill(&[id], point.trim()).or_else(own) else { continue };
            if !points.iter().any(|p| p.text == text) {
                points.push(Point { id: id.into(), text, source: fact.source() });
            }
        }
        points
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_that_a_pdf_breaks_at_its_hyphen_is_still_found() {
        let of = |s: &str| whole_words(&plain(s));
        assert_eq!(of("2,200 new-\nto-bank customers"), "2,200 new-to-bank customers");
        assert_eq!(of("mass- affluent, multi- \nyear"), of("mass-affluent, multi-year"));
        // A range over a line break, a dash between two words and a minus sign stay as they are.
        assert_eq!([of("10-\n20 days"), of("price - not included"), of("- 5% off")], ["10- 20 days", "price - not included", "- 5% off"]);
        let document = [Part { place: String::new(), text: "It brought over 2,200 new-\nto-bank customers.".into() }];
        let line = |n: &str| format!(r#"{{"id":"new","says":"It brought over {n} new-to-bank customers.","quote":"over {n} new-to-bank customers"}}"#);
        assert_eq!((read_facts(&line("2,200"), "a.pdf", &document).0.len(), read_facts(&line("2,300"), "a.pdf", &document).0.len()), (1, 0));
    }

    fn fact(id: &str, says: &str) -> Fact {
        Fact { id: id.into(), says: says.into(), quote: says.into(), file: "deck.md".into(), place: String::new(), asked: None }
    }

    fn sheet() -> Sheet {
        Sheet::new(vec![
            fact("runway", "Cash of $3.9 million gives 21 months of runway."),
            fact("outage", "The last outage was on 14 May 2026 and lasted 48 minutes."),
            fact("soc2", "The SOC 2 Type II audit was completed in June 2026."),
        ])
    }

    #[test]
    fn a_number_keeps_everything_that_belongs_to_it() {
        let parts = |s: &str| written(s).into_iter().map(|(a, z)| s[a..z].to_string()).collect::<Vec<_>>();
        // Right behind it, or with a space.
        for v in ["£69.7m", "£69.7M", "461k", "461K", "$3bn", "$3b", "4.2mn", "1tn", "3x", "2pp", "30bps", "50+", "12%", "80%+", "1.6m+", "$25/month", "$25/user/month", "30GB", "200ms", "24h", "3.3p", "£65.7 m", "4.2 mn", "3 bn", "€1.2 Mio", "$3.9 million", "15 percent", "17.6 £'m", "$3 million+"] {
            assert_eq!(parts(&format!("It was {v} in all.")), [v]);
            assert_eq!(parts(&format!("It was {v}.")), [v]);
        }
        // Before it.
        for v in ["-5%", "−5%", "-£4m", "£-4m", "+6%", "(4.2)", "£(2.5)m", "(£2.5m)", "<1%", "< 1%", ">99.9%", "~40", "c.£65m", "c. £65m", "approx. 40", "up to $4 million", "about 40", "more than 65,000", "just over 40", "USD 5 million", "US$5m", "≥3"] {
            let v = v.strip_prefix("just ").unwrap_or(v);
            assert_eq!(parts(&format!("It was {v} in all.")), [v]);
        }
        // Ranges and pairs are one value.
        for v in ["£65m–£70m", "£65–70m", "10-12", "2021 – 2024", "2026-05-14", "24/7", "140/90mmHg", "2025/26", "37% / 30%", "-4% / -6%", "10 to 12", "$4 to $5 million", "15% to 25%", "between 5 and 7", "2021 to 2024", "Q4'26", "Q4"] {
            assert_eq!(parts(&format!("It was {v} in all.")), [v]);
        }
        // Everything else stays apart.
        assert_eq!(parts("Active Members grew 23% to 461k in 2026, compared with 375k in 2025."), ["23%", "461k", "2026", "375k", "2025"]);
        assert_eq!(parts("Net Revenue was £69.7m (2025: £65.7m)."), ["£69.7m", "2025", "£65.7m"]);
        assert_eq!(parts("SOC 2 in June 2026, a 21-month runway, TLS 1.3, up 6% over 2025, saved over 10 years."), ["June 2026", "21", "6%", "2025", "10"]);
        for change in ["It went from 10 to 12 weeks.", "It rose 10 to 12.", "It is up 10 to 12.", "It took 12 to 10.", "We have 5 and 7."] {
            assert_eq!(parts(change).len(), 2, "{change}");
        }
        assert_eq!(parts("Sales in 1H26 rose, ARR 4.2m, CAGR 12% (in 2025)."), ["1H26", "4.2m", "12%", "2025"]);
    }

    #[test]
    fn a_table_number_without_its_unit_is_no_fact() {
        let page = "£m 2026 2025\nnet revenue 69.7 65.7\nloss (2.5) (1.1)\nmaterial contracts 32 31\nemployees 1,128 1,188";
        let missing = |says: &str| unit_missing(says, page);
        assert_eq!(missing("Net revenue was 69.7 in 2026."), Some("69.7".into()));
        assert_eq!(missing("The loss was (2.5) in 2026."), Some("(2.5)".into()));
        for good in ["Net revenue was £69.7m in 2026.", "Net revenue was £69.7 million.", "Material contracts were 32 in 2026.", "There were 1,128 employees.", "The average was 1.5 days in 2026.", "Growth was 6.1% in 2026."] {
            assert_eq!(missing(good), None, "{good}");
        }
        assert_eq!(unit_missing("The score was 4.6 in 2026.", "average score 4.6, 2026. costs £4m."), None, "an amount in the text is no heading");
        assert_eq!(unit_missing("Sales were 4,200 in 2026.", "(in thousands) sales 4,200"), Some("4,200".into()));
    }

    #[test]
    fn an_answer_never_loses_or_doubles_a_unit() {
        let s = Sheet::new(vec![
            fact("members", "Active Members grew to 461k in 2026."),
            fact("revenue", "Net Revenue was £69.7m."),
            fact("cash", "We have $3.9 million in cash."),
            fact("clients", "Ten serves 50+ clients."),
            fact("tests", "They carry out more than 65,000 tests per year."),
            fact("change", "Working capital changed by £(2.5)m."),
            fact("team", "We are 21 people."),
            fact("reply", "Questions are answered within 2 working days."),
        ]);
        assert!(s.text.contains("{members.1=461k} in") && s.text.contains("{tests.1=more than 65,000} tests"), "{}", s.text);
        for (reply, want) in [
            ("members\nWe have {members.1} active members.", "We have 461k active members."),
            ("members\nWe have {members.1}k active members.", "We have 461k active members."),
            ("revenue\nNet revenue was {revenue.1}.", "Net revenue was £69.7m."),
            ("revenue\nNet revenue was £{revenue.1}m.", "Net revenue was £69.7m."),
            ("cash\nWe have {cash.1} million.", "We have $3.9 million."),
            ("clients\nWe serve {clients.1} clients.", "We serve 50+ clients."),
            ("tests\nThey do {tests.1} tests a year.", "They do more than 65,000 tests a year."),
            ("tests\nThey do more than {tests.1} tests a year.", "They do more than 65,000 tests a year."),
            ("tests\n{tests.1} tests per year.", "More than 65,000 tests per year."),
            ("change\nIt changed by {change.1}.", "It changed by £(2.5)m."),
            // The model adds something that isn't in the fact, so the fact itself is shown.
            ("reply\nWe answer within {reply.1}.", "Questions are answered within 2 working days."),
            ("reply\nWe answer within {reply.1} days.", "Questions are answered within 2 working days."),
            ("reply\nWe answer within {reply.1} business days.", "We answer within 2 business days."),
            ("team\nWe are {team.1}k people.", "We are 21 people."),
            ("team\nWe are {team.1} million people.", "We are 21 people."),
            ("team\nWe are over {team.1} people.", "We are 21 people."),
            ("team\nWe are -{team.1} people.", "We are 21 people."),
            ("revenue\nNet revenue was {revenue.1} million.", "Net Revenue was £69.7m."),
            ("members\nWe have 461k members.", "Active Members grew to 461k in 2026."),
        ] {
            assert_eq!(line(s.read(reply)), want, "{reply}");
        }
    }

    #[test]
    fn a_share_never_becomes_a_change() {
        let nrr = "Net revenue retention is 118%.";
        for line in ["Existing customers spend 118% more.", "Existing customers grow 118% on their own.", "Existing customers grow by 118%.", "Existing customers grow at 118% net retention.", "We see 118% net growth.", "Existing customers grow revenue by 118%.",
            "Revenue is up 118%.", "That's 118% higher.", "Existing customers grew their spend 118%.", "Spend has more than doubled, to 118%.", "They pay twice as much, 118%."] {
            assert!(!keeps_change(line, nrr), "{line}");
        }
        for line in ["Net retention is 118%.", "Existing customers grow to 118% of their spend.", "Existing customers grow, net revenue retention is 118%.", "We keep 118% of revenue from existing customers."] {
            assert!(keeps_change(line, nrr), "{line}");
        }
        let grew = "Active Members grew 23% to 461k in 2026, compared with 375k in 2025.";
        for line in ["Active members are up 23%.", "We have 23% more active members.", "Active members grew by 23% to 461k.", "We have 461k active members.", "Member growth was 23%.", "We're at 461k, up from 375k."] {
            assert!(keeps_change(line, grew), "{line}");
        }
        for line in ["Active members are down 23%.", "23% of members are active.", "Active members grew 461k.", "We have 461k more members.", "Active members doubled to 461k."] {
            assert!(!keeps_change(line, grew), "{line}");
        }
        let discount = "Volume discounts start at 15% for ten or more warehouses and reach 25% above thirty.";
        assert!(["You get 15% off for ten or more warehouses.", "Above thirty warehouses, the discount is 25%.", "15% less from ten warehouses."].iter().all(|l| keeps_change(l, discount)));
        assert!(!keeps_change("You pay 15% more for ten or more warehouses.", discount));
        assert!(keeps_change("We were down 48 minutes on 14 May 2026.", "The last major outage was on 14 May 2026 and lasted 48 minutes."));
        assert!(!keeps_change("Service is 40% faster.", "Repair time was reduced by 40%.") && keeps_change("Repair time is down 40%.", "Repair time was reduced by 40%."));
        assert!(!keeps_change("Express is 30% of the price.", "Express delivery adds 30% to the price.") && keeps_change("Express costs 30% more.", "Express delivery adds 30% to the price."));
        assert!(keeps_change("Revenue doubled to £4m.", "Revenue was twice that of 2024, £4m."));
        // On the panel stands the document's own sentence then.
        let s = Sheet::new(vec![fact("nrr", nrr)]);
        assert_eq!(line(s.read("nrr\nExisting customers spend {nrr.1} more.")), nrr);
    }

    #[test]
    fn a_number_stays_a_number_of_the_same_thing() {
        let arr = "Annual recurring revenue was $2.6 million in Sep 2025.";
        let pilot = "A pilot covers one warehouse for eight weeks at a flat fee of $5,000, credited against the first year.";
        let discount = "Volume discounts start at 15% for ten or more warehouses and reach 25% above thirty.";
        let fits = [("Recurring revenue was $2.6 million.", arr), ("ARR was $2.6 million.", arr), ("The top five are 34% of recurring revenue.", "The top five customers together are 34% of recurring revenue."),
            ("You get 10%, capped at 50% of the monthly fee.", "Customers get a 10% service credit, capped at 50% of the monthly fee."), ("80% of registered members shared 12 preferences.", "80% of registered members shared an average of 12 preferences."),
            ("61% of members said so.", "61% of members surveyed said so."), ("Existing customers grow to 118% of their revenue.", "Net revenue retention is 118%."), ("We keep 71% of revenue.", "Gross margin was 71%."), ("Our gross margin is 71%.", "Gross margin was 71%."), ("Profit before tax was £3.4m.", "Profit before tax was £3.4m in 2026."), ("Net profit went to £2.1m.", "Net profit was £2.1m in 2025."),
            ("The margin was 22.2%.", "The margin was 22.2% in 2025."),
            ("A pilot is $5,000 for eight weeks.", pilot), ("You get 15% for ten or more warehouses.", discount), ("Above thirty warehouses, it's 25%.", discount), ("For ten or more, it's £265 a month.", "For ten chairs or more the rate drops to £265 a month."),
            ("We have 1,128 full-time equivalents.", "There were 1,128 full-time equivalent employees."), ("It happens in 13% of cases.", "13% of cases are affected.")];
        fits.iter().for_each(|(line, says)| assert!(keeps_meaning(line, says), "{line}"));
        let wrong = [("Revenue was $2.6 million in Sep 2025.", arr), ("The top five are 34% of revenue.", "The top five customers together are 34% of recurring revenue."), ("Revenue was £69.7m.", "Net Revenue was £69.7m in 2026."), ("Our margin is 71%.", "Gross margin was 71%."), ("Margins rose to 23.1%.", "Adjusted EBITDA margin rose to 23.1%."),
            ("Profit went to £2.1m.", "Net profit was £2.1m in 2025."), ("We made a profit of £3.4m.", "Profit before tax was £3.4m in 2026."), ("EBITDA was £16.1m.", "Adjusted EBITDA was £16.1m."),
            ("It's capped at 50% of the fee.", "It is capped at 50% of the monthly fee."), ("80% of members shared 12 preferences.", "80% of registered members shared an average of 12 preferences."), ("We keep 71% after costs.", "Gross margin was 71%."),
            ("The pilot runs for $5,000 weeks.", pilot), ("For thirty or more warehouses, the discount is 25%.", discount), ("We have 1,128 full-time employees.", "There were 1,128 full-time equivalent employees."),
            ("Supplier revenue was £9.0m in 13%.", "Supplier revenue was £9.0m, representing 13% of Net Revenue.")];
        wrong.iter().for_each(|(line, says)| assert!(!keeps_meaning(line, says), "{line}"));
    }

    #[test]
    fn a_number_without_its_label_is_no_fact() {
        for (says, quote) in [
            ("Very high value members numbered 461 in 2026.", "461"),
            ("Very high value members numbered 461 in 26.", "461"),
            ("High value members numbered 22 in 26.", "22  23  24  25  26"),
            ("Members were 2,057 in 2024.", "2,095 2,057 2,129"),
            ("Supplier revenue was £46.8m in 2026.", "46.8"),
            ("There were 461 members.", "461"),
            ("Depots were 14 in 2024.", "2025 | 14"),
        ] {
            assert!(!labelled(says, quote), "{says}");
        }
        for (says, quote) in [
            ("Net revenue was £65.7m in 2025.", "(2025: £65.7m)"),
            ("Net revenue was £69.7m, up 6.1% from £65.7m in 2025.", "£69.7m\n 6.1%\n(2025: £65.7m)"),
            ("Depots were 14 in 2025.", "2025 | 14"),
            ("Depots were 14 in 2025.", "2025: 14"),
            ("It was 37 in the first quarter of 2026.", "Q1: 37"),
            ("A bag costs €34.", "€34"),
            ("In England in 2011, 31.00% of men had it.", "Hypertensive | 31.00%"),
        ] {
            assert!(labelled(says, quote), "{says}");
        }
    }

    #[test]
    fn a_fact_never_talks_about_the_file() {
        let doc = [Part { place: String::new(), text: "- No **free** trial.\nThe document fee is $20.".into() }];
        let reply = r#"{"id":"trial","says":"The document states that there is no free trial.","quote":"- No **free** trial."}
{"id":"fee","says":"The document fee is $20.","quote":"The document fee is $20."}"#;
        let (kept, _) = read_facts(reply, "a.txt", &doc);
        assert_eq!(kept.iter().map(|f| f.says.as_str()).collect::<Vec<_>>(), ["No free trial.", "The document fee is $20."]);
    }

    #[test]
    fn nothing_of_the_format_is_ever_shown() {
        let s = Sheet::new(vec![fact("runway", "Runway is 21 months."), fact("net_burn", "Net burn is $185,000 per month.")]);
        for bad in ["NONE", "none", "None.", "\"NONE\"", "SKIP", "Skip.", "runway", "net_burn", "See net_burn.", "[runway] It is fine.", "Runway is {runway.1", "Runway is runway.1}", "NONE, runway is fine.", "{runway.9}", "`NONE`", "|", "-"] {
            match s.read(&format!("runway\n{bad}")) {
                Reply::Answer { line, .. } => assert_eq!(line, "Runway is 21 months.", "{bad}"),
                r => panic!("{bad}: {r:?}"),
            }
            match s.read(&format!("runway\nRunway is {{runway.1}} months.\nnet_burn\n{bad}")) {
                Reply::Answer { line, also: Some(b), .. } => assert_eq!((line.as_str(), b.line.as_str()), ("Runway is 21 months.", "Net burn is $185,000 per month."), "{bad}"),
                r => panic!("{bad}: {r:?}"),
            }
            for p in s.read_points(&format!("runway | {bad}\nnet_burn | {bad}")) {
                assert!(["Runway is 21 months.", "Net burn is $185,000 per month."].contains(&p.text.as_str()), "{bad}: {}", p.text);
            }
            for r in [format!("NONE\n{bad}"), bad.to_string()] {
                match s.read(&r) {
                    Reply::None { line } => assert_eq!(line, "I'll check that and get back to you.", "{r}"),
                    Reply::Answer { line, .. } => assert!(["Runway is 21 months.", "Net burn is $185,000 per month."].contains(&line.as_str()), "{r}: {line}"),
                    Reply::Skip => {}
                }
            }
        }
        assert!(s.is_speech("None of it is spent yet.") && s.is_speech("Runway is 21 months."));
    }

    #[test]
    fn no_line_judges_whether_a_limit_is_reached() {
        for (says, line) in [
            ("Contracts for ten or more sites get 5% off.", "5% off from ten sites, so not yet."),
            ("Contracts for ten or more sites get 5% off.", "That starts at ten sites."),
            ("Contracts for ten or more sites get 5% off.", "Yes, you get 5% off."),
            ("Contracts for ten or more sites get 5% off.", "You'd need ten sites for the 5%."),
            ("Clients who order more than 500 pages get 8% back.", "That isn’t enough for the 8%."),
            ("The minimum order is 20 boxes.", "No, that's below 20 boxes."),
            ("Cancelling takes a notice of at least 60 days.", "You're already past the 60 days."),
            ("Delivery is free from 30 crates on.", "Free, you're over 30 crates."),
            ("Urgent issues are answered within 4 hours.", "Yes, within 4 hours."),
        ] {
            assert!(!keeps_limit(line, says), "{line}");
        }
        for (says, line) in [
            ("Contracts for ten or more sites get 5% off.", "5% off for ten or more sites."),
            ("Renting at least four smoke machines takes 20% off.", "20% off from four machines."),
            ("Over 20 machines it is $74, but not for the first month.", "It's $74 over 20 machines, not for the first month."),
            ("Churn was 6.5% in 2025.", "No, it was 6.5%."),
            ("Logo churn over the last twelve months was 6.5%.", "No, logo churn was 6.5%."),
        ] {
            assert!(keeps_limit(line, says), "{line}");
        }
        let s = Sheet::new(vec![fact("off", "Contracts for ten or more sites get 5% off.")]);
        match s.read_for("Four sites now and thirteen more, so seventeen. What comes off?", "", "off\n{off.1} from ten sites, so not yet.") {
            Reply::Answer { line, .. } => assert_eq!(line, "Contracts for ten or more sites get 5% off."),
            r => panic!("{r:?}"),
        }
    }

    #[test]
    fn an_answer_names_the_figure_of_what_it_names() {
        let credit = "Below the commitment, customers get a 10% service credit for each full hour of downtime, capped at 50% of the monthly fee.";
        assert!(!keeps_figure("You get a service credit for each full hour down.", credit));
        assert!(keeps_figure("You get a 10% service credit.", credit) && !keeps_condition("You get a 10% service credit.", credit));
        let pilot = "A pilot covers one warehouse for eight weeks at a flat fee of $5,000, credited against the first year.";
        assert!(!keeps_figure("A pilot is one warehouse for eight weeks at a flat fee.", pilot) && keeps_figure("The pilot covers one warehouse for eight weeks.", pilot));
        assert!(keeps_figure("Fenwick Ventures led the last round.", "The most recent round was a $7 million Series A in March 2025 led by Fenwick Ventures."));
        assert!(keeps_figure("Yes, that is included.", "Support is included and answered within 30 minutes."));
    }

    #[test]
    fn an_answer_names_its_case_and_never_adds_the_other() {
        let s = Sheet::new(vec![
            fact("organic_belgium", "The share of organic food in Belgium was 44% last year."),
            fact("organic_netherlands", "The share of organic food in the Netherlands was 71% last year."),
        ]);
        let ask = |said: &str| match s.read_for(said, "", "organic_belgium\nIt was {organic_belgium.1} last year.") { Reply::Answer { line, also, .. } => (line, also.map(|a| a.line)), _ => Default::default() };
        assert_eq!(ask("How much of it is organic?"), ("The share of organic food in Belgium was 44% last year.".into(), None));
        assert_eq!(ask("How much of it is organic in Belgium?"), ("It was 44% last year.".into(), None));
    }

    #[test]
    fn an_answer_keeps_the_condition_of_its_fact() {
        let s = Sheet::new(vec![
            fact("battery", "The sensor's battery lasts 6 years at one reading every ten minutes."),
            fact("pictures", "Pictures are deleted after 72 hours unless the police ask for them."),
            fact("parts", "Spare parts are kept for up to 15 years, but only for our own lifts."),
            fact("month", "The clinic pays nothing for that month if the repair takes longer than 5 days."),
            fact("network", "If the network fails, faults are sent within 2 days."),
        ]);
        let line = |r: &str| match s.read(r) { Reply::Answer { line, .. } => line, _ => String::new() };
        assert_eq!(line("battery\nThe battery lasts {battery.1} years."), "The sensor's battery lasts 6 years at one reading every ten minutes.");
        assert_eq!(line("battery\nIt lasts {battery.1} years at one reading every ten minutes."), "It lasts 6 years at one reading every ten minutes.");
        assert_eq!(line("pictures\nAfter {pictures.1} hours."), "Pictures are deleted after 72 hours unless the police ask for them.");
        assert_eq!(line("parts\nUp to {parts.1} years, only for our own lifts."), "Up to 15 years, only for our own lifts.");
        assert_eq!(line("month\nYou pay nothing for that month."), "The clinic pays nothing for that month if the repair takes longer than 5 days.");
        assert_eq!(line("network\nFaults are sent within {network.1} days."), "Faults are sent within 2 days.");
    }

    /// Every sentence that was shown so far, against its fact: CUE_SAID is a file with "fact<tab>sentence" lines.
    #[test]
    #[ignore = "needs a file"]
    fn sentences_that_are_no_longer_shown() {
        for l in std::fs::read_to_string(std::env::var("CUE_SAID").unwrap()).unwrap().lines() {
            let mut of = l.split('\t');
            let (n, says, line) = (of.next().unwrap(), of.next().unwrap(), of.next().unwrap());
            let kind = if !keeps_change(line, says) { "change" } else if !keeps_meaning(line, says) { "meaning" } else if !keeps_condition(line, says) { "condition" } else if !keeps_figure(line, says) { "figure" } else if !keeps_limit(line, says) { "limit" } else if faithful(line, says) && promises(line).iter().all(|p| promises(says).contains(p)) { continue } else { "before" };
            println!("GONE\t{n}\t{line}\t{says}\t{kind}");
        }
    }

    #[test]
    fn a_year_from_another_page_is_not_taken() {
        let page = |place: &str, text: &str| Part { place: place.into(), text: text.into() };
        let document = [page("page 1", "Report 2026"), page("page 2", "Results 2025"), page("page 3", "Revenue £9.7m"), page("page 4", "Founded in 1998")];
        let read = |says: &str| {
            let line = serde_json::json!({ "id": "revenue", "says": says, "quote": "Revenue £9.7m" }).to_string();
            read_facts(&line, "report.pdf", &document).0.len()
        };
        assert_eq!((read("Revenue was £9.7m in 2026."), read("Revenue was £9.7m in 2025."), read("Revenue was £9.7m.")), (1, 1, 1));
        assert_eq!(read("Revenue was £9.7m in 1998."), 0);
    }

    #[test]
    fn an_answer_keeps_the_span_and_brings_no_time_of_its_own() {
        let s = Sheet::new(vec![
            fact("burn", "Net burn is $185,000 per month on average."),
            fact("price", "The plan costs $1,900 per warehouse per month, billed annually."),
            fact("raised", "Receipts from shares were £5.7m in 2025."),
            fact("churn", "Churn over the last year was 6.5%."),
            fact("onboarding", "Onboarding takes 10 to 12 weeks."),
            fact("reply", "Urgent issues get a reply within 30 minutes, day or night."),
            fact("staff", "We have 47 people."),
            fact("trailing", "Churn over the last twelve months was 6.5%."),
            fact("credit", "Credits are capped at 50% of the monthly fee."),
        ]);
        for (reply, want) in [
            ("burn\nWe burn {burn.1} a month.", "We burn $185,000 a month."),
            ("burn\nOur monthly burn is {burn.1}.", "Our monthly burn is $185,000."),
            ("burn\nWe burn {burn.1} a year.", "Net burn is $185,000 per month on average."),
            ("burn\nWe burn {burn.1} on average.", "Net burn is $185,000 per month on average."),
            ("price\nIt's {price.1} per warehouse a month.", "It's $1,900 per warehouse a month."),
            ("price\nIt's {price.1} per warehouse.", "The plan costs $1,900 per warehouse per month, billed annually."),
            ("price\nIt's billed annually.", "It's billed annually."),
            ("raised\nWe raised {raised.1} last year.", "Receipts from shares were £5.7m in 2025."),
            ("raised\nWe raised {raised.1} in {raised.2}.", "We raised £5.7m in 2025."),
            ("churn\nIt was {churn.1} over the last year.", "It was 6.5% over the last year."),
            ("reply\nUrgent ones get a reply within {reply.1}, day or night.", "Urgent issues get a reply within 30 minutes, day or night."),
            ("reply\nWe have a {reply.1}-minute reply time.", "We have a 30-minute reply time."),
            ("staff\nTwelve months back we had {staff.1} people.", "We have 47 people."),
            ("staff\nA year ago it was {staff.1}.", "We have 47 people."),
            ("trailing\nWe lost {trailing.1} over the last year.", "We lost 6.5% over the last year."),
            ("trailing\nLast year we lost {trailing.1}.", "Churn over the last twelve months was 6.5%."),
            ("credit\nIt's capped at {credit.1}.", "It's capped at 50%."),
            ("onboarding\nIt takes {onboarding.1} weeks.", "It takes 10 to 12 weeks."),
        ] {
            assert_eq!(line(s.read(reply)), want, "{reply}");
        }
    }

    #[test]
    fn an_amount_never_gets_the_year_of_another_one() {
        let members = "Active Members increased by 23% to 461k, compared with 375k in 2025.";
        let revenue = "Net Revenue was £69.7m in 2026 (2025: £65.7m).";
        let s = Sheet::new(vec![fact("m", members), fact("r", revenue), fact("i", "In 2026, sales were £9m, compared with £8m in 2025."), fact("a", "The audit was completed in June 2026.")]);
        for (reply, want) in [
            ("m\nActive Members were {m.2} in {m.4}.", members), // 461k in 2025
            ("m\nWe grew {m.1} since {m.4}.", members),
            ("m\nWe have {m.2} active members.", "We have 461k active members."),
            ("m\nWe had {m.3} in {m.4}.", "We had 375k in 2025."),
            ("m\n{m.2}, up from {m.3} in {m.4}.", "461k, up from 375k in 2025."),
            ("r\nIt was {r.4} in {r.2}.", revenue), // £65.7m in 2026
            ("r\nIt was {r.4} in {r.3}.", "It was £65.7m in 2025."),
            ("r\nIt was {r.1} in {r.2}.", "It was £69.7m in 2026."),
            ("i\nSales were {i.3} in {i.1}.", "In 2026, sales were £9m, compared with £8m in 2025."),
            ("i\nSales were {i.2} in {i.1}.", "Sales were £9m in 2026."),
            ("a\nIt was completed in {a.1}.", "It was completed in June 2026."),
        ] {
            assert_eq!(line(s.read(reply)), want, "{reply}");
        }
    }

    fn line(r: Reply) -> String {
        match r {
            Reply::Answer { line, .. } | Reply::None { line } => line,
            Reply::Skip => "SKIP".into(),
        }
    }

    #[test]
    fn numbers_become_placeholders_and_names_do_not() {
        let s = sheet();
        assert!(s.text.contains("Cash of {runway.1=$3.9 million} gives {runway.2=21} months"), "{}", s.text);
        assert!(s.text.contains("on {outage.1=14 May 2026} and lasted {outage.2=48} minutes"), "{}", s.text);
        assert!(s.text.contains("The SOC 2 Type II audit was completed in {soc2.1=June 2026}."), "{}", s.text);
    }

    #[test]
    fn a_good_answer_gets_its_numbers() {
        assert_eq!(line(sheet().read("runway\nWe have {runway.2} months of runway.")), "We have 21 months of runway.");
        assert_eq!(line(sheet().read("[soc2]\nOur SOC 2 audit finished {soc2.1}.")), "Our SOC 2 audit finished June 2026.");
    }

    #[test]
    fn a_wrong_number_never_reaches_the_panel() {
        let says = "Cash of $3.9 million gives 21 months of runway.";
        for bad in ["We have 24 months.", "We have 21 months.", "We have {outage.2} months.", "We have {runway.7} months.", "We have {runway.2 months."] {
            assert_eq!(line(sheet().read(&format!("runway\n{bad}"))), says, "{bad}");
        }
    }

    #[test]
    fn unknown_facts_and_made_up_numbers_become_an_honest_line() {
        assert_eq!(line(sheet().read("profit\nWe made {profit.1}.")), "I'll check that and get back to you.");
        assert_eq!(line(sheet().read("NONE\nAbout 40 percent, I think.")), "I'll check that and get back to you.");
        assert_eq!(line(sheet().read("NONE\nLet me confirm that with the team.")), "Let me confirm that with the team.");
        assert_eq!(sheet().read("SKIP"), Reply::Skip);
    }

    #[test]
    fn facts_need_a_real_quote_and_real_numbers() {
        let page = |n: u32, text: &str| Part { place: format!("page {n}"), text: text.into() };
        let doc = [page(1, "Larkfield\n- 47 people"), page(2, "- Runway: **21 months** at current burn")];
        let reply = r#"{"id":"runway","says":"Runway is 21 months.","quote":"Runway: 21 months"}
{"id":"team","says":"The team is 48 people.","quote":"47 people"}
{"id":"arr","says":"Revenue is strong.","quote":"strong revenue"}
sure, here are the facts"#;
        let (kept, dropped) = read_facts(reply, "Pitch deck.pdf", &doc);
        assert_eq!(kept.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["runway"]);
        assert_eq!(kept[0].source(), "Pitch deck, page 2");
        assert_eq!(dropped.len(), 3);
        assert_eq!(dropped.iter().filter(|d| d.lost).count(), 2);
    }

    #[test]
    fn the_same_values_are_no_contradiction() {
        let can = |a: &str, b: &str| can_differ(&fact("a", a), &fact("b", b)) && can_differ(&fact("b", b), &fact("a", a));
        assert!(!can("They are 30% more likely to have it.", "There are 30% more people with it."));
        assert!(!can("Growth was 6% in 2026.", "Growth was 6% in 2026, after 4% in 2025."));
        assert!(!can("Net revenue retention is 118%.", "Net revenue retention is almost 120%."));
        assert!(!can("Larkfield has 138 paying customers in 9 countries.", "Larkfield has about 140 paying customers."));
        assert!(!can("Net burn is $185,000 a month.", "Net burn is $185,000 per month on average."));
        assert!(!can("Net revenue retention is 118%.", "Net revenue retention is ~120%."));
        assert!(can("Net revenue retention is 118%.", "Net revenue retention is 120%."));
        assert!(can("Net revenue retention is about 118%.", "Net revenue retention is 120%."), "only 118 is said to be rounded, and it isn't 120");
        assert!(can("Sales were £70m.", "Sales were almost £100m."));
        assert!(can("Runway is 21 months at current burn.", "Runway is down to about 18 months."));
        assert!(can("The plan costs $2,100 per month.", "The plan costs $2,100 per year."));
        assert!(can("Pay starts at £12.85 an hour.", "Pay starts at £12.85 a day."));
        assert!(can("We have 138 customers.", "We have 141 customers."));
        assert!(can("We answer within 30 minutes.", "We answer within 30 hours."));
        assert!(can("Sales were £70m.", "Sales were £70bn."));
        assert!(!can("Sales were £70m in 2025.", "Sales were £80m in 2026."));
        assert!(can("Sales were £70m in 2026.", "Sales were £80m in 2026, after £60m in 2025."));
        assert!(can("Sales were £70m.", "Sales were £80m in 2026."));
        assert!(can("Data is stored in Dublin.", "Data has been stored in Virginia since 2024."));
    }

    #[test]
    fn amounts_with_their_own_year_disagree_only_about_the_same_year() {
        let can = |a: &str, b: &str| {
            let there = can_differ(&fact("a", a), &fact("b", b));
            assert_eq!(there, can_differ(&fact("b", b), &fact("a", a)), "{a} {b}");
            there
        };
        let last = "Net cash was £9.7m in 2025, compared with £3.9m in 2024.";
        assert!(!can(last, "Net cash was £11.1m in 2026, up from £9.7m in 2025, with borrowings at year end."));
        assert!(!can("EBITDA was £14.6m in 2025, compared with £12.8m in 2024.", "EBITDA was £16.1m in 2026, up 10% from £14.6m in 2025."));
        assert!(!can("The margin was 22.2% in 2025, compared with 20.3% in 2024.", "The margin rose to 23.1% in 2026 from 22.2% in 2025."));
        // Another value for a year both name.
        assert!(can(last, "Net cash was £11.1m in 2026, up from £9.2m in 2025."));
        assert!(can(last, "Net cash was £9.7m in 2025, compared with £4.2m in 2024."));
        assert!(can("Net cash was £9.7m in 2025.", "Net cash was £9.7bn in 2025."));
        // An amount without a year of its own can be about any year.
        assert!(can(last, "Net cash was £9.7m in 2025, up from £4.2m."));
        assert!(can("Sales were £70m in 2025, and £80m in 2026.", "Sales were £75m, up from £70m in 2025."));
        assert!(can("Sales were £70m in 2025, and £80m in 2026.", "Sales for the year to 31 August 2026 were £75m, up from £70m in 2025."));
        assert!(can("Net cash was £9.7m in 2025.", "Net cash was never £9.7m in 2025."));
        assert!(can("There were 20 sites in 2025.", "There were 25 sites in 2025."));
    }

    #[test]
    fn a_contradiction_can_be_in_the_date_or_in_the_words() {
        for (a, b) in [
            ("Larkfield was founded in 2021 in Leeds.", "Larkfield was founded in 2019."),
            ("A $7 million Series A closed in March 2025.", "The $7 million Series A closed in March 2024."),
            ("The last outage was in May 2026 and lasted 48 minutes.", "The last outage was in March 2025 and lasted 20 minutes."),
            ("Data has been stored in Dublin since 2024.", "Data has been stored in Virginia since 2024."),
            ("The SOC 2 Type I audit was completed in June 2026.", "The SOC 2 Type II audit was completed in June 2026."),
            ("SOC 2 is certified.", "SOC 2 is not certified yet."),
            ("Support is included in the Business plan, 24/7.", "Support is not included in the Business plan, 24/7."),
            ("Support is included in the Business plan, 24/7.", "Support is included in the Enterprise plan, 24/7."),
            ("The CFO joined in 2023 from SAP.", "The CFO joined in 2023 from Oracle."),
            ("A pilot costs $5,000.", "A pilot doesn't cost $5,000."),
        ] {
            assert!(can_differ(&fact("a", a), &fact("b", b)) && can_differ(&fact("b", b), &fact("a", a)), "{a} {b}");
        }
    }

    #[test]
    fn two_facts_never_share_an_id() {
        let ids = |v: &[Fact]| v.iter().map(|f| f.id.clone()).collect::<Vec<_>>();
        let once = unique(vec![fact("a", "x"), fact("a", "y"), fact("a_2", "z"), fact("a", "w")]);
        assert_eq!(ids(&once), ["a", "a_2", "a_2_2", "a_3"]);
        assert_eq!(ids(&unique(once.clone())), ids(&once));
    }

    #[test]
    fn points_that_fail_the_check_become_the_facts_own_sentence() {
        let texts = |s: &Sheet, reply: &str| s.read_points(reply).into_iter().map(|p| p.text).collect::<Vec<_>>();
        let reply = "runway | {runway.2} months of runway\noutage | Only {runway.1} lost\n[soc2] | SOC 2 audit done\n[runway] {runway.1} in cash\nno id here\nmade_up | We are great";
        assert_eq!(texts(&sheet(), reply), ["21 months of runway", "The last outage was on 14 May 2026 and lasted 48 minutes.", "SOC 2 audit done", "$3.9 million in cash"]);
        // Twice the same sentence is shown once, and one that is too long not at all.
        let s = Sheet::new(vec![fact("churn", "Churn was 6.5% in 2026."), fact("credit", "Below the commitment, customers get a 10% credit for each full hour of downtime, capped at 50% of the monthly fee.")]);
        assert_eq!(texts(&s, "churn | Under {churn.1}\nchurn | Over {churn.1}\ncredit | Only {credit.1}, or 60%"), ["Churn was 6.5% in 2026."]);
    }

    #[test]
    fn nothing_is_promised_that_the_files_dont_say() {
        let s = Sheet::new(vec![fact("arr", "Recurring revenue is $4.2 million."), fact("uptime", "We commit to 99.9% uptime."), fact("setup", "Installation is free.")]);
        let hold = "I'll check that and get back to you.";
        for (reply, want) in [
            ("NONE\nI'll put that in writing and send it over.", hold),
            ("NONE\nI'll check that and send it over.", hold),
            ("NONE\nI'll check, but we can surely do that.", hold),
            ("NONE\nI'll check and we'll waive the fee.", hold),
            ("NONE\nYes, we can do that.", hold),
            ("NONE\nI'll check our payment terms and get back to you.", "I'll check our payment terms and get back to you."),
            ("NONE\nI'll check what the figure includes.", "I'll check what the figure includes."),
            ("arr\nIt's {arr.1}, including renewals.", "Recurring revenue is $4.2 million."),
            ("arr\nWe guarantee {arr.1}.", "Recurring revenue is $4.2 million."),
            ("uptime\nWe're committed to {uptime.1}.", "We're committed to 99.9%."),
            ("uptime\nWe always have {uptime.1} uptime.", "We commit to 99.9% uptime."),
            ("setup\nIt's free.", "It's free."),
        ] {
            assert_eq!(line(s.read(reply)), want, "{reply}");
        }
    }

    fn growing() -> Sheet {
        Sheet::new(vec![
            fact("arr_sep_2025", "Recurring revenue was $2.6 million in Sep 2025."),
            fact("arr_sep_2026", "Recurring revenue was $4.2 million in Sep 2026."),
            fact("staff_2025", "We had 60 people in 2025."),
            fact("staff_2026", "We have 47 people in 2026."),
            fact("cash", "Cash is $3.9 million."),
            fact("leases_end_2025", "Leases in force were 2,900 at the end of 2025."),
            fact("leases_aug_2026", "Leases in force were 3,400 in August 2026."),
        ])
    }

    #[test]
    fn a_change_needs_both_values_the_right_way_round() {
        let s = growing();
        let own = "Recurring revenue was $2.6 million in Sep 2025. Recurring revenue was $4.2 million in Sep 2026.";
        for (reply, want) in [
            ("arr_sep_2025 arr_sep_2026\nRevenue went from {arr_sep_2025.1} to {arr_sep_2026.1}.", own), // which revenue?
            ("arr_sep_2025 arr_sep_2026\nRecurring revenue went from {arr_sep_2025.1} to {arr_sep_2026.1}.", "Recurring revenue went from $2.6 million to $4.2 million."),
            ("arr_sep_2026, arr_sep_2025\nIt's {arr_sep_2026.1}, up from {arr_sep_2025.1}.", "It's $4.2 million, up from $2.6 million."),
            ("arr_sep_2025 arr_sep_2026\nIt grew from {arr_sep_2025.1} in {arr_sep_2025.2} to {arr_sep_2026.1} in {arr_sep_2026.2}.", "It grew from $2.6 million in Sep 2025 to $4.2 million in Sep 2026."),
            ("arr_sep_2025 arr_sep_2026\nRecurring revenue went from {arr_sep_2026.1} to {arr_sep_2025.1}.", own),
            ("arr_sep_2025 arr_sep_2026\nIt fell from {arr_sep_2025.1} to {arr_sep_2026.1}.", own),
            ("arr_sep_2025 arr_sep_2026\nIt doubled from {arr_sep_2025.1} to {arr_sep_2026.1}.", own),
            ("arr_sep_2025 arr_sep_2026\nIt grew 62% from {arr_sep_2025.1} to {arr_sep_2026.1}.", own),
            ("arr_sep_2025 arr_sep_2026\nIt went from {arr_sep_2025.1} in {arr_sep_2026.2} to {arr_sep_2026.1}.", own),
            ("staff_2025 staff_2026\nWe grew from {staff_2025.1} to {staff_2026.1}.", "We had 60 people in 2025. We have 47 people in 2026."),
            ("staff_2025 staff_2026\nWe're down from {staff_2025.1} to {staff_2026.1}.", "We're down from 60 to 47."),
            ("leases_end_2025 leases_aug_2026\nLeases rose from {leases_end_2025.1} to {leases_aug_2026.1}.", "Leases rose from 2,900 to 3,400."),
            // Two facts that have nothing to do with each other are no change.
            ("arr_sep_2026 cash\nIt went from {arr_sep_2026.1} to {cash.1}.", "Recurring revenue was $4.2 million in Sep 2026."),
            ("arr_sep_2025 staff_2026\nIt went from {arr_sep_2025.1} to {staff_2026.1}.", "Recurring revenue was $2.6 million in Sep 2025."),
        ] {
            assert_eq!(line(s.read(reply)), want, "{reply}");
        }
    }

    #[test]
    fn two_questions_get_two_lines_each_with_its_own_check() {
        let s = growing();
        let read = |reply: &str| match s.read(reply) {
            Reply::Answer { line, source, also, .. } => (line, source, also.map(|a| (a.line, a.source))),
            other => (format!("{other:?}"), String::new(), None),
        };
        let cash = || "We have $3.9 million.".to_string();
        let deck = || "deck".to_string();
        assert_eq!(read("cash\nWe have {cash.1}.\nstaff_2026\nWe're {staff_2026.1} people."), (cash(), deck(), Some(("We're 47 people.".into(), deck()))));
        assert_eq!(read("cash\nWe have {cash.1}.\nstaff_2026\nWe're 48 people."), (cash(), deck(), Some(("We have 47 people in 2026.".into(), deck()))));
        // One half isn't in the files, whichever comes first.
        for reply in ["cash\nWe have {cash.1}.\nNONE\nI'll check the delivery date.", "NONE\nI'll check the delivery date.\ncash\nWe have {cash.1}."] {
            assert_eq!(read(reply), (cash(), deck(), Some(("I'll check the delivery date.".into(), String::new()))), "{reply}");
        }
        assert_eq!(read("cash\nWe have {cash.1}.\nNONE\nWe deliver on 5 May."), (cash(), deck(), None));
        assert_eq!(s.read("NONE\nI'll check that.\nNONE\nI'll check this."), Reply::None { line: "I'll check that.".into() });
        assert_eq!(read("cash staff_2026\nWe have {cash.1} and {staff_2026.1} people."), ("Cash is $3.9 million.".into(), deck(), Some(("We have 47 people in 2026.".into(), deck()))));
        // Something else behind the answer is no second one.
        for reply in ["cash\nWe have {cash.1}.\nThat is a lot.", "cash\nWe have {cash.1}.\ncash\nIt's {cash.1}.", "cash\nWe have {cash.1}.\nSKIP", "cash\nWe have {cash.1}.\nmade_up\nIt's 5."] {
            assert_eq!(read(reply), (cash(), deck(), None), "{reply}");
        }
    }

    #[test]
    fn small_words_of_the_model_dont_spoil_a_number() {
        let s = Sheet::new(vec![fact("burn", "Net burn is $185,000 per month."), fact("runway", "Runway is 21 months."), fact("staff", "We have about 40 people."), fact("price", "It costs USD 5 million.")]);
        for (reply, want) in [
            ("runway\nThat gives us {runway.1} months.", "That gives us 21 months."),
            ("burn\nWe burn about {burn.1} a month.", "We burn $185,000 a month."),
            ("burn\nAbout {burn.1} a month.", "$185,000 a month."),
            ("staff\nThere are about {staff.1} people.", "There are about 40 people."),
            ("price\nIt's {price.1}.", "It's USD 5 million."),
            ("burn\nWe burn under {burn.1} a month.", "Net burn is $185,000 per month."), // this one would say something else
            ("burn\nWe burn almost {burn.1} a month.", "Net burn is $185,000 per month."),
        ] {
            assert_eq!(line(s.read(reply)), want, "{reply}");
        }
    }
}
