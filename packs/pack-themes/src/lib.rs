//! The `themes` pack: what a vault looks like, worn in layers, and each theme's cast of avatars.
//!
//! A THEME is a row at a place: a name, a `look` (text keys to text values, of which the Engine reads none: a host
//! maps the keys it knows and ignores the rest), a `style` (the words a picture of this theme is painted in) and its
//! maker. A theme also holds a CAST of AVATARS — faces (number or picture file) for members of the vault or spare
//! figures for members without one — and each member's pick among their avatars in that theme. A place wears an ordered
//! list of themes for everybody, and each person a list of their own at each place. [`verbs::WORN`] lays the lists of
//! every place that contains the asked one over each other, folds their looks, and resolves each member's shown avatar
//! and the top-most layer's spare figures.
//!
//! A host adds the pack with two calls, [`declaration`] and [`body`], and reads its forms with [`forms()`].

mod body;
mod declaration;
pub mod forms;
mod rows;
mod stock;
#[cfg(test)]
mod tests;

pub use body::ThemesBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("themes");

/// The kinds of its rows.
pub mod kinds {
    use core_pack_api::base::register::Name;

    /// A theme: an entity of Memory's whose label is its name.
    pub const THEME: Name = Name::new("themes.theme");
    /// What a theme holds beside its name.
    pub const SHEET: Name = Name::new("themes.sheet");
    /// One theme in one list.
    pub const LAYER: Name = Name::new("themes.layer");
    /// One avatar figure in a theme (for a person of the vault, or a spare figure).
    pub const AVATAR: Name = Name::new("themes.avatar");
    /// One person's chosen avatar in one theme.
    pub const PICK: Name = Name::new("themes.pick");
}

/// Its verbs, each also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;

    pub const REGISTER: Name = Name::new("themes.register");
    /// A new name, look or style.
    pub const REVISE: Name = Name::new("themes.revise");
    pub const WITHDRAW: Name = Name::new("themes.withdraw");
    pub const RESTORE: Name = Name::new("themes.restore");
    /// The themes of a place, the stock ones among them.
    pub const LIST: Name = Name::new("themes.list");
    pub const READ: Name = Name::new("themes.read");
    /// On top of the caller's own list at a place.
    pub const WEAR: Name = Name::new("themes.wear");
    pub const TAKE_OFF: Name = Name::new("themes.take_off");
    /// On top of the list a place wears for everybody.
    pub const PLACE_WEAR: Name = Name::new("themes.place.wear");
    pub const PLACE_TAKE_OFF: Name = Name::new("themes.place.take_off");
    /// Every layer the caller sees at a place, their looks as one, and each member's shown avatar.
    pub const WORN: Name = Name::new("themes.worn");
    /// Adds an avatar (for a person or as a spare) to a theme.
    pub const AVATAR_ADD: Name = Name::new("themes.avatar.add");
    /// Removes an avatar from its theme.
    pub const AVATAR_REMOVE: Name = Name::new("themes.avatar.remove");
    /// Picks which of a person's avatars in a theme shows.
    pub const AVATAR_PICK: Name = Name::new("themes.avatar.pick");
}

/// Its Settings: how large a theme and an avatar's label may be. A theme has no other limit.
pub mod keys {
    use core_pack_api::base::register::Name;

    pub const NAME_MAX_BYTES: Name = Name::new("themes.name_max_bytes");
    /// The keys and the values of a look, all together.
    pub const LOOK_MAX_BYTES: Name = Name::new("themes.look_max_bytes");
    pub const STYLE_MAX_BYTES: Name = Name::new("themes.style_max_bytes");
    /// The short label of an avatar.
    pub const LABEL_MAX_BYTES: Name = Name::new("themes.label_max_bytes");
}

/// Its one effect: rows of this vault alone.
pub const EFFECT_ROWS: Name = Name::new("themes.rows");

/// What its fingerprints are made for.
pub(crate) mod purposes {
    use core_pack_api::base::fingerprint::Purpose;

    /// The id of a stock theme, from its name.
    pub const STOCK: Purpose = Purpose::new("themes.stock");
    /// A place, in the keys of the lists and picks kept there.
    pub const PLACE: Purpose = Purpose::new("themes.place");
    /// The id of an avatar row, from the act that added it.
    pub const AVATAR: Purpose = Purpose::new("themes.avatar");

    pub const ALL: [Purpose; 3] = [STOCK, PLACE, AVATAR];
}

/// The words its refusals say.
pub mod words {
    use core_pack_api::base::register::Name;

    pub const INPUT_UNREADABLE: Name = Name::new("themes.input_unreadable");
    pub const NO_SUCH_THEME: Name = Name::new("themes.no_such_theme");
    pub const NOT_YOURS: Name = Name::new("themes.not_yours");
    /// A theme or avatar is changed at the place it stands at.
    pub const AT_ANOTHER_PLACE: Name = Name::new("themes.at_another_place");
    /// A theme the pack ships is changed by nobody.
    pub const IS_STOCK: Name = Name::new("themes.is_stock");
    pub const TOO_LARGE: Name = Name::new("themes.too_large");
    pub const NOT_WORN: Name = Name::new("themes.not_worn");
    pub const NO_SUCH_ENTRY: Name = Name::new("themes.no_such_entry");
    pub const NO_SUCH_AVATAR: Name = Name::new("themes.no_such_avatar");
    pub const NO_SUCH_PERSON: Name = Name::new("themes.no_such_person");
    pub const NO_SUCH_PICTURE: Name = Name::new("themes.no_such_picture");

    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE,
        NO_SUCH_THEME,
        NOT_YOURS,
        AT_ANOTHER_PLACE,
        IS_STOCK,
        TOO_LARGE,
        NOT_WORN,
        NO_SUCH_ENTRY,
        NO_SUCH_AVATAR,
        NO_SUCH_PERSON,
        NO_SUCH_PICTURE,
    ];
}

/// The compiled body, pinned to [`declaration`].
pub fn body() -> ThemesBody {
    ThemesBody::new()
}

/// Every form the declaration names, once each, with its Rust type.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}
