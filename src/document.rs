//! Turns a file into plain text, in parts: the pages of a PDF, the slides of a deck, the sheets of a workbook.

use calamine::{Data, ExcelDateTime, ExcelDateTimeType, Reader as _, Xlsx};
use pdf_extract::{Document, Object};
use quick_xml::events::Event;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::Path;

pub const KINDS: &[&str] = &["pdf", "docx", "pptx", "xlsx", "csv", "txt", "md"];
const MOST: usize = 200_000; // characters, about 80 pages

#[derive(Debug, PartialEq)]
pub struct Part {
    /// "page 4", "slide 2", "Prices sheet". Empty if the file has no such parts.
    pub place: String,
    pub text: String,
}

/// The parts of a file, and how many of its charts weren't read, or not all of them. The error is short enough to stand next to the file's name.
pub fn read(path: &Path) -> Result<(Vec<Part>, usize), String> {
    let kind = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if !KINDS.contains(&kind.as_str()) {
        return Err("Can't read this kind".into());
    }
    let bytes = std::fs::read(path).map_err(|_| "Can't open this file")?;
    let pictures = kind == "pdf" || matches!(kind.as_str(), "docx" | "pptx") && has_pictures(&bytes);
    // A damaged file must not take the app down with it, whatever the library does.
    let parts = std::panic::catch_unwind(|| match kind.as_str() {
        "pdf" => pdf(&bytes).map(|p| (p, 0)),
        "docx" => word(&bytes),
        "pptx" => slides(&bytes),
        "xlsx" => sheets(bytes).map(|p| (p, 0)), // a chart there shows the cells, and those are read
        _ => Some((vec![Part { place: String::new(), text: String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_string() }], 0)),
    });
    let (mut parts, unread) = parts.ok().flatten().ok_or("This file is damaged or locked")?;
    parts.retain(|p| !p.text.trim().is_empty());
    match parts.iter().map(|p| p.text.chars().count()).sum::<usize>() {
        0 if unread > 0 => Err("Couldn’t read the charts".into()),
        0 if pictures => Err("Only pictures, no text".into()),
        0 => Err("This file is empty".into()),
        n if n > MOST => Err("Too long for one meeting".into()),
        _ => Ok((parts, unread)),
    }
}

fn pdf(bytes: &[u8]) -> Option<Vec<Part>> {
    let mut doc = pdf_extract::Document::load_mem(bytes).ok()?;
    if doc.is_encrypted() {
        doc.decrypt("").ok()?;
    }
    let fonts: Vec<_> = doc.objects.iter().filter_map(|(id, object)| Some((*id, with_every_width(object, &doc)?))).collect();
    doc.objects.extend(fonts);
    // A page that can't be read refuses the file. Otherwise its facts would be missing and nobody would know.
    doc.get_pages().into_keys().map(|n| {
        let mut text = String::new();
        pdf_extract::output_doc_page(&doc, &mut pdf_extract::PlainTextOutput::new(&mut text), n).ok()?;
        Some(Part { place: format!("page {n}"), text: apart(&text) })
    }).collect()
}

/// Calibri and others draw "ff", "fi" and "fl" as one letter, and the PDF says so: "Staﬀ". The model writes "Staff", and its quote has to be found.
fn apart(text: &str) -> String {
    const JOINED: [(char, &str); 7] = [('ﬀ', "ff"), ('ﬁ', "fi"), ('ﬂ', "fl"), ('ﬃ', "ffi"), ('ﬄ', "ffl"), ('ﬅ', "st"), ('ﬆ', "st")];
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match JOINED.iter().find(|j| j.0 == c) {
            Some(j) => out.push_str(j.1),
            None => out.push(c),
        }
    }
    out
}

/// A font can give the widths of its letters one by one, "3 [278 556]", or for a range, "19 28 556". pdf-extract 0.12.1 takes a range for an empty one,
/// so the font's default width counts, the next letter seems too far away, and Calibri's digits come out as "1 8 8". Chrome writes digits as a range.
/// So every range is written out one by one here. None if there is nothing to change.
fn with_every_width(object: &Object, doc: &Document) -> Option<Object> {
    const MOST: usize = 100_000; // glyphs. A font has 65,536 at most, a broken file can claim more
    match object {
        Object::Array(list) => {
            let new: Vec<_> = list.iter().map(|o| with_every_width(o, doc)).collect();
            new.iter().any(Option::is_some).then(|| Object::Array(new.into_iter().zip(list).map(|(n, old)| n.unwrap_or_else(|| old.clone())).collect()))
        }
        Object::Dictionary(old) if old.has(b"CIDSystemInfo") && old.has(b"FontDescriptor") => {
            let mut font = old.clone();
            // The library knows a default width only as a whole number.
            if let Some(Object::Real(width)) = old.get(b"DW").ok().map(|w| follow(w, doc)) {
                font.set("DW", Object::Integer(width.round() as i64));
            }
            let Some(Object::Array(list)) = old.get(b"W").ok().map(|w| follow(w, doc)) else { return Some(Object::Dictionary(font)) };
            let (mut widths, mut i, mut glyphs) = (vec![], 0, 0);
            while let (Some(first), Some(second)) = (list.get(i), list.get(i + 1)) {
                let (first, second) = (follow(first, doc), follow(second, doc));
                if let Object::Array(each) = second {
                    widths.extend([first.clone(), Object::Array(each.iter().map(|w| follow(w, doc).clone()).collect())]);
                    i += 2;
                    continue;
                }
                let (from, to, width) = (first.as_i64().ok()?, second.as_i64().ok()?, follow(list.get(i + 2)?, doc));
                let many = usize::try_from(to.checked_sub(from)?.checked_add(1)?).ok()?;
                glyphs += many.min(MOST + 1);
                if glyphs > MOST {
                    return None;
                }
                widths.extend([first.clone(), Object::Array(vec![width.clone(); many])]);
                i += 3;
            }
            font.set("W", Object::Array(widths));
            Some(Object::Dictionary(font))
        }
        // A composite font can hold the font itself, without a reference.
        Object::Dictionary(font) => {
            let inner = with_every_width(font.get(b"DescendantFonts").ok()?, doc)?;
            let mut font = font.clone();
            font.set("DescendantFonts", inner);
            Some(Object::Dictionary(font))
        }
        _ => None,
    }
}

fn follow<'a>(object: &'a Object, doc: &'a Document) -> &'a Object {
    doc.dereference(object).map_or(object, |(_, o)| o)
}

fn word(bytes: &[u8]) -> Option<(Vec<Part>, usize)> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut text = office_text(&inside(&mut zip, "word/document.xml")?)?;
    for notes in ["word/footnotes.xml", "word/endnotes.xml"] {
        text += &inside(&mut zip, notes).and_then(|x| office_text(&x)).unwrap_or_default();
    }
    let (more, unread) = drawings(&mut zip, "word", "word/_rels/document.xml.rels");
    text += &more;
    Some((vec![Part { place: String::new(), text }], unread))
}

fn slides(bytes: &[u8]) -> Option<(Vec<Part>, usize)> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    // Slides are shown in the order the presentation lists them, which isn't always the order of their file names.
    let list = inside(&mut zip, "ppt/presentation.xml")?;
    let files = links(&inside(&mut zip, "ppt/_rels/presentation.xml.rels")?)?;
    let (mut parts, mut unread) = (vec![], 0);
    for id in attributes(&list, "sldId", "id")? {
        let Some(file) = files.get(&id).map(|f| f.trim_start_matches('/').trim_start_matches("ppt/").to_string()) else { continue };
        let mut text = office_text(&inside(&mut zip, &format!("ppt/{file}"))?)?;
        let name = file.rsplit('/').next().unwrap_or_default().to_string();
        let rels = format!("ppt/slides/_rels/{name}.rels");
        let (more, left) = drawings(&mut zip, "ppt", &rels);
        text += &more;
        unread += left;
        let notes = inside(&mut zip, &rels).and_then(|x| links(&x)).unwrap_or_default();
        if let Some(n) = notes.values().find(|f| f.contains("notesSlide")) {
            text += &inside(&mut zip, &linked("ppt", n)).and_then(|x| office_text(&x)).unwrap_or_default();
        }
        parts.push(Part { place: format!("slide {}", parts.len() + 1), text });
    }
    Some((parts, unread))
}

