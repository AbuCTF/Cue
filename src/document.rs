//! Turns a file into plain text, in parts: the pages of a PDF, the slides of a deck, the sheets of a workbook.

use calamine::{Data, Reader as _, Xlsx};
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

/// The error is short enough to stand next to the file's name.
pub fn read(path: &Path) -> Result<Vec<Part>, String> {
    let kind = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if !KINDS.contains(&kind.as_str()) {
        return Err("Can't read this kind".into());
    }
    let bytes = std::fs::read(path).map_err(|_| "Can't open this file")?;
    // A damaged file must not take the app down with it, whatever the library does.
    let parts = std::panic::catch_unwind(|| match kind.as_str() {
        "pdf" => pdf(&bytes),
        "docx" => word(&bytes),
        "pptx" => slides(&bytes),
        "xlsx" => sheets(bytes),
        _ => Some(vec![Part { place: String::new(), text: String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_string() }]),
    });
    let mut parts = parts.ok().flatten().ok_or("This file is damaged or locked")?;
    parts.retain(|p| !p.text.trim().is_empty());
    match parts.iter().map(|p| p.text.chars().count()).sum::<usize>() {
        0 if kind == "pdf" => Err("Only pictures, no text".into()),
        0 => Err("This file is empty".into()),
        n if n > MOST => Err("Too long for one meeting".into()),
        _ => Ok(parts),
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

fn word(bytes: &[u8]) -> Option<Vec<Part>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut text = office_text(&inside(&mut zip, "word/document.xml")?)?;
    for notes in ["word/footnotes.xml", "word/endnotes.xml"] {
        text += &inside(&mut zip, notes).and_then(|x| office_text(&x)).unwrap_or_default();
    }
    Some(vec![Part { place: String::new(), text }])
}

fn slides(bytes: &[u8]) -> Option<Vec<Part>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    // Slides are shown in the order the presentation lists them, which isn't always the order of their file names.
    let list = inside(&mut zip, "ppt/presentation.xml")?;
    let files = links(&inside(&mut zip, "ppt/_rels/presentation.xml.rels")?)?;
    let mut parts = vec![];
    for id in attributes(&list, "sldId", "id")? {
        let Some(file) = files.get(&id).map(|f| f.trim_start_matches('/').trim_start_matches("ppt/").to_string()) else { continue };
        let mut text = office_text(&inside(&mut zip, &format!("ppt/{file}"))?)?;
        let name = file.rsplit('/').next().unwrap_or_default().to_string();
        let notes = inside(&mut zip, &format!("ppt/slides/_rels/{name}.rels")).and_then(|x| links(&x)).unwrap_or_default();
        if let Some(n) = notes.values().find(|f| f.contains("notesSlide")) {
            text += &inside(&mut zip, &format!("ppt/{}", n.trim_start_matches("../"))).and_then(|x| office_text(&x)).unwrap_or_default();
        }
        parts.push(Part { place: format!("slide {}", parts.len() + 1), text });
    }
    Some(parts)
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
        Data::DateTime(d) if d.is_datetime() => {
            const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
            let (year, month, day, ..) = d.to_ymd_hms_milli();
            return MONTHS.get(usize::from(month).wrapping_sub(1)).map_or(String::new(), |m| format!("{day} {m} {year}"));
        }
        other => return other.to_string().trim().replace('\n', " "),
    };
    let mut code = format.split(';').next().unwrap_or_default().to_string();
    // [$€-407] carries a currency, "text" and \x are shown as they are.
    let currency = ["$", "€", "£", "₹", "¥"].into_iter().find(|c| code.replace("[$-", "").replace("[$", "[").contains(c) || (*c == "$" && code.contains("[$$")));
    while let (Some(a), Some(b)) = (code.find('['), code.find(']')) {
        if a > b {
            break;
        }
        code.replace_range(a..=b, "");
    }
    let percent = code.contains('%');
    let shown = if percent { number * 100.0 } else { number };
    let placed = code.split_once('.').map(|(_, d)| d.chars().take_while(|c| matches!(c, '0' | '#')).count());
    let plain = !code.contains(['0', '#']);
    let mut text = match placed {
        Some(places) => format!("{:.places$}", shown.abs()),
        None if plain || percent && shown.fract().abs() > 1e-9 => trimmed(shown.abs()),
        None => format!("{:.0}", shown.abs()),
    };
    if code.contains("#,") || code.contains("0,0") {
        let whole = text.find('.').unwrap_or(text.len());
        for i in (1..whole).rev().filter(|i| (whole - i) % 3 == 0) {
            text.insert(i, ',');
        }
    }
    format!("{}{}{text}{}", if shown < 0.0 { "-" } else { "" }, currency.unwrap_or_default(), if percent { "%" } else { "" })
}

/// Without the noise of binary numbers: 0.1 + 0.2 is 0.3.
fn trimmed(n: f64) -> String {
    let t = format!("{n:.6}");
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
}
