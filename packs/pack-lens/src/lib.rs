//! The **lens** pack: what a view is, as data. A view is a tree of atoms from a closed set, the read verbs it names
//! with their arguments, and the references that tie an atom to a row. Every row a view shows comes from a read verb
//! called as the viewer, so a view shows a person what that person may read, and a host draws it with its own
//! components.
//!
//! A host adds the pack with [`declaration`] and [`body`]. Every name the pack declares is a constant of this file.
//! - [`wire`]: the closed atom kit and the generated-ui protocol (JSON), as other packs compile their lens files
//!   against it; pure, values in and values out.
//! - [`forms`]: the input and output forms of the verbs, `lens.live`, `artifacts.kind` and `hubs.taker` (postcard).

mod body;
pub mod builtin;
mod declaration;
mod error;
mod file;
pub mod forms;
pub mod wire;

#[cfg(test)]
mod tests;

pub use body::LensBody;
pub use declaration::{VERSION, declaration};
pub use error::{Error, Result};

/// Every form this pack's declaration names, once each, with its
/// Rust type (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("lens");

/// Its kinds of row.
pub use forms_lens::kinds;

/// Its verbs. Each is also the power a caller's Grant must name, except [`SLOTS`], which shares [`LIST`].
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const RENDER: Name = Name::new("lens.render");
    pub const ACTION_RESOLVE: Name = Name::new("lens.action.resolve");
    pub const REF_MAKE: Name = Name::new("lens.ref.make");
    pub const REF_RESOLVE: Name = Name::new("lens.ref.resolve");
    pub const CHECK: Name = Name::new("lens.check");
    pub const LIST: Name = Name::new("lens.list");
    pub const SLOTS: Name = Name::new("lens.slots");
    pub const EXPORT: Name = Name::new("lens.export");
    pub const PROPOSE: Name = Name::new("lens.propose");
    pub const WITHDRAW: Name = Name::new("lens.withdraw");
    pub const CARD_EMIT: Name = Name::new("lens.card.emit");
    pub const CARD_PATCH: Name = Name::new("lens.card.patch");
    pub const CARD_RESPOND: Name = Name::new("lens.card.respond");
    pub const CARD_ARCHIVE: Name = Name::new("lens.card.archive");
    pub const CARD_READ: Name = Name::new("lens.card.read");
}

/// Core-only entries: the reads for the six operations of `artifacts.kind`, and the write for `hubs.taker.take`.
pub mod fills {
    use core_pack_api::base::register::Name;
    pub const VERSIONS: Name = Name::new("lens.fill.versions");
    pub const UNITS: Name = Name::new("lens.fill.units");
    pub const CARRY: Name = Name::new("lens.fill.carry");
    pub const FILE: Name = Name::new("lens.fill.file");
    pub const PIN: Name = Name::new("lens.fill.pin");
    pub const ENTRY: Name = Name::new("lens.fill.entry");
    /// Keeps the lens of a package a hub fetched as a proposed version.
    pub const TAKE_FETCHED: Name = Name::new("lens.take_fetched");
}

/// The port of `hubs` this pack fills, and its operation.
pub const HUB_TAKER: Name = Name::new("hubs.taker");
pub const HUB_TAKER_TAKE: Name = Name::new("hubs.taker.take");

/// The port another pack fills: which version of a slot is live.
pub mod port {
    use core_pack_api::base::register::Name;
    pub const LIVE: Name = Name::new("lens.live");
    /// The one operation: request [`crate::forms::LiveRequest`], answer [`crate::forms::LiveAnswer`]. Inside the vault.
    pub const LIVE_VERSION: Name = Name::new("lens.live.version");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    pub const THEME_WORN: Name = Name::new("lens.theme.worn");
    pub const THEME_SEASONAL_MODE: Name = Name::new("lens.theme.seasonal_mode");
    pub const THEME_SEASONAL_PIN: Name = Name::new("lens.theme.seasonal_pin");
    pub const THEME_CALENDAR_LOCALE: Name = Name::new("lens.theme.calendar_locale");
    pub const THEME_HEMISPHERE: Name = Name::new("lens.theme.hemisphere");
    pub const THEME_CONTRAST_PROFILE: Name = Name::new("lens.theme.contrast_profile");
    pub const THEME_QUIET_FOCUS: Name = Name::new("lens.theme.quiet_focus");
    pub const THEME_REDUCED_MOTION: Name = Name::new("lens.theme.reduced_motion");
    pub const THEME_SOUND_HAPTICS: Name = Name::new("lens.theme.sound_haptics");
    pub const THEME_ORNAMENTS: Name = Name::new("lens.theme.ornaments");

