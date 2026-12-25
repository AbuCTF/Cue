//! Prices that depend on a quantity. The model sometimes takes the wrong one: "fourteen chairs" got the price of a single chair.
//! So the quantity in the question is held against what the facts say: "from 50 pallets a week", "for ten chairs or more", "500 to 1,999 flyers".

use super::{Fact, is_money, written};

/// Something counted, such as 80 pallets a week. For a tier it is a range, both ends included.
#[derive(Debug, Clone, PartialEq)]
struct Count {
    from: f64,
    to: f64,
    /// What is counted, in the singular, with the words before it: "city", "bike". Empty if the words don't say it.
    of: Vec<String>,
    per: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
enum Word {
    Number(f64),
    /// An amount, a percentage or a year is no quantity.
    Other,
    Plain(String),
}

pub(super) const TIMES: [&str; 8] = ["second", "minute", "hour", "day", "week", "month", "quarter", "year"];

pub(super) fn single(word: &str) -> String {
    match word {
        "people" | "persons" | "staff" | "colleagues" | "employees" | "us" => "employee".into(), // "there are 240 of us"
        w if w.len() > 4 && w.ends_with("ies") => format!("{}y", &w[..w.len() - 3]),
        w if ["ches", "shes", "xes", "sses"].iter().any(|e| w.ends_with(e)) => w[..w.len() - 2].into(),
        w if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") => w[..w.len() - 1].into(),
        w => w.into(),
    }
}

pub(super) fn number(word: &str) -> Option<f64> {
    const SMALL: [&str; 20] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let small = |w: &str| SMALL.iter().position(|s| *s == w).map(|n| n as f64).or_else(|| TENS.iter().position(|t| *t == w).map(|n| (n as f64 + 2.0) * 10.0));
    word.split_once('-').and_then(|(a, b)| Some(small(a)? + small(b)?)).or_else(|| small(word))
}

/// The words of a sentence, with every number as one word, also "two hundred and fifty", "a dozen" and "a couple of hundred".
fn words(s: &str) -> Vec<Word> {
    let mut raw: Vec<Word> = vec![];
    for token in s.split_whitespace() {
        let start = token.trim_start_matches(['(', '"', '\'', '“', '‘']);
        let bare = start.trim_end_matches(|c: char| !(c.is_alphanumeric() || c == '%'));
        let stop = bare.len() < start.len();
        if bare.is_empty() {
            continue;
        }
        let digit = bare.starts_with(|c: char| c.is_ascii_digit());
        let plain = bare.replace(',', "");
        match (digit, plain.parse::<f64>()) {
            (true, Ok(n)) if !(plain.len() == 4 && !bare.contains(',') && (1900.0..2100.0).contains(&n)) => raw.push(Word::Number(n)),
            // "500-1,999"
            (true, Err(_)) if plain.split(['-', '–']).count() == 2 && plain.split(['-', '–']).all(|p| p.parse::<f64>().is_ok()) => {
                let ends: Vec<f64> = plain.split(['-', '–']).filter_map(|p| p.parse().ok()).collect();
                raw.extend([Word::Number(ends[0]), Word::Plain("to".into()), Word::Number(ends[1])]);
            }
            _ if bare.contains(|c: char| c.is_ascii_digit()) => raw.push(Word::Other),
            _ => raw.push(Word::Plain(bare.to_lowercase())),
        }
        if stop {
            raw.push(Word::Plain(".".into()));
        }
    }
    let mut out: Vec<Word> = vec![];
    let mut i = 0;
    let plain = |i: usize| match raw.get(i) { Some(Word::Plain(w)) => w.as_str(), _ => "" };
    while i < raw.len() {
        // "a hundred", "a dozen", "a couple of hundred", "a few thousand" stays unknown
        let many = |w: &str| match w { "dozen" => Some(12.0), "hundred" => Some(100.0), "thousand" => Some(1000.0), _ => None };
        if plain(i) == "a" && many(plain(i + 1)).is_some() {
            i += 1;
        } else if plain(i) == "a" && plain(i + 1) == "couple" {
            let of = if plain(i + 2) == "of" { i + 3 } else { i + 2 };
            if let Some(n) = many(plain(of).trim_end_matches('s')) {
                out.push(Word::Number(2.0 * n));
                i = of + 1;
                continue;
            }
        }
        let first = match &raw[i] {
            Word::Number(n) => Some(*n),
            Word::Plain(w) => number(w).or_else(|| many(w).map(|_| 1.0)),
            Word::Other => None,
        };
        let Some(first) = first else {
            out.push(raw[i].clone());
            i += 1;
            continue;
        };
        let (mut total, mut part) = (0.0, first);
        if many(plain(i)).is_none() {
            i += 1;
        }
        loop {
            if let Some(m) = many(plain(i)) {
                part *= m;
                if m == 1000.0 {
                    (total, part) = (total + part, 0.0);
                }
                i += 1;
            } else if let Some(n) = number(plain(i)).filter(|n| (part >= 100.0 || part == 0.0 && total > 0.0) && *n < 100.0 || (20.0..100.0).contains(&part) && part % 10.0 == 0.0 && *n < 10.0 && *n > 0.0) {
                part += n;
                i += 1;
            } else if plain(i) == "and" && (part >= 100.0 || part == 0.0) && number(plain(i + 1)).is_some() {
                i += 1;
            } else {
                break;
            }
        }
        out.push(Word::Number(total + part));
    }
    out
}

fn is(words: &[Word], at: usize, any: &[&str]) -> bool {
    matches!(words.get(at), Some(Word::Plain(w)) if any.contains(&w.as_str()))
}

/// What is counted right behind a number, and per what: "[80] pallets a week", "[240] of us".
fn counted(words: &[Word], mut at: usize) -> (Vec<String>, Option<String>, usize) {
    const SMALL: &[&str] = &[
        "cost", "costs", "is", "get", "what", "would", "do", "can", "will", "by", "as", "who", "per", "need", "be", "have", "this", "that", "than", "when", "are", "but", "please", "there", "here", "already", "each", "in", "at", "same", "instead", ".", "a", "an", "the", "and", "or", "of", "to", "on", "in", "for", "per", "each", "every", "at", "with", "from", "is", "are", "we", "you", "it", "one", "so", "now", "today", "next", "off", "up", "then", "more", "if",
    ];
    if is(words, at, &["of"]) && is(words, at + 1, &["us"]) {
        return (vec!["employee".into()], None, at + 2);
    }
    let mut of = vec![];
    while let Some(Word::Plain(w)) = words.get(at).filter(|_| of.len() < 3 && !is(words, at, SMALL)) {
        of.push(single(w));
        at += 1;
        if TIMES.contains(&single(w).as_str()) {
            break; // "three weeks" is a time and no quantity
        }
    }
    // "twenty boxes of cups a year"
    let skip = if !of.is_empty() && is(words, at, &["of"]) && matches!(words.get(at + 1), Some(Word::Plain(w)) if w != ".") { at + 2 } else { at };
    let end = at;
    if is(words, skip, &["a", "per", "each", "every"]) {
        at = skip;
    }
    let per = is(words, at, &["a", "per", "each", "every"]).then(|| words.get(at + 1)).flatten().and_then(|w| match w {
        Word::Plain(w) => TIMES.contains(&single(w).as_str()).then(|| single(w)),
        _ => None,
    });
    let at = if per.is_some() { at + 2 } else { end };
    (of, per, at)
}

fn is_time(of: &[String]) -> bool {
    of.iter().any(|w| TIMES.contains(&w.as_str()))
}

/// Every quantity in what they said. Times are none: "in three weeks".
fn quantities(said: &str) -> Vec<Count> {
    let words = words(said);
    let mut out = vec![];
    for (i, w) in words.iter().enumerate() {
        let Word::Number(n) = w else { continue };
        if is(&words, i + 1, &["percent", "per"]) && is(&words, i + 1, &["percent"]) || is(&words, i + 1, &["euros", "euro", "dollars", "pounds", "cents", "kroner"]) {
            continue;
        }
        let (of, per, _) = counted(&words, i + 1);
        // "What's one a month?": that "one" is the thing itself.
        if !is_time(&of) && !(of.is_empty() && (per.is_none() || *n == 1.0)) {
            out.push(Count { from: *n, to: *n, of, per });
        }
    }
    out
}

/// The quantities a fact is about. Empty if it says nothing about any.
fn tiers(says: &str) -> Vec<Count> {
    let mut out = stated(says);
    // "For fleets of 15 and up": what the fact is about is what is counted.
    let about = subject(says);
    for c in out.iter_mut().filter(|c| c.of.is_empty()) {
        c.of = about.clone();
    }
    out.retain(|c| !c.of.is_empty() && !is_time(&c.of));
    out
}

fn stated(says: &str) -> Vec<Count> {
    let words = words(says);
    let mut out: Vec<Count> = vec![];
    let mut i = 0;
    while i < words.len() {
        let Word::Number(n) = words[i] else {
            i += 1;
            continue;
        };
        let before = |any: &[&str]| i > 0 && is(&words, i - 1, any);
        let two = |a: &str, b: &str| i > 1 && is(&words, i - 1, &[b]) && is(&words, i - 2, &[a]);
        if let (true, Some(Word::Number(to))) = (is(&words, i + 1, &["to", "and"]) && (is(&words, i + 1, &["to"]) || before(&["between"])), words.get(i + 2)) {
            let (of, per, at) = counted(&words, i + 3);
            out.push(Count { from: n, to: *to, of, per });
            i = at.max(i + 3);
            continue;
        }
        let (mut of, mut per, mut at) = counted(&words, i + 1);
        let more = |at: usize| is(&words, at, &["or"]) && is(&words, at + 1, &["more", "above"]);
        let less = |at: usize| is(&words, at, &["or"]) && is(&words, at + 1, &["fewer", "less"]);
        let (over, under) = (more(at) || is(&words, at, &["and"]) && is(&words, at + 1, &["above", "up"]), less(at));
        if (over || under) && of.is_empty() {
            (of, per, at) = counted(&words, at + 2);
        }
        let range = if over || two("at", "least") || before(&["from"]) && is(&words, at, &["on", "onwards", "up", ".", "a", "the", "we", "it"]) {
            Some((n, f64::INFINITY))
        } else if before(&["above", "over"]) || two("more", "than") {
            Some((n + 1.0, f64::INFINITY))
        } else if under || two("up", "to") || two("at", "most") {
            Some((0.0, n))
        } else if before(&["below", "under"]) || two("fewer", "than") || two("less", "than") {
            Some((0.0, n - 1.0))
        } else {
            None
        };
        if let Some((from, to)) = range {
            out.push(Count { from, to, of, per });
        }
        i = at.max(i + 1);
    }
    // "15% from ten warehouses on and 25% above thirty"
    let named = out.iter().find(|c| !c.of.is_empty()).cloned();
    if let Some(n) = named {
        for c in out.iter_mut().filter(|c| c.of.is_empty()) {
            (c.of, c.per) = (n.of.clone(), c.per.clone().or(n.per.clone()));
        }
    }
    out
}

/// "Bike" is counted in "e-bikes" as well.
fn named(a: &str, b: &str) -> bool {
    let ends = |long: &str, short: &str| long.strip_suffix(short).is_some_and(|r| r.ends_with('-'));
    a == b || ends(a, b) || ends(b, a)
}

fn same(tier: &Count, asked: &Count) -> bool {
    let period = tier.per == asked.per;
    // "Two hundred and fifty a week. Price per pallet?" fits by its week alone.
    period && (tier.of.iter().any(|t| asked.of.iter().any(|a| named(t, a))) || asked.of.is_empty() && asked.per.is_some())
}

fn fits(tier: &Count, n: f64) -> bool {
    tier.from <= n && n <= tier.to
}

/// The currency of the price in a fact, as a sign or a word: "€", "kroner". None if it has none.
fn currency(says: &str) -> Option<String> {
    let sign = written(says).into_iter().map(|(a, z)| &says[a..z]).filter(|v| is_money(v) && !v.ends_with('%')).find_map(|v| v.chars().next());
    let lower = says.to_lowercase();
    sign.map(String::from).or_else(|| ["kroner", "kronor", "euros", "euro", "dollars", "pounds", "francs", "chf", "usd", "eur", "gbp"].into_iter().find(|c| lower.split(|c: char| !c.is_alphanumeric()).any(|w| w == *c)).map(String::from))
}

/// The words that say what is priced. Two facts are about the same thing if the shorter one has no word of its own.
fn subject(says: &str) -> Vec<String> {
    const COMMON: &[&str] = &[
        "rent", "rents", "rented", "lease", "leases", "leased", "charged", "paid", "sold", "sell", "sells", "goes",
        "if", "when", "you", "we", "they", "our", "your", "their", "take", "takes", "buy", "buys", "need", "have", "get", "be", "then", "that", "this", "all", "any", "only", "just", "number", "client", "clients", "customer", "customers",
        "from", "on", "onwards", "or", "more", "up", "to", "for", "of", "the", "a", "an", "is", "are", "at", "per", "each", "every", "one", "and", "in", "with", "it", "its", "cost", "costs", "price", "prices", "priced", "rate", "fee", "drops", "falls", "charge", "charges", "pay", "pays", "week", "weeks", "month", "months", "year", "years", "day", "days", "above", "over", "below", "under", "than", "least", "most", "between", "volume", "quantity", "order", "orders", ".",
    ];
    words(says).into_iter().filter_map(|w| match w { Word::Plain(w) if !COMMON.contains(&w.as_str()) => Some(single(&w)), _ => None }).collect()
}

fn alike(a: &str, b: &str) -> bool {
    let (x, y) = (subject(a), subject(b));
    let counted: Vec<String> = stated(a).into_iter().chain(stated(b)).filter_map(|c| c.of.last().cloned()).collect(); // "bike" of "20 city bikes"
    let own = |of: &[String], other: &[String]| of.iter().all(|w| other.contains(w) || counted.contains(w));
    let shared = x.iter().any(|w| y.contains(w));
    // A coffee machine is no coffee: the last word before the price has to be in the other fact too.
    let thing = |s: &str, other: &[String]| head(s).last().is_none_or(|w| own(std::slice::from_ref(w), other));
    shared && (own(&x, &y) || own(&y, &x)) && thing(a, &y) && thing(b, &x)
}

/// The words that name the quantity: what they said, or the question before it if this one has none and points back, "And what would that cost us?".
pub fn meant<'a>(said: &'a str, before: &'a str) -> &'a str {
    let back = said.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "that" | "it" | "those" | "them" | "this" | "these" | "each"));
    if back && quantities(said).is_empty() { before } else { said }
}