/// The text of charts and SmartArt. They are files of their own, and the page or slide only points to them.
/// One that can't be read is left out. It must not cost the whole file, so the second number says how many charts weren't read, or not all of them.
fn drawings(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, folder: &str, rels: &str) -> (String, usize) {
    let (mut text, mut unread) = (String::new(), 0);
    let files = inside(zip, rels).and_then(|x| links(&x)).unwrap_or_default();
    // By the number in the name, so that chart2 comes before chart10.
    let mut files: Vec<&String> = files.values().collect();
    files.sort_by_key(|f| (f.len(), f.to_string()));
    for file in files {
        let name = file.rsplit('/').next().unwrap_or_default();
        let is_chart = file.contains("charts/") && name.starts_with("chart") && name.ends_with(".xml");
        if !is_chart && !file.contains("diagrams/data") {
            continue;
        }
        let xml = inside(zip, &linked(folder, file));
        let read = match xml {
            Some(x) if is_chart => chart(&x),
            Some(x) => office_text(&x).map(|t| (t, true)),
            None => None,
        };
        let (new, whole) = read.unwrap_or_default();
        // SmartArt has an empty paragraph for every shape without words.
        text += &new.lines().filter(|l| !l.trim().is_empty()).fold(String::from("\n"), |t, l| t + l + "\n");
        unread += usize::from(is_chart && !whole);
    }
    (text, unread)
}

/// A linked file's full name. "../charts/chart1.xml", "charts/chart1.xml" and "/ppt/charts/chart1.xml" all happen.
fn linked(folder: &str, target: &str) -> String {
    target.strip_prefix('/').map_or_else(|| format!("{folder}/{}", target.trim_start_matches("../")), str::to_string)
}

fn has_pictures(bytes: &[u8]) -> bool {
    zip::ZipArchive::new(Cursor::new(bytes)).is_ok_and(|z| z.file_names().flatten().any(|n| n.contains("/media/")))
}

/// A value in a chart: the number as it is stored, and the format it is shown in.
type Point = (String, String);

#[derive(Default)]
struct Series {
    name: String,
    /// The lowest level first: the quarter, then the year above it.
    labels: Vec<BTreeMap<u32, Point>>,
    values: BTreeMap<u32, Point>,
    /// How the labels on the chart show the values, if that isn't how they are stored.
    format: Option<String>,
    /// The two axes it stands on, the one with the values last.
    axes: Vec<String>,
    /// A bar without a fill only holds up the one above it.
    clear: bool,
    /// Its labels are numbers on an axis, as in a cloud of points.
    across: bool,
}

