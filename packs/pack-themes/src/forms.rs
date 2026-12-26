//! The forms the verbs name. Inside they are postcard, fields in the order written here; at the
//! door they are JSON by name, and an input that holds a field its form does not have is refused.

use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
pub use core_pack_api::decls::people::{Face, FaceSeen};
use core_pack_api::rows::scope::Place;
pub use forms_model_call::{PassedOver, ServedBy, Unable};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;

    pub const REGISTER_ARGS: Name = Name::new("themes.form.register_args");
    pub const REVISE_ARGS: Name = Name::new("themes.form.revise_args");
    pub const THEME_REF: Name = Name::new("themes.form.theme_ref");
    pub const NOTHING: Name = Name::new("themes.form.nothing");
    pub const THEME_SEEN: Name = Name::new("themes.form.theme_seen");
    pub const THEME_LIST: Name = Name::new("themes.form.theme_list");
    pub const WORN: Name = Name::new("themes.form.worn");
    pub const AVATAR_ADD_ARGS: Name = Name::new("themes.form.avatar_add_args");
    pub const AVATAR_REF: Name = Name::new("themes.form.avatar_ref");
    pub const AVATAR_PICK_ARGS: Name = Name::new("themes.form.avatar_pick_args");
    pub const PAINT_ARGS: Name = Name::new("themes.form.paint_args");
    pub const PAINTED: Name = Name::new("themes.form.painted");
    pub const CAN_SERVE: Name = Name::new("themes.form.can_serve");
    pub const DRAFT_ARGS: Name = Name::new("themes.form.draft_args");
    pub const THEME_DRAFT: Name = Name::new("themes.form.theme_draft");
}

/// How a theme looks: text keys to text values. The Engine reads no key of it.
pub type Look = BTreeMap<String, String>;

/// The input of `themes.register`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisterArgs {
    pub name: String,
    pub look: Look,
    /// The words a picture of this theme is painted in.
    pub style: String,
}

/// The input of `themes.revise`. What is left out stays as it is; a `look` takes the place of the
/// whole look.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviseArgs {
    pub theme: Id,
    pub name: Option<String>,
    pub look: Option<Look>,
    pub style: Option<String>,
}

/// One theme: the input of every verb about one but `themes.revise`, and what every theme write
/// answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeRef {
    pub theme: Id,
}

/// The input of `themes.list`, `themes.worn`, `themes.can_paint`, and `themes.can_draft`: the
/// place of the call is all they are asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nothing {}

/// The input of `themes.avatar.add`: one avatar added to a theme for a person of the vault, or as a
/// spare figure (`who: None`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AvatarAddArgs {
    pub theme: Id,
    /// A person of the vault, or `None` for a spare figure of the theme.
    #[serde(default)]
    pub who: Option<Id>,
    pub face: Face,
    #[serde(default)]
    pub label: String,
}

/// One avatar: the output of `themes.avatar.add`, and the input and output of
/// `themes.avatar.remove`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AvatarRef {
    pub avatar: Id,
}

/// The input and output of `themes.avatar.pick`: selects which avatar shows for `who` in `theme`
/// (or `None` to clear the pick and fall back to the last-added avatar).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AvatarPickArgs {
    pub theme: Id,
    pub who: Id,
    #[serde(default)]
    pub avatar: Option<Id>,
}

/// The input of `themes.paint`: paints one picture for `who` (a person of the vault, or `None` for
/// a spare figure) in `theme`, uploads it as a file of the vault, and adds it as an avatar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaintArgs {
    pub theme: Id,
    /// A person of the vault, or `None` for a spare figure of the theme.
    #[serde(default)]
    pub who: Option<Id>,
    pub words: String,
    /// Optional starting face: a readable picture file is sent as the reference image; `None` or a
    /// bare number face sends no reference image.
    #[serde(default)]
    pub from: Option<Face>,
    #[serde(default)]
    pub label: String,
}

/// The output of `themes.paint`: the added avatar, its kept picture face, and who served the image
/// call (including any cost `model.image` reported).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Painted {
    pub avatar: Id,
    pub face: FaceSeen,
    pub served: ServedBy,
}

