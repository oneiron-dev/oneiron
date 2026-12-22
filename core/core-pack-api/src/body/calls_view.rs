use super::*;
use core_rows::memory::{Source, WriterClass};

/// A row an answer names, as it was served to the reader ([`CoreCalls::read_as_viewer`]): the way back to the row, and
/// what its content may be trusted as.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedLink {
    pub row: RowKey,
    /// The version the reader was served: a change of the row after it has another.
    pub version: Id,
    /// Who wrote that version, as the Gate proved it, never as the row's text says it.
    pub writer: WriterClass,
    /// Where its content came from, for a row that says it (a record, a claim).
    pub source: Option<Source>,
}

/// What a read for a viewer answers ([`CoreCalls::read_as_viewer`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewRead {
    /// The verb's answer, in its output form.
    pub output: Vec<u8>,
    /// The rows the answer names.
    pub links: Vec<ServedLink>,
}

macro_rules! methods {
    () => {
        /// Reads `verb` for the caller of this act, under the holders [`CoreCalls::call_as_caller`] acts under (never
        /// this pack's Grant, never owner grade), in the run cut and with the sight they have now. A frame that names no
        /// place, for a verb that reads its place there, is read at the place this act was judged at.
        /// It evaluates and does nothing else: a verb that writes, reaches an effect, spends or leaves the vault is
        /// refused `gate.read_wrote`, and so is every such act started inside the read, by whatever body. So it never
        /// waits and proposes nothing. The default body refuses, as that of `call_as_caller` does.
        fn read_as_viewer(&self, verb: &Name, input: &[u8]) -> Result<ViewRead, Refusal> {
            let _ = (verb, input);
            Err(Refusal::new(
                words::NOT_CALLER_PROGRAM_VERB,
                "this act does not run a caller's program",
            ))
        }
    };
}
pub(super) use methods;
