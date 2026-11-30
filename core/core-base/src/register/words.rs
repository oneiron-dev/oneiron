// COPIED FROM crates/oneiron-contracts/src/register.rs @ fc850abbb26
//! Words: the closed lists of names that are plain enums (the Register pattern, ARCH-0094).
//!
//! A Register is a closed list of names declared once in the source. Anything stored or sent under
//! one of its names is written by the Register's one door, which stamps it, and the build refuses
//! a name declared twice. A list of words (a Gate outcome, a receipt kind) is a plain enum with
//! `#[derive(Words)]` and one `#[register("lower.dotted")]` line: the derive writes `NAME`,
//! `ROWS`, `name` and an inherent `as_str`, and takes each row's name from the serde attributes
//! of the same enum, so the name serde writes and the name the table writes are one.
//!
//! An enum whose names differ from serde's, or that has no serde derive, states its own spelling:
//! `#[register("x.y", rename_all = "snake_case")]` for every row, `#[register(name = "..")]` on one
//! variant. The derive refuses a variant that carries data, two rows with one name, an empty name
//! or one with white space, and an enum with no `#[register("...")]` line.
//!
//! What is not a list of words: anything a person or an agent adds while the engine runs (a Grant,
//! a schedule, the value of a Setting), free text, names built from parts at run time, numbers, and
//! enums whose variants carry data. A list whose rows each carry their own declaration (verbs,
//! kinds, setting keys) is a [`super::Register`], joined when a build is put together.

/// A closed list of names, declared once in the source as a plain enum.
///
/// ```
/// use core_base::register::Words;
///
/// #[derive(Debug, Clone, Copy, PartialEq, Eq, Words)]
/// #[register("doc.example", rename_all = "snake_case")]
/// enum Example {
///     First,
///     #[register(name = "second.row")]
///     Second,
/// }
///
/// assert_eq!(Example::NAME, "doc.example");
/// assert_eq!(Example::ROWS, &[Example::First, Example::Second]);
/// assert_eq!(Example::First.as_str(), "first");
/// assert_eq!(Example::named("second.row"), Some(Example::Second));
/// ```
///
/// The derive refuses, at compile time, a variant that carries data:
///
/// ```compile_fail
/// use core_base::register::Words;
///
/// #[derive(Debug, Clone, Copy, PartialEq, Eq, Words)]
/// #[register("doc.example", rename_all = "snake_case")]
/// enum Example {
///     First,
///     Second(u8),
/// }
/// ```
///
/// two rows with one name:
///
/// ```compile_fail
/// use core_base::register::Words;
///
/// #[derive(Debug, Clone, Copy, PartialEq, Eq, Words)]
/// #[register("doc.example", rename_all = "snake_case")]
/// enum Example {
///     First,
///     #[register(name = "first")]
///     Second,
/// }
/// ```
///
/// an empty name, or one with white space:
///
/// ```compile_fail
/// use core_base::register::Words;
///
/// #[derive(Debug, Clone, Copy, PartialEq, Eq, Words)]
/// #[register("doc.example", rename_all = "snake_case")]
/// enum Example {
///     First,
///     #[register(name = "")]
///     Second,
/// }
/// ```
///
/// ```compile_fail
/// use core_base::register::Words;
///
/// #[derive(Debug, Clone, Copy, PartialEq, Eq, Words)]
/// #[register("doc.example", rename_all = "snake_case")]
/// enum Example {
///     First,
///     #[register(name = "second row")]
///     Second,
/// }
/// ```
///
/// an enum with no `#[register("...")]` line:
///
/// ```compile_fail
/// use core_base::register::Words;
///
/// #[derive(Debug, Clone, Copy, PartialEq, Eq, Words)]
/// enum Example {
///     First,
///     Second,
/// }
/// ```
///
/// and a Register name that is not lower case and dotted:
///
/// ```compile_fail
/// use core_base::register::Words;
///
/// #[derive(Debug, Clone, Copy, PartialEq, Eq, Words)]
/// #[register("Doc Example")]
/// enum Example {
///     First,
///     Second,
/// }
/// ```
///
/// and a row whose spelling is no [`Name`](super::Name) (here serde's default, the variant as it stands):
///
/// ```compile_fail
/// use core_base::register::Words;
///
/// #[derive(Debug, Clone, Copy, PartialEq, Eq, Words)]
/// #[register("doc.example")]
/// enum Example {
///     First,
///     Second,
/// }
/// ```
// CHOICE[words-name]: the old trait was named `Register`. The trial's `Register<T>` (a seam) keeps
// that name, so the trait and its derive take ARCH-0094's word for this kind of Register: words.
pub trait Words: Copy + Eq + 'static {
    /// The Register's own name: lower case, dotted (`gate.outcome`). No two Registers share one.
    const NAME: &'static str;
    /// Every row, in declaration order.
    const ROWS: &'static [Self];

    /// The row's name: the one token that is stored and sent.
    fn name(self) -> &'static str;

    /// The row as a [`Name`](super::Name). The derive makes each row with `Name::new` while the crate is built.
    fn as_name(self) -> super::Name;

    /// The row with this name. `None` for a name the Register does not declare.
    fn named(name: &str) -> Option<Self> {
        Self::ROWS.iter().copied().find(|row| row.name() == name)
    }
}

/// `#[derive(Words)]`: the derive carries the trait's name, as serde's derives do.
pub use core_base_derive::Words;