    /// RISKY. On: a tree with a leaf that holds an address, a script or a network call is refused.
    pub const REFUSE_ADDRESSES_IN_LEAVES: Name = Name::new("lens.refuse_addresses_in_leaves");
    pub const CARD_ROWS_MAX: Name = Name::new("lens.card.rows_max");
    pub const CARD_BYTES_MAX: Name = Name::new("lens.card.bytes_max");
    pub const FILE_BYTES_MAX: Name = Name::new("lens.file.bytes_max");
    pub const FILE_READS_MAX: Name = Name::new("lens.file.reads_max");
    pub const SURFACE_PRIMITIVES_MAX: Name = Name::new("lens.surface.primitives_max");
    pub const SURFACE_COMPONENTS_MAX: Name = Name::new("lens.surface.components_max");
    pub const STREAM_TEXT_BYTES_MAX: Name = Name::new("lens.stream.text_bytes_max");
    pub const PATCH_COPIED_VALUES_MAX: Name = Name::new("lens.patch.copied_values_max");
    pub const PATCH_OPS_MAX: Name = Name::new("lens.patch.ops_max");
    pub const DRAWING_NODES_MAX: Name = Name::new("lens.drawing.nodes_max");
    pub const DRAWING_PATH_BYTES_MAX: Name = Name::new("lens.drawing.path_bytes_max");
    pub const DRAWING_FILTERS_MAX: Name = Name::new("lens.drawing.filters_max");
    pub const EXPRESSION_WORK_MAX: Name = Name::new("lens.expression.work_max");
    pub const ISLAND_NETWORK: Name = Name::new("lens.island.network");
    pub const ISLAND_RUN_DEFAULT: Name = Name::new("lens.island.run_default");
    pub const TAINTED_ACTIONS: Name = Name::new("lens.tainted_actions");
    pub const TEXT_MAX: Name = Name::new("lens.text_max");
    pub const TOKEN_MAX: Name = Name::new("lens.token_max");
    pub const PROP_EXPRESSION_DEPTH: Name = Name::new("lens.prop_expression_depth");
    pub const LIST_PAGE_MAX: Name = Name::new("lens.list.page_max");
    pub const SLOTS_PAGE_MAX: Name = Name::new("lens.slots.page_max");
    pub const REF_SNIPPET_CHARS: Name = Name::new("lens.ref.snippet_chars");
    pub const DEFAULT_DOSSIER_LINES: Name = Name::new("lens.default.dossier_lines");
    pub const DEFAULT_DOSSIER_LINE_BYTES: Name = Name::new("lens.default.dossier_line_bytes");
    pub const DEFAULT_EXCERPT_BYTES: Name = Name::new("lens.default.excerpt_bytes");
    pub const DEFAULT_READ_STEP: Name = Name::new("lens.default.read_step");
    /// The pack that fills `lens.live` for this vault, by its name as text; empty: no filler, the shipped file is drawn.
    pub const LIVE_FILLER: Name = Name::new("lens.live.filler");
}

/// The one effect its writes reach: rows of lenses and cards change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("lens.rows");

/// The purpose of a reference's pin (the fingerprint of what a reference was made from).
pub const PURPOSE_REF: Purpose = Purpose::new("lens.ref");
/// The purpose of a lens's fingerprint: equal for two versions that read the same rows for the same viewer and whose
/// controls resolve to the same verb calls.
pub const PURPOSE_FINGERPRINT: Purpose = Purpose::new("lens.fingerprint");

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The tree names an atom that is not of the closed set.
    pub const UNKNOWN_ATOM: Name = Name::new("lens.unknown_atom");
    /// What the reference was made from has changed since.
    pub const STALE_REF: Name = Name::new("lens.stale_ref");
    /// The row is not there for this reader: missing and unreadable answer the same.
    pub const NOT_VISIBLE: Name = Name::new("lens.not_visible");
    /// A tree, a render, a patch or a frame that breaks a rule of the wire (the detail says which).
    pub const TREE_REFUSED: Name = Name::new("lens.tree_refused");
    /// A leaf holds an address, a script or a network call, and `lens.refuse_addresses_in_leaves` is on.
    pub const ADDRESS_IN_LEAF: Name = Name::new("lens.address_in_leaf");
    /// A text, a token or an expression is over a bound; the detail names the Setting.
    pub const OVER_BOUND: Name = Name::new("lens.over_bound");
    /// The input's arguments do not decode as the verb's input form, or a hub's package holds no one lens to read.
    pub const INPUT_UNREADABLE: Name = Name::new("lens.input_unreadable");
    /// No such version, slot, card or action at the call's place.
    pub const NO_SUCH: Name = Name::new("lens.no_such");
    /// No such verb or file entry.
    pub const NO_SUCH_ENTRY: Name = Name::new("lens.no_such_entry");
    /// The version is live for its slot and is not withdrawn.
    pub const VERSION_LIVE: Name = Name::new("lens.version_live");
    /// A part of a card by anyone but the writer of the card's first `card_start`.
    pub const NOT_THE_EMITTER: Name = Name::new("lens.not_the_emitter");

    /// The words a done act's receipt can end in.
    /// `lens.propose`, or the take of a hub's package, froze a version.
    pub const PROPOSED: Name = Name::new("lens.proposed");
    /// `lens.withdraw` archived a version.
    pub const WITHDRAWN: Name = Name::new("lens.withdrawn");
    /// A drawing (`lens.render`, `lens.card.read`) gave one atom or more as its fallback text for the surface.
    pub const LOWERED: Name = Name::new("lens.lowered");
    pub const RECEIPTS: &[Name] = &[PROPOSED, WITHDRAWN, LOWERED];

    pub const ERRORS: &[Name] = &[UNKNOWN_ATOM, STALE_REF, NOT_VISIBLE, TREE_REFUSED, ADDRESS_IN_LEAF, OVER_BOUND, INPUT_UNREADABLE, NO_SUCH, NO_SUCH_ENTRY, VERSION_LIVE, NOT_THE_EMITTER];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> LensBody {
    LensBody::new()
}
