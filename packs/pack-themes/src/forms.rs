//! The forms of the `themes` pack.
//!
//! Every published wire type lives in `packs/forms-themes` (`forms-themes`) and is
//! re-exported here unchanged so callers and the host door share one definition.

use core_pack_api::FormWalker;

pub use forms_themes::{
    AbleOutput, Avatar, AvatarAddArgs, AvatarAddOutput, AvatarPickArgs, AvatarPickOutput,
    AvatarRemoveArgs, AvatarRemoveOutput, EmptyArgs, Face, FileFace, ListOutput, ReadOutput,
    RegisterArgs, RegisterOutput, RestoreOutput, STOCK_THEME_NAME, STOCK_THEME_PURPOSE,
    TakeOffArgs, TakeOffOutput, ThemeRefArgs, ThemeRow, UnableOffer, WearOutput, WithdrawOutput,
    WornFace, WornLayer, WornOutput, WornSpare, stock_theme_id, stock_theme_row,
};

/// The form names declared by the pack's verbs and registered through [`walk`].
pub mod names {
    use core_pack_api::base::register::Name;

    pub const EMPTY_ARGS: Name = Name::new("themes.form.empty_args");
    pub const WORN_OUTPUT: Name = Name::new("themes.form.worn_output");
    pub const LIST_OUTPUT: Name = Name::new("themes.form.list_output");
    pub const REGISTER_ARGS: Name = Name::new("themes.form.register_args");
    pub const REGISTER_OUTPUT: Name = Name::new("themes.form.register_output");
    pub const THEME_REF_ARGS: Name = Name::new("themes.form.theme_ref_args");
    pub const WEAR_OUTPUT: Name = Name::new("themes.form.wear_output");
    pub const TAKE_OFF_ARGS: Name = Name::new("themes.form.take_off_args");
    pub const TAKE_OFF_OUTPUT: Name = Name::new("themes.form.take_off_output");
    pub const WITHDRAW_OUTPUT: Name = Name::new("themes.form.withdraw_output");
    pub const RESTORE_OUTPUT: Name = Name::new("themes.form.restore_output");
    pub const READ_OUTPUT: Name = Name::new("themes.form.read_output");
    pub const AVATAR_ADD_ARGS: Name = Name::new("themes.form.avatar_add_args");
    pub const AVATAR_ADD_OUTPUT: Name = Name::new("themes.form.avatar_add_output");
    pub const AVATAR_REMOVE_ARGS: Name = Name::new("themes.form.avatar_remove_args");
    pub const AVATAR_REMOVE_OUTPUT: Name = Name::new("themes.form.avatar_remove_output");
    pub const AVATAR_PICK_ARGS: Name = Name::new("themes.form.avatar_pick_args");
    pub const AVATAR_PICK_OUTPUT: Name = Name::new("themes.form.avatar_pick_output");
    pub const ABLE_OUTPUT: Name = Name::new("themes.form.able_output");
}

/// Registers every form of this pack with a [`FormWalker`].
pub fn walk(forms: &mut impl FormWalker) {
    forms.form::<EmptyArgs>(names::EMPTY_ARGS);
    forms.form::<WornOutput>(names::WORN_OUTPUT);
    forms.form::<ListOutput>(names::LIST_OUTPUT);
    forms.form::<RegisterArgs>(names::REGISTER_ARGS);
    forms.form::<RegisterOutput>(names::REGISTER_OUTPUT);
    forms.form::<ThemeRefArgs>(names::THEME_REF_ARGS);
    forms.form::<WearOutput>(names::WEAR_OUTPUT);
    forms.form::<TakeOffArgs>(names::TAKE_OFF_ARGS);
    forms.form::<TakeOffOutput>(names::TAKE_OFF_OUTPUT);
    forms.form::<WithdrawOutput>(names::WITHDRAW_OUTPUT);
    forms.form::<RestoreOutput>(names::RESTORE_OUTPUT);
    forms.form::<ReadOutput>(names::READ_OUTPUT);
    forms.form::<AvatarAddArgs>(names::AVATAR_ADD_ARGS);
    forms.form::<AvatarAddOutput>(names::AVATAR_ADD_OUTPUT);
    forms.form::<AvatarRemoveArgs>(names::AVATAR_REMOVE_ARGS);
    forms.form::<AvatarRemoveOutput>(names::AVATAR_REMOVE_OUTPUT);
    forms.form::<AvatarPickArgs>(names::AVATAR_PICK_ARGS);
    forms.form::<AvatarPickOutput>(names::AVATAR_PICK_OUTPUT);
    forms.form::<AbleOutput>(names::ABLE_OUTPUT);
}
