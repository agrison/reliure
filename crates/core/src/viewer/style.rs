//! The subset of the publisher's CSS the viewer follows (VIEWER.md §1): `text-align`,
//! `font-style`, `font-weight`, `text-indent`, vertical margins in em, `display: none`, with
//! the selectors `tag`, `.class` and `tag.class` only. Anything else is skipped: a complex
//! selector is ignored rather than applied too widely, a value that cannot be read is dropped.

use super::document::{Block, Document};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

/// What the publisher's styles say about an element; `None` = not said.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Decl {
    pub align: Option<Align>,
    pub italic: Option<bool>,
    pub bold: Option<bool>,
    /// In em.
    pub indent: Option<f32>,
    pub margin_top: Option<f32>,
    pub margin_bottom: Option<f32>,
    pub hidden: Option<bool>,
}

impl Decl {
    /// `other` wins where it says something.
    fn merge(&mut self, other: &Decl) {
        fn pick<T: Copy>(mine: &mut Option<T>, theirs: Option<T>) {
            if theirs.is_some() {
                *mine = theirs;
            }
        }
        pick(&mut self.align, other.align);
        pick(&mut self.italic, other.italic);
        pick(&mut self.bold, other.bold);
        pick(&mut self.indent, other.indent);
        pick(&mut self.margin_top, other.margin_top);
        pick(&mut self.margin_bottom, other.margin_bottom);
        pick(&mut self.hidden, other.hidden);
    }
}

/// A rule with one simple selector.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// Lowercase; empty = any element.
    tag: String,
    /// Empty = no class required.
    class: String,
    decl: Decl,
}

impl Rule {
    fn specificity(&self) -> u8 {
        u8::from(!self.tag.is_empty()) + 2 * u8::from(!self.class.is_empty())
    }

    fn matches(&self, tag: &str, classes: &str) -> bool {
        (self.tag.is_empty() || self.tag == tag)
            && (self.class.is_empty() || classes.split_whitespace().any(|c| c == self.class))
    }
}

/// Reads a stylesheet. Never fails.
pub fn parse(css: &str) -> Vec<Rule> {
    let css = strip_comments(css);
    let mut rules = Vec::new();
    let mut rest = css.as_str();
    while let Some(open) = rest.find('{') {
        let selectors = &rest[..open];
        let Some(close) = rest[open..].find('}') else {
            break;
        };
        let body = &rest[open + 1..open + close];
        rest = &rest[open + close + 1..];
        // An at-rule: skip it, and its nested block for @media and the like.
        if let Some(at) = selectors.trim().strip_prefix('@') {
            if (at.starts_with("media") || at.starts_with("supports"))
                && let Some(end) = rest.find('}')
            {
                rest = &rest[end + 1..];
            }
            continue;
        }
        let decl = declarations(body);
        if decl == Decl::default() {
            continue;
        }
        for selector in selectors.split(',') {
            if let Some((tag, class)) = simple_selector(selector.trim()) {
                rules.push(Rule { tag, class, decl });
            }
        }
    }
    rules
}

/// The declarations of an inline `style` attribute.
pub fn inline(style: &str) -> Decl {
    declarations(style)
}

/// What applies to an element: rules by specificity, then by order, then its `style`.
pub fn resolve(rules: &[Rule], tag: &str, classes: &str, style: &str) -> Decl {
    let mut matching: Vec<(u8, usize, &Rule)> = rules
        .iter()
        .enumerate()
        .filter(|(_, rule)| rule.matches(tag, classes))
        .map(|(order, rule)| (rule.specificity(), order, rule))
        .collect();
    matching.sort_by_key(|(specificity, order, _)| (*specificity, *order));
    let mut decl = Decl::default();
    for (_, _, rule) in matching {
        decl.merge(&rule.decl);
    }
    if !style.is_empty() {
        decl.merge(&inline(style));
    }
    decl
}

/// Applies the rules to the blocks: alignment, indent and margins on the block, bold and
/// italic on its text, hidden blocks removed (anchors moved to the next block).
pub fn apply(doc: &mut Document, rules: &[Rule]) {
    if rules.is_empty() && doc.blocks.iter().all(|b| b.style.is_empty()) {
        return;
    }
    let mut kept = Vec::with_capacity(doc.blocks.len());
    // Old index → new index (the next kept block for a removed one).
    let mut moved = Vec::with_capacity(doc.blocks.len() + 1);
    for mut block in std::mem::take(&mut doc.blocks) {
        moved.push(kept.len());
        let decl = resolve(rules, &block.tag, &block.class, &block.style);
        if decl.hidden == Some(true) {
            continue;
        }
        style_block(&mut block, &decl, rules);
        kept.push(block);
    }
    moved.push(kept.len());
    let last = kept.len().saturating_sub(1);
    for index in doc.anchors.values_mut() {
        *index = moved.get(*index).copied().unwrap_or(last).min(last);
    }
    doc.blocks = kept;
}

fn style_block(block: &mut Block, decl: &Decl, rules: &[Rule]) {
    block.publisher = Some(*decl);
    for span in &mut block.spans {
        let mut marks = Decl::default();
        marks.merge(decl);
        if !span.class.is_empty() {
            marks.merge(&resolve(rules, "span", &span.class, ""));
        }
        span.publisher.bold = marks.bold == Some(true);
        span.publisher.italic = marks.italic == Some(true);
    }
}

fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        match rest[start + 2..].find("*/") {
            Some(end) => rest = &rest[start + 2 + end + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// `tag`, `.class` or `tag.class`; anything else (descendants, ids, pseudo-classes,
/// attributes, several classes) is `None`.
fn simple_selector(selector: &str) -> Option<(String, String)> {
    if selector.is_empty()
        || selector
            .chars()
            .any(|c| !(c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.'))
    {
        return None;
    }
    let (tag, class) = match selector.split_once('.') {
        Some((tag, class)) => (tag, class),
        None => (selector, ""),
    };
    if class.contains('.') || (tag.is_empty() && class.is_empty()) {
        return None;
    }
    Some((tag.to_ascii_lowercase(), class.to_string()))
}

fn declarations(body: &str) -> Decl {
    let mut decl = Decl::default();
    for item in body.split(';') {
        let Some((name, value)) = item.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value
            .trim()
            .trim_end_matches("!important")
            .trim()
            .to_ascii_lowercase();
        match name.as_str() {
            "text-align" => {
                decl.align = match value.as_str() {
                    "center" => Some(Align::Center),
                    "right" | "end" => Some(Align::End),
                    "left" | "start" | "justify" => Some(Align::Start),
                    _ => decl.align,
                }
            }
            "font-style" => {
                decl.italic = match value.as_str() {
                    "italic" | "oblique" => Some(true),
                    "normal" => Some(false),
                    _ => decl.italic,
                }
            }
            "font-weight" => {
                decl.bold = match value.as_str() {
                    "bold" | "bolder" | "600" | "700" | "800" | "900" => Some(true),
                    "normal" | "lighter" | "100" | "200" | "300" | "400" | "500" => Some(false),
                    _ => decl.bold,
                }
            }
            "text-indent" => decl.indent = length(&value).or(decl.indent),
            "margin-top" => decl.margin_top = length(&value).or(decl.margin_top),
            "margin-bottom" => decl.margin_bottom = length(&value).or(decl.margin_bottom),
            "margin" => {
                let parts: Vec<Option<f32>> = value.split_whitespace().map(length).collect();
                let (top, bottom) = match parts.as_slice() {
                    [all] => (*all, *all),
                    [vertical, _] => (*vertical, *vertical),
                    [top, _, bottom] | [top, _, bottom, _] => (*top, *bottom),
                    _ => (None, None),
                };
                decl.margin_top = top.or(decl.margin_top);
                decl.margin_bottom = bottom.or(decl.margin_bottom);
            }
            "display" if value == "none" => decl.hidden = Some(true),
            "display" => decl.hidden = Some(false),
            _ => {}
        }
    }
    decl
}

/// A length in em: `em`, `rem`, `px` (16 per em), `pt` (12 per em), `%` of the font for
/// margins is not known here and is skipped; a bare 0 is 0.
fn length(value: &str) -> Option<f32> {
    let value = value.trim();
    if value == "0" {
        return Some(0.);
    }
    let (number, unit) = value
        .find(|c: char| c.is_ascii_alphabetic())
        .map_or((value, ""), |at| value.split_at(at));
    let number: f32 = number.trim().parse().ok()?;
    let em = match unit {
        "em" | "rem" => number,
        "px" => number / 16.,
        "pt" => number / 12.,
        _ => return None,
    };
    em.is_finite().then_some(em)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_selectors_only() {
        let rules = parse(
            "p { text-indent: 1.5em } .center, h1 { text-align: center }
             p.first { text-indent: 0 } div p { font-weight: bold } #x { display: none }
             a:hover { font-style: italic } p.a.b { display: none }",
        );
        let selectors: Vec<(&str, &str)> = rules
            .iter()
            .map(|r| (r.tag.as_str(), r.class.as_str()))
            .collect();
        assert_eq!(
            selectors,
            [("p", ""), ("", "center"), ("h1", ""), ("p", "first")]
        );
    }

    #[test]
    fn specificity_then_order_then_inline() {
        let rules =
            parse(".first { text-indent: 2em } p.first { text-indent: 0 } p { text-indent: 1em }");
        assert_eq!(resolve(&rules, "p", "", "").indent, Some(1.));
        assert_eq!(resolve(&rules, "p", "other first", "").indent, Some(0.));
        assert_eq!(resolve(&rules, "div", "first", "").indent, Some(2.));
        assert_eq!(
            resolve(&rules, "p", "first", "text-indent: 3em").indent,
            Some(3.)
        );
    }

    #[test]
    fn values_and_units() {
        let decl = inline(
            "text-align:RIGHT; font-style: oblique; font-weight: 700 !important;
             margin: 2em 0 1em; text-indent: 24px",
        );
        assert_eq!(decl.align, Some(Align::End));
        assert_eq!((decl.italic, decl.bold), (Some(true), Some(true)));
        assert_eq!((decl.margin_top, decl.margin_bottom), (Some(2.), Some(1.)));
        assert_eq!(decl.indent, Some(1.5));
        let two = inline("margin: 1em 3em");
        assert_eq!((two.margin_top, two.margin_bottom), (Some(1.), Some(1.)));
        assert_eq!(inline("margin-top: 12pt").margin_top, Some(1.));
    }

    #[test]
    fn broken_css_keeps_what_can_be_read() {
        let rules = parse(
            "/* comment { p { display: none } */ h2 { text-align: center }
             @media screen { p { display: none } } p { text-indent: 1em }
             h3 { text-indent: banana; font-weight: bold } p { color: red",
        );
        assert_eq!(resolve(&rules, "h2", "", "").align, Some(Align::Center));
        assert_eq!(resolve(&rules, "p", "", "").hidden, None);
        assert_eq!(resolve(&rules, "p", "", "").indent, Some(1.));
        let h3 = resolve(&rules, "h3", "", "");
        assert_eq!((h3.indent, h3.bold), (None, Some(true)));
    }
}
