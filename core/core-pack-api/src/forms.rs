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
