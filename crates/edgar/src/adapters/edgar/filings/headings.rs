//! Item headings in a filing's flattened text.
//!
//! Headings are found by number ("Item 1A"), since filers' titles vary. The
//! same number also turns up in the table of contents, in running page headers
//! and in sentences that mention it. Of those places, the one followed by the
//! most text is where the section really starts.

use finance_query_base::models::filings::FilingSectionForm;
use std::collections::HashMap;

/// Longest line read as a heading when no punctuation follows its number.
const HEADING_LINE: usize = 120;

/// Longest title and page number that follow an item in a table of contents.
const CONTENTS_ENTRY: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Label {
    /// The part a 10-Q item belongs to; its two parts both start at Item 1.
    pub(super) part: Option<u8>,
    /// `7`, `1A` or `5.02`.
    pub(super) item: String,
}

impl Label {
    /// Where the item comes in its form.
    fn position(&self) -> (Option<u8>, u32, &str) {
        let digits = self.item.bytes().take_while(u8::is_ascii_digit).count();
        let (number, suffix) = self.item.split_at(digits);
        (self.part, number.parse().unwrap_or(0), suffix)
    }
}

/// A section's place in the text, as byte offsets.
#[derive(Debug)]
pub(super) struct Section {
    pub(super) label: Label,
    /// Where the text after the heading starts.
    pub(super) start: usize,
    pub(super) end: usize,
}

struct Mark {
    label: Label,
    heading: usize,
    body: usize,
    /// Text length up to the next mark with another label.
    size: usize,
}

pub(super) fn sections(text: &str, form: FilingSectionForm) -> Vec<Section> {
    let mut marks = marks(text, form);
    discount_contents_ends(&mut marks);
    let mut longest: HashMap<&Label, usize> = HashMap::new();
    for (index, mark) in marks.iter().enumerate() {
        let best = longest.entry(&mark.label).or_insert(index);
        if mark.size >= marks[*best].size {
            *best = index;
        }
    }
    let mut kept: Vec<&Mark> = longest.into_values().map(|index| &marks[index]).collect();
    kept.sort_by_key(|mark| mark.heading);
    kept.iter()
        .enumerate()
        .map(|(index, mark)| Section {
            label: mark.label.clone(),
            start: mark.body,
            end: kept.get(index + 1).map_or(text.len(), |next| next.heading),
        })
        .collect()
}

/// The last entry of a table of contents is followed by whatever comes before
/// the first section, which can outweigh the section it points at. It is known
/// by the short entries before it and the numbering starting over after it.
fn discount_contents_ends(marks: &mut [Mark]) {
    for index in 2..marks.len().saturating_sub(1) {
        let listed = marks[index - 2..index]
            .iter()
            .all(|entry| entry.size <= CONTENTS_ENTRY);
        if listed && marks[index + 1].label.position() < marks[index].label.position() {
            marks[index].size = 0;
        }
    }
}

/// Every place that reads like an item heading, in order. A label repeated
/// before any other one, such as a running page header, is one place.
fn marks(text: &str, form: FilingSectionForm) -> Vec<Mark> {
    let mut found: Vec<Mark> = Vec::new();
    let mut part = None;
    let mut part_line = 0..0;
    let mut lines = lines(text).peekable();
    while let Some((mut heading, line)) = lines.next() {
        let mut item_text = line;
        if form == FilingSectionForm::TenQ
            && let Some((numeral, rest)) = part_number(line)
        {
            if rest.is_empty() || !starts_with_item(rest) {
                part = Some(numeral);
                part_line = heading..heading + line.len();
                continue;
            }
            if item_number(rest, form).is_none() {
                continue;
            }
            part = Some(numeral);
            item_text = rest;
        }
        let mut body = heading + line.len();
        let mut item = item_number(item_text, form);
        if item.is_none()
            && item_text.trim().eq_ignore_ascii_case("item")
            && let Some(&(next, number)) = lines.peek()
        {
            item = item_number(&format!("Item {}", number.trim()), form);
            if item.is_some() {
                body = next + number.len();
                lines.next();
            }
        }
        let Some(item) = item else { continue };
        let label = Label { part, item };
        if !part_line.is_empty() && text[part_line.end..heading].trim().is_empty() {
            heading = part_line.start;
        }
        if let Some(last) = found.last_mut() {
            let between = text[last.body..heading].trim().len();
            if last.label == label {
                if between == 0 {
                    last.body = body;
                }
                continue;
            }
            last.size = between;
        }
        found.push(Mark {
            label,
            heading,
            body,
            size: text[body..].trim().len(),
        });
    }
    found
}

/// Lines with something on them, each with its byte offset.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split_inclusive('\n')
        .scan(0, |offset, line| {
            let start = *offset;
            *offset += line.len();
            Some((start, line.trim_end()))
        })
        .filter(|(_, line)| !line.trim().is_empty())
}

