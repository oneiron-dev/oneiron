//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-skills` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_skills as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    // A line "before" a field is the form as it was sent before that field: it is still read, and written, so.
    kept.holds::<forms::FilePart, pack_skills::forms::FilePart>("FilePart");
    kept.holds::<forms::GetArgs, pack_skills::forms::GetArgs>("GetArgs");
    kept.holds::<forms::Got, pack_skills::forms::Got>("Got");
    kept.holds::<forms::Got, pack_skills::forms::Got>("Got, before `files`");
    kept.holds::<forms::LoadSeen, pack_skills::forms::LoadSeen>("LoadSeen");
    kept.holds::<forms::Needs, pack_skills::forms::Needs>("Needs");
    kept.holds::<Vec<forms::Origin>, Vec<pack_skills::forms::Origin>>("Origin, every case");
    kept.holds::<forms::RankAnswer, pack_skills::forms::RankAnswer>("RankAnswer");
    kept.holds::<forms::RankCandidate, pack_skills::forms::RankCandidate>("RankCandidate");
    kept.holds::<forms::RankRequest, pack_skills::forms::RankRequest>("RankRequest");
    kept.holds::<forms::RankScore, pack_skills::forms::RankScore>("RankScore");
    kept.holds::<Vec<forms::Role>, Vec<pack_skills::forms::Role>>("Role, every case");
    kept.holds::<forms::SkillSeen, pack_skills::forms::SkillSeen>("SkillSeen");
    kept.holds::<Vec<forms::SkillState>, Vec<pack_skills::forms::SkillState>>(
        "SkillState, every case",
    );
    kept.all_were_read();
}
