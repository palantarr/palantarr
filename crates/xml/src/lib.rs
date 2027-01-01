//! XML read whole: a feed (RSS, Atom, OPDS) or an upstream's answer parsed
//! into [`Element`]s, through `quick-xml`, and read by name.
//!
//! Names are as written, prefix included (`media:thumbnail`): no namespace
//! is resolved. Text keeps its whitespace; a caller trims or collapses it.
//! A reference to an entity XML doesn't define (`&nbsp;`) stays as written,
//! as does a lone `&`. Anything else that isn't well-formed, or nested past
//! [`MAX_DEPTH`], is an [`Error`].

use std::fmt;

use quick_xml::events::{BytesStart, Event};

/// How deep elements may nest: deeper is refused, as no feed or answer
/// nests this far and an element tree is dropped and compared by recursion.
pub const MAX_DEPTH: usize = 256;

/// One element: its name, its attributes in order, and what it holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    /// `(name, value)`, the value unescaped and normalized as XML says (a
    /// tab or line break is a space); one naming an undefined entity as
    /// written.
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Node>,
}

/// What an element holds: an element, or text (CDATA included).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Element(Element),
    Text(String),
}

/// Why a document couldn't be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// The document: an element with no name, holding its top-level elements.
/// Elements nested past [`MAX_DEPTH`] are an [`Error`].
pub fn parse(xml: &str) -> Result<Element, Error> {
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().allow_dangling_amp = true;
    let fail = |reader: &quick_xml::Reader<&[u8]>, e: &dyn fmt::Display| {
        Error(format!("{e} at byte {}", reader.error_position()))
    };
    // The open elements, the document outermost.
    let mut open = vec![Element::default()];
    loop {
        let text = match reader.read_event().map_err(|e| fail(&reader, &e))? {
            // The document itself is one of the open.
            Event::Start(_) | Event::Empty(_) if open.len() > MAX_DEPTH => {
                return Err(Error(format!("elements nested deeper than {MAX_DEPTH}")));
            }
            Event::Start(e) => {
                open.push(element(&e));
                continue;
            }
            Event::Empty(e) => {
                let el = element(&e);
                push(&mut open, Node::Element(el));
                continue;
            }
            Event::End(_) => {
                // The reader checks the end matches its start.
                if open.len() > 1
                    && let Some(el) = open.pop()
                {
                    push(&mut open, Node::Element(el));
                }
                continue;
            }
            Event::Text(t) => t.into_inner().into_owned(),
            Event::CData(t) => t.into_inner().into_owned(),
            Event::GeneralRef(r) => match r.resolve_char_ref() {
                Ok(Some(c)) => c.to_string(),
                _ => match quick_xml::escape::resolve_predefined_entity(&r) {
                    Some(s) => s.to_owned(),
                    None => format!("&{};", &*r),
                },
            },
            Event::Eof => break,
            _ => continue,
        };
        push(&mut open, Node::Text(text));
    }
    let document = open.swap_remove(0);
    match open.last() {
        Some(unclosed) => Err(Error(format!("<{}> is never closed", unclosed.name))),
        None => Ok(document),
    }
}

fn element(e: &BytesStart) -> Element {
    let attributes = e
        .attributes()
        .flatten()
        .map(|a| {
            let value = a
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map(|v| v.into_owned())
                .unwrap_or_else(|_| a.value.to_string());
            (a.key.as_ref().to_owned(), value)
        })
        .collect();
    Element { name: e.name().as_ref().to_owned(), attributes, children: vec![] }
}

/// Adds `node` to the innermost open element, joining text to text.
fn push(open: &mut [Element], node: Node) {
    let Some(parent) = open.last_mut() else { return };
    match (parent.children.last_mut(), node) {
        (Some(Node::Text(t)), Node::Text(more)) => t.push_str(&more),
        (_, node) => parent.children.push(node),
    }
}