#[derive(Default)]
struct Axis {
    title: String,
    format: Option<String>,
    /// The axis shows millions, and the values are stored in full. An empty word is a unit nobody says, such as hundreds.
    unit: Option<(f64, &'static str)>,
}

impl Series {
    /// "2025, Q3". An upper level names only the first of its columns.
    fn label(&self, i: u32, from_1904: bool, axis: Option<&str>) -> String {
        // Without its lowest level it would say "2025" for a quarter.
        if !self.labels.first().is_some_and(|l| l.contains_key(&i)) {
            return String::new();
        }
        let of = |(level, l): (usize, &BTreeMap<u32, Point>)| if level == 0 { l.get(&i) } else { l.range(..=i).next_back().map(|(_, p)| p) }.map(|(v, f)| {
            // Dates are stored as a count of days, and sometimes only the axis says that they are dates. 2023 is a year and no day in 1905.
            let format = axis.filter(|a| is_day(a) && !is_day(f) && v.trim().parse::<f64>().is_ok_and(|n| n > 10_000.0)).unwrap_or(f);
            shown(v, format, from_1904, true)
        });
        self.labels.iter().enumerate().rev().filter_map(of).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(", ")
    }
}

/// A chart as text: its titles, then one line for each value with the name of its series and its label, "Parcels, 2025: 41".
/// In a table the model could take the wrong column. A value whose label or series has no name is left out: a wrong year next to a right number is worse than none.
/// Also says whether every value is there. The newer kinds, such as a waterfall, are written differently and give none.
fn chart(xml: &str) -> Option<(String, bool)> {
    const MANY: usize = 100;
    let mut reader = quick_xml::Reader::from_str(xml);
    let (mut path, mut titles, mut all) = (Vec::<String>::new(), String::new(), Vec::<Series>::new());
    let (mut at, mut format, mut text) = (0, String::new(), String::new());
    let (mut own, mut for_all, mut from_1904) = (None, None, false);
    let (mut axes, mut this, mut on, mut placed) = (BTreeMap::<String, Axis>::new(), String::new(), vec![], 0);
    loop {
        let event = reader.read_event().ok()?;
        match &event {
            Event::Start(e) | Event::Empty(e) => {
                let name = e.local_name().as_ref().to_string();
                let value = |n: &str| e.try_get_attribute(n).ok().flatten().and_then(|a| quick_xml::escape::unescape(&a.value).ok().map(|v| v.into_owned()));
                let inside = |n: &str| path.iter().any(|p| p == n);
                match name.as_str() {
                    // What newer versions add, such as a series that is switched off, isn't on the chart.
                    _ if inside("extLst") => {}
                    "ser" => all.push(Series::default()),
                    "axId" if path.last().is_some_and(|p| p.ends_with("Ax")) => {
                        this = value("val")?;
                        if inside("dateAx") {
                            axes.entry(this.clone()).or_default().format = Some("d mmm yyyy".into());
                        }
                    }
                    "axId" => on.push(value("val")?),
                    "noFill" if path.last().is_some_and(|p| p == "spPr") && path.iter().rev().nth(1).is_some_and(|p| p == "ser") => all.last_mut()?.clear = true,
                    "builtInUnit" => {
                        axes.entry(this.clone()).or_default().unit = Some(match value("val")?.as_str() {
                            "thousands" => (1e3, "thousand"),
                            "millions" => (1e6, "million"),
                            "billions" => (1e9, "billion"),
                            "trillions" => (1e12, "trillion"),
                            _ => (1.0, ""),
                        });
                    }
                    // The format of a date axis counts even if it is the one of the cells.
                    "numFmt" if inside("dateAx") => axes.entry(this.clone()).or_default().format = value("formatCode").filter(|f| is_day(f)).or(Some("d mmm yyyy".into())),
                    "custUnit" => axes.entry(this.clone()).or_default().unit = Some((1.0, "")),
                    "numRef" | "numLit" | "strRef" | "strLit" | "multiLvlStrRef" => format.clear(),
                    "lvl" if inside("cat") => all.last_mut()?.labels.push(BTreeMap::new()),
                    "pt" => {
                        at = value("idx").and_then(|a| a.parse().ok())?;
                        own = value("formatCode");
                    }
                    "date1904" => from_1904 = value("val").is_none_or(|v| v == "1" || v == "true"),
                    "numFmt" if value("sourceLinked").is_some_and(|v| v == "0" || v == "false") => {
                        let code = value("formatCode").filter(|f| f.contains(['0', '#']) || is_day(f));
                        if inside("dLbl") {
                            // It is about one label only.
                        } else if inside("dLbls") && inside("ser") {
                            all.last_mut()?.format = code;
                        } else if inside("dLbls") {
                            for_all = code;
                        } else if inside("valAx") || inside("catAx") {
                            axes.entry(this.clone()).or_default().format = code;
                        }
                    }
                    _ => {}
                }
                if matches!(event, Event::Start(_)) {
                    text.clear();
                    path.push(name);
                }
            }
            Event::Text(t) => text.push_str(&t.xml10_content()),
            Event::GeneralRef(r) => match r.resolve_char_ref() {
                Ok(Some(c)) => text.push(c),
                _ => text.push_str(quick_xml::escape::resolve_predefined_entity(&r.xml10_content()).unwrap_or(" ")),
            },
            Event::End(_) => {
                let name = path.pop()?;
                let inside = |n: &str| path.iter().any(|p| p == n);
                match name.as_str() {
                    _ if inside("extLst") => {}
                    "t" if inside("title") && path.iter().any(|p| p.ends_with("Ax")) => axes.entry(this.clone()).or_default().title += &text,
                    "t" if inside("title") => titles += &text,
                    "p" if inside("title") && !path.iter().any(|p| p.ends_with("Ax")) => titles.push('\n'),
                    // The axes of a group of series stand behind them.
                    n if n.ends_with("Chart") => {
                        all.iter_mut().skip(placed).for_each(|s| s.axes = on.clone());
                        placed = all.len();
                        on.clear();
                    }
                    "formatCode" => format = std::mem::take(&mut text),
                    "v" if inside("ser") => {
                        let point = (std::mem::take(&mut text), own.clone().unwrap_or_else(|| format.clone()));
                        let s = all.last_mut()?;
                        if inside("tx") {
                            s.name = [s.name.as_str(), point.0.trim()].join(" ").trim().to_string(); // the name can take two cells
                        } else if inside("cat") || inside("xVal") {
                            s.across = inside("xVal");
                            if s.labels.is_empty() {
                                s.labels.push(BTreeMap::new());
                            }
                            s.labels.last_mut()?.insert(at, point);
                        } else if inside("val") || inside("yVal") {
                            s.values.insert(at, point);
                        }
                    }
                    _ => {}
                }
                text.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    all.retain(|s| !s.values.is_empty());
    let mut whole = !all.is_empty() && !all.iter().any(|s| s.clear);
    all.retain(|s| !s.clear);
    let none = Axis::default();
    let axis = |s: &Series, n: usize| s.axes.get(n).and_then(|a| axes.get(a)).unwrap_or(&none);
    let tidy = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    // What the values are stands at their axis, "in thousands". With two of them it belongs to the series, not to the chart.
    let shared = all.iter().all(|s| s.axes.get(1) == all[0].axes.get(1));
    let mut head: Vec<String> = titles.lines().map(tidy).filter(|l| !l.is_empty()).collect();
    if shared && let Some(s) = all.first() {
        let along = if s.across { String::new() } else { tidy(&axis(s, 0).title) };
        head.extend([along, tidy(&axis(s, 1).title)].into_iter().filter(|t| !t.is_empty()));
    }
    let (several, too_many) = (all.len() > 1, all.iter().map(|s| s.values.len()).sum::<usize>() > MANY);
    let mut lines: Vec<(String, String)> = vec![];
    for s in &all {
        let (across, up) = (axis(s, 0), axis(s, 1));
        if several && s.name.is_empty() || up.unit.is_some_and(|u| u.1.is_empty()) {
            whole = false;
            continue;
        }
        let measure = if shared { String::new() } else { tidy(&up.title) };
        let ends = [s.values.keys().next().copied(), s.values.keys().next_back().copied()];
        for (i, (value, stored)) in &s.values {
            let label = s.label(*i, from_1904, across.format.as_deref());
            let number = value.trim().parse::<f64>().ok().filter(|n| n.is_finite());
            // A chart with a point for every day would push out everything else. Its two ends say how it went.
            let (Some(number), false, false) = (number, too_many && !ends.contains(&Some(*i)), label.is_empty() && s.values.len() > 1) else {
                whole = false;
                continue;
            };
            let number = (number / up.unit.map_or(1.0, |u| u.0)).to_string();
            let mut value = with_unit(&number, stored, s.format.as_ref().or(for_all.as_ref()).map(String::as_str), up.format.as_deref());
            if let Some((_, word)) = up.unit.filter(|_| !value.contains(char::is_alphabetic)) {
                value = format!("{value} {word}");
            }
            // "In thousands" often stands only in a title. A 410 that means 410,000 is the worst mistake a chart can cause.
            let words = value.trim_start_matches(|c: char| !c.is_ascii_digit()).trim_start_matches(|c: char| !c.is_alphabetic());
            if !value.contains('%') && matches!(words, "" | "k" | "m" | "bn" | "thousand" | "million" | "billion") {
                // Over several series a title doesn't say whose unit it is: under "Revenue (£m)" there can be a line for staff, and 21 people are not £21m.
                let whole_chart = || match unit_in(&titles, false) {
                    u @ Unit::One(..) if all.len() > 1 || two_things(&titles) && !s.name.is_empty() && !stands_before(&titles, &s.name, &u) => Unit::Unclear,
                    u => u,
                };
                let named = [unit_in(&s.name, true), unit_in(&up.title, true)].into_iter().find(|u| *u != Unit::None).unwrap_or_else(whole_chart);
                match named {
                    // The size is there already, only the currency may be missing.
                    Unit::One(sign, _) if !words.is_empty() => value = in_unit(&value, sign, ""),
                    _ if !words.is_empty() => {}
                    // "Revenue was 4.2" is a wrong number to anyone who hears it.
                    Unit::Unclear => {
                        whole = false;
                        continue;
                    }
                    // 0.08 is 8% in one file and 0.08% in the next.
                    Unit::One(_, "%") if s.values.values().all(|v| v.0.trim().parse::<f64>().is_ok_and(|n| n.abs() <= 1.0)) => {
                        whole = false;
                        continue;
                    }
                    Unit::One(sign, unit) => value = in_unit(&value, sign, unit),
                    Unit::None => {}
                }
            }
            // "Distance in km 10" for a point that stands at 10.
            let label = if s.across { format!("{} {label}", tidy(&across.title)).trim().to_string() } else { label };
            let name = [s.name.as_str(), &measure, &label].into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ");
            lines.push((name, value));
        }
    }
    // Two different values with the same name: nobody could say which is which.
    let twice = |l: &(String, String)| lines.iter().any(|o| o.0 == l.0 && o.1 != l.1);
    let clear: Vec<String> = lines.iter().filter(|l| !twice(l)).map(|(n, v)| if n.is_empty() { format!("{v}\n") } else { format!("{n}: {v}\n") }).collect();
    whole = whole && clear.len() == lines.len();
    // A title alone would say nothing that can be asked about.
    Some((if clear.is_empty() { String::new() } else { format!("Chart: {}\n{}", head.join(", "), clear.concat()) }, whole))
}

/// A format that says nothing about the unit.
fn is_plain(format: &str) -> bool {
    matches!(format.split(';').next().unwrap_or_default().trim_end_matches([' ', '_', ')']), "" | "General" | "0" | "0.0" | "0.00" | "#,##0" | "#,##0.0" | "#,##0.00")
}

/// The part of a format for positive numbers, without what stands in brackets, such as a color or a language.
fn bare(format: &str) -> String {
    let mut code = format.split(';').next().unwrap_or_default().to_lowercase();
    while let (Some(a), Some(b)) = (code.find('['), code.find(']')) && a < b {
        code.replace_range(a..=b, "");
    }
    code
}

fn is_day(format: &str) -> bool {
    let code = bare(format);
    code != "general" && !code.contains(['0', '#', 'h']) && code.contains(['y', 'm', 'd'])
}

/// A value with the sign and the unit it has on the chart: from its label, from its cell, and if neither says anything from its axis.
fn with_unit(value: &str, stored: &str, label: Option<&str>, axis: Option<&str>) -> String {
    match label {
        Some(l) if !is_plain(l) => shown(value, l, false, false),
        _ if !is_plain(stored) => shown(value, stored, false, false),
        Some(l) => on_axis(&shown(value, l, false, false).replace(',', ""), stored, axis),
        None => on_axis(value, stored, axis),
    }
}

/// A value whose own format says nothing gets the sign and the unit of its axis: "£4.2m".
fn on_axis(value: &str, stored: &str, axis: Option<&str>) -> String {
    let first = section(axis.filter(|a| !is_plain(a)).unwrap_or_default(), value.trim().parse().unwrap_or_default());
    if let (Ok(n), Some(from), Some(to)) = (value.trim().parse::<f64>(), first.find(['0', '#']), first.rfind(['0', '#'])) && first[from..=to].chars().all(|c| matches!(c, '0' | '#' | '.' | ',')) {
        let number = if first[from..=to].contains(',') { "#,##0" } else { "0" };
        return cell(&Data::Float(n), &format!("{}{number}{}", &first[..from], &first[to + 1..]));
    }
    shown(value, stored, false, false)
}

/// "Revenue (£m) and staff", "Revenue, staff (£m)". Not "Revenue, 2025 (£m)", "Parcels, in thousands" or "Price (£/month)".
fn two_things(title: &str) -> bool {
    let (mut text, mut depth) = (String::new(), 0);
    for c in title.to_lowercase().chars() {
        depth += i32::from(matches!(c, '(' | '['));
        if depth == 0 {
            text.push(if c == '–' { '-' } else { c });
        }
        depth -= i32::from(matches!(c, ')' | ']') && depth > 0);
    }
    let mut parts = text.split([',', ';', ':']).flat_map(|p| p.split(" - "));
    parts.next();
    let more = parts.map(str::trim).any(|p| !p.is_empty() && !p.starts_with(|c: char| c.is_ascii_digit()) && unit_in(p, true) == Unit::None);
    more || text.contains(['&', '+', '/']) || text.split_whitespace().any(|w| matches!(w, "and" | "vs" | "vs." | "versus"))
}

/// Whether the unit follows the name directly: "Revenue and staff (£m)" for Staff.
fn stands_before(title: &str, name: &str, unit: &Unit) -> bool {
    let (title, name) = (title.to_lowercase(), name.trim().to_lowercase());
    title.match_indices(&name).any(|(at, _)| {
        let behind = &title[at + name.len()..];
        let rest = behind.trim_start_matches([' ', ',', ':']);
        let words: Vec<&str> = rest.split_whitespace().take(2).collect();
        let head = match words.first() {
            Some(w) if w.starts_with(['(', '[']) => rest.split_inclusive([')', ']']).next().unwrap_or_default().to_string(),
            Some(w) if *w == "in" || unit_in(w, true) != Unit::None => words.join(" "),
            _ => return false,
        };
        !title[..at].ends_with(char::is_alphanumeric) && !behind.starts_with(char::is_alphanumeric) && unit_in(&head, true) == *unit
    })
}

/// The unit that a title names. If it names two, or one that may not be meant as a unit, nobody can say what a bare value is.
#[derive(Debug, PartialEq)]
enum Unit {
    None,
    Unclear,
    /// "£" and "m", "" and " thousand", or "€" and nothing more.
    One(&'static str, &'static str),
}

/// "Parcels, in thousands", "Revenue (£m)", "Margin, %". Not "deaths per million people" or "2 million homes".
/// `short`: the title of an axis or the name of a series, where the unit can stand first.
fn unit_in(title: &str, short: bool) -> Unit {
    let low = title.to_lowercase().replace('’', "'");
    let words: Vec<&str> = low.split_whitespace().flat_map(|w| w.split('/')).collect();
    let bare = |w: &str| w.trim_matches(|c| matches!(c, '(' | ')' | '[' | ']' | ',' | ';' | ':' | '.')).to_string();
    let coin = |w: &str| [("£", "£"), ("€", "€"), ("$", "$"), ("gbp", "£"), ("eur", "€"), ("euro", "€"), ("euros", "€"), ("usd", "$"), ("pounds", ""), ("dollars", "")].into_iter().find(|c| bare(w) == c.0).map(|c| c.1);
    let (mut found, mut coins) = (vec![], vec![]);
    for (i, w) in words.iter().enumerate() {
        let before = i.checked_sub(1).map_or("", |i| words[i]);
        let word = bare(w);
        let sign = ["£", "€", "$"].into_iter().find(|s| word.starts_with(s)).unwrap_or("");
        let marked = w.starts_with(['(', '[']) || before.ends_with([',', ';', ':', '–', '-']) || before == "in" || coin(before).is_some() || short && i == 0;
        coins.extend(coin(w).filter(|c| !c.is_empty() && !coins.contains(c) && (short || marked || words.get(i + 1).is_some_and(|n| matches!(bare(n).as_str(), "thousand" | "thousands" | "million" | "millions" | "billion" | "billions")))));
        let unit = match word.strip_prefix(sign).unwrap_or(&word) {
            "k" if !sign.is_empty() => "k",
            "m" | "mn" | "mio" if !sign.is_empty() => "m",
            "bn" | "b" if !sign.is_empty() => "bn",
            "'000" | "'000s" | "000s" => " thousand",
            "000" if marked || !sign.is_empty() => " thousand",
            "thousand" | "thousands" if marked || !sign.is_empty() => " thousand",
            "million" | "millions" if marked || !sign.is_empty() => " million",
            "billion" | "billions" if marked || !sign.is_empty() => " billion",
            "%" | "percent" | "percentage" if marked || short || i + 1 == words.len() => "%",
            "thousands" | "millions" | "billions" if before != "per" => return Unit::Unclear, // "how we saved millions"
            _ => continue,
        };
        found.push((sign, unit));
    }
    found.dedup();
    match (&found[..], &coins[..]) {
        ([], []) => Unit::None,
        ([], [coin]) => Unit::One(coin, ""),
        // "£ in thousands", "millions of euros"
        ([(sign, unit)], []) => Unit::One(sign, unit),
        ([("", unit)], [coin]) if *unit != "%" => Unit::One(coin, unit),
        _ => Unit::Unclear,
    }
}

fn in_unit(value: &str, sign: &str, unit: &str) -> String {
    let sign = if unit == "%" || value.contains(['£', '€', '$']) || value.trim_start_matches('-').starts_with(char::is_alphabetic) { "" } else { sign };
    match value.strip_prefix('-') {
        Some(v) => format!("-{sign}{v}{unit}"),
        None => format!("{sign}{value}{unit}"),
    }
}

/// Takes away the zeros at the end of a decimal number, down to so many places.
fn zeros(mut text: String, places: usize) -> String {
    if let Some(dot) = text.find('.') {
        let end = text[dot + 1..].find(|c: char| !c.is_ascii_digit()).map_or(text.len(), |i| dot + 1 + i);
        let kept = text[..end].trim_end_matches('0').len().max(dot + 1 + places).min(end);
        text.replace_range(if kept == dot + 1 { dot } else { kept }..end, "");
    }
    text
}

/// A number the way its format shows it. A date is stored as a count of days, and a chart of months says "January 2026", not a day.
fn shown(text: &str, format: &str, from_1904: bool, label: bool) -> String {
    let Ok(n) = text.trim().parse::<f64>() else { return text.trim().to_string() };
    if is_day(format) {
        return date(&ExcelDateTime::new(n, ExcelDateTimeType::DateTime, from_1904), format);
    }
    // "2025" as a label, whatever separators its format has.
    if label && n.fract() == 0.0 && (1900.0..=2100.0).contains(&n) {
        return format!("{n:.0}");
    }
    zeros(cell(&Data::Float(n), format), 2) // a single point sometimes has more places than the rest: "16.7400%" is 16.74%
}

fn inside(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<String> {
    let mut text = String::new();
    // A small file can unpack to a huge one, so there is a limit.
    zip.by_name(name).ok()?.take(50_000_000).read_to_string(&mut text).ok()?;
    Some(text)
}

/// Relationship id to file.
fn links(xml: &str) -> Option<BTreeMap<String, String>> {
    Some(attributes(xml, "Relationship", "Id")?.into_iter().zip(attributes(xml, "Relationship", "Target")?).collect())
}

/// One attribute of every element with that name. For a slide's id this is the relationship (r:id), not the number.
fn attributes(xml: &str, element: &str, name: &str) -> Option<Vec<String>> {
    let (mut reader, mut found) = (quick_xml::Reader::from_str(xml), vec![]);
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == element => {
                let with_prefix = format!("r:{name}");
                let value = |n: &str| e.try_get_attribute(n).ok().flatten().map(|a| a.value.into_owned());
                found.push(value(&with_prefix).or_else(|| value(name))?);
            }
            Event::Eof => return Some(found),
            _ => {}
        }
    }
}

/// The text of a Word page or a slide: one line per paragraph, table cells separated by |.
/// Text that was deleted with tracked changes is left out.
fn office_text(xml: &str) -> Option<String> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let (mut out, mut in_text, mut cells) = (String::new(), false, 0);
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) => match e.local_name().as_ref() {
                "t" => in_text = true,
                "tc" => cells += 1,
                _ => {}
            },
            Event::Empty(e) => match e.local_name().as_ref() {
                "tab" => out.push(' '),
                "br" | "cr" => out.push('\n'),
                _ => {}
            },
            Event::End(e) => match e.local_name().as_ref() {
                "t" => in_text = false,
                "p" => out.push(if cells > 0 { ' ' } else { '\n' }),
                "tc" => {
                    cells -= 1;
                    out.push_str("| ");
                }
                "tr" => out.push('\n'),
                _ => {}
            },
            Event::Text(t) if in_text => out.push_str(&t.xml10_content()),
            Event::GeneralRef(r) if in_text => match r.resolve_char_ref() {
                Ok(Some(c)) => out.push(c),
                _ => out.push_str(quick_xml::escape::resolve_predefined_entity(&r.xml10_content()).unwrap_or(" ")),
            },
            Event::Eof => return Some(out),
            _ => {}
        }
    }
}