/// What stands before the price, "Broken lamps are charged at": that is what is priced. What comes after it is only more about it.
fn head(says: &str) -> Vec<String> {
    let sign = written(says).into_iter().find(|&(a, z)| is_money(&says[a..z]) && !says[a..z].ends_with('%')).map(|(a, _)| a);
    let word = || {
        let at = says.to_lowercase().find(currency(says)?.as_str())?;
        says.get(..at)?.trim_end().rfind(' ')
    };
    subject(sign.or_else(word).and_then(|z| says.get(..z)).unwrap_or(says))
}

/// Both prices are for exactly the same thing. "Broken lamps" and "lamps" are not, "a chair" and "ten chairs or more" are.
fn twins(a: &str, b: &str) -> bool {
    let counted: Vec<String> = stated(a).into_iter().chain(stated(b)).filter_map(|c| c.of.last().cloned()).collect();
    let within = |of: Vec<String>, other: Vec<String>| of.iter().all(|w| other.contains(w) || counted.contains(w));
    within(head(a), subject(b)) && within(head(b), subject(a))
}

/// What the quantity in the question makes of the fact the model took.
#[derive(Debug, PartialEq)]
pub enum Fit<'a> {
    /// It is the right one, or nothing speaks against it.
    Yes,
    /// These fit instead. Two if they named two quantities.
    Rather(Vec<&'a Fact>),
    /// It may be for the same thing or for another one, so it stands next to the first.
    Beside(&'a Fact),
}

/// `line` is what would be shown for `fact`. If the quantity they named belongs to another price, that fact comes back, and its own sentence says for how many it holds.
pub fn fit<'a>(said: &str, fact: &'a Fact, line: &str, all: &[&'a Fact]) -> Fit<'a> {
    let asked = quantities(said);
    let mine = tiers(&fact.says);
    let priced = currency(&fact.says);
    // "€44 per page, whatever the number of pages"
    let always = ["whatever the", "no matter how", "regardless of", "independent of"].iter().any(|w| fact.says.to_lowercase().contains(w));
    if always || asked.is_empty() || priced.is_none() && mine.is_empty() {
        return Fit::Yes;
    }
    // The other prices for the same thing.
    let family: Vec<(&Fact, Vec<Count>)> = all.iter().filter(|f| f.id == fact.id || priced.is_some() && currency(&f.says) == priced && alike(&f.says, &fact.says)).map(|f| (*f, tiers(&f.says))).collect();
    let mut right: Vec<&Fact> = vec![];
    for q in asked.iter().filter(|q| family.iter().any(|(_, t)| t.iter().any(|t| same(t, q)))) {
        let of = |t: &[Count]| t.iter().filter(|t| same(t, q) && fits(t, q.from)).map(|t| t.from).fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.max(b))));
        // "From 50" and "from 200" both hold for 300. The later one is meant.
        let best = family.iter().filter_map(|(f, t)| Some((*f, of(t)?))).fold(None, |a: Option<(&Fact, f64, bool)>, (f, from)| match a {
            Some(a) if a.1 > from => Some(a),
            Some(a) if a.1 == from => Some((a.0, a.1, true)),
            _ => Some((f, from, false)),
        });
        let plain: Vec<&Fact> = family.iter().filter(|(_, t)| t.is_empty()).map(|(f, _)| *f).collect();
        let one = match (best, &plain[..]) {
            (Some((_, _, true)), _) => return Fit::Yes, // two prices for the same quantity: nothing here can tell which
            (Some((f, ..)), _) => f,
            (None, [one]) => one,
            _ => fact, // its own sentence says for how many it holds
        };
        if !right.iter().any(|r| r.id == one.id) {
            right.push(one);
        }
    }
    let held = match right[..] {
        [] => return Fit::Yes,
        [one] if one.id == fact.id => {
            // One fact with several tiers: the line may have picked the wrong number, so all of them are shown.
            let several = mine.len() > 1;
            let outside = !mine.is_empty() && !asked.iter().any(|q| mine.iter().any(|t| same(t, q) && fits(t, q.from)));
            let values = |s: &str| written(s).into_iter().map(|(a, z)| s[a..z].to_string()).filter(|v| is_money(v)).collect::<Vec<_>>();
            let shown = values(line);
            !(several && values(&fact.says).iter().any(|v| !shown.contains(v)) || outside)
        }
        _ => false,
    };
    match right[..] {
        _ if held || right.len() > 2 => Fit::Yes,
        [one] if one.id != fact.id && !twins(&one.says, &fact.says) => Fit::Beside(one),
        _ if right.iter().any(|r| r.id != fact.id && !twins(&r.says, &fact.says)) => Fit::Yes,
        _ => Fit::Rather(right),
    }
}

