use super::*;
use crate::declaration::{ContentHash, FileDecl, Pin};
use core_rows::document::DocumentId;
use core_rows::layout::DocumentCut;

/// One of the calling pack's own texts, as it is in force in this vault ([`CoreCalls::text_in_force`]): the words, and
/// exactly what they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextInForce {
    /// The path the pack declares the text under.
    pub path: String,
    /// The words in force: the vault's branch where it keeps one, else the shipped file's.
    pub text: String,
    /// The hash of `text`. It is the shipped file's where nobody forked the text.
    pub hash: ContentHash,
    /// The file the declaration in force ships at the path, and that declaration's exact pin. `pin` is `None` only of a
    /// core that keeps no vault (the default body).
    pub shipped: FileDecl,
    pub pin: Option<Pin>,
    /// The branch the words were read from, at the exact version of its text and its tree. `None`: the shipped file.
    pub branch: Option<TextBranch>,
    /// The rows the words were read from. The request that carries the words names them (`Ask::binds`), so what the
    /// words may be sent to and what an erase of the branch takes are judged with them. Empty for the shipped file,
    /// which stands in no row of Memory's.
    pub read_from: Vec<RowKey>,
}

/// The vault's branch of a shipped text, at one version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextBranch {
    pub line: DocumentId,
    pub cut: DocumentCut,
}

impl TextInForce {
    /// The file a body was built with, where no vault keeps a branch of it: what a core with no vault answers.
    pub fn of_the_build(path: &str, words: &str) -> TextInForce {
        let shipped = FileDecl::of(path, words.as_bytes());
        TextInForce {
            path: path.to_string(),
            text: words.to_string(),
            hash: shipped.hash,
            shipped,
            pin: None,
            branch: None,
            read_from: Vec::new(),
        }
    }
}

macro_rules! methods {
    () => {
        /// The text this pack declares at `path`, as it is in force in this vault: the words of the branch the vault
        /// chose, else the bytes of the file the INSTALLED pin declares, checked against it. A body asks it anew for
        /// each request it makes and keeps no answer, so a change of the branch is in the next request.
        ///
        /// `built_with` is the file as the body was compiled with it. The Gate never answers it: it is checked nowhere
        /// and wins over nothing. It is what a core that keeps no vault (this default body) has to answer.
        ///
        /// Refused, and never answered as an empty text or as the build's own: a path the pin in force does not
        /// declare; the file's bytes not on this machine, or not the pinned ones; a branch this act is not shown. It
        /// can NOT read another pack's text, and it writes nothing.
        fn text_in_force(
            &self,
            path: &str,
            built_with: &'static str,
        ) -> Result<TextInForce, Refusal> {
            Ok(TextInForce::of_the_build(path, built_with))
        }
    };
}
pub(super) use methods;