/// The output of `themes.can_paint` and `themes.can_draft`, directly from `model.offers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanServe {
    /// True when at least one offer can serve this caller at this place now.
    pub able: bool,
    /// Names of the able offers, in the order `model.offers` gave them.
    pub offers: Vec<String>,
    /// Bound offers that cannot serve now and why, as `model.offers` gave them.
    pub unable: Vec<PassedOver>,
    /// The routing pack's refusal word when `model.offers` itself had no bound role
    /// (for example `model.no_offer`); `None` when the role resolved to a list of offers.
    pub word: Option<Name>,
    /// The routing pack's explanation when `word` is `Some`.
    pub why: Option<String>,
}

/// One look key handed by the caller's host to `themes.draft`, with a few words on what it holds.
/// The Engine reads no key of it and passes the list on verbatim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftKey {
    pub key: String,
    #[serde(default)]
    pub about: String,
}

/// The input of `themes.draft`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftArgs {
    pub words: String,
    pub keys: Vec<DraftKey>,
    #[serde(default)]
    pub from: Option<Id>,
}

/// The output of `themes.draft`: a proposal `{name, look, style}`. Nothing is written by the verb.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeDraft {
    pub name: String,
    pub look: Look,
    pub style: String,
}

/// One readable avatar of a theme, as `themes.read` and `themes.worn` (`spares`) hand it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvatarSeen {
    pub avatar: Id,
    pub theme: Id,
    /// The person this avatar belongs to, or `None` for a spare figure of the theme.
    pub who: Option<Id>,
    pub face: FaceSeen,
    pub label: String,
}

/// One person's shown avatar in `themes.worn`: from the top-most layer that has a readable avatar
/// for `who`, with its theme.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WornFace {
    pub who: Id,
    pub avatar: Id,
    pub theme: Id,
    pub face: FaceSeen,
    pub label: String,
}

/// One theme, whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeSeen {
    pub theme: Id,
    pub name: String,
    pub look: Look,
    pub style: String,
    /// Who registered it; `None`: the pack ships it.
    pub maker: Option<Id>,
    /// The place it stands at; `None`: the pack ships it, and it is found at every place.
    pub place: Option<Place>,
    /// The pack ships it.
    pub stock: bool,
    /// No list shows it until it is restored.
    pub withdrawn: bool,
    /// The theme's readable avatars (persons' and spares), in addition order.
    pub avatars: Vec<AvatarSeen>,
}

/// The output of `themes.list`: the themes of the asked place and of the places that contain it,
/// those of the widest place first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeList {
    /// The stock ones, then the registered ones.
    pub themes: Vec<ThemeSeen>,
    /// Those that `themes.restore` brings back.
    pub withdrawn: Vec<ThemeSeen>,
}

/// One layer of what the caller sees: a theme, and the list it is in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layer {
    pub theme: ThemeSeen,
    /// The place whose list it is in; `None`: the stock theme that lies under every list.
    pub place: Option<Place>,
    /// Whose own list it is; `None`: nobody's, it is worn for everybody.
    pub person: Option<Id>,
}

/// The output of `themes.worn`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worn {
    /// The lowest first.
    pub layers: Vec<Layer>,
    /// Their looks as one: each key has the value of the top-most layer that names it.
    pub look: Look,
    /// For each person with a readable avatar in any layer, the shown avatar of the top-most layer
    /// that has one for them, with its theme.
    pub faces: Vec<WornFace>,
    /// The readable spare figures of the top-most layer that has any.
    pub spares: Vec<AvatarSeen>,
}

/// Walks every form the declaration names, once each.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<RegisterArgs>(names::REGISTER_ARGS);
    w.form::<ReviseArgs>(names::REVISE_ARGS);
    w.form::<ThemeRef>(names::THEME_REF);
    w.form::<Nothing>(names::NOTHING);
    w.form::<ThemeSeen>(names::THEME_SEEN);
    w.form::<ThemeList>(names::THEME_LIST);
    w.form::<Worn>(names::WORN);
    w.form::<AvatarAddArgs>(names::AVATAR_ADD_ARGS);
    w.form::<AvatarRef>(names::AVATAR_REF);
    w.form::<AvatarPickArgs>(names::AVATAR_PICK_ARGS);
    w.form::<PaintArgs>(names::PAINT_ARGS);
    w.form::<Painted>(names::PAINTED);
    w.form::<CanServe>(names::CAN_SERVE);
    w.form::<DraftArgs>(names::DRAFT_ARGS);
    w.form::<ThemeDraft>(names::THEME_DRAFT);
}
