//! Item headings in a filing's flattened text.
//!
//! Headings are found by number ("Item 1A"), since filers' titles vary. The
//! same number also turns up in the table of contents, in running page headers
//! and in sentences that mention it. A 10-K or 10-Q numbers its items in order,
//! so its sections are the places that follow that order and hold the most text.
//! An 8-K has no table of contents and keeps no order, so each of its items is
//! the place followed by the most text.

use finance_query_base::models::filings::FilingSectionForm;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Longest line read as a heading when no punctuation follows its number.
const HEADING_LINE: usize = 120;

/// Longest title and page number that follow an item in a table of contents.
const CONTENTS_ENTRY: usize = 200;

/// Text beyond this counts no further towards a section being the real one, so
/// one long passage after a mention cannot outweigh several true sections.
const ENOUGH_TEXT: usize = 2_000;

/// Skipped items that show a table of contents was left behind. A sentence
/// mentions fewer.
const TABLE_ITEMS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Label {
    /// The part a 10-Q item belongs to; its two parts both start at Item 1.
    pub(super) part: Option<u8>,
    /// `7`, `1A` or `5.02`.
    pub(super) item: String,
}

type Position<'a> = (Option<u8>, u32, &'a str);

impl Label {
    /// Where the item comes in its form.
    fn position(&self) -> Position<'_> {
        let digits = self.item.bytes().take_while(u8::is_ascii_digit).count();
        let (number, suffix) = self.item.split_at(digits);
        (self.part, number.parse().unwrap_or(0), suffix)
    }

    /// Whether the form has such an item. Others are mentions of another form's.
    fn belongs_to(&self, form: FilingSectionForm) -> bool {
        match (form, self.position()) {
            (FilingSectionForm::TenQ, (Some(1), 1..=4, "")) => true,
            (FilingSectionForm::TenQ, (Some(1), ..)) => false,
            (FilingSectionForm::TenQ, (_, 1, "A")) => true,
            (FilingSectionForm::TenQ, (_, number, suffix)) => {
                (1..=6).contains(&number) && suffix.is_empty()
            }
            (FilingSectionForm::TenK, (_, number, _)) => (1..=16).contains(&number),
            _ => true,
        }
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
    let marks = marks(text, form);
    let kept = match form {
        FilingSectionForm::TenK | FilingSectionForm::TenQ => in_order(&marks),
        _ => longest(&marks),
    };
    let sections: Vec<Section> = kept
        .iter()
        .enumerate()
        .map(|(index, mark)| Section {
            label: mark.label.clone(),
            start: mark.body,
            end: kept.get(index + 1).map_or(text.len(), |next| next.heading),
        })
        .collect();
    if is_index(&sections, text.len()) {
        return Vec::new();
    }
    sections
}

/// Each label's place with the most text after it.
fn longest(marks: &[Mark]) -> Vec<&Mark> {
    let mut longest: HashMap<&Label, &Mark> = HashMap::new();
    for mark in marks {
        let best = longest.entry(&mark.label).or_insert(mark);
        if mark.size >= best.size {
            *best = mark;
        }
    }
    let mut kept: Vec<&Mark> = longest.into_values().collect();
    kept.sort_by_key(|mark| mark.heading);
    kept
}

/// The places that follow the form's numbering and together hold the most text.
fn in_order(marks: &[Mark]) -> Vec<&Mark> {
    // For each item, the best run of places that ends with it.
    let mut best: BTreeMap<Position<'_>, (usize, usize)> = BTreeMap::new();
    let mut previous: Vec<Option<usize>> = Vec::with_capacity(marks.len());
    for (index, mark) in marks.iter().enumerate() {
        let position = mark.label.position();
        let before = best
            .range(..position)
            .map(|(_, &run)| run)
            .max_by_key(|&(score, _)| score);
        let text = if ends_a_table(marks, index) {
            0
        } else {
            mark.size.min(ENOUGH_TEXT)
        };
        let score = text + before.map_or(0, |(score, _)| score);
        previous.push(before.map(|(_, last)| last));
        if best.get(&position).is_none_or(|&(known, _)| score > known) {
            best.insert(position, (score, index));
        }
    }

    let mut run = Vec::new();
    let mut last = best
        .into_values()
        .max_by_key(|&(score, _)| score)
        .map(|(_, last)| last);
    while let Some(index) = last {
        let next = run.last().copied();
        if next.is_some_and(|next| leaves_a_table(marks, index, next)) {
            break;
        }
        run.push(index);
        last = previous[index];
    }
    run.iter().rev().map(|&index| &marks[index]).collect()
}

/// Whether a place is the last entry of a table of contents. The text after it
/// is whatever comes before the first section, not its own.
fn ends_a_table(marks: &[Mark], index: usize) -> bool {
    let after_short_entries = index >= 2
        && marks[index - 2..index]
            .iter()
            .all(|entry| entry.size <= CONTENTS_ENTRY);
    after_short_entries
        && marks
            .get(index + 1)
            .is_some_and(|next| next.label.position() < marks[index].label.position())
}

/// Whether the numbering runs past `to` and starts over between two places,
/// which puts `from` in a table of contents.
fn leaves_a_table(marks: &[Mark], from: usize, to: usize) -> bool {
    let end = marks[to].label.position();
    let skipped: HashSet<Position<'_>> = marks[from + 1..to]
        .iter()
        .map(|mark| mark.label.position())
        .filter(|&position| position > end)
        .collect();
    skipped.len() >= TABLE_ITEMS
}