fn sheets(bytes: Vec<u8>) -> Option<Vec<Part>> {
    let mut book = Xlsx::new(Cursor::new(bytes)).ok()?;
    let mut parts = vec![];
    for name in book.sheet_names() {
        let Ok(cells) = book.worksheet_range(&name) else { continue }; // a chart, for example
        let styles = book.worksheet_style(&name).ok();
        let (top, left) = cells.start().unwrap_or_default();
        let mut text = String::new();
        for (r, row) in cells.rows().enumerate() {
            let line: Vec<String> = row
                .iter()
                .enumerate()
                .map(|(c, value)| {
                    let style = styles.as_ref().and_then(|s| s.get((top + r as u32, left + c as u32)));
                    cell(value, style.and_then(|s| s.number_format.as_ref()).map_or("", |f| f.format_code.as_str()))
                })
                .collect();
            if line.iter().any(|c| !c.is_empty()) {
                text += &format!("{}\n", line.join(" | ").trim_end_matches([' ', '|']));
            }
        }
        parts.push(Part { place: format!("{name} sheet"), text });
    }
    Some(parts)
}

/// A cell the way Excel shows it. It stores 71% as 0.71, and an answer must say 71%.
fn cell(value: &Data, format: &str) -> String {
    let number = match value {
        Data::Int(n) => *n as f64,
        Data::Float(n) => *n,
        Data::DateTime(d) if d.is_datetime() => return date(d, format),
        // 36 hours are stored as 1.5 days.
        Data::DateTime(d) => {
            let minutes = (d.as_f64().abs() * 1440.0).round() as i64;
            return format!("{}{}:{:02}", if d.as_f64() < 0.0 { "-" } else { "" }, minutes / 60, minutes % 60);
        }
        other => return other.to_string().trim().replace('\n', " "),
    };
    let mut code = section(format, number);
    // [$€-407] and [$CHF] carry a currency, "text" and \x are shown as they are.
    let named = code.split("[$").skip(1).filter_map(|c| c.split([']', '-']).next()).map(str::trim).find(|c| c.contains(char::is_alphabetic)).map(|c| match c {
        "EUR" => "€".to_string(),
        "GBP" => "£".to_string(),
        "USD" | "US$" => "$".to_string(),
        c if c.ends_with(char::is_alphabetic) => format!("{c} "),
        c => c.to_string(),
    });
    let sign = ["$", "€", "£", "₹", "¥"].into_iter().find(|c| code.replace("[$-", "").replace("[$", "[").contains(c) || (*c == "$" && code.contains("[$$")));
    let currency = named.or(sign.map(str::to_string));
    while let (Some(a), Some(b)) = (code.find('['), code.find(']')) {
        if a > b {
            break;
        }
        code.replace_range(a..=b, "");
    }
    let (thousands, mut unit) = ending(&code);
    // "#,##0," shows 4,200,000 as 4,200 and says nothing about it. Here it says "4,200 thousand".
    if (1..=3).contains(&thousands) && !names_a_size(&unit) {
        let word = if unit.contains(char::is_alphabetic) { format!(" {}", unit.trim()) } else { String::new() };
        unit = [" thousand", " million", " billion"][thousands as usize - 1].to_string() + &word;
    }
    let code = without_words(&code);
    let percent = code.contains('%'); // in quotes it is only a letter, and the number is a percentage already
    let shown = if percent { number * 100.0 } else { number } / 1000f64.powi(thousands);
    let money = currency.is_some() && !percent && unit.is_empty();
    let placed = code.split_once('.').map(|(_, d)| d.chars().take_while(|c| matches!(c, '0' | '#')).count());
    let plain = !code.contains(['0', '#']);
    let mut text = if plain { trimmed(shown.abs()) } else { exact(shown.abs(), placed.unwrap_or(0), money) };
    if code.contains("#,") || code.contains("0,0") {
        let whole = text.find('.').unwrap_or(text.len());
        for i in (1..whole).rev().filter(|i| (whole - i) % 3 == 0) {
            text.insert(i, ',');
        }
    }
    format!("{}{}{text}{}", if shown < 0.0 { "-" } else { "" }, currency.unwrap_or_default(), if percent { "%".to_string() } else { unit })
}

