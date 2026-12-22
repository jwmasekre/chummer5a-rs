//! A small owned XML tree.
//!
//! Characters and game data stay in this form instead of being copied into
//! structs, so anything this program does not understand yet (or a custom
//! data file added) survives a load and save untouched.

use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};
use rust_decimal::Decimal;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Element(Element),
    Text(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub nodes: Vec<Node>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError(pub String);

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid XML: {}", self.0)
    }
}

impl std::error::Error for ParseError {}

const MAX_DEPTH: usize = 200;

fn err(e: impl std::fmt::Display) -> ParseError {
    ParseError(e.to_string())
}

impl Element {
    pub fn new(name: &str) -> Self {
        Element { name: name.to_string(), ..Default::default() }
    }

    pub fn with_text(name: &str, text: impl Into<String>) -> Self {
        let mut e = Element::new(name);
        e.set_own_text(text);
        e
    }

    /// Parses a document and returns its root element.
    pub fn parse(source: &str) -> Result<Element, ParseError> {
        let source = source.trim_start_matches('\u{feff}');
        let mut reader = Reader::from_str(source);
        let mut stack: Vec<Element> = Vec::new();
        let mut root = None;
        loop {
            let event = reader.read_event().map_err(err)?;
            match event {
                Event::Start(ref s) | Event::Empty(ref s) => {
                    let mut e = Element::new(&String::from_utf8_lossy(s.name().as_ref()));
                    for a in s.attributes() {
                        let a = a.map_err(err)?;
                        let value = a.unescape_value().map_err(err)?.into_owned();
                        e.attrs.push((String::from_utf8_lossy(a.key.as_ref()).into_owned(), value));
                    }
                    if matches!(event, Event::Start(_)) {
                        // Files come over the network too, and the tree is
                        // walked by functions that call themselves.
                        if stack.len() >= MAX_DEPTH {
                            return Err(err("the elements are nested too deep"));
                        }
                        stack.push(e);
                    } else {
                        close(e, &mut stack, &mut root)?;
                    }
                }
                Event::End(_) => {
                    let e = stack.pop().ok_or_else(|| err("unexpected end tag"))?;
                    close(e, &mut stack, &mut root)?;
                }
                Event::Text(t) => {
                    if let Some(top) = stack.last_mut() {
                        top.push_text(&t.unescape().map_err(err)?.replace("\r\n", "\n"));
                    }
                }
                Event::CData(t) => {
                    if let Some(top) = stack.last_mut() {
                        top.push_text(&String::from_utf8_lossy(&t).replace("\r\n", "\n"));
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        if !stack.is_empty() {
            return Err(err("the file ends in the middle of an element"));
        }
        root.ok_or_else(|| err("no root element"))
    }

    fn push_text(&mut self, text: &str) {
        if let Some(Node::Text(last)) = self.nodes.last_mut() {
            last.push_str(text);
        } else if !text.is_empty() {
            self.nodes.push(Node::Text(text.to_string()));
        }
    }

    /// Writes the element as an indented document with an XML declaration.
    pub fn to_xml(&self) -> String {
        let mut w = Writer::new_with_indent(Vec::new(), b'\t', 1);
        // Writing to memory cannot fail.
        w.write_event(Event::Decl(BytesDecl::new("1.0", Some("utf-8"), None))).expect("in memory");
        self.write(&mut w);
        String::from_utf8(w.into_inner()).expect("only UTF-8 is written")
    }

    fn write(&self, w: &mut Writer<Vec<u8>>) {
        let mut start = BytesStart::new(self.name.as_str());
        for (k, v) in &self.attrs {
            start.push_attribute((k.as_str(), v.as_str()));
        }
        if self.nodes.is_empty() {
            w.write_event(Event::Empty(start)).expect("in memory");
            return;
        }
        w.write_event(Event::Start(start)).expect("in memory");
        for n in &self.nodes {
            match n {
                Node::Element(e) => e.write(w),
                Node::Text(t) => {
                    let escaped = quick_xml::escape::partial_escape(t.as_str()).replace('\r', "&#xD;");
                    w.write_event(Event::Text(BytesText::from_escaped(escaped))).expect("in memory");
                }
            }
        }
        w.write_event(Event::End(BytesEnd::new(self.name.as_str()))).expect("in memory");
    }

    pub fn children(&self) -> impl Iterator<Item = &Element> {
        self.nodes.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    pub fn children_mut(&mut self) -> impl Iterator<Item = &mut Element> {
        self.nodes.iter_mut().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    pub fn named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.children().filter(move |e| e.name == name)
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children().find(|e| e.name == name)
    }

    pub fn child_mut(&mut self, name: &str) -> Option<&mut Element> {
        self.children_mut().find(|e| e.name == name)
    }

    /// The child with this name, added at the end if there is none.
    pub fn child_or_add(&mut self, name: &str) -> &mut Element {
        let at = self.nodes.iter().position(|n| matches!(n, Node::Element(e) if e.name == name));
        let at = at.unwrap_or_else(|| {
            self.push(Element::new(name));
            self.nodes.len() - 1
        });
        match &mut self.nodes[at] {
            Node::Element(e) => e,
            Node::Text(_) => unreachable!("the position of an element"),
        }
    }

    pub fn push(&mut self, e: Element) {
        self.nodes.push(Node::Element(e));
    }

    /// Removes every child with this name.
    pub fn remove(&mut self, name: &str) {
        self.nodes.retain(|n| !matches!(n, Node::Element(e) if e.name == name));
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// The text directly inside this element.
    pub fn own_text(&self) -> &str {
        self.nodes
            .iter()
            .find_map(|n| match n {
                Node::Text(t) => Some(t.as_str()),
                Node::Element(_) => None,
            })
            .unwrap_or("")
    }

    pub fn set_own_text(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.nodes.retain(|n| matches!(n, Node::Element(_)));
        if !text.is_empty() {
            self.nodes.insert(0, Node::Text(text));
        }
    }

    /// The text of a child, or "" if there is no such child.
    pub fn text(&self, name: &str) -> &str {
        self.child(name).map(Element::own_text).unwrap_or("")
    }

    pub fn set(&mut self, name: &str, value: impl ToString) {
        self.child_or_add(name).set_own_text(value.to_string());
    }

    pub fn int(&self, name: &str) -> i32 {
        self.dec(name).trunc().try_into().unwrap_or(0)
    }

    pub fn dec(&self, name: &str) -> Decimal {
        parse_dec(self.text(name))
    }

    pub fn flag(&self, name: &str) -> bool {
        self.text(name).trim().eq_ignore_ascii_case("true")
    }
}

pub fn parse_dec(s: &str) -> Decimal {
    let s = s.trim();
    s.parse().or_else(|_| Decimal::from_scientific(s)).unwrap_or_default()
}

/// Whitespace between elements is layout, not content.
fn close(mut e: Element, stack: &mut [Element], root: &mut Option<Element>) -> Result<(), ParseError> {
    if e.children().next().is_some() {
        e.nodes.retain(|n| !matches!(n, Node::Text(t) if t.trim().is_empty()));
    }
    match stack.last_mut() {
        Some(parent) => parent.push(e),
        None if root.is_none() => *root = Some(e),
        None => return Err(err("more than one root element")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endless_nesting_is_refused() {
        assert!(Element::parse(&"<a>".repeat(500_000)).unwrap_err().0.contains("nested"));
        assert!(Element::parse(&format!("{}{}", "<a>".repeat(150), "</a>".repeat(150))).is_ok());
    }

    #[test]
    fn round_trip_keeps_text_entities_and_attributes() {
        let src = "<a x=\"1 &lt; 2\"><b>R&amp;D\n line two &#xD;</b><c/><d>  </d></a>";
        let e = Element::parse(src).unwrap();
        assert_eq!(e.text("b"), "R&D\n line two \r");
        assert_eq!(e.attr("x"), Some("1 < 2"));
        assert_eq!(e.text("d"), "  ");
        assert_eq!(Element::parse(&e.to_xml()).unwrap(), e);
    }

    #[test]
    fn truncated_files_are_errors() {
        assert!(Element::parse("<a><b>").is_err());
        assert!(Element::parse("").is_err());
    }

    #[test]
    fn set_replaces_or_adds() {
        let mut e = Element::parse("<a><b>1</b></a>").unwrap();
        e.set("b", 2);
        e.set("c", 3);
        assert_eq!((e.int("b"), e.int("c")), (2, 3));
    }
}
