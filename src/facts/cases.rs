//! Facts that differ only by the case they hold for: "inside the city, 45 minutes" and "outside the city, 2 hours".
//! An answer that leaves out the case is half true, and the person promises something the files don't say.
//! No list of conditions gets them all. So a fact is held against the others: what tells it apart from another one about the same thing has to be in the line.

use super::{Fact, is_date, is_money, tiers::{TIMES, number, single}};
use std::collections::HashSet;
use std::sync::LazyLock;

/// Words that say nothing about what a sentence is about. Those in APART are small too, but they tell one case from the other.
const SMALL: &str = "a an the and or of to in on at by for from with as is are was were be been has have had will would can could cannot do does did it its this that these those there their they we our us you your he she his her which who whom whose what than then so also about per each every any all most least off into within until since between while whether not no only one two three both either very just much many such own same whatever matter how compared \
    rate share number representing equal equals growth rose rise grew grow increased increase fell fall dropped decreased declined up down cost costs price pay pays paid get gets take takes taken \
    january february march april may june july august september october november december jan feb mar apr jun jul aug sep sept oct nov dec";
static LITTLE: LazyLock<HashSet<&str>> = LazyLock::new(|| SMALL.split_whitespace().collect());
const APART: [(&[&str], &[&str]); 4] = [(&["with"], &["without"]), (&["inside", "in the"], &["outside"]), (&["below", "under", "less"], &["above", "over", "more", "beyond"]), (&["before"], &["after"])];
const OTHER: [&str; 5] = ["other", "others", "else", "otherwise", "remaining"];
/// Behind these words a condition stands: "when a pump has stopped", "for other questions", "in Belgium".
const HEADS: [&str; 18] = ["when", "whenever", "if", "for", "outside", "inside", "with", "without", "during", "in", "on", "at", "from", "after", "before", "unless", "under", "while"];

/// What a value is a number of. Only two of the same kind can be about the same thing.
#[derive(Debug, PartialEq)]
enum Kind {
    Money,
    Percent,
    Time,
    Of(String),
    Bare,
}

struct Told<'a> {
    fact: &'a Fact,
    values: Vec<(Kind, String)>,
    about: HashSet<String>,
    /// Those of them that stand in a condition.
    under: HashSet<String>,
    /// Those that stand in "when a pump has stopped", or in front, as in "At weekends, ...". They name a case even without another fact.
    front: HashSet<String>,
    id: HashSet<String>,
    /// "For all other questions", "everything else"
    rest: bool,
}

/// The words in small letters, and whether a comma or a full stop comes after each.
fn tokens(s: &str) -> Vec<(String, bool)> {
    let text = s.replace('’', "'");
    let inside = |c: char| c.is_alphanumeric() || matches!(c, '€' | '£' | '$' | '%');
    // "(ARR)" says again what stands before it.
    let short = |t: &str| t.strip_prefix('(').and_then(|t| t.split_once(')')).is_some_and(|(t, _)| t.chars().all(|c| c.is_uppercase()));
    text.split_whitespace().filter(|t| !short(t)).map(str::to_lowercase).filter_map(|t| {
        let word = t.trim_matches(|c| !inside(c));
        let word = word.strip_suffix("'s").unwrap_or(word);
        (!word.is_empty()).then(|| (word.to_string(), t.ends_with([',', ';', '.', ':'])))
    }).collect()
}

/// "stopped" and "stops" are one word here, and so are "refurbished" and "refurbish".
fn stem(word: &str) -> String {
    let w = single(word);
    let cut = if w.len() > 5 && w.ends_with("ing") { 3 } else if w.len() > 4 && w.ends_with("ed") { 2 } else { 0 };
    let mut w = w[..w.len() - cut].to_string();
    if w.len() > 4 && w.ends_with('e') {
        w.pop();
    }
    let mut end = w.chars().rev();
    if w.len() > 4 && end.next().is_some_and(|c| c.is_ascii_alphabetic() && end.next() == Some(c)) {
        w.pop();
    }
    w
}

