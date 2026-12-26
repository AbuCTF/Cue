//! The notes after a call: what they asked, and what is left to check. Both come from what Cue itself has heard and shown, word for word.
//! No model and no connection is needed, and nothing of the call leaves the PC for it.

use super::{Said, Shown, Who};
use serde::{Deserialize, Serialize};

/// A longer question is cut in `text`. `quote` has all of it.
const LONG: usize = 120;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Item {
    /// By the clock: "14:05"
    pub at: String,
    pub text: String,
    pub quote: String,
    /// What Cue showed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// notes.json
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Notes {
    pub asked: Vec<Item>,
    pub check: Vec<Item>,
    /// Only the other side was heard.
    pub only: bool,
}

/// `earlier`: what is there from before Cue was closed in the middle of the call.
pub fn make(earlier: &Notes, said: &[Said], clock: impl Fn(f64) -> String) -> Notes {
    let mut notes = earlier.clone();
    notes.only = !said.iter().any(|s| s.who == Who::You) && (earlier.only || *earlier == Notes::default());
    for s in said.iter().filter(|s| !s.shown.is_empty()) {
        let quote = question(&s.text);
        let item = Item { at: clock(s.t), text: cut(&quote), quote, ..Item::default() };
        let known: Vec<&Shown> = s.shown.iter().filter(|x| x.source.is_some()).collect();
        if !known.is_empty() {
            let mut sources: Vec<&str> = known.iter().filter_map(|x| x.source.as_deref()).collect();
            sources.dedup();
            let shown = known.iter().map(|x| x.line.as_str()).collect::<Vec<_>>().join(" ");
            add(&mut notes.asked, Item { shown: Some(shown), source: Some(sources.join(", ")), ..item.clone() });
        }
        if let Some(open) = s.shown.iter().find(|x| x.source.is_none()) {
            add(&mut notes.check, Item { shown: Some(open.line.clone()).filter(|l| !l.is_empty()), ..item });
        }
    }
    notes
}

/// The same question in the same words, with the same answer, is one entry. In other words it is a second one: nothing is lost by a guess.
fn add(list: &mut Vec<Item>, new: Item) {
    let words = |i: &Item| i.quote.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !matches!(*w, "" | "and" | "so" | "okay" | "ok" | "again" | "sorry")).map(str::to_string).collect::<Vec<_>>();
    if !list.iter().any(|old| old.shown == new.shown && words(old) == words(&new)) {
        list.push(new);
    }
}

/// Where each sentence begins and ends, as byte ranges.
fn sentences(text: &str) -> Vec<(usize, usize)> {
    let (mut out, mut from) = (vec![], 0);
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        if matches!(c, '.' | '?' | '!') && text[end..].chars().next().is_none_or(char::is_whitespace) {
            out.push((from, end));
            from = end;
        }
    }
    out.push((from, text.len()));
    out.into_iter().map(|(a, z)| (a + text[a..z].len() - text[a..z].trim_start().len(), z)).filter(|(a, z)| z > a && text[*a..*z].contains(char::is_alphanumeric)).collect()
}

/// The sentences that ask, or the last one if there is no question mark. With what was said right before, as far as it fits:
/// "We run everything on NetSuite. Is that going to be a headache" says nothing without its first half.
fn question(text: &str) -> String {
    let s = sentences(text);
    let Some(end) = s.iter().rposition(|x| text[x.0..x.1].ends_with('?')).or(s.len().checked_sub(1)) else { return text.into() };
    let mut from = end;
    while from > 0 && text[s[from - 1].0..s[end].1].chars().count() <= LONG {
        from -= 1;
    }
    // "Okay. Right." in front helps nobody.
    while from < end && text[s[from].0..s[from].1].split_whitespace().count() <= 2 && !text[s[from].0..s[from].1].ends_with('?') {
        from += 1;
    }
    text[s[from].0..s[end].1].into()
}