fn strip_word<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let head = text.get(..word.len())?;
    let rest = &text[word.len()..];
    (head.eq_ignore_ascii_case(word) && rest.starts_with(char::is_whitespace))
        .then(|| rest.trim_start())
}

fn starts_with_item(text: &str) -> bool {
    strip_word(text, "item").is_some() || strip_word(text, "items").is_some()
}

/// The part a line opens, and what follows it: `Part II. Other Information`.
fn part_number(line: &str) -> Option<(u8, &str)> {
    let line = line.trim_start();
    if line.chars().count() > HEADING_LINE {
        return None;
    }
    let rest = strip_word(line, "part")?;
    let end = rest
        .find(|c: char| !c.is_alphanumeric())
        .unwrap_or(rest.len());
    let part = match &rest[..end] {
        "I" | "i" | "1" => 1,
        "II" | "ii" | "2" => 2,
        _ => return None,
    };
    let after = rest[end..].trim_start_matches(|c: char| !c.is_alphanumeric());
    (!after.starts_with(char::is_lowercase)).then_some((part, after))
}

/// The item a line is the heading of, or `None` for any other line.
///
/// A line naming several, such as "Items 1 and 2. Business and Properties",
/// is the heading of the first.
fn item_number(line: &str, form: FilingSectionForm) -> Option<String> {
    let line = line.trim_start_matches(|c: char| !c.is_alphanumeric());
    let plural = strip_word(line, "items");
    let (item, rest) = leading_number(plural.or_else(|| strip_word(line, "item"))?)?;
    // A page header such as "Item 1B, 1C, 2" lists what the page touches.
    let listed = rest.strip_prefix(',').map(str::trim_start);
    if plural.is_none() && listed.is_some_and(|rest| leading_number(rest).is_some()) {
        return None;
    }
    if item.contains('.') != (form == FilingSectionForm::EightK) {
        return None;
    }
    let punctuated = rest.is_empty() || rest.starts_with(['.', ':', '-', '\u{2013}', '\u{2014}']);
    let title = rest.trim_start_matches(|c: char| !c.is_alphanumeric());
    let sentence = title.starts_with(char::is_lowercase);
    let short = line.chars().count() <= HEADING_LINE;
    (punctuated || (short && (!sentence || names_another_item(title)))).then_some(item)
}

/// Whether a title opens by adding an item: `and 2. Business and Properties`.
fn names_another_item(title: &str) -> bool {
    strip_word(title, "and")
        .or_else(|| strip_word(title, "through"))
        .is_some_and(|rest| {
            let rest = strip_word(rest, "item").unwrap_or(rest);
            leading_number(rest).is_some()
        })
}

