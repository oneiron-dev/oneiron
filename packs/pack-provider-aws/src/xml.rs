//! The answers of EC2 are XML: read whole into plain elements by `quick-xml`, or not at all.

use quick_xml::Reader;
use quick_xml::escape::resolve_xml_entity;
use quick_xml::events::{BytesStart, Event};

/// No answer of EC2 nests deeper than a dozen.
const DEPTH_AT_MOST: usize = 32;

/// An element: its name without a prefix, the text in it, and what stands in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    text: String,
    children: Vec<Element>,
}

impl Element {
    fn named(tag: &BytesStart) -> Element {
        Element {
            name: tag.local_name().as_ref().to_owned(),
            ..Element::default()
        }
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|one| one.name == name)
    }

    /// The `item`s of a set; a set that is not there has none.
    pub fn items(&self, set: &str) -> impl Iterator<Item = &Element> {
        let set = self.child(set).into_iter();
        set.flat_map(|set| set.children.iter().filter(|one| one.name == "item"))
    }

    /// The text at the end of a path; nothing when it is empty.
    pub fn text(&self, path: &[&str]) -> Option<&str> {
        let end = path.iter().try_fold(self, |at, name| at.child(name))?;
        Some(end.text.trim()).filter(|text| !text.is_empty())
    }
}

/// The one element of a document. A document that declares anything of its own is not read.
pub fn read(bytes: &[u8]) -> Option<Element> {
    let mut reader = Reader::from_str(std::str::from_utf8(bytes).ok()?);
    // The first stands for the document itself.
    let mut open = vec![Element::default()];
    loop {
        match reader.read_event().ok()? {
            Event::Start(tag) if open.len() <= DEPTH_AT_MOST => open.push(Element::named(&tag)),
            Event::Start(_) | Event::DocType(_) => return None,
            Event::Empty(tag) => open.last_mut()?.children.push(Element::named(&tag)),
            Event::End(_) => {
                let done = open.pop()?;
                open.last_mut()?.children.push(done);
            }
            Event::Text(text) => open.last_mut()?.text.push_str(&text.xml10_content()),
            Event::CData(text) => open.last_mut()?.text.push_str(&text.xml10_content()),
            Event::GeneralRef(one) => match one.resolve_char_ref().ok()? {
                Some(letter) => open.last_mut()?.text.push(letter),
                None => {
                    let known = resolve_xml_entity(&one.into_inner())?;
                    open.last_mut()?.text.push_str(known);
                }
            },
            Event::Eof => break,
            _ => {}
        }
    }
    let mut document = open.pop().filter(|_| open.is_empty())?;
    document
        .children
        .pop()
        .filter(|_| document.children.is_empty())
}
