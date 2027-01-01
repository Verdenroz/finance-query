//! Every `#[tool]` must have a `#[soothfast::route]` marker, and vice versa.
//!
//! `spec gen --check` reconciles markers against `mcp-tools.json` but never
//! against the tools themselves, so a tool with no marker is absent from the
//! manifest and a marker with no tool advertises something that cannot be
//! called. Neither shows up in any other gate.
//!
//! The manifest also takes each description from the marker's docstring while
//! the running server advertises the `#[tool]` one, so the two must match.

use std::collections::BTreeMap;

const TOOLS: &str = include_str!("../src/tools/mod.rs");
const MARKERS: &str = include_str!("../spec/routes.rs");

fn declared_tools() -> Vec<String> {
    let mut names = Vec::new();
    for block in TOOLS.split("#[tool(").skip(1) {
        let Some(start) = block.find("async fn ") else {
            continue;
        };
        let rest = &block[start + "async fn ".len()..];
        let end = rest
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(rest.len());
        names.push(rest[..end].to_string());
    }
    names.sort();
    names
}

fn marker_operations() -> Vec<String> {
    let mut names: Vec<String> = MARKERS
        .split("operation = \"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next().map(str::to_string))
        .collect();
    names.sort();
    names
}

fn normalise(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Reads a string literal body up to its closing quote.
fn literal(body: &str) -> String {
    let mut chars = body.chars();
    let mut text = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            // A backslash before a newline continues the line.
            '\\' => text.extend(chars.next().filter(|&c| c != '\n')),
            c => text.push(c),
        }
    }
    normalise(&text)
}

fn tool_descriptions() -> BTreeMap<String, String> {
    TOOLS
        .split("#[tool(")
        .skip(1)
        .filter_map(|block| {
            let (attr, rest) = block.split_once("async fn ")?;
            let (name, _) = rest.split_once('(')?;
            let (_, body) = attr.split_once("description = \"")?;
            Some((name.to_string(), literal(body)))
        })
        .collect()
}

/// Docstring of each marker, without the `Implements` trailer.
fn marker_descriptions() -> BTreeMap<String, String> {
    let mut descriptions = BTreeMap::new();
    let mut doc = String::new();
    for line in MARKERS.lines().map(str::trim) {
        if let Some(text) = line.strip_prefix("///") {
            doc.push_str(text);
            doc.push(' ');
        } else if let Some(rest) = line.strip_prefix("operation = \"") {
            let name = rest.split('"').next().unwrap_or(rest);
            let summary = doc.split("Implements `tools::").next().unwrap_or(&doc);
            descriptions.insert(name.to_string(), normalise(summary));
        } else if line.starts_with("fn ") {
            doc.clear();
        }
    }
    descriptions
}

#[test]
fn every_marker_docstring_matches_its_tool_description() {
    let tools = tool_descriptions();
    let markers = marker_descriptions();
    assert_eq!(
        tools.len(),
        declared_tools().len(),
        "a #[tool] has no description literal"
    );

    let differing: Vec<String> = tools
        .iter()
        .filter(|(name, description)| markers.get(*name) != Some(*description))
        .map(|(name, description)| {
            let marker = markers.get(name);
            format!("{name}\n  tool:   {description:?}\n  marker: {marker:?}")
        })
        .collect();

    assert!(
        differing.is_empty(),
        "{} marker docstrings differ from their tool description:\n{}",
        differing.len(),
        differing.join("\n")
    );
}

#[test]
fn every_tool_has_a_marker_and_every_marker_has_a_tool() {
    let tools = declared_tools();
    let markers = marker_operations();
    assert!(!tools.is_empty(), "no #[tool] found — parser is broken");

    let unmarked: Vec<&String> = tools.iter().filter(|t| !markers.contains(t)).collect();
    let unimplemented: Vec<&String> = markers.iter().filter(|m| !tools.contains(m)).collect();

    assert!(
        unmarked.is_empty(),
        "tools missing a spec/routes.rs marker, so absent from mcp-tools.json: {unmarked:?}"
    );
    assert!(
        unimplemented.is_empty(),
        "markers naming no #[tool], so advertised but uncallable: {unimplemented:?}"
    );
}
