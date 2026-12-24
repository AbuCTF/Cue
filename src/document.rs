//! Turns a file into plain text, in parts: the pages of a PDF, the slides of a deck, the sheets of a workbook.

use calamine::{Data, Reader as _, Xlsx};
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
    let pages = pdf_extract::extract_text_from_mem_by_pages(bytes).ok()?;
    Some(pages.into_iter().enumerate().map(|(i, text)| Part { place: format!("page {}", i + 1), text }).collect())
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