/// The part of a format that is for this number. [>=1000000]0.0,,"m";[>=1000]0.0,"k";0 has one for each size, and shows 412,600 as 412.6k.
fn section(format: &str, number: f64) -> String {
    let mut quoted = false;
    let parts: Vec<&str> = format.split(|c| {
        quoted ^= c == '"';
        c == ';' && !quoted
    }).collect();
    let condition = |part: &str| {
        let from = ["[<", "[>", "[="].into_iter().filter_map(|s| part.find(s)).min()?;
        let to = from + part[from..].find(']')?;
        let what = &part[from + 1..to];
        let limit: f64 = what.trim_start_matches(['<', '>', '=']).trim().parse().ok()?;
        let holds = match &what[..what.len() - what.trim_start_matches(['<', '>', '=']).len()] {
            "<" => number < limit,
            "<=" => number <= limit,
            ">" => number > limit,
            ">=" => number >= limit,
            "<>" => number != limit,
            _ => number == limit,
        };
        Some((holds, format!("{}{}", &part[..from], &part[to + 1..])))
    };
    if condition(parts[0]).is_none() {
        return parts[0].to_string();
    }
    parts.iter().find_map(|p| condition(p).map_or_else(|| Some(p.to_string()), |(holds, rest)| holds.then_some(rest))).unwrap_or_default()
}

/// "k", " m", "k€", "bn USD". Not " units".
fn names_a_size(unit: &str) -> bool {
    let low = unit.to_lowercase();
    let first = low.split(|c: char| !c.is_alphabetic()).find(|w| !w.is_empty()).unwrap_or_default();
    let size = ["eur", "usd", "gbp"].into_iter().find_map(|c| first.strip_suffix(c)).unwrap_or(first);
    matches!(size, "k" | "t" | "tsd" | "thousand" | "thousands" | "m" | "mm" | "mn" | "mio" | "mil" | "mill" | "million" | "millions" | "b" | "bn" | "mrd" | "billion" | "billions")
}

/// Only what the format shows: a cell with "mmm yy" holds a day too, but nobody wrote that day. Nor the year of a "Jan".
fn date(d: &ExcelDateTime, format: &str) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let mut code = format.split(';').next().unwrap_or_default().to_lowercase();
    while let (Some(a), Some(b)) = (code.find('['), code.find(']')) && a < b {
        code.replace_range(a..=b, "");
    }
    let code = without_words(&code);
    let (year, month, day, hour, minute, ..) = d.to_ymd_hms_milli();
    if code.contains('h') && !code.contains(['d', 'y']) {
        return format!("{hour}:{minute:02}");
    }
    // "ddd" is the name of a weekday.
    let days = code.split(|c| c != 'd').any(|d| (1..=2).contains(&d.len()));
    let (mut shows, month) = ([days, code.contains('m'), code.contains('y')], MONTHS.get(usize::from(month).wrapping_sub(1)).copied().unwrap_or_default());
    if !shows.contains(&true) {
        shows = [true; 3];
    }
    let parts = [day.to_string(), month.to_string(), year.to_string()];
    parts.into_iter().zip(shows).filter(|(_, s)| *s).map(|(p, _)| p).collect::<Vec<_>>().join(" ")
}

/// The format says how a number looks, never how exact it is: 9.5 in a cell without decimals is £9.50 and not £10, and 4.2 million is not £4 million.
/// What somebody typed, with two decimals at most, stays as it is. The result of a calculation, 4,183,333.3333, stays short,
/// and gets decimals only if it would be off by more than a thousandth.
fn exact(n: f64, places: usize, money: bool) -> String {
    let at = |p: usize| format!("{n:.p$}");
    let off = |p: usize| (at(p).parse().unwrap_or(n) - n).abs();
    let typed = |most: usize| (places..=most).find(|p| off(*p) <= n * 1e-12);
    let near = || Some(places).filter(|p| off(*p) <= n * 0.001);
    let p = typed(2).or_else(near).or_else(|| typed(3)).or_else(|| (places..=15).find(|p| off(*p) <= n * 0.001)).unwrap_or(15);
    at(if money && p > places { p.max(2) } else { p })
}

/// A format without the words and signs that it only shows: "approx. "0 is 0.
fn without_words(code: &str) -> String {
    let (mut out, mut quoted, mut chars) = (String::new(), false, code.chars());
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' | '_' | '*' if !quoted => drop(chars.next()),
            _ if !quoted => out.push(c),
            _ => {}
        }
    }
    out
}