/// Whether the items only point at pages, for a report whose own headings do
/// not number them.
fn is_index(sections: &[Section], length: usize) -> bool {
    let Some((_, listed)) = sections.split_last() else {
        return false;
    };
    let sizes = || listed.iter().map(|section| section.end - section.start);
    listed.len() > TABLE_ITEMS
        && sizes().all(|size| size <= CONTENTS_ENTRY)
        && sizes().sum::<usize>() < length / 20
}

/// Every place that reads like an item heading, in order. A label repeated
/// before any other one, such as a running page header, is one place.
fn marks(text: &str, form: FilingSectionForm) -> Vec<Mark> {
    let mut found: Vec<Mark> = Vec::new();
    let mut part = None;
    let mut part_line = 0..0;
    let mut reached = 0;
    let mut lines = lines(text).peekable();
    while let Some((mut heading, line)) = lines.next() {
        let mut item_text = line;
        if form == FilingSectionForm::TenQ
            && let Some((numeral, rest)) = part_number(line)
        {
            if rest.is_empty() || !starts_with_item(rest) {
                part = Some(numeral);
                part_line = heading..heading + line.len();
                reached = 0;
                continue;
            }
            if item_number(rest, form).is_none() {
                continue;
            }
            part = Some(numeral);
            reached = 0;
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
        let mut label = Label { part, item };
        if part == Some(2) {
            // Numbers that fall back without a new part heading are the body's
            // first part, whose own heading the filer left out.
            let number = label.position().1;
            if number < reached {
                label.part = Some(1);
            } else {
                reached = number;
            }
        }
        if !label.belongs_to(form) {
            continue;
        }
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
    fn a_short_section_is_not_taken_from_the_table_of_contents() {
        let text = "Item 1. Business\n3\nItem 1B. Unresolved Staff Comments\nFourteen\n\
            Item 2. Properties\n20\n\
            Item 1. Business\nWe make phones and sell them in stores around the world.\n\
            Item 1B. Unresolved Staff Comments\nNone.\n\
            Item 2. Properties\nWe own a campus and lease stores.\n";
        assert_eq!(labels(text, TenK), ["1", "1B", "2"]);
        assert_eq!(body(text, TenK, "1B"), "None.");
    }

    #[test]
    fn a_long_passage_after_a_mention_stays_in_its_section() {
        let long = "Demand can fall. ".repeat(400);
        let text = format!(
            "Item 1A. Risk Factors\nWe face risks.\nItem 3. Legal Proceedings\n{long}\n\
             Item 1B. Staff Comments\n{short}\nItem 2. Properties\n{short}\n\
             Item 3. Legal Proceedings\n{short}\n",
            short = "We own a campus. ".repeat(60),
        );
        assert_eq!(labels(&text, TenK), ["1A", "1B", "2", "3"]);
        assert!(body(&text, TenK, "1A").ends_with("Demand can fall."));
    }

    #[test]
    fn items_the_body_does_not_number_are_left_out() {
        let text = format!(
            "Part I\nItem 1.\nStatements\n92\nItem 2.\nMD&A\n3\nItem 3.\nMarket Risk\n80\n\
             Item 4.\nControls\n90\nPart II\nItem 1.\nLegal\n200\nItem 1A.\nRisks\n200\n\
             Item 2.\nSales\n200\nItem 6.\nExhibits\n201\n{report}\n\
             Item 3. Market Risk\nSee the discussion on pages 80 to 88.\n\
             Item 4. Controls\n{controls}\n\
             Part II\nItem 1. Legal\nSee Note 24 on litigation.\n\
             Item 1A. Risks\nNo material changes since the annual report.\n\
             Item 2. Sales\nWe bought back shares in July.\nItem 6. Exhibits\nListed below.\n",
            report = "Revenue rose in every business this quarter.\n".repeat(200),
            controls = "The controls were effective at quarter end. ".repeat(8),
        );
        assert_eq!(
            labels(&text, TenQ),
            ["1/3", "1/4", "2/1", "2/1A", "2/2", "2/6"]
        );
        assert_eq!(
            body(&text, TenQ, "1/3"),
            "See the discussion on pages 80 to 88."
        );
    }

    #[test]
    fn an_index_that_only_points_at_pages_yields_no_sections() {
        let text = format!(
            "{report}Form 10-K Cross-Reference Index\nItem 1. Business\nPages 3-24\n\
             Item 1A. Risk Factors\nPages 37-51\nItem 2. Properties\nPage 11\n\
             Item 3. Legal Proceedings\nPage 102\nItem 7. MD&A\nPages 25-36\n\
             Item 8. Financial Statements\nPages 55-105\n",
            report = "Our products power computers.\n".repeat(400),
        );
        assert_eq!(labels(&text, TenK), Vec::<String>::new());
    }

    #[test]
    fn an_item_the_form_does_not_have_is_a_mention() {
        let text = "Part I\nItem 2. MD&A\nSales rose.\nItem 1A. Risk Factors\nlists risks.\n\
            Item 3. Market Risk\nNo change.\n";
        assert_eq!(labels(text, TenQ), ["1/2", "1/3"]);
        assert!(body(text, TenQ, "1/2").ends_with("lists risks."));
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
