//! A small namespace-aware XML tree. GPX files are small enough to hold whole, and a tree
//! lets unknown extensions pass through unchanged while known ones are edited in place.

use crate::Error;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;
use quick_xml::reader::NsReader;
use std::collections::BTreeMap;

/// Deeper nesting than this is rejected; real GPX files nest about 6 levels.
pub const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug)]
pub struct Element {
    /// Resolved namespace URI, if any.
    pub ns: Option<String>,
    /// Prefix as written in the source, kept to write the file back the same way.
    pub prefix: Option<String>,
    pub name: String,
    /// Attributes other than namespace declarations, sorted by name.
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Element(Element),
    Text(String),
}

/// Equality ignores the prefix: `a:x` and `b:x` in the same namespace are the same element.
impl PartialEq for Element {
    fn eq(&self, o: &Self) -> bool {
        self.ns == o.ns
            && self.name == o.name
            && self.attrs == o.attrs
            && self.children == o.children
    }
}

impl Element {
    pub fn new(ns: Option<&str>, prefix: Option<&str>, name: &str) -> Self {
        Self {
            ns: ns.map(str::to_owned),
            prefix: prefix.map(str::to_owned),
            name: name.to_owned(),
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }

    pub fn is(&self, ns: &str, name: &str) -> bool {
        self.ns.as_deref() == Some(ns) && self.name == name
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    pub fn child(&self, ns: &str, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.is(ns, name))
    }

    pub fn child_mut(&mut self, ns: &str, name: &str) -> Option<&mut Element> {
        self.children.iter_mut().find_map(|n| match n {
            Node::Element(e) if e.is(ns, name) => Some(e),
            _ => None,
        })
    }

    /// Concatenated direct text, trimmed.
    pub fn text(&self) -> String {
        let mut s = String::new();
        for n in &self.children {
            if let Node::Text(t) = n {
                s.push_str(t);
            }
        }
        s.trim().to_owned()
    }

    pub fn set_text(&mut self, text: &str) {
        self.children.retain(|n| matches!(n, Node::Element(_)));
        self.children.push(Node::Text(text.to_owned()));
    }

    pub fn with_text(mut self, text: &str) -> Self {
        self.set_text(text);
        self
    }

    pub fn push(&mut self, e: Element) {
        self.children.push(Node::Element(e));
    }

    pub fn remove_children(&mut self, mut f: impl FnMut(&Element) -> bool) {
        self.children.retain(|n| match n {
            Node::Element(e) => !f(e),
            Node::Text(_) => true,
        });
    }
}

fn err(reader: &NsReader<&[u8]>, msg: impl std::fmt::Display) -> Error {
    Error::Xml(format!("{msg} (near byte {})", reader.buffer_position()))
}

/// Parses a whole document into its root element. Whitespace-only text is dropped.
pub fn parse(input: &[u8]) -> Result<Element, Error> {
    let mut reader = NsReader::from_reader(input);
    reader.config_mut().expand_empty_elements = true;
    let mut stack: Vec<Element> = Vec::new();
    let mut root: Option<Element> = None;

    loop {
        let (resolved, event) = match reader.read_resolved_event() {
            Ok((ResolveResult::Bound(ns), ev)) => {
                (Ok(Some(AsRef::<str>::as_ref(&ns).to_owned())), ev)
            }
            Ok((ResolveResult::Unbound, ev)) => (Ok(None), ev),
            Ok((ResolveResult::Unknown(p), ev)) => (Err(format!("undeclared prefix {p:?}")), ev),
            Err(e) => return Err(Error::Xml(e.to_string())),
        };
        match event {
            Event::Start(start) => {
                if root.is_some() {
                    return Err(err(&reader, "content after the root element"));
                }
                if stack.len() >= MAX_DEPTH {
                    return Err(err(&reader, "elements nested too deeply"));
                }
                let ns = resolved.map_err(|m| err(&reader, m))?;
                let qname = start.name();
                let local = AsRef::<str>::as_ref(&qname.local_name()).to_owned();
                let prefix = qname.prefix().map(|p| AsRef::<str>::as_ref(&p).to_owned());
                let mut attrs = BTreeMap::new();
                for a in start.attributes() {
                    let a = a.map_err(|e| err(&reader, e))?;
                    let key = AsRef::<str>::as_ref(&a.key).to_owned();
                    if key == "xmlns" || key.starts_with("xmlns:") {
                        continue;
                    }
                    let value = a
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|e| err(&reader, e))?
                        .into_owned();
                    attrs.insert(key, value);
                }
                stack.push(Element {
                    ns,
                    prefix,
                    name: local,
                    attrs: attrs.into_iter().collect(),
                    children: Vec::new(),
                });
            }
            Event::End(_) => {
                let mut done = stack
                    .pop()
                    .ok_or_else(|| err(&reader, "unexpected end tag"))?;
                // Indentation between child elements is not content.
                done.children
                    .retain(|n| !matches!(n, Node::Text(t) if t.trim().is_empty()));
                match stack.last_mut() {
                    Some(parent) => parent.children.push(Node::Element(done)),
                    None => root = Some(done),
                }
            }
            Event::Text(t) => {
                push_text(&mut stack, t.xml10_content().into_owned());
            }
            Event::CData(c) => {
                push_text(&mut stack, c.xml10_content().into_owned());
            }
            Event::GeneralRef(r) => {
                let name = r.clone().into_inner();
                let ch = match name.as_ref() {
                    "lt" => "<".to_owned(),
                    "gt" => ">".to_owned(),
                    "amp" => "&".to_owned(),
                    "apos" => "'".to_owned(),
                    "quot" => "\"".to_owned(),
                    _ => match r.resolve_char_ref().map_err(|e| err(&reader, e))? {
                        Some(c) => c.to_string(),
                        None => return Err(err(&reader, format!("unknown entity &{name};"))),
                    },
                };
                push_text(&mut stack, ch);
            }
            Event::Empty(_) => return Err(err(&reader, "unexpected empty element")),
            Event::Eof => break,
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) => {}
        }
    }
    if !stack.is_empty() {
        return Err(Error::Xml(
            "the file ends before its last element is closed".into(),
        ));
    }
    root.ok_or_else(|| Error::Xml("no root element".into()))
}

