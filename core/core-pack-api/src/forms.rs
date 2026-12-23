//! The FormWalker seam: the Rust form behind each form name a verb declares.
//!
//! A verb's declaration names its input and output forms ([`crate::VerbDecl::input`], [`crate::VerbDecl::output`]); the
//! bytes of a form are the postcard bytes of one Rust type. A notion (or a pack) lists its forms once, by walking a
//! [`FormWalker`]: `w.form::<T>(name)` says the form `name` is `T`, `w.bytes(name)` says the form is a run of bytes read
//! as they come (a declaration's own stored bytes, say), with no Rust type behind it. The walker is what the caller makes
//! of it: the door keeps, for each name, the step from JSON text to the form's bytes and back; a test counts the names.
//!
//! This crate names no text format: the walker's caller brings its own (`serde_json` at the door), monomorphised over `T`.

use core_base::register::Name;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Walked over every form a notion's (or a pack's) verbs name, once each.
pub trait FormWalker {
    /// The form `name` is the postcard bytes of a `T`.
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name);
    /// The form `name` is a run of bytes taken as they come: no Rust type stands behind it.
    fn bytes(&mut self, name: Name);
}

/// How a form is walked: as a Rust type (with the type's name, for a message) or as bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Walked {
    Form(&'static str),
    Bytes,
}

/// A walker that writes down every name it is walked over, in order, with how it was walked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormNames(pub Vec<(Name, Walked)>);

impl FormWalker for FormNames {
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        self.0
            .push((name, Walked::Form(std::any::type_name::<T>())));
    }
    fn bytes(&mut self, name: Name) {
        self.0.push((name, Walked::Bytes));
    }
}

impl FormNames {
    /// The names walked more than once, each once.
    pub fn twice(&self) -> Vec<Name> {
        let mut seen = std::collections::BTreeSet::new();
        let mut twice = std::collections::BTreeSet::new();
        for (name, _) in &self.0 {
            if !seen.insert(name.clone()) {
                twice.insert(name.clone());
            }
        }
        twice.into_iter().collect()
    }

    /// Every name walked.
    pub fn names(&self) -> std::collections::BTreeSet<Name> {
        self.0.iter().map(|(name, _)| name.clone()).collect()
    }

    /// This walk against a pack's declaration: every form it names ([`named_by`]) walked, none twice, nothing walked
    /// that it does not name. The count of forms walked, or what is wrong, in one sentence.
    pub fn against(&self, decl: &crate::Declaration) -> Result<usize, String> {
        let named = named_by(decl);
        let walked = self.names();
        let twice = self.twice();
        let missing: Vec<&Name> = named.difference(&walked).collect();
        let extra: Vec<&Name> = walked.difference(&named).collect();
        if twice.is_empty() && missing.is_empty() && extra.is_empty() {
            return Ok(walked.len());
        }
        Err(format!(
            "{}: walked twice {twice:?}; named and not walked {missing:?}; walked and not named {extra:?}",
            decl.name
        ))
    }
}

