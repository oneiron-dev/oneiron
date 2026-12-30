//! The **themes** pack: per-vault custom themes, layered theme wearing (stock `default`
//! at the bottom, place theme in the middle, personal preference on top), and per-theme
//! multi-avatar faces and spares.
//!
//! A host links the pack with [`declaration`], [`body`], and [`forms`]. Every name it
//! declares is a constant of this file; the published wire types stand in `forms-themes`
//! and are re-exported through [`mod@forms`].

mod body;
pub mod check;
mod declaration;
pub mod forms;

#[cfg(test)]
mod tests;

pub use body::ThemesBody;
pub use declaration::declaration;

use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;

/// The pack's own name.
pub const PACK: Name = Name::new("themes");

/// Its kinds of row (all plain tables under the `themes.` namespace).
pub mod kinds {
    use core_pack_api::base::register::Name;

    /// One registered custom theme, keyed by its `Id` (`RowKey::by_id`).
    pub const THEME: Name = Name::new("themes.theme");
    /// The theme worn by a place, keyed by postcard-encoded `Place`.
    pub const PLACE_WORN: Name = Name::new("themes.place_worn");
    /// The theme worn personally by one member at a place, keyed by postcard-encoded `(Place, Id)`.
    pub const PERSON_WORN: Name = Name::new("themes.person_worn");
    /// One avatar entry (member-bound or unassigned spare) belonging to a theme, keyed by its `Id`.
    pub const AVATAR: Name = Name::new("themes.avatar");
    /// The avatar picked for one member in one theme at a place, keyed by postcard-encoded `(Place, Id, Id)`.
    pub const PICK: Name = Name::new("themes.pick");
}

/// Its verbs. Each verb name is also the power a caller needs.
pub mod verbs {
    use core_pack_api::base::register::Name;

    /// Read: folded layers worn by the caller at the call's place, with look, faces, and spares.
    pub const WORN: Name = Name::new("themes.worn");
    /// Read: all visible non-withdrawn themes at the call's place (stock `"default"` first).
    pub const LIST: Name = Name::new("themes.list");
    /// Write: register a new custom theme (`name`, `look`, optional `style`).
    pub const REGISTER: Name = Name::new("themes.register");
    /// Write: wear a theme personally for the caller at the call's place.
    pub const WEAR: Name = Name::new("themes.wear");
    /// Write: clear the caller's personal worn theme at the call's place.
    pub const TAKE_OFF: Name = Name::new("themes.take_off");
    /// Write: wear a theme at the call's place for all readers there.
    pub const PLACE_WEAR: Name = Name::new("themes.place.wear");
    /// Write: clear the place-level worn theme at the call's place.
    pub const PLACE_TAKE_OFF: Name = Name::new("themes.place.take_off");
    /// Write: withdraw a registered theme from listings and active layers.
    pub const WITHDRAW: Name = Name::new("themes.withdraw");
    /// Write: restore a previously withdrawn theme.
    pub const RESTORE: Name = Name::new("themes.restore");
    /// Read: inspect one theme together with its visible avatars.
    pub const READ: Name = Name::new("themes.read");
    /// Write: add a member avatar or unassigned spare avatar to a theme.
    pub const AVATAR_ADD: Name = Name::new("themes.avatar.add");
    /// Write: remove an avatar and clear any picks pointing to it.
    pub const AVATAR_REMOVE: Name = Name::new("themes.avatar.remove");
    /// Write: select one avatar (member's own or spare) as a member's active face in a theme.
    pub const AVATAR_PICK: Name = Name::new("themes.avatar.pick");
    /// Read: whether AI avatar painting is available at the call's place.
    pub const CAN_PAINT: Name = Name::new("themes.can_paint");
    /// Read: whether AI theme drafting is available at the call's place.
    pub const CAN_DRAFT: Name = Name::new("themes.can_draft");
}

/// The one effect this pack's writes reach: its own tables change. Unguarded.
pub const EFFECT_THEME_ROWS: Name = Name::new("themes.rows");

/// The error words an act of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;

    /// The input arguments did not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("themes.input_unreadable");
    /// The body was called with a verb or hook name it does not declare.
    pub const NO_SUCH_ENTRY: Name = Name::new("themes.no_such_entry");
    /// No visible theme with that id exists at this place.
    pub const NO_SUCH_THEME: Name = Name::new("themes.no_such_theme");
    /// No visible avatar with that id exists at this place.
    pub const NO_SUCH_AVATAR: Name = Name::new("themes.no_such_avatar");
    /// The theme name is empty or collides with the reserved stock name `"default"`.
    pub const BAD_NAME: Name = Name::new("themes.bad_name");
    /// A look key or CSS token value violates the look safety rules.
    pub const BAD_LOOK: Name = Name::new("themes.bad_look");
    /// `themes.avatar.add` was given no face value (`null`).
    pub const BAD_FACE: Name = Name::new("themes.bad_face");
    /// The target theme is withdrawn and cannot be worn or modified until restored.
    pub const THEME_WITHDRAWN: Name = Name::new("themes.withdrawn");
    /// The built-in stock `"default"` theme cannot be withdrawn.
    pub const STOCK_LOCKED: Name = Name::new("themes.stock_locked");
    /// The picked avatar does not belong to the named theme or is bound to another member.
    pub const AVATAR_MISMATCH: Name = Name::new("themes.avatar_mismatch");

    pub const ERRORS: &[Name] = &[
        INPUT_UNREADABLE,
        NO_SUCH_ENTRY,
        NO_SUCH_THEME,
        NO_SUCH_AVATAR,
        BAD_NAME,
        BAD_LOOK,
        BAD_FACE,
        THEME_WITHDRAWN,
        STOCK_LOCKED,
        AVATAR_MISMATCH,
    ];
}

/// The compiled body a host links beside [`declaration`].
pub fn body() -> ThemesBody {
    ThemesBody::new()
}

/// Registers every input and output form declared by this pack with the host door's [`FormWalker`].
pub fn forms(walk: &mut impl FormWalker) {
    forms::walk(walk);
}