fn told(fact: &Fact) -> Told<'_> {
    let t = tokens(&fact.says);
    let word = |i: usize| t.get(i).map_or("", |t: &(String, bool)| t.0.as_str());
    let (mut values, mut about, mut under, mut front, mut open, mut i) = (vec![], HashSet::new(), HashSet::new(), HashSet::new(), false, 0);
    let comma = fact.says.contains(", ");
    let mut first = false;
    while i < t.len() {
        let (w, stop) = (word(i), t[i].1);
        if w.contains(|c: char| c.is_ascii_digit()) || number(w).is_some() {
            let mut at = i + 1;
            let mut value = w.to_string();
            while !stop && matches!(word(at), "working" | "business" | "calendar" | "full" | "million" | "billion" | "thousand" | "percent") {
                value += word(at);
                at += 1;
            }
            let unit = single(word(at));
            let kind = if is_money(w) && !w.ends_with('%') || matches!(word(at), "euros" | "dollars" | "pounds" | "francs" | "kroner" | "kronor" | "rupees") {
                Some(Kind::Money)
            } else if w.ends_with('%') || value.ends_with("percent") {
                Some(Kind::Percent)
            } else if is_date(w) {
                None
            } else if TIMES.contains(&unit.as_str()) {
                value += &unit;
                at += 1;
                Some(Kind::Time)
            } else if w == "one" {
                None // "within one country" counts nothing
            } else if unit.is_empty() || stop || !unit.starts_with(char::is_alphabetic) || LITTLE.contains(unit.as_str()) {
                Some(Kind::Bare)
            } else {
                Some(Kind::Of(stem(&unit)))
            };
            values.extend(kind.map(|k| (k, value)));
            // What is counted belongs to what the fact is about.
            open = open && !t[i..at.min(t.len())].iter().any(|t| t.1);
            first = first && open;
            i = at;
            continue;
        }
        if HEADS.contains(&w) {
            open = true;
            first = first || i == 0 && comma || matches!(w, "when" | "whenever" | "if");
        }
        if !w.contains('\'') && !LITTLE.contains(w) && !HEADS.contains(&w) && !APART.iter().any(|(a, b)| a.contains(&w) || b.contains(&w)) {
            about.insert(stem(w));
            if open {
                under.insert(stem(w));
                if first {
                    front.insert(stem(w));
                }
            }
        }
        (open, first) = (open && !stop, first && !stop);
        i += 1;
    }
    let rest = (0..t.len()).any(|i| OTHER.contains(&word(i)) && !(i > 0 && word(i - 1) == "each") && (i < 3 || under.contains(&stem(word(i)))));
    let id = fact.id.split('_').filter(|w| !w.contains(|c: char| c.is_ascii_digit())).map(stem).collect();
    Told { fact, values, about, under, front, id, rest }
}

impl Told<'_> {
    /// Prices by quantity are for `tiers`.
    fn by_quantity(&self) -> bool {
        self.values.iter().any(|v| v.0 == Kind::Money) && self.values.iter().any(|v| matches!(v.0, Kind::Of(_) | Kind::Bare))
    }

    fn same_kind(&self, o: &Told) -> bool {
        let mut shared = self.values.iter().filter(|v| v.0 != Kind::Bare).flat_map(|v| o.values.iter().filter(move |w| w.0 == v.0).map(move |w| w.1 != v.1)).peekable();
        shared.peek().is_some() && shared.all(|differs| differs) && !self.by_quantity() && !o.by_quantity()
    }

    /// Whether both are about the same thing, with another value.
    fn pairs(&self, o: &Told) -> bool {
        let enough = |a: &HashSet<String>, b: &HashSet<String>| {
            let shared = a.intersection(b).count();
            shared >= 2 && shared * 5 >= a.len().min(b.len()) * 3
        };
        self.fact.id != o.fact.id && self.same_kind(o) && (enough(&self.about, &o.about) || enough(&self.id, &o.id))
    }

    /// "with" if the other one says "without".
    fn apart(&self, o: &Told) -> Vec<&'static str> {
        let has = |t: &Told, w: &[&str]| holds(&t.fact.says, w);
        APART.iter().flat_map(|(a, b)| [(*a, *b), (*b, *a)]).filter(|(mine, his)| has(self, mine) && !has(self, his) && has(o, his)).flat_map(|(mine, _)| mine.iter().copied()).collect()
    }

    /// The words that tell this fact apart from the other one, those of its condition if it has one. If any of them is in the line, the line says which case it is.
    fn telling(&self, o: &Told) -> HashSet<String> {
        let own: HashSet<String> = self.about.difference(&o.about).cloned().collect();
        let mut case: HashSet<String> = self.under.intersection(&own).cloned().collect();
        case.extend(self.apart(o).into_iter().map(String::from));
        if self.rest && !o.rest {
            case.extend(OTHER.map(String::from));
        }
        if case.is_empty() { own } else { case }
    }
}