impl Element {
    /// The elements it holds directly.
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    /// Its first direct child named `name`.
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.name == name)
    }

    /// Every element inside it, at any depth, in document order.
    pub fn descendants(&self) -> Descendants<'_> {
        Descendants { stack: self.elements().collect::<Vec<_>>().into_iter().rev().collect() }
    }

    /// Its first element named `name`, at any depth.
    pub fn find(&self, name: &str) -> Option<&Element> {
        self.descendants().find(|e| e.name == name)
    }

    /// Its attribute `name`'s value.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// Its text and its descendants', in document order, as written.
    pub fn text(&self) -> String {
        let mut out = String::new();
        self.collect_text(&mut out);
        out
    }

    fn collect_text(&self, out: &mut String) {
        for n in &self.children {
            match n {
                Node::Text(t) => out.push_str(t),
                Node::Element(e) => e.collect_text(out),
            }
        }
    }
}

/// [`Element::descendants`].
pub struct Descendants<'a> {
    stack: Vec<&'a Element>,
}

impl<'a> Iterator for Descendants<'a> {
    type Item = &'a Element;

    fn next(&mut self) -> Option<&'a Element> {
        let e = self.stack.pop()?;
        let start = self.stack.len();
        self.stack.extend(e.elements());
        self.stack[start..].reverse();
        Some(e)
    }
}

/// `text` as XML holds it, in an element or a quoted attribute: the five
/// markup characters as entities, and the control characters XML can't
/// hold dropped.
pub fn escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// `text` with its character references read, each once: XML's five named
/// entities, `&nbsp;` (a space), and numeric ones (`&#39;`, `&#x27;`). An
/// `&` that starts none is left as written.
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let read = after.find(';').filter(|end| *end <= 10).and_then(|end| Some((reference(&after[..end])?, end)));
        match read {
            Some((c, end)) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// HTML's text: its tags dropped, its references read ([`unescape`]).
pub fn html_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(ch),
            _ => {}
        }
    }
    unescape(&text)
}

