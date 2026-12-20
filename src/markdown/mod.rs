//! A CommonMark-style Markdown parser for the preview: headings, paragraphs, emphasis,
//! code, links, images (as text), lists (nested, task lists), block quotes, rules, tables.

mod block;
mod inline;
mod lines;

use block::blocks;
use lines::expand_tabs;

pub use inline::inline;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    pub task: Option<bool>,
    pub blocks: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(u8, Vec<Run>),
    Para(Vec<Run>),
    Code { lang: String, text: String },
    Quote(Vec<Node>),
    List { ordered: bool, start: u64, items: Vec<ListItem> },
    Rule,
    Table { header: Vec<Vec<Run>>, align: Vec<Align>, rows: Vec<Vec<Vec<Run>>> },
}

/// A block and its first source line (0-based).
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub line: usize,
    pub block: Block,
}

pub fn parse(text: &str) -> Vec<Node> {
    let lines: Vec<String> = text.split('\n').map(|l| expand_tabs(l.trim_end_matches('\r'))).collect();
    let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
    blocks(&refs, 0, 0)
}

/// Plain text of runs.
pub fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// The anchor GitHub gives a heading, as `#anchor` links use it: lower case, spaces as `-`,
/// punctuation other than `-` and `_` dropped. Repeated headings get `-1`, `-2`, ... (see
/// `unique_anchors`).
pub fn heading_anchor(text: &str) -> String {
    text.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

/// Anchors in document order, made unique the way GitHub does it: the second "Usage" heading
/// is `usage-1`.
pub fn unique_anchors(anchors: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::HashMap::<String, usize>::new();
    anchors
        .into_iter()
        .map(|a| {
            let n = seen.entry(a.clone()).or_insert(0);
            let unique = if *n == 0 { a } else { format!("{a}-{n}") };
            *n += 1;
            unique
        })
        .collect()
}

/// A link's `#anchor` as text: `%XX` escapes decoded (`caf%C3%A9` is `café`) and lower case.
pub fn link_anchor(fragment: &str) -> String {
    let b = fragment.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_lowercase()
}