pub fn asks_discount(said: &str) -> bool {
    is_discount(said) || said.to_lowercase().contains("take off")
}

fn is_discount(s: &str) -> bool {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "off" | "discount" | "discounts" | "rebate" | "reduction"))
}

/// The one discount that their number earns. With `price` only if that price is for the same thing they count, "$1,900 per warehouse" for twelve warehouses.
/// "Eighty users at twelve sites": the price is per user and the discount goes by sites. Then it counts if it names nothing else that it is for, as "10% off the cups" does.
pub fn discount<'a>(said: &str, price: Option<&Fact>, all: &[&'a Fact]) -> Option<&'a Fact> {
    let asked = quantities(said);
    let within = |of: &[String], other: &[String]| of.iter().any(|a| other.iter().any(|b| named(a, b)));
    let goes_with = |p: &Fact, f: &Fact, t: &Count| {
        const GENERAL: [&str; 16] = ["off", "discount", "rebate", "reduction", "percent", "contract", "deal", "agreement", "total", "bill", "whole", "everything", "start", "reach", "give", "come"];
        let (priced, low) = (subject(&p.says), format!("{} {}", p.says, f.says).to_lowercase());
        // "Not together with other discounts", "except for schools"
        if [" not ", "n't ", "except", "exclud", "instead", "cannot", "no other", "no further"].iter().any(|w| low.contains(w)) {
            return false;
        }
        let general = || subject(&f.says).iter().all(|w| t.of.contains(w) || GENERAL.contains(&single(w).as_str()));
        within(&priced, &t.of) || asked.iter().any(|q| !same(t, q) && within(&priced, &q.of)) && general()
    };
    let of = |f: &Fact| -> Option<f64> {
        let percent = written(&f.says).into_iter().any(|(a, z)| f.says[a..z].ends_with('%'));
        if !percent || !is_discount(&f.says) || price.is_some_and(|p| p.id == f.id) {
            return None;
        }
        tiers(&f.says).iter().filter(|t| t.from > 1.0 && asked.iter().any(|q| same(t, q) && fits(t, q.from)) && price.is_none_or(|p| goes_with(p, f, t))).map(|t| t.from).fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.max(b))))
    };
    if price.is_some_and(|p| currency(&p.says).is_none()) {
        return None;
    }
    let mut found: Vec<(&'a Fact, f64)> = all.iter().filter_map(|f| Some((*f, of(f)?))).collect();
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    match found[..] {
        [one] => Some(one.0),
        [one, two, ..] if one.1 > two.1 => Some(one.0),
        _ => None, // two for the same number: nothing here can tell which
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(all: &[&str]) -> Vec<Fact> {
        all.iter().enumerate().map(|(i, says)| serde_json::from_value(serde_json::json!({ "id": format!("f{i}"), "says": says, "quote": "", "file": "", "place": "" })).unwrap()).collect()
    }

    /// The facts that are shown instead, by their place in the list. The model took the first one. Empty if its answer stays.
    fn instead(said: &str, all: &[&str]) -> Vec<usize> {
        with_line(said, all[0], all)
    }

    fn with_line(said: &str, line: &str, all: &[&str]) -> Vec<usize> {
        let facts = facts(all);
        let every: Vec<&Fact> = facts.iter().collect();
        match fit(said, &facts[0], line, &every) {
            Fit::Yes => vec![],
            Fit::Rather(right) => right.iter().map(|f| f.id[1..].parse().unwrap()).collect(),
            Fit::Beside(one) => vec![0, one.id[1..].parse().unwrap()],
        }
    }

    fn one(n: f64, of: &str, per: Option<&str>) -> Count {
        Count { from: n, to: n, of: of.split(' ').filter(|w| !w.is_empty()).map(String::from).collect(), per: per.map(String::from) }
    }

    #[test]
    fn quantities_are_read_as_people_say_them() {
        for (said, n, of, per) in [
            ("We'd ship about eighty pallets a week.", 80.0, "pallet", Some("week")),
            ("We have three hundred employees.", 300.0, "employee", None),
            ("There are two hundred and forty of us.", 240.0, "employee", None),
            ("We'd take a dozen chairs.", 12.0, "chair", None),
            ("Say a couple of hundred flyers.", 200.0, "flyer", None),
            ("Twenty-five city bikes, please.", 25.0, "city bike", None),
            ("fifteen hundred flyers at a time", 1500.0, "flyer", None),
            ("one thousand two hundred and fifty boxes", 1250.0, "box", None),
            ("twenty-five lifts", 25.0, "lift", None),
            ("1,999 flyers", 1999.0, "flyer", None),
            ("We'd order twenty boxes of cups a year.", 20.0, "box", Some("year")),
            ("Two hundred and fifty a week. Price per pallet?", 250.0, "", Some("week")),
        ] {
            assert_eq!(quantities(said), [one(n, of, per)], "{said}");
        }
        assert_eq!(quantities("We have fourteen rooms, so fourteen chairs."), [one(14.0, "room", None), one(14.0, "chair", None)]);
        for said in ["It's on page 12.", "What was it in 2026?", "You said 99.9% uptime.", "In three weeks?", "We pay €40 now.", "Is there one?", "Twenty percent off?"] {
            assert!(!quantities(said).iter().any(|q| q.of != ["page"] && !q.of.is_empty()), "{said}: {:?}", quantities(said));
        }
    }

    #[test]
    fn tiers_are_read_with_their_edges() {
        let at = |says: &str| tiers(says).into_iter().map(|t| (t.from, t.to, t.of.join(" "), t.per.unwrap_or_default())).collect::<Vec<_>>();
        let t = |from: f64, to: f64, of: &str, per: &str| (from, to, of.to_string(), per.to_string());
        let no = f64::INFINITY;
        assert_eq!(at("From 50 pallets a week, the price is €41 per pallet."), [t(50.0, no, "pallet", "week")]);
        assert_eq!(at("For ten chairs or more, the rate is £265 a month."), [t(10.0, no, "chair", "")]);
        assert_eq!(at("For orders of 500 to 1,999 flyers, the price is €0.60 per flyer."), [t(500.0, 1999.0, "flyer", "")]);
        assert_eq!(at("Up to 499 flyers cost €0.90 each."), [t(0.0, 499.0, "flyer", "")]);
        assert_eq!(at("Above 50 pallets the price is €41."), [t(51.0, no, "pallet", "")]);
        assert_eq!(at("Fewer than 50 pallets cost €46 each."), [t(0.0, 49.0, "pallet", "")]);
        assert_eq!(at("Discounts start at 15% for ten or more warehouses and reach 25% above thirty."), [t(10.0, no, "warehouse", ""), t(31.0, no, "warehouse", "")]);
        assert!(at("Contracts run for 12 months, with 60 days' notice.").is_empty());
        assert!(at("For orders above €1,000, delivery is free.").is_empty());
        assert!(at("We have 212 trucks, up from 148 in 2024.").is_empty());
    }

    #[test]
    fn the_price_for_the_quantity_they_named_comes_instead() {
        let pallets = ["A pallet costs €46 per trip within one country.", "From 50 pallets a week, the price is €41 per pallet.", "From 200 pallets a week, the price is €36 per pallet."];
        assert_eq!(instead("We'd ship about eighty pallets a week. What would each one cost us?", &pallets), [1]);
        assert_eq!(instead("Fifty pallets a week, what's one?", &pallets), [1]);
        assert_eq!(instead("Three hundred pallets a week, what's one?", &pallets), [2]);
        assert_eq!(instead("Two hundred and fifty a week. Price per pallet?", &pallets), [2]);
        assert!(instead("Forty-nine pallets a week, what's one?", &pallets).is_empty());
        assert!(instead("What does a pallet cost?", &pallets).is_empty());
        // Not clearly the same thing: another period, or something else that is counted.
        assert!(instead("We ship eighty pallets a month. What's one?", &pallets).is_empty());
        assert!(instead("We ship eighty pallets. What's one?", &pallets).is_empty());
        assert!(instead("We have eighty trucks. What does a pallet cost?", &pallets).is_empty());
        // The model took a price for more than they need.
        assert_eq!(instead("Five pallets a week. What's one?", &[pallets[1], pallets[0], pallets[2]]), [1]);
        assert_eq!(instead("Three hundred pallets a week. What's one?", &[pallets[1], pallets[0], pallets[2]]), [2]);
        // Two quantities, two prices.
        assert_eq!(instead("Eighty pallets a week now and three hundred pallets a week next year. What's one?", &pallets), [1, 2]);
    }

    #[test]
    fn only_a_price_for_the_same_thing_counts() {
        let slip = ["A payslip costs 38 kroner.", "From 200 employees on, a payslip costs 31 kroner.", "Setting up a new client costs 9,500 kroner."];
        assert_eq!(instead("We have three hundred employees. What's a payslip?", &slip), [1]);
        assert!(instead("We have three hundred employees. What does it cost to set us up?", &[slip[2], slip[0], slip[1]]).is_empty());
        let chairs = ["A chair costs £310 a month on a five-year lease.", "For ten chairs or more, the rate drops to £265 a month.", "A deep clean costs £90 per visit."];
        assert_eq!(instead("We have fourteen rooms, so fourteen chairs. What's the rent?", &chairs), [1]);
        let machines = ["A coffee machine rents for $95 a month.", "If you take five or more machines, the rent is $82 per machine a month.", "If you take over 20 machines, the rent is $74 per machine a month."];
        assert_eq!(instead("We'd need eight machines. What's one a month?", &machines), [0, 1]); // coffee machines and machines: both stay
        let lamps = ["Broken lamps are charged at £60 each.", "A lamp rents for £12 a day.", "Orders of 40 lamps or more pay £9 a lamp and day."];
        assert_eq!(instead("We have eighty lamps. What if one breaks?", &lamps), [0, 2]);
        assert_eq!(instead("We have eighty lamps. What's one a day?", &[lamps[1], lamps[0], lamps[2]]), [2]);
        assert_eq!(head("A payslip costs 38 kroner."), ["payslip"]);
        let coffee = ["A coffee machine rents for $95 a month.", "Coffee costs $14.50 per bag when you take 1 to 24 bags a month.", machines[1], machines[2]];
        assert_eq!(instead("We'd need eight machines. What's one a month?", &coffee), [0, 2]);
        assert!(!alike(coffee[0], coffee[1]) && alike(coffee[0], coffee[2]));
        assert!(quantities("What's one a month?").is_empty()); // "one" stands for the thing
        assert_eq!(instead("And for twenty machines?", &[machines[2], machines[0], machines[1]]), [2]);
        let bikes = ["An e-bike is leased for €89 per bike per month.", "An e-bike is leased for €79 per bike per month for fleets of 15 and up.", "A city bike is leased for €34 per bike per month when 20 bikes or more are taken.", "A cargo bike costs €145 per month, no matter how many are taken."];
        assert_eq!(instead("We're thinking about sixteen e-bikes. What's the monthly price?", &bikes), [1]);
        assert!(instead("Fourteen e-bikes. What's one?", &bikes).is_empty());
        assert!(instead("Thirty cargo bikes. What's one?", &[bikes[3], bikes[0], bikes[1], bikes[2]]).is_empty());
        let pages = ["Certified translations cost €44 per page, whatever the number of pages.", "Translation costs €27 per page for orders of 21 to 100 pages."];
        assert!(instead("We need sixty pages certified. What's a page?", &pages).is_empty());
        assert!(instead("Fourteen chairs. What's a deep clean?", &[chairs[2], chairs[0], chairs[1]]).is_empty());
        // A limit on all discounts is no tier of the discount.
        assert!(instead("Forty lifts and twenty percent off. Do we have a deal?", &["We never give more than 12% off, whatever the number of lifts.", "From 25 lifts on, we take off 8%."]).is_empty());
    }

    #[test]
    fn several_tiers_in_one_fact_are_shown_together() {
        let all = ["Volume discounts start at 15% for ten or more warehouses and reach 25% above thirty."];
        assert_eq!(with_line("We have forty warehouses. What do you take off?", "Discounts start at 15% for ten or more warehouses.", &all), [0]);
        assert!(with_line("We have forty warehouses. What do you take off?", "15% for ten or more, 25% above thirty.", &all).is_empty());
        assert_eq!(with_line("A pallet costs what for 80 pallets?", "A pallet costs €46.", &["A pallet costs €46 up to 50 pallets and €41 above that."]), [0]);
        assert_eq!(with_line("We have eight warehouses. What do we get?", "You get 15%.", &["From ten warehouses on, the discount is 15%."]), [0]);
    }

    #[test]
    fn the_quantity_can_be_in_the_question_before() {
        assert_eq!(meant("And what would that cost us?", "We'd need fourteen chairs."), "We'd need fourteen chairs.");
        assert_eq!(meant("What does a chair cost?", "We'd need fourteen chairs."), "What does a chair cost?");
        assert_eq!(meant("And what would three chairs cost, is that less?", "We'd need fourteen chairs."), "And what would three chairs cost, is that less?");
    }

    #[test]
    fn a_discount_their_number_earns_stands_next_to_the_price() {
        let facts = facts(&["The Business plan costs $1,900 per warehouse per month.", "Volume discounts start at 15% for ten or more warehouses and reach 25% above thirty.", "A pilot costs $5,000.", "Setting up costs $900 per site."]);
        let all: Vec<&Fact> = facts.iter().collect();
        let with = |said: &str, price: usize| discount(said, Some(&facts[price]), &all).map(|f| f.id.clone());
        assert_eq!(with("We have twelve warehouses. What would we pay?", 0).as_deref(), Some("f1"));
        for (said, price) in [("We have eight warehouses. What would we pay?", 0), ("What does the plan cost?", 0), ("We have twelve warehouses. What's the pilot?", 2), ("We have twelve sites. What's the setup?", 3), ("Twelve users. What would we pay?", 0)] {
            assert_eq!(with(said, price), None, "{said}");
        }
        let bikes = self::facts(&["An e-bike costs €79 a month for fleets of 15 and up.", "Contracts over 100 bikes get 7% off the leasing price."]);
        let both: Vec<&Fact> = bikes.iter().collect();
        assert!(discount("A hundred and fifty e-bikes. What's each?", Some(&bikes[0]), &both).is_some() && discount("Ninety e-bikes. What's each?", Some(&bikes[0]), &both).is_none());
        let sites = self::facts(&["The licence costs €30 per user per month.", "Contracts for ten or more sites get 5% off.", "Setting up costs €900.", "From 12 boxes a year on, 10% off the cups.", "Ten or more sites get 5% off, not together with other discounts."]);
        let some = |said: &str, price: usize, of: &[usize]| discount(said, Some(&sites[price]), &of.iter().map(|&i| &sites[i]).collect::<Vec<_>>()).is_some();
        assert!(some("Eighty users at twelve sites. What would we pay?", 0, &[0, 1, 2]) && !some("Eighty users at four sites. What would we pay?", 0, &[0, 1, 2]));
        assert!(!some("Twelve sites. What's the setup?", 2, &[0, 1, 2]) && !some("Eighty users and twenty boxes a year. What's a user?", 0, &[0, 3]) && !some("Eighty users at twelve sites. What would we pay?", 0, &[0, 4]));
        assert_eq!(discount("What comes off for forty warehouses?", None, &all).map(|f| f.id.as_str()), Some("f1"));
        assert!(discount("What comes off for five warehouses?", None, &all).is_none());
        let two = self::facts(&["From ten chairs on you get 5% off.", "From ten chairs on you get 8% off with the five-year lease."]);
        assert!(discount("Twenty chairs. What's off?", None, &two.iter().collect::<Vec<_>>()).is_none());
    }
}