/// Every form a pack's declaration names: the input and output of each verb, and of each port it offers with the
/// request and answer of each of the port's operations.
pub fn named_by(decl: &crate::Declaration) -> std::collections::BTreeSet<Name> {
    let verbs = decl
        .verbs
        .iter()
        .flat_map(|v| [v.input.clone(), v.output.clone()]);
    let ports = decl.ports_offered.iter().flat_map(|p| {
        [p.input.clone(), p.output.clone()].into_iter().chain(
            p.operations
                .iter()
                .flat_map(|o| [o.request.clone(), o.answer.clone()]),
        )
    });
    verbs.chain(ports).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(w: &mut impl FormWalker) {
        w.form::<u64>(Name::new("test.count"));
        w.bytes(Name::new("test.raw"));
        w.form::<Vec<Name>>(Name::new("test.count"));
    }

    /// A walker of the test's own, as the door's will be: for each typed form, the step from JSON text to the form's
    /// postcard bytes and back; for a bytes form, nothing to turn.
    #[derive(Default)]
    struct TextWalker {
        seen: Vec<Name>,
        raw: Vec<Name>,
        to_bytes: std::collections::BTreeMap<Name, fn(&str) -> Result<Vec<u8>, String>>,
        to_text: std::collections::BTreeMap<Name, fn(&[u8]) -> Result<String, String>>,
    }

    fn text_to_bytes<T: Serialize + DeserializeOwned>(text: &str) -> Result<Vec<u8>, String> {
        let value: T = serde_json::from_str(text).map_err(|e| e.to_string())?;
        postcard::to_allocvec(&value).map_err(|e| e.to_string())
    }

    fn bytes_to_text<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<String, String> {
        let value: T = postcard::from_bytes(bytes).map_err(|e| e.to_string())?;
        serde_json::to_string(&value).map_err(|e| e.to_string())
    }

    impl FormWalker for TextWalker {
        fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
            self.seen.push(name.clone());
            self.to_bytes.insert(name.clone(), text_to_bytes::<T>);
            self.to_text.insert(name, bytes_to_text::<T>);
        }
        fn bytes(&mut self, name: Name) {
            self.seen.push(name.clone());
            self.raw.push(name);
        }
    }

    /// A form of the test's own, with the field kinds a verb's arguments have.
    #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct Find {
        words: String,
        kind: Option<String>,
        count: Option<u32>,
    }

    #[test]
    fn a_walker_reads_a_form_from_its_json_text() {
        let mut w = TextWalker::default();
        w.form::<Find>(Name::new("test.find"));
        w.bytes(Name::new("test.raw"));
        assert_eq!(
            w.seen,
            vec![Name::new("test.find"), Name::new("test.raw")],
            "each name is seen once"
        );
        assert_eq!(w.raw, vec![Name::new("test.raw")]);
        assert!(
            !w.to_bytes.contains_key(&Name::new("test.raw")),
            "a bytes form has no type to read text into"
        );

        let text = r#"{"words":"heirloom","kind":null,"count":3}"#;
        let bytes = w.to_bytes[&Name::new("test.find")](text).expect("the form's text is read");
        let typed = Find {
            words: "heirloom".into(),
            kind: None,
            count: Some(3),
        };
        assert_eq!(
            bytes,
            postcard::to_allocvec(&typed).unwrap(),
            "the text gives the Rust form's own bytes"
        );
        let back = w.to_text[&Name::new("test.find")](&bytes).expect("the bytes are read back");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&back).unwrap(),
            serde_json::from_str::<serde_json::Value>(text).unwrap()
        );
        let wrong = w.to_bytes[&Name::new("test.find")](r#"{"words":7}"#)
            .expect_err("text that is not the form is refused");
        assert!(wrong.contains("invalid type"), "{wrong}");
    }

    #[test]
    fn a_walk_is_written_down_in_order_and_a_name_walked_twice_is_named() {
        let mut names = FormNames::default();
        walk(&mut names);
        assert_eq!(names.0.len(), 3);
        assert_eq!(names.0[0], (Name::new("test.count"), Walked::Form("u64")));
        assert_eq!(names.0[1], (Name::new("test.raw"), Walked::Bytes));
        assert_eq!(names.twice(), vec![Name::new("test.count")]);
        assert_eq!(names.names().len(), 2);
    }

    /// Row hole-note-pin: a version is taken as ONE pin (the id of its one head) in the door's text, and as its heads;
    /// its bytes and the text it is written in do not change.
    #[test]
    fn a_version_is_taken_as_one_pin() {
        use core_rows::document::{OpId, Version};
        let (a, b) = (OpId::of(&[b"a".as_slice()]), OpId::of(&[b"b".as_slice()]));
        let one = Version::of([a]);
        let pin = serde_json::to_string(&a).unwrap();
        let heads = serde_json::to_string(&one).unwrap();
        assert_eq!(heads, format!("{{\"heads\":[{pin}]}}"));
        assert_eq!(serde_json::from_str::<Version>(&pin).unwrap(), one);
        assert_eq!(serde_json::from_str::<Version>(&heads).unwrap(), one);
        assert_eq!(
            serde_json::from_str::<Option<Version>>("null").unwrap(),
            None
        );
        assert_eq!(one.pin(), Some(a));
        let two = Version::of([a, b]);
        assert_eq!(two.pin(), None);
        assert_eq!(
            serde_json::from_str::<Version>(&serde_json::to_string(&two).unwrap()).unwrap(),
            two
        );
        assert_eq!(
            text_to_bytes::<Version>(&pin).unwrap(),
            postcard::to_allocvec(&vec![a]).unwrap()
        );
        assert_eq!(
            postcard::from_bytes::<Version>(&postcard::to_allocvec(&two).unwrap()).unwrap(),
            two
        );
    }
}