/// The character a reference's name (between `&` and `;`) stands for.
fn reference(name: &str) -> Option<char> {
    let code = |digits: &str, radix| u32::from_str_radix(digits, radix).ok().and_then(char::from_u32);
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        _ => match name.strip_prefix('#')? {
            hex if hex.starts_with(['x', 'X']) => code(&hex[1..], 16),
            dec => code(dec, 10),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_references_are_read_once() {
        assert_eq!(unescape("A &amp; B &lt;C&gt; &quot;D&quot; &apos;E&apos;"), "A & B <C> \"D\" 'E'");
        // An escaped entity is text, not a second entity.
        assert_eq!(unescape("&amp;lt; &amp;amp;"), "&lt; &amp;");
        assert_eq!(unescape("&#39;&#x27;&#X41;&nbsp;"), "''A ");
        // What isn't a reference stays as written.
        assert_eq!(unescape("Tom & Jerry &bogus; &#xZZ; &"), "Tom & Jerry &bogus; &#xZZ; &");
    }

    #[test]
    fn html_text_is_its_tags_dropped_and_references_read() {
        assert_eq!(html_text("<p>Fish &amp;amp; <b>chips</b>&nbsp;&#39;n&#39;</p>"), "Fish &amp; chips 'n'");
    }

    #[test]
    fn text_is_escaped_as_xml_holds_it_and_what_xml_cant_hold_is_dropped() {
        assert_eq!(escape("A & B <C> \"D\" 'E'"), "A &amp; B &lt;C&gt; &quot;D&quot; &apos;E&apos;");
        assert_eq!(escape("a\u{0}b\u{1b}c\td\ne\rf"), "abc\td\ne\rf");
        let written = format!("<t a=\"{}\">{}</t>", escape("\"&'"), escape("<&>"));
        let doc = parse(&written).unwrap();
        let read = doc.child("t").unwrap();
        assert_eq!((read.attr("a"), read.text().as_str()), (Some("\"&'"), "<&>"), "read back as written");
    }

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!-- a comment -->
<feed xmlns:media="http://search.yahoo.com/mrss/">
  <title>A &amp; B</title>
  <entry>
    <id>one</id>
    <link rel="alternate" href="https://example.test/?a=1&amp;b=2"/>
    <content><p>First <a href="x">linked</a> line</p><![CDATA[ <raw> ]]></content>
    <media:group><media:thumbnail url="https://example.test/1.jpg"/></media:group>
  </entry>
  <entry><id>two</id></entry>
</feed>"#;

    #[test]
    fn reads_elements_attributes_and_text_in_document_order() {
        let doc = parse(FEED).unwrap();
        let feed = doc.child("feed").unwrap();
        assert_eq!(feed.child("title").unwrap().text(), "A & B");
        let ids: Vec<String> =
            doc.descendants().filter(|e| e.name == "entry").map(|e| e.find("id").unwrap().text()).collect();
        assert_eq!(ids, ["one", "two"]);
        let entry = feed.child("entry").unwrap();
        assert_eq!(entry.child("link").unwrap().attr("href"), Some("https://example.test/?a=1&b=2"));
        assert_eq!(entry.child("link").unwrap().attr("title"), None);
        assert_eq!(entry.find("media:thumbnail").unwrap().attr("url"), Some("https://example.test/1.jpg"));
        assert_eq!(entry.child("content").unwrap().text(), "First linked line <raw> ");
        assert_eq!(entry.child("media:thumbnail"), None);
    }

    #[test]
    fn decodes_references_and_keeps_what_xml_does_not_define() {
        let doc = parse("<t>Don&#39;t &amp; &#x2014; &nbsp; Tom & Jerry</t>").unwrap();
        assert_eq!(doc.child("t").unwrap().text(), "Don't & \u{2014} &nbsp; Tom & Jerry");
        let doc = parse("<a ok=\"1&amp;2\" odd=\"x&nbsp;y\"/>").unwrap();
        let a = doc.child("a").unwrap();
        assert_eq!((a.attr("ok"), a.attr("odd")), (Some("1&2"), Some("x&nbsp;y")));
    }

    #[test]
    fn a_document_that_is_not_well_formed_is_an_error() {
        for bad in ["<a><b></a>", "<a>", "<a></b>", "<a x=\"1></a>", "</a>"] {
            assert!(parse(bad).is_err(), "{bad} read as well-formed");
        }
        assert_eq!(parse("").unwrap(), Element::default());
    }

    #[test]
    fn nesting_past_the_limit_is_an_error_not_a_stack_overflow() {
        let nested = |depth: usize| format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
        assert!(parse(&nested(MAX_DEPTH)).is_ok());
        let err = parse(&nested(MAX_DEPTH + 1)).unwrap_err();
        assert!(err.to_string().contains("nested"), "{err}");
        assert!(parse(&nested(1_000_000)).is_err());
        assert!(parse(&"<a>".repeat(1_000_000)).is_err(), "unclosed too");
        let empty_inside = format!("{}<b/>{}", "<a>".repeat(MAX_DEPTH), "</a>".repeat(MAX_DEPTH));
        assert!(parse(&empty_inside).is_err(), "an empty element counts");
    }

    /// Fuzzing-style: every truncation of a feed, and the feed with any one
    /// byte dropped, reads or fails without panicking.
    #[test]
    fn no_damaged_feed_panics() {
        let bytes = FEED.as_bytes();
        for cut in 0..=bytes.len() {
            if let Ok(prefix) = std::str::from_utf8(&bytes[..cut]) {
                let _ = parse(prefix);
            }
            let mut dropped = bytes.to_vec();
            if cut < bytes.len() {
                dropped.remove(cut);
            }
            if let Ok(s) = std::str::from_utf8(&dropped) {
                let _ = parse(s);
            }
        }
    }
}