/// What stands behind the digits of a format: a comma there divides by a thousand, and words in quotes are shown. 0.0,,"m" shows 4,200,000 as 4.2m.
fn ending(code: &str) -> (i32, String) {
    let Some(last) = code.rfind(['0', '#']) else { return (0, String::new()) };
    let tail = &code[last + 1..];
    let commas = tail.chars().take_while(|c| *c == ',').count();
    let (mut unit, mut quoted, mut chars) = (String::new(), false, tail[commas..].chars());
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' if !quoted => unit.extend(chars.next()),
            '_' | '*' if !quoted => drop(chars.next()), // room as wide as the next letter, or the next letter as filling
            _ if quoted => unit.push(c),
            _ => {}
        }
    }
    unit.retain(|c| !matches!(c, '$' | '€' | '£' | '₹' | '¥' | ')')); // the currency stands in front already
    (commas as i32, unit.trim_end().to_string())
}

/// Without the noise of binary numbers: 0.1 + 0.2 is 0.3.
fn trimmed(n: f64) -> String {
    let t = format!("{n:.6}");
    if (t.parse().unwrap_or(n) - n).abs() > n * 0.001 {
        return exact(n, 6, false); // 0.0000004
    }
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_look_the_way_excel_shows_them() {
        let f = |n: f64, code: &str| cell(&Data::Float(n), code);
        assert_eq!(f(0.71, "0%"), "71%");
        assert_eq!(f(0.065, "0.0%"), "6.5%");
        assert_eq!(f(4_200_000.0, "\"$\"#,##0"), "$4,200,000");
        assert_eq!(f(1900.0, "[$€-407]#,##0.00"), "€1,900.00");
        assert_eq!(f(1900.0, "[$-409]#,##0"), "1,900");
        assert_eq!(f(-1250.5, "$#,##0.00;[Red]($#,##0.00)"), "-$1,250.50");
        assert_eq!(f(0.1 + 0.2, "General"), "0.3");
        assert_eq!(f(138.0, ""), "138");
        assert_eq!(f(12_345_678.0, "#,##0"), "12,345,678");
    }

    #[test]
    fn a_format_never_makes_a_number_less_exact() {
        for (n, code, want) in [
            (9.5, "£0", "£9.50"),
            (12.5, "\"£\"#,##0", "£12.50"),
            (13.5, "0", "13.5"),
            (12.5, "0", "12.5"),
            (14.99, "£0", "£14.99"),
            (4_200_000.0, "£0,,\"m\"", "£4.2m"),
            (4_200_000.0, "£0,,", "£4.2 million"),
            (4_200_000.0, "#,##0,", "4,200 thousand"),
            (0.582, "0%", "58.2%"),
            (0.7134, "0%", "71.34%"),
            (2.0 / 3.0, "0%", "66.7%"),
            (0.71, "0%", "71%"),
            (0.004, "0.00", "0.004"),
            (0.0000004, "General", "0.0000004"),
            (-9.5, "£0;(£0)", "-£9.50"),
            (0.0, "£0", "£0"),
            (0.0, "0.00", "0.00"),
            // As the cell shows them: a calculation, noise, a year, a whole price.
            (4_183_333.333_333, "£#,##0", "£4,183,333"),
            (0.1 + 0.2, "0.0", "0.3"),
            (2025.0, "0", "2025"),
            (1900.0, "£#,##0", "£1,900"),
            (1234.5, "£#,##0", "£1,234.50"),
            (4_183_333.33, "£#,##0", "£4,183,333.33"),
            (0.100772, "0.00%", "10.08%"),
            // The percent sign is only a letter here, and the number is a percentage already.
            (7.1, "0.0\"%\"", "7.1%"),
            (7.1, "0.0\\%", "7.1%"),
            (12.0, "\"approx. \"0", "12"),
            (412_000.0, "#,##0,\" units\"", "412 thousand units"),
            (412_000.0, "#,##0,\" k€\"", "€412 k"),
        ] {
            assert_eq!(cell(&Data::Float(n), code), want, "{n} {code}");
        }
    }

    #[test]
    fn a_title_can_be_about_two_things() {
        for (title, want) in [
            ("Revenue (£m) and staff", true),
            ("Revenue, staff (£m)", true),
            ("Revenue/staff (£m)", true),
            ("Revenue – staff (£m)", true),
            ("Gross margin & headcount (%)", true),
            ("Revenue (£m), staff", true),
            ("Revenue (£m)", false),
            ("Revenue, 2025 (£m)", false),
            ("Parcels delivered, in thousands", false),
            ("Revenue by year – £m", false),
            ("Price (£/month)", false),
            ("Our year\nin £m", false),
        ] {
            assert_eq!(two_things(title), want, "{title}");
        }
        let m = Unit::One("£", "m");
        assert!(stands_before("Sales and marketing (£m)", "Sales and marketing", &m) && stands_before("Staff and revenue in £m", "Revenue", &m));
        assert!(!stands_before("Revenue, staff £m", "Revenue", &m) && stands_before("Costs, revenue £m by year", "Revenue", &m));
        assert!(!stands_before("Revenue (£m) and staff", "Staff", &m) && !stands_before("Revenue and staff (£m)", "Revenue", &m) && !stands_before("Net revenues (£m) and tax", "revenue", &m));
    }

    #[test]
    fn a_format_can_have_a_part_for_each_size() {
        let sizes = "[>=1000000]£0.0,,\"m\";[>=1000]£0.0,\"k\";£0";
        for (n, code, want) in [
            (4_200_000.0, sizes, "£4.2m"),
            (412_600.0, sizes, "£412.6k"),
            (412.0, sizes, "£412"),
            (-9.5, sizes, "-£9.50"),
            (412_600.0, "[>=1000000]£0.0,,\"m\"", "412600"), // Excel shows nothing at all
            (5.0, "[Red][<10]0.0;[Blue]0", "5.0"),
            (50.0, "[Red][<10]0.0;[Blue]0", "50"),
            (1250.0, "\"a;b\"#,##0;0", "1,250"),
            (1250.0, "[$EUR] #,##0", "€1,250"),
            (1250.0, "#,##0 [$GBP-809]", "£1,250"),
            (-1250.0, "[$CHF] #,##0", "-CHF 1,250"),
            (1250.0, "[$CA$-1009]#,##0", "CA$1,250"),
            (1250.0, "[$US$-409]#,##0", "$1,250"),
            (1250.0, "[$$-409]#,##0", "$1,250"),
            (1250.0, "#,##0 [$€-407]", "€1,250"),
            (4_200_000.0, "[$CHF] 0.0,,\"m\"", "CHF 4.2m"),
        ] {
            assert_eq!(cell(&Data::Float(n), code), want, "{n} {code}");
        }
    }

    #[test]
    fn a_currency_code_stays_with_its_number() {
        assert_eq!(in_unit("CHF 4.2", "£", " thousand"), "CHF 4.2 thousand");
    }

    #[test]
    fn a_date_says_only_what_its_cell_shows() {
        let cell = |n: f64, code: &str| cell(&Data::DateTime(ExcelDateTime::new(n, ExcelDateTimeType::DateTime, false)), code);
        for (code, want) in [
            ("mmm yy", "March 2026"),
            ("[$-409]mmmm\\ yyyy;@", "March 2026"),
            ("yyyy", "2026"),
            ("mmm", "March"),
            ("d-mmm", "17 March"),
            ("dddd", "17 March 2026"),
            ("ddd, d mmm yyyy", "17 March 2026"),
            ("m/d/yyyy h:mm", "17 March 2026"),
            ("d\" de \"mmmm", "17 March"),
            ("", "17 March 2026"),
        ] {
            assert_eq!(cell(46098.0, code), want, "{code}");
        }
        assert_eq!(cell(46098.375, "h:mm AM/PM"), "9:00");
    }

    /// A one-page PDF as Chrome writes it: every letter has its own place. Digits are glyphs 1004 to 1013, "K" is 60, "e" is 286, a comma 853, a space 3.
    /// `list` is what the font says about widths. The letters stand where `real` puts them, and "|" starts the next column.
    fn small_pdf(list: &str, inline: bool, text: &str, real: impl Fn(char) -> f64) -> Vec<u8> {
        let glyph = |c: char| c.to_digit(10).map_or(match c { 'K' => 60, 'e' => 286, ',' => 853, _ => 3 }, |d| 1004 + d);
        let (mut draw, mut step) = (String::from("BT /F1 20 Tf 1 0 0 1 50 700 Tm "), 0.0);
        for c in text.chars() {
            if c == '|' {
                step += 30.0;
                continue;
            }
            draw += &format!("{step:.3} 0 Td <{:04X}> Tj ", glyph(c));
            step = real(c) / 50.0; // of 1000, at 20 points
        }
        draw += "ET";
        let names: String = "0123456789Ke, ".chars().map(|c| format!("<{:04X}> <{:04X}>\n", glyph(c), c as u32)).collect();
        let map = format!("/CIDInit /ProcSet findresource begin 12 dict begin begincmap 1 begincodespacerange <0000> <FFFF> endcodespacerange 14 beginbfchar\n{names}endbfchar endcmap end end");
        let stream = |s: &str| format!("<</Length {}>> stream\n{s}\nendstream", s.len());
        let font = format!("<</Type /Font /Subtype /CIDFontType2 /BaseFont /A /CIDSystemInfo <</Registry (Adobe) /Ordering (Identity) /Supplement 0>> /FontDescriptor 7 0 R {list}>>");
        let inner = if inline { font.clone() } else { "8 0 R".into() };
        let objects = ["<</Type /Catalog /Pages 2 0 R>>".into(), "<</Type /Pages /Kids [3 0 R] /Count 1>>".into(),
            "<</Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Contents 4 0 R /Resources <</Font <</F1 5 0 R>>>>>>".into(), stream(&draw),
            format!("<</Type /Font /Subtype /Type0 /BaseFont /A /Encoding /Identity-H /DescendantFonts [{inner}] /ToUnicode 6 0 R>>"), stream(&map),
            "<</Type /FontDescriptor /FontName /A>>".into(), font, "[3 [226] 1004 1013 507]".into()];
        let (mut file, mut places) = (String::from("%PDF-1.4\n"), vec![]);
        for (i, object) in objects.iter().enumerate() {
            places.push(file.len());
            file += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
        }
        let start = file.len();
        file += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        places.iter().for_each(|p| file += &format!("{p:010} 00000 n \n"));
        file += &format!("trailer <</Size {} /Root 1 0 R>>\nstartxref\n{start}\n%%EOF", objects.len() + 1);
        file.into_bytes()
    }

    #[test]
    fn a_number_in_a_pdf_stays_whole_however_the_font_lists_its_widths() {
        let real = |c: char| match c { 'K' => 667.0, 'e' => 498.0, ',' => 250.0, ' ' => 226.0, _ => 507.0 };
        let digits = "507 ".repeat(10);
        let lists = [
            ("a range", "/DW 0 /W [3 [226] 60 [667] 286 [498] 853 [250] 1004 1013 507]".to_string()),
            ("single widths", format!("/DW 0 /W [3 [226] 60 [667] 286 [498] 853 [250] 1004 [{digits}]]")),
            ("both mixed", "/DW 0 /W [1004 1008 507 3 [226] 60 60 667 286 286 498.0 853 [250] 1009 [507 507] 1011 1013 507.4]".into()),
            ("a default that is almost right", "/DW 480 /W [3 [226] 60 60 667 853 [250] 1004 1013 507]".into()),
            ("a default that isn't a whole number", "/DW 507.2 /W [3 [226] 60 [667] 853 [250]]".into()),
            ("more glyphs than the font has", "/DW 0 /W [0 65535 507 60 60 667 853 853 250]".into()),
        ];
        for (name, list) in &lists {
            for inline in [false, true] {
                let parts = pdf(&small_pdf(list, inline, "Ke 1,900 188 90|1|2|3", real)).unwrap();
                assert_eq!(parts[0].text.split_whitespace().collect::<Vec<_>>(), ["Ke", "1,900", "188", "90", "1", "2", "3"], "{name}");
            }
        }
        assert_eq!(apart("Staﬀ of the ﬁrst oﬃce, 5 ﬂoors"), "Staff of the first office, 5 floors");
        // The list as an object of its own, and a font without any list.
        for list in ["/DW 0 /W 9 0 R", "/DW 507"] {
            assert_eq!(pdf(&small_pdf(list, false, "188 90", |_| 507.0)).unwrap()[0].text.split_whitespace().collect::<Vec<_>>(), ["188", "90"], "{list}");
        }
    }

    #[test]
    fn a_strange_list_of_widths_takes_no_time_or_memory() {
        let begin = std::time::Instant::now();
        for list in ["/DW 0 /W [0 99999999999 507]", "/DW 0 /W [5 2 507]", "/DW 0 /W [-9223372036854775808 9223372036854775807 507]", "/DW 0 /W [3 [226] 60]", "/DW 0 /W 9 9 R", "/DW 0 /W []"] {
            let _ = std::panic::catch_unwind(|| pdf(&small_pdf(list, false, "188", |_| 507.0))); // as in `read`: a message at worst
        }
        let long = format!("/DW 0 /W [{}]", "0 65535 507 ".repeat(5_000));
        let _ = std::panic::catch_unwind(|| pdf(&small_pdf(&long, false, "188", |_| 507.0)));
        assert!(begin.elapsed().as_secs() < 5, "{:?}", begin.elapsed());
    }

    #[test]
    fn office_text_joins_split_words_and_keeps_tables_readable() {
        let xml = r#"<w:document xmlns:w="w"><w:p><w:r><w:t>Run</w:t></w:r><w:r><w:t>way is 21</w:t></w:r><w:r><w:t xml:space="preserve"> months &amp; more</w:t></w:r></w:p>
            <w:p><w:del><w:r><w:delText>24 months</w:delText></w:r></w:del></w:p>
            <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Price</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>$1,900</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:document>"#;
        let text = office_text(xml).unwrap();
        assert!(text.contains("Runway is 21 months & more\n"), "{text}");
        assert!(text.contains("Price | $1,900"), "{text}");
        assert!(!text.contains("24"), "{text}");
    }

    #[test]
    fn broken_files_give_a_message() {
        let dir = std::env::temp_dir();
        for (name, body, want) in [("a.pdf", "%PDF-1.4 nonsense", "This file is damaged or locked"), ("a.docx", "not a zip", "This file is damaged or locked"), ("a.txt", "  \n", "This file is empty"), ("a.exe", "x", "Can't read this kind")] {
            let path = dir.join(format!("cue-test-{}-{name}", std::process::id()));
            std::fs::write(&path, body).unwrap();
            let got = read(&path);
            std::fs::remove_file(&path).unwrap();
            assert_eq!(got, Err(want.to_string()), "{name}");
        }
        assert_eq!(read(&dir.join("cue-test-missing.pdf")), Err("Can't open this file".into()));
    }

    /// A small Office file from names and contents.
    fn office_file(files: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
        for (name, body) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_deck_gives_the_text_of_shapes_tables_charts_and_smartart() {
        let text = |t: &str| format!("<a:p><a:r><a:t>{t}</a:t></a:r></a:p>");
        let slide = format!(
            r#"<p:sld xmlns:p="p" xmlns:a="a"><p:sp>{}</p:sp><p:grpSp><p:grpSp><p:sp>{}</p:sp></p:grpSp></p:grpSp><a:tbl><a:tr><a:tc>{}</a:tc><a:tc>{}</a:tc></a:tr></a:tbl></p:sld>"#,
            text("Our year"), text("In a group: 14 depots"), text("Vans"), text("52")
        );
        let point = |i: u32, v: &str| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#);
        let series = |name: &str, a: &str, b: &str| {
            format!(
                r#"<c:ser><c:tx><c:strRef><c:strCache>{}</c:strCache></c:strRef></c:tx><c:cat><c:strRef><c:strCache>{}{}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:formatCode>0.0%</c:formatCode>{}{}</c:numCache></c:numRef></c:val></c:ser>"#,
                point(0, name), point(0, "North"), point(1, "R&amp;D"), point(0, a), point(1, b)
            )
        };
        let chart = format!(r#"<c:chartSpace xmlns:c="c" xmlns:a="a"><c:chart><c:title>{}</c:title>{}{}</c:chart></c:chartSpace>"#, text("Late parcels"), series("2025", "0.071", "0.2"), series("2026", "0.043", "0.1"));
        let diagram = format!(r#"<dgm:dataModel xmlns:dgm="d" xmlns:a="a">{}{}</dgm:dataModel>"#, text("Collect") + &text(" "), text("Deliver in 2 days"));
        let file = office_file(&[
            ("ppt/presentation.xml", r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst></p:presentation>"#),
            ("ppt/_rels/presentation.xml.rels", r#"<Relationships><Relationship Id="rId1" Target="slides/slide1.xml"/></Relationships>"#),
            ("ppt/slides/slide1.xml", &slide),
            ("ppt/slides/_rels/slide1.xml.rels", r#"<Relationships><Relationship Id="rId1" Target="../charts/chart1.xml"/><Relationship Id="rId2" Target="/ppt/diagrams/data1.xml"/><Relationship Id="rId3" Target="../diagrams/layout1.xml"/></Relationships>"#),
            ("ppt/charts/chart1.xml", &chart),
            ("ppt/diagrams/data1.xml", &diagram),
        ]);
        let (parts, unread) = slides(&file).unwrap();
        assert_eq!(unread, 0);
        assert_eq!((parts.len(), parts[0].place.as_str()), (1, "slide 1"));
        let text = &parts[0].text;
        for want in ["Our year", "In a group: 14 depots", "Vans | 52", "Chart: Late parcels\n2025, North: 7.1%\n2025, R&D: 20.0%\n2026, North: 4.3%\n2026, R&D: 10.0%\n", "Collect\nDeliver in 2 days"] {
            assert!(text.contains(want), "{want} is missing in {text}");
        }
    }

    #[test]
    fn a_deck_of_pictures_is_not_called_empty() {
        let files = [
            ("ppt/presentation.xml", r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldId id="256" r:id="rId1"/></p:presentation>"#),
            ("ppt/_rels/presentation.xml.rels", r#"<Relationships><Relationship Id="rId1" Target="slides/slide1.xml"/></Relationships>"#),
            ("ppt/slides/slide1.xml", r#"<p:sld xmlns:p="p"><p:pic/></p:sld>"#),
            ("ppt/media/image1.png", "not a real picture"),
        ];
        for (n, want) in [(4, "Only pictures, no text"), (3, "This file is empty")] {
            let path = std::env::temp_dir().join(format!("cue-test-{}-{n}.pptx", std::process::id()));
            std::fs::write(&path, office_file(&files[..n])).unwrap();
            let got = read(&path);
            std::fs::remove_file(&path).unwrap();
            assert_eq!(got, Err(want.to_string()));
        }
    }

    #[test]
    fn every_value_of_a_chart_has_its_own_label() {
        let (parts, unread) = slides(include_bytes!("../samples/charts/charts.pptx")).unwrap();
        assert_eq!(unread, 10); // the six with a unit in the title that may be for something else, the one without years, the one that could be a fraction or percent, the one with a label twice, the one with a clear bar
        let text: String = parts.iter().map(|p| format!("[{}]\n{}", p.place, p.text.lines().filter(|l| !l.trim().is_empty()).fold(String::new(), |t, l| t + l + "\n"))).collect();
        assert_eq!(text, include_str!("../samples/charts/expected.txt").replace("\r\n", "\n"));
    }

    #[test]
    fn a_chart_that_cannot_be_read_does_not_cost_the_deck() {
        let file = office_file(&[
            ("ppt/presentation.xml", r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst></p:presentation>"#),
            ("ppt/_rels/presentation.xml.rels", r#"<Relationships><Relationship Id="rId1" Target="slides/slide1.xml"/></Relationships>"#),
            ("ppt/slides/slide1.xml", r#"<p:sld xmlns:p="p" xmlns:a="a"><a:p><a:r><a:t>We have 14 depots</a:t></a:r></a:p></p:sld>"#),
            ("ppt/slides/_rels/slide1.xml.rels", r#"<Relationships><Relationship Id="rId1" Target="../charts/chart1.xml"/><Relationship Id="rId2" Target="../charts/chart2.xml"/><Relationship Id="rId3" Target="../charts/chartEx1.xml"/></Relationships>"#),
            ("ppt/charts/chart1.xml", "<c:chart><c:ser></c:chart>"),
            ("ppt/charts/chartEx1.xml", "<cx:chartSpace/>"),
        ]);
        let (parts, unread) = slides(&file).unwrap();
        assert_eq!((parts[0].text.trim(), unread), ("We have 14 depots", 3)); // one is damaged, one is missing, one is of a newer kind
    }

    #[test]
    fn a_line_with_a_point_for_every_day_gives_its_two_ends() {
        let points = |v: &dyn Fn(u32) -> String| (0..365).map(|i| format!(r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, v(i))).collect::<String>();
        let xml = format!(r#"<c:chartSpace xmlns:c="c"><c:ser><c:cat><c:numRef><c:formatCode>d\-mmm\-yy</c:formatCode>{}</c:numRef></c:cat><c:val><c:numRef>{}</c:numRef></c:val></c:ser></c:chartSpace>"#, points(&|i| (45658 + i).to_string()), points(&|i| (100 + i).to_string()));
        assert_eq!(chart(&xml).unwrap(), ("Chart: \n1 January 2025: 100\n31 December 2025: 464\n".into(), false));
    }

    #[test]
    fn numbers_in_charts_look_the_way_the_chart_shows_them() {
        let value = |v: &str, f: &str| shown(v, f, false, false);
        assert_eq!(value("46.7", "\"$\"0.0"), "$46.7");
        assert_eq!(value("1234", "General"), "1234");
        assert_eq!(value("North", ""), "North");
        assert_eq!(value("46023", "mmm-yy"), "January 2026");
        assert_eq!((value("46023", "yyyy"), value("46023", "d mmm yyyy")), ("2026".into(), "1 January 2026".into()));
        assert_eq!((shown("2025", "#,##0", false, true), value("2025", "#,##0")), ("2025".into(), "2,025".into())); // a label, a value
        assert_eq!((value("0.1674", "0.0000%"), value("0.31", "0.00%"), value("0.12345", "0.0000"), value("1200", "0")), ("16.74%".into(), "31.00%".into(), "0.1235".into(), "1200".into()));
        assert_eq!((value("4200000", "\"€\"0.0,,\"m\""), value("4.2", "0.0\" million\""), value("4200", "#,##0,\"k\"")), ("€4.2m".into(), "4.2 million".into(), "4.2k".into()));
        assert_eq!((on_axis("4.25", "General", Some("\"£\"0\"m\"")), with_unit("4.25", "0.0%", None, Some("\"£\"0\"m\"")), on_axis("4.25", "General", None)), ("£4.25m".into(), "425.0%".into(), "4.25".into()));
        assert_eq!((on_axis("4200000", "General", Some("\"£\"0,,\"m\"")), on_axis("0.055", "General", Some("0%"))), ("£4.2m".into(), "5.5%".into()));
        // The year of a "Jan" isn't on the chart, and Excel often put it there by itself.
        assert_eq!((value("45658", "mmm"), value("45658", "[$-de-DE]mmm yy"), value("-3.1", "\"€\"0.0\"m\";(\"€\"0.0\"m\")")), ("January".into(), "January 2025".into(), "-€3.1m".into()));
        // The number is shortened, and the format doesn't say so.
        assert_eq!((value("4200000", "#,##0,"), value("4200000", "0.0,,"), value("4200000", "\"£\"0.0,,")), ("4,200 thousand".into(), "4.2 million".into(), "£4.2 million".into()));
        assert_eq!((with_unit("4.234", "General", Some("0.0"), Some("\"£\"0\"m\"")), with_unit("0.071", "General", None, Some("0%"))), ("£4.234m".into(), "7.1%".into()));
    }

    #[test]
    fn a_unit_in_a_title_counts_only_if_it_is_one() {
        for (title, short, want) in [
            ("Parcels, in thousands", false, Unit::One("", " thousand")),
            ("Revenue (£m)", false, Unit::One("£", "m")),
            ("Revenue, £ millions", false, Unit::One("£", " million")),
            ("£'000", true, Unit::One("£", " thousand")),
            ("Millions of euros", true, Unit::One("€", " million")),
            ("£ in thousands", true, Unit::One("£", " thousand")),
            ("In thousands, £", true, Unit::One("£", " thousand")),
            ("Revenue in €", true, Unit::One("€", "")),
            ("Revenue (€)", false, Unit::One("€", "")),
            ("Life after the euro", false, Unit::None),
            ("£ against $", true, Unit::Unclear),
            ("Margin %", true, Unit::One("", "%")),
            ("Deaths per million people", false, Unit::None),
            ("Cases per 100,000 people", true, Unit::None),
            ("How we saved millions", false, Unit::Unclear),
            ("We reach 2 million homes", false, Unit::None),
            ("Revenue (£m), margin (%)", false, Unit::Unclear),
            ("Length (m)", true, Unit::None),
            ("Investment", true, Unit::None),
        ] {
            assert_eq!(unit_in(title, short), want, "{title}");
        }
        assert_eq!((in_unit("-4.2", "£", "m"), in_unit("410", "", " thousand"), in_unit("€7", "€", "m")), ("-£4.2m".into(), "410 thousand".into(), "€7m".into()));
    }
}