/// `7`, `1A` or `5.02` at the start of `text`, and what follows it.
fn leading_number(text: &str) -> Option<(String, &str)> {
    let bytes = text.as_bytes();
    let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
    let mut end = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if !(1..=2).contains(&end) {
        return None;
    }
    if bytes.get(end) == Some(&b'.') && digit(end + 1) && digit(end + 2) && !digit(end + 3) {
        end += 3;
    } else if matches!(bytes.get(end), Some(b'a'..=b'd' | b'A'..=b'D')) {
        end += 1;
    }
    let (number, rest) = text.split_at(end);
    let whole = !rest.starts_with(char::is_alphanumeric);
    whole.then(|| (number.trim_start_matches('0').to_uppercase(), rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str, form: FilingSectionForm) -> Vec<(String, String)> {
        sections(text, form)
            .into_iter()
            .map(|s| {
                let part = s.label.part.map(|p| format!("{p}/")).unwrap_or_default();
                let body = text[s.start..s.end].trim().to_string();
                (format!("{part}{}", s.label.item), body)
            })
            .collect()
    }

    fn labels(text: &str, form: FilingSectionForm) -> Vec<String> {
        found(text, form).into_iter().map(|(l, _)| l).collect()
    }

    fn body(text: &str, form: FilingSectionForm, label: &str) -> String {
        found(text, form)
            .into_iter()
            .find(|(l, _)| l == label)
            .unwrap()
            .1
    }

    use FilingSectionForm::{EightK, TenK, TenQ};

    #[test]
    fn a_later_mention_does_not_replace_the_section() {
        let text = "Item 1A. Risk Factors 12\nItem 7. MD&A 30\n\
            Item 1A. Risk Factors\nWe depend on one supplier for most parts.\nDemand can fall.\n\
            Item 7. MD&A\nRevenue grew by a tenth this year.\n\
            Item 1A. Risk Factors\nlists more.\n";
        assert_eq!(
            body(text, TenK, "1A"),
            "We depend on one supplier for most parts.\nDemand can fall."
        );
    }

    #[test]
    fn text_after_the_table_of_contents_does_not_belong_to_its_last_entry() {
        let text = "Item 1. Business\n3\nItem 14. Fees\n40\nItem 15. Exhibits\n41\nItem 16. Summary\n45\n\
            Forward-looking statements\nThis report looks ahead, and events may differ from it.\n\
            Item 1. Business\nWe make phones.\nItem 14. Fees\nIn the proxy.\n\
            Item 15. Exhibits\nListed below.\nItem 16. Summary\nNone.\n";
        assert_eq!(labels(text, TenK), ["1", "14", "15", "16"]);
        assert_eq!(body(text, TenK, "16"), "None.");
    }

    #[test]
    fn a_sentence_that_opens_with_an_item_is_not_a_heading() {
        for sentence in [
            "Item 1A of this report describes the risks we face in more detail.",
            "Item 7 and the notes that follow it cover this in full.",
        ] {
            assert_eq!(item_number(sentence, TenK), None, "{sentence}");
        }
    }

    #[test]
    fn headings_are_read_in_every_usual_spelling() {
        for (line, item) in [
            ("ITEM 1A. RISK FACTORS", "1A"),
            ("Item 1a\u{2014}Risk Factors", "1A"),
            ("Item 7", "7"),
            ("Item 7 Management's Discussion", "7"),
            ("  \u{2022} Item 07: MD&A", "7"),
            ("Items 1 and 2. Business and Properties", "1"),
            ("ITEMS 10 through 13. Directors", "10"),
            ("Items 1, 1A and 2. Business", "1"),
        ] {
            assert_eq!(item_number(line, TenK).as_deref(), Some(item), "{line}");
        }
        assert_eq!(item_number("Item 5.02 Departure", EightK).unwrap(), "5.02");
        for line in [
            "Item 1B, 1C, 2",
            "Item 601(b)(10)",
            "Item 1Apple",
            "Itemized 7",
            "Item 5.02 x",
        ] {
            assert_eq!(item_number(line, TenK), None, "{line}");
        }
    }

    #[test]
    fn a_page_header_repeated_through_a_section_does_not_cut_it() {
        let text = "Item 1A\nITEM 1A. RISK FACTORS\nPage one.\nItem 1A\nPage two is longer.\n\
            Item 1A\nPage three.\nItem 2\nITEM 2. PROPERTIES\nWe lease offices.\n";
        let risk = body(text, TenK, "1A");
        assert!(
            risk.contains("Page one.") && risk.contains("Page three."),
            "{risk}"
        );
        assert!(!risk.contains("lease"), "{risk}");
    }

    #[test]
    fn a_heading_split_over_two_lines_is_read() {
        let text = "Item\n1A.\nRisk Factors\nWe face risks.\nItem 2.\nProperties\nOffices.\n";
        assert_eq!(body(text, TenK, "1A"), "Risk Factors\nWe face risks.");
    }

    #[test]
    fn each_part_of_a_quarterly_report_keeps_its_own_items() {
        let text = "Part I\nItem 1.\nFinancial Statements\n1\nItem 2.\nMD&A\n13\n\
            Part II\nItem 1.\nLegal Proceedings\n19\nItem 1A.\nRisk Factors\n19\n\
            PART I \u{2014} FINANCIAL INFORMATION\n\
            Item 1. Financial Statements\nNet sales were 85 billion for the quarter.\n\
            Item 2. MD&A\nSales rose in every region this quarter.\n\
            PART II \u{2014} OTHER INFORMATION\n\
            Item 1. Legal Proceedings\nThe Commission opened a case in March.\n\
            Item 1A. Risk Factors\nNo material changes since the annual report.\n";
        assert_eq!(labels(text, TenQ), ["1/1", "1/2", "2/1", "2/1A"]);
        assert!(body(text, TenQ, "1/1").starts_with("Net sales"));
        assert_eq!(
            body(text, TenQ, "1/2"),
            "Sales rose in every region this quarter."
        );
        assert!(body(text, TenQ, "2/1").starts_with("The Commission"));
    }

    #[test]
    fn a_part_and_item_on_one_line_are_both_read() {
        let text = "PART I - ITEM 2. MD&A\nSales rose.\n\
            Part II, Item 1A of our annual report\ncovers this.\n\
            PART II. ITEM 1. LEGAL PROCEEDINGS\nNone.\n";
        assert_eq!(labels(text, TenQ), ["1/2", "2/1"]);
    }

    #[test]
    fn a_quarterly_report_without_part_headings_leaves_the_part_out() {
        let text = "Item 2. MD&A\nSales rose.\nItem 4. Controls\nEffective.\n";
        assert_eq!(labels(text, TenQ), ["2", "4"]);
    }
}