/// Cut at a word, and with a capital, because speech without full stops starts small.
fn cut(text: &str) -> String {
    let big: String = text.chars().take(1).flat_map(char::to_uppercase).chain(text.chars().skip(1)).collect();
    if big.chars().count() <= LONG {
        return big;
    }
    let short: String = big.chars().take(LONG).collect();
    format!("{} …", short.rsplit_once(' ').map_or(short.as_str(), |x| x.0).trim_end_matches([',', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_they_asked_and_what_is_open_comes_from_what_was_shown() {
        let shown = |line: &str, source: Option<&str>| Shown { line: line.into(), source: source.map(str::to_string) };
        let them = |t: f64, text: &str, shown: Vec<Shown>| Said { t, who: Who::Them, text: text.into(), shown };
        let said = [
            them(5.0, "Good morning.", vec![]),
            them(60.0, "Nice. How many customers do you have?", vec![shown("We have 138.", Some("deck"))]),
            them(120.0, "So how many customers do you have?", vec![shown("We have 138.", Some("deck"))]),
            them(130.0, "What is the price? And when could we start?", vec![shown("$1,900 a month.", Some("deck")), shown("I'll check the start date.", None)]),
            them(200.0, "Do you have the ISO?", vec![shown("I'll check that.", None)]),
            them(210.0, "Do you have a SOC 2?", vec![shown("I'll check that.", None)]),
            them(220.0, "And is there an office in Rome?", vec![shown("", None)]),
        ];
        let clock = |t: f64| format!("{}", t as u32);
        let notes = make(&Notes::default(), &said, clock);
        assert_eq!(notes.asked.iter().map(|i| (i.at.as_str(), i.shown.as_deref().unwrap())).collect::<Vec<_>>(), [("60", "We have 138."), ("130", "$1,900 a month.")]);
        assert_eq!(notes.check.iter().map(|i| (i.text.as_str(), i.shown.is_some())).collect::<Vec<_>>(), [("What is the price? And when could we start?", true), ("Do you have the ISO?", true), ("Do you have a SOC 2?", true), ("And is there an office in Rome?", false)]);
        assert!(notes.only);
        // What was there before Cue was closed stays, in front.
        let more = [them(300.0, "Do you have the ISO?", vec![shown("I'll check that.", None)]), them(310.0, "Who trains us?", vec![shown("I'll check that.", None)]), Said { t: 311.0, who: Who::You, text: "Hm.".into(), shown: vec![] }];
        let after = make(&notes, &more, clock);
        assert_eq!((after.check.len(), after.check[4].text.as_str(), after.asked.len(), after.only), (5, "Who trains us?", 2, false));
    }

    #[test]
    fn a_question_keeps_what_it_is_about() {
        assert_eq!(question("We run everything on NetSuite. Is that going to be a headache"), "We run everything on NetSuite. Is that going to be a headache");
        assert_eq!(question("Right. Okay. What does it cost? We have forty sites."), "What does it cost?");
        assert_eq!(question("Why? And who?"), "Why? And who?");
        let long = format!("We have {}sites. And we use NetSuite. Is that a problem?", "very ".repeat(30));
        assert_eq!(question(&long), "And we use NetSuite. Is that a problem?");
        assert_eq!((question("okay").as_str(), question("").as_str(), cut("and who trains us").as_str()), ("okay", "", "And who trains us"));
    }

    #[test]
    fn a_long_question_is_cut_only_on_the_page() {
        let long = format!("{}and is that all right?", "we have, as you know, many sites in the north ".repeat(6));
        let said = [Said { t: 0.0, who: Who::Them, text: long.clone(), shown: vec![Shown { line: "I'll check that.".into(), source: None }] }];
        let item = &make(&Notes::default(), &said, |_| String::new()).check[0];
        assert!(item.quote == long && item.text.ends_with(" …") && item.text.chars().count() <= LONG + 2);
    }
}
