//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-themes` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_themes as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::AbleOutput, pack_themes::forms::AbleOutput>("AbleOutput");
    kept.holds::<forms::Avatar, pack_themes::forms::Avatar>("Avatar");
    kept.holds::<forms::AvatarAddArgs, pack_themes::forms::AvatarAddArgs>("AvatarAddArgs");
    kept.holds::<forms::AvatarAddOutput, pack_themes::forms::AvatarAddOutput>("AvatarAddOutput");
    kept.holds::<forms::AvatarPickArgs, pack_themes::forms::AvatarPickArgs>("AvatarPickArgs");
    kept.holds::<forms::AvatarPickOutput, pack_themes::forms::AvatarPickOutput>("AvatarPickOutput");
    kept.holds::<forms::AvatarRemoveArgs, pack_themes::forms::AvatarRemoveArgs>("AvatarRemoveArgs");
    kept.holds::<forms::AvatarRemoveOutput, pack_themes::forms::AvatarRemoveOutput>(
        "AvatarRemoveOutput",
    );
    kept.holds::<Vec<forms::EmptyArgs>, Vec<pack_themes::forms::EmptyArgs>>("EmptyArgs, one");
    kept.holds::<Vec<forms::Face>, Vec<pack_themes::forms::Face>>("Face, every case");
    kept.holds::<forms::FileFace, pack_themes::forms::FileFace>("FileFace");
    kept.holds::<forms::ListOutput, pack_themes::forms::ListOutput>("ListOutput");
    kept.holds::<forms::ReadOutput, pack_themes::forms::ReadOutput>("ReadOutput");
    kept.holds::<forms::RegisterArgs, pack_themes::forms::RegisterArgs>("RegisterArgs");
    kept.holds::<forms::RegisterOutput, pack_themes::forms::RegisterOutput>("RegisterOutput");
    kept.holds::<forms::RestoreOutput, pack_themes::forms::RestoreOutput>("RestoreOutput");
    kept.holds::<forms::TakeOffArgs, pack_themes::forms::TakeOffArgs>("TakeOffArgs");
    kept.holds::<forms::TakeOffOutput, pack_themes::forms::TakeOffOutput>("TakeOffOutput");
    kept.holds::<forms::ThemeRefArgs, pack_themes::forms::ThemeRefArgs>("ThemeRefArgs");
    kept.holds::<forms::ThemeRow, pack_themes::forms::ThemeRow>("ThemeRow");
    kept.holds::<forms::UnableOffer, pack_themes::forms::UnableOffer>("UnableOffer");
    kept.holds::<forms::WearOutput, pack_themes::forms::WearOutput>("WearOutput");
    kept.holds::<forms::WithdrawOutput, pack_themes::forms::WithdrawOutput>("WithdrawOutput");
    kept.holds::<forms::WornFace, pack_themes::forms::WornFace>("WornFace");
    kept.holds::<forms::WornLayer, pack_themes::forms::WornLayer>("WornLayer");
    kept.holds::<forms::WornOutput, pack_themes::forms::WornOutput>("WornOutput");
    kept.holds::<forms::WornSpare, pack_themes::forms::WornSpare>("WornSpare");
    kept.all_were_read();
}