/// Adjacent text pieces (text, entities, CDATA) become one node.
fn push_text(stack: &mut [Element], text: String) {
    if let Some(parent) = stack.last_mut() {
        if let Some(Node::Text(prev)) = parent.children.last_mut() {
            prev.push_str(&text);
        } else {
            parent.children.push(Node::Text(text));
        }
    }
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// Prefix → namespace URI declarations, chosen once for the whole output document.
#[derive(Default)]
pub struct Namespaces {
    map: BTreeMap<String, String>,
}

impl Namespaces {
    /// Records the prefixes used in `e` and its descendants. A prefix already bound to a
    /// different URI is not added; such elements declare their namespace locally instead.
    pub fn collect(&mut self, e: &Element) {
        if let (Some(p), Some(ns)) = (&e.prefix, &e.ns) {
            self.map.entry(p.clone()).or_insert_with(|| ns.clone());
        }
        for c in e.elements() {
            self.collect(c);
        }
    }
    pub fn declarations(&self) -> String {
        self.map
            .iter()
            .map(|(p, ns)| format!(" xmlns:{p}=\"{}\"", escape(ns)))
            .collect()
    }
}

/// Writes `e` with `indent` levels. `default_ns` is the namespace unprefixed names have here.
pub fn write(
    out: &mut String,
    e: &Element,
    ns: &Namespaces,
    default_ns: Option<&str>,
    indent: usize,
) {
    let pad = "  ".repeat(indent);
    let qname = match &e.prefix {
        Some(p) => format!("{p}:{}", e.name),
        None => e.name.clone(),
    };
    out.push_str(&pad);
    out.push('<');
    out.push_str(&qname);
    let mut child_default = default_ns;
    match &e.prefix {
        Some(p) => {
            if ns.map.get(p) != e.ns.as_ref()
                && let Some(uri) = &e.ns
            {
                out.push_str(&format!(" xmlns:{p}=\"{}\"", escape(uri)));
            }
        }
        None => {
            if e.ns.as_deref() != default_ns {
                out.push_str(&format!(
                    " xmlns=\"{}\"",
                    escape(e.ns.as_deref().unwrap_or(""))
                ));
                child_default = e.ns.as_deref();
            }
        }
    }
    for (k, v) in &e.attrs {
        out.push_str(&format!(" {k}=\"{}\"", escape(v)));
    }
    if e.children.is_empty() {
        out.push_str("/>\n");
        return;
    }
    // Any text child means the content is text or mixed: write it inline, adding no
    // whitespace, so text comes back exactly as read.
    if e.children.iter().any(|n| matches!(n, Node::Text(_))) {
        out.push('>');
        write_inline(out, &e.children, ns, child_default);
        out.push_str(&format!("</{qname}>\n"));
        return;
    }
    out.push_str(">\n");
    for n in &e.children {
        match n {
            Node::Element(c) => write(out, c, ns, child_default, indent + 1),
            Node::Text(_) => {} // not reached: text content is written inline above
        }
    }
    out.push_str(&format!("{pad}</{qname}>\n"));
}

fn write_inline(out: &mut String, children: &[Node], ns: &Namespaces, default_ns: Option<&str>) {
    for n in children {
        match n {
            Node::Text(t) => out.push_str(&escape(t)),
            Node::Element(c) => {
                let mut one = String::new();
                write(&mut one, c, ns, default_ns, 0);
                out.push_str(one.trim_end_matches('\n'));
            }
        }
    }
}
