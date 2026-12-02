//! The pack's one error type. The wire's validators and constructors answer it; a body turns it into a refusal
//! with one of the pack's declared words.

/// What a check of the wire refuses, with the sentence that says which rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A tree, a token, a text, a patch or a frame that breaks a rule of the wire.
    InvalidConfig(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::InvalidConfig(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Error {}
