//! Facts taken from the user's documents, and the check every answer passes before it is shown.
//! The model never types a number. It writes a placeholder and this file puts the number in.

use crate::document::Part;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};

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
}

/// What the panel may show for one thing the other side said.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Reply {
    Skip,
    None { line: String },
    Answer { id: String, line: String, source: String, fact: String },
}

/// Lower case, single spaces, no Markdown emphasis, so a quote can be compared with its document.
fn plain(s: &str) -> String {
    s.replace("**", "").replace('`', "").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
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
    let parts: Vec<String> = document.iter().map(|p| plain(&p.text)).collect();
    let text = parts.join(" "); // a quote may run on to the next page
    let known = digits(&text);
    let (mut kept, mut dropped) = (vec![], vec![]);
    for line in reply.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut drop = |why: String| dropped.push(Dropped { line: line.into(), why });
        let Ok(mut fact) = serde_json::from_str::<Fact>(line) else {
            drop("not a fact".into());
            continue;
        };
        let quote = plain(&fact.quote);
        if quote.is_empty() || !text.contains(&quote) {
            drop("the quote isn't in the document".into());
        } else if let Some(n) = digits(&fact.says).into_iter().find(|n| !known.contains(n)) {
            drop(format!("{n} isn't in the document"));
        } else if let Some(n) = unit_missing(&fact.says, parts.iter().find(|p| p.contains(&quote)).unwrap_or(&text)) {
            drop(format!("{n} has no unit, and the table's heading has one"));
        } else if fact.id.is_empty() || !fact.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            drop("unusable id".into());
        } else {
            fact.asked = fact.asked.filter(|a| digits(a).is_empty() && !a.contains(['{', '\n']) && a.len() < 300);
            fact.file = file.into();
            fact.place = parts.iter().position(|p| p.contains(&quote)).map(|i| document[i].place.clone()).unwrap_or_default();
            kept.push(fact);
        }
    }
    (kept, dropped)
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
        }
        out.push((a, z));
    }
    out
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

/// The last check before something is shown: every number in it is in the fact exactly like that, and no amount gets the year of another one.
fn faithful(line: &str, says: &str) -> bool {
    let has = |v: &str| written(says).iter().any(|&(a, z)| says[a..z].eq_ignore_ascii_case(v));
    let mine: Vec<&str> = written(line).into_iter().map(|(a, z)| &line[a..z]).collect();
    let (own, shown) = (owners(says), owners(line));
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    mine.iter().all(|v| has(v))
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
    fn fill(&self, id: &str, line: &str) -> Option<String> {
        let (mut shown, mut typed, mut rest) = (String::new(), String::new(), line);
        while let Some(open) = rest.find('{') {
            let close = open + rest[open..].find('}')?;
            let key = rest[open + 1..close].split('=').next()?.trim();
            if key.rsplit_once('.')?.0 != id {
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
        let says = &self.facts.get(id)?.says;
        let slots = written(says);
        let names: Vec<String> = digits(&slots.iter().rev().fold(says.clone(), |s, &(a, z)| format!("{} {}", &s[..a], &s[z..])));
        (digits(&typed).iter().all(|n| names.contains(n)) && faithful(&shown, says)).then_some(shown)
    }

    /// Turns the model's reply into something safe to show.
    /// If its line fails the check, the fact's own sentence is shown, because that one was checked against the document.
    pub fn read(&self, reply: &str) -> Reply {
        const HOLD: &str = "I'll check that and get back to you.";
        let mut lines = reply.lines().map(str::trim).filter(|l| !l.is_empty());
        let id = lines.next().unwrap_or("").trim_matches(|c: char| !c.is_alphanumeric() && c != '_');
        let line = lines.next().unwrap_or("").trim_matches('"');
        if id.eq_ignore_ascii_case("skip") {
            return Reply::Skip;
        }
        let Some(fact) = self.facts.get(id) else {
            let safe = !line.is_empty() && !line.contains('{') && digits(line).is_empty();
            return Reply::None { line: if safe && id.eq_ignore_ascii_case("none") { line } else { HOLD }.into() };
        };
        let line = Some(line).filter(|l| !l.is_empty()).and_then(|l| self.fill(id, l)).unwrap_or_else(|| fact.says.clone());
        Reply::Answer { id: fact.id.clone(), line, source: fact.source(), fact: fact.says.clone() }
    }

    /// The longer answer: one "fact id | point" per line, or "[fact id] point", which the model also writes.
    /// A point that fails the check is replaced by the fact's own sentence, as in `read`, unless that is too long to talk from.
    pub fn read_points(&self, reply: &str) -> Vec<(String, String)> {
        const LONG: usize = 14; // words
        let mut points: Vec<(String, String)> = vec![];
        for l in reply.lines() {
            let l = l.trim().trim_start_matches("- ");
            let Some((id, point)) = l.split_once('|').or_else(|| l.strip_prefix('[')?.split_once(']')) else { continue };
            let id = id.trim().trim_matches(['[', ']']);
            let Some(fact) = self.facts.get(id) else { continue };
            let own = || Some(fact.says.clone()).filter(|s| s.split_whitespace().count() <= LONG);
            let Some(text) = self.fill(id, point.trim()).or_else(own) else { continue };
            if !points.iter().any(|(t, _)| *t == text) {
                points.push((text, fact.source()));
            }
        }
        points
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for v in ["£65m–£70m", "£65–70m", "10-12", "2021 – 2024", "2026-05-14", "24/7", "140/90mmHg", "2025/26", "37% / 30%", "-4% / -6%", "Q4'26", "Q4"] {
            assert_eq!(parts(&format!("It was {v} in all.")), [v]);
        }
        // Everything else stays apart.
        assert_eq!(parts("Active Members grew 23% to 461k in 2026, compared with 375k in 2025."), ["23%", "461k", "2026", "375k", "2025"]);
        assert_eq!(parts("Net Revenue was £69.7m (2025: £65.7m)."), ["£69.7m", "2025", "£65.7m"]);
        assert_eq!(parts("SOC 2 in June 2026, a 21-month runway, TLS 1.3, up 6% over 2025, saved over 10 years."), ["June 2026", "21", "6%", "2025", "10"]);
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
        let texts = |s: &Sheet, reply: &str| s.read_points(reply).into_iter().map(|x| x.0).collect::<Vec<_>>();
        let reply = "runway | {runway.2} months of runway\noutage | Only {runway.1} lost\n[soc2] | SOC 2 audit done\n[runway] {runway.1} in cash\nno id here\nmade_up | We are great";
        assert_eq!(texts(&sheet(), reply), ["21 months of runway", "The last outage was on 14 May 2026 and lasted 48 minutes.", "SOC 2 audit done", "$3.9 million in cash"]);
        // Twice the same sentence is shown once, and one that is too long not at all.
        let s = Sheet::new(vec![fact("churn", "Churn was 6.5% in 2026."), fact("credit", "Below the commitment, customers get a 10% credit for each full hour of downtime, capped at 50% of the monthly fee.")]);
        assert_eq!(texts(&s, "churn | Under {churn.1}\nchurn | Over {churn.1}\ncredit | Only {credit.1}, or 60%"), ["Churn was 6.5% in 2026."]);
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
