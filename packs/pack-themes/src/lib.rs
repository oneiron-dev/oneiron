//! The `themes` pack: what a vault looks like, worn in layers, each theme's cast of avatars, and
//! model-assisted avatar painting and theme drafting.
//!
//! A THEME is a row at a place: a name, a `look` (text keys to text values, of which the Engine
//! reads none: a host maps the keys it knows and ignores the rest), a `style` (the words a picture
//! of this theme is painted in) and its maker. A theme also holds a CAST of AVATARS — faces
//! (number or picture file) for members of the vault or spare figures for members without one —
//! and each member's pick among their avatars in that theme. A place wears an ordered list of
//! themes for everybody, and each person a list of their own at each place. [`verbs::WORN`] lays
//! the lists of every place that contains the asked one over each other, folds their looks, and
//! resolves each member's shown avatar and the top-most layer's spare figures.
//!
//! [`verbs::PAINT`] paints one avatar picture through `model.image` as the caller, keeps the
//! returned bytes as a vault file through `artifacts.upload`, and adds it as an avatar of `who` in
//! the theme. [`verbs::DRAFT`] proposes `{name, look, style}` through `model.generate` as the
//! caller without writing any theme, list, or file. [`verbs::CAN_PAINT`] and [`verbs::CAN_DRAFT`]
//! read `model.offers` to report whether a call can be served here for this caller now.
//!
//! A host adds the pack with two calls, [`declaration`] and [`body`], and reads its forms with
//! [`forms()`].

mod body;
mod declaration;
pub mod forms;
mod model_calls;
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
    /// Paints one picture for `who` in a theme via `model.image`, uploads it, and adds the avatar.
    pub const PAINT: Name = Name::new("themes.paint");
    /// Reports whether an image call can be served here for this caller now, via `model.offers`.
    pub const CAN_PAINT: Name = Name::new("themes.can_paint");
    /// Proposes `{name, look, style}` from words and handed look keys via `model.generate`.
    pub const DRAFT: Name = Name::new("themes.draft");
    /// Reports whether a text call can be served here for this caller now, via `model.offers`.
    pub const CAN_DRAFT: Name = Name::new("themes.can_draft");
}

/// Its Settings: theme/label size bounds and model call bindings, deadlines, and draft prompt.
pub mod keys {
    use core_pack_api::base::register::Name;

    pub const NAME_MAX_BYTES: Name = Name::new("themes.name_max_bytes");
    /// The keys and the values of a look, all together.
    pub const LOOK_MAX_BYTES: Name = Name::new("themes.look_max_bytes");
    pub const STYLE_MAX_BYTES: Name = Name::new("themes.style_max_bytes");
    /// The short label of an avatar.
    pub const LABEL_MAX_BYTES: Name = Name::new("themes.label_max_bytes");
    /// The role or purpose `themes.paint` and `themes.can_paint` bind (default role `"image"`).
    pub const PAINT_BIND: Name = Name::new("themes.paint.bind");
    /// The call deadline of `themes.paint`, in seconds from the bind moment.
    pub const PAINT_DEADLINE_SECS: Name = Name::new("themes.paint.deadline_secs");
    /// The role or purpose `themes.draft` and `themes.can_draft` bind (default role `"chat"`).
    pub const DRAFT_BIND: Name = Name::new("themes.draft.bind");
    /// The system instruction `themes.draft` sends before the caller's words and keys.
    pub const DRAFT_INSTRUCTION: Name = Name::new("themes.draft.instruction");
    /// The call deadline of `themes.draft`, in seconds from the bind moment.
    pub const DRAFT_DEADLINE_SECS: Name = Name::new("themes.draft.deadline_secs");
}

/// Its effects: rows of this vault alone, and nested calls to the vault's model routing pack.
pub const EFFECT_ROWS: Name = Name::new("themes.rows");
pub const EFFECT_MODEL_CALL: Name = Name::new("themes.model_call");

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

/// Verbs and refusal words of `model` and `artifacts` called nested inside this pack's acts.
pub(crate) mod theirs {
    use core_pack_api::base::register::Name;

    pub const MODEL_OFFERS: Name = Name::new("model.offers");
    pub const MODEL_BIND: Name = Name::new("model.bind");
    pub const MODEL_IMAGE: Name = Name::new("model.image");
    pub const MODEL_GENERATE: Name = Name::new("model.generate");
    pub const MODEL_ATTEMPT_FREE: Name = Name::new("model.attempt.free");
    pub const MODEL_NO_OFFER: Name = Name::new("model.no_offer");
    pub const MODEL_SCHEMA_NOT_MET: Name = Name::new("model.schema_not_met");
    pub const ARTIFACTS_READ: Name = Name::new("artifacts.read");
    pub const ARTIFACTS_UPLOAD: Name = Name::new("artifacts.upload");
    pub const ARTIFACTS_NO_SUCH_ARTIFACT: Name = Name::new("artifacts.no_such_artifact");
    pub const ARTIFACTS_NO_SUCH_VERSION: Name = Name::new("artifacts.no_such_version");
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
    /// The image model returned no single inline picture of valid bytes.
    pub const PAINT_UNREADABLE: Name = Name::new("themes.paint_unreadable");
    /// The text model's reply did not read as a theme draft `{name, look, style}`.
    pub const DRAFT_UNREADABLE: Name = Name::new("themes.draft_unreadable");
    /// A nested model or artifact call ran before and its answer is not at hand.
    pub const NOT_CONFIRMED: Name = Name::new("themes.not_confirmed");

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
        PAINT_UNREADABLE,
        DRAFT_UNREADABLE,
        NOT_CONFIRMED,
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