fn holds(s: &str, any: &[&str]) -> bool {
    let words: Vec<String> = tokens(s).into_iter().map(|t| t.0).collect();
    let text = format!(" {} ", words.join(" "));
    any.iter().any(|w| text.contains(&format!(" {w} ")))
}

fn names(s: &str, any: &HashSet<String>) -> bool {
    tokens(s).iter().any(|t| any.contains(&stem(&t.0))) || any.iter().any(|w| holds(s, &[w]))
}

/// Whether the line leaves out the case its fact holds for. If they named the case themselves, it may.
pub(super) fn half(said: &str, fact: &Fact, line: &str, all: &[&Fact]) -> bool {
    if line == fact.says {
        return false;
    }
    let mine = told(fact);
    if mine.values.is_empty() {
        return false;
    }
    if mine.rest && !holds(line, &OTHER) && !holds(said, &["other", "else", "normal", "usual"]) {
        return true;
    }
    // "How long until it runs again?" gets a restore from a backup, which is something else than an outage.
    if holds(&fact.says, &["backup"]) && ["restor", "restoring", "restored"].iter().any(|w| names(&fact.says, &HashSet::from([w.to_string()]))) && !names(line, &HashSet::from(["backup".into()])) && !names(said, &HashSet::from(["backup".into(), "restor".into()])) {
        return true;
    }
    let others: Vec<Told> = all.iter().map(|f| told(f)).collect();
    // A word that many facts have, such as "clinic", doesn't name the case. Nor does "with" in a question.
    let rare = |words: &HashSet<String>| -> HashSet<String> {
        let often = |w: &String| others.iter().filter(|t| t.about.contains(w)).count();
        let least = words.iter().map(often).min().unwrap_or(0).max(1);
        words.iter().filter(|w| often(w) <= 3 * least && *w != "with" && *w != "in the").cloned().collect()
    };
    let front = rare(&mine.front);
    if !mine.rest && !front.is_empty() && !names(line, &front) && !names(said, &front) {
        return true;
    }
    others.iter().filter(|o| mine.pairs(o)).any(|o| {
        let words = mine.telling(o);
        !words.is_empty() && !names(line, &words) && !names(said, &rare(&words))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(id: &str, says: &str) -> Fact {
        Fact { id: id.into(), says: says.into(), quote: says.into(), file: "deck.md".into(), place: String::new(), asked: None }
    }

    fn check(facts: &[Fact], id: &str, said: &str, line: &str) -> bool {
        let all: Vec<&Fact> = facts.iter().collect();
        let f = all.iter().find(|f| f.id == id).unwrap();
        half(said, f, line, &all)
    }

    #[test]
    fn a_line_says_which_case_it_is_about() {
        let facts = [
            fact("callback_stopped", "When a pump has stopped, a technician calls back within 20 minutes."),
            fact("callback_other", "For every other question, Varden gets back in 2 working days."),
            fact("reach_city", "An engineer reaches a stuck lift within 45 minutes inside the city."),
            fact("reach_outside", "An engineer reaches a stuck lift within 2 hours outside the city."),
            fact("service_contract", "Full service costs €210 per lift per month with the three-year contract."),
            fact("service_no_contract", "Without the three-year contract, full service costs €265 per lift per month."),
            fact("margin_europe", "The Adjusted EBITDA margin for Europe was 12% in 2026."),
            fact("margin_americas", "The Adjusted EBITDA margin for the Americas was 4% in 2026."),
            fact("warranty_new", "New pumps have a warranty of 3 years."),
            fact("warranty_refurbished", "Refurbished pumps have a warranty of 9 months."),
            fact("organic_share_netherlands", "Corvin's share of organic food in the Netherlands was 71% last year."),
            fact("organic_share_belgium", "Corvin's share of organic food in Belgium was 44% last year."),
            fact("backup_restore", "A full restore from a backup takes about 4 hours."),
        ];
        for (id, said, line, half) in [
            ("callback_other", "How quickly do you get back to us?", "We get back to you in 2 working days.", true),
            ("callback_other", "How quickly do you get back to us?", "For other questions, in 2 working days.", false),
            ("callback_other", "And for everything else?", "We get back to you in 2 working days.", false),
            ("callback_stopped", "You call back within twenty minutes, I gather?", "A technician calls back within 20 minutes.", true),
            ("callback_stopped", "Our pump has stopped. When do we hear from you?", "A technician calls back within 20 minutes.", false),
            ("reach_outside", "How fast is somebody there?", "An engineer is there within 2 hours.", true),
            ("reach_city", "How fast is somebody there?", "Within 45 minutes in the city.", false),
            ("reach_outside", "We're outside the city. How fast is somebody there?", "An engineer is there within 2 hours.", false),
            ("service_contract", "What does full service cost per lift?", "Full service costs €210 per lift per month.", true),
            ("service_no_contract", "And without the contract?", "That's €265 per lift per month.", false),
            ("margin_americas", "What's your margin?", "Our margin was 4% in 2026.", true),
            ("warranty_new", "How long is the warranty?", "New pumps have a 3-year warranty.", false),
            ("warranty_refurbished", "How long is the warranty?", "The warranty is 9 months.", true),
            ("organic_share_belgium", "How much of it is organic in Belgium?", "In Belgium, 44% was organic last year.", false),
            ("backup_restore", "What happens when the system goes down?", "A full restore takes about 4 hours.", true),
            ("backup_restore", "How long does a restore take?", "A full restore takes about 4 hours.", false),
        ] {
            assert_eq!(check(&facts, id, said, line), half, "{said} {line}");
        }
    }

    #[test]
    fn facts_about_different_things_are_no_cases() {
        let facts = [
            fact("nrr", "The Net Revenue Retention Rate (NRR) was 104% in 2026."),
            fact("growth", "Net Revenue growth was 6% in 2026."),
            fact("largest", "The largest customer is 11% of recurring revenue."),
            fact("top_five", "The top five customers together are 34% of recurring revenue."),
            fact("arr_2025", "Annual recurring revenue was $2.6 million in Sep 2025."),
            fact("arr_2026", "Annual recurring revenue was $4.2 million in Sep 2026."),
            fact("rest", "Data at rest is encrypted with AES-256."),
            fact("transit", "Data in transit is encrypted with TLS 1.3."),
            fact("bike", "A city bike is leased for €39 per bike per month."),
            fact("bikes", "A city bike is leased for €34 per bike per month when 20 bikes or more are taken."),
            fact("truck", "If a truck breaks down, another one takes over the load within 3 hours."),
            fact("opex", "Operating expenses and other income were £53.6m in 2026."),
        ];
        for (id, said, line) in [
            ("nrr", "Do customers spend more over time?", "Net revenue retention was 104% in 2026."),
            ("growth", "How fast are you growing?", "Net revenue grew 6% in 2026."),
            ("largest", "How big is your biggest customer?", "Our largest customer is 11% of recurring revenue."),
            ("arr_2026", "What's your recurring revenue?", "Recurring revenue was $4.2 million in Sep 2026."),
            ("rest", "Can someone read our data?", "Stored data is encrypted with AES-256."),
            ("bikes", "What are thirty city bikes?", "That's €34 per bike per month."),
            ("truck", "What if a truck breaks down?", "Another one takes over within 3 hours."),
            ("opex", "What were your operating expenses?", "They were £53.6m in 2026."),
        ] {
            assert!(!check(&facts, id, said, line), "{said} {line}");
        }
    }
}
