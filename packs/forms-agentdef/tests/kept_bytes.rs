//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-agent-definitions` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_agentdef as forms;
use pack_agent_definitions::definition_forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::Bound, pack_agent_definitions::forms::Bound>("Bound");
    kept.holds::<forms::Definition, pack_agent_definitions::forms::Definition>("Definition");
    kept.holds::<forms::DefinitionListed, pack_agent_definitions::forms::DefinitionListed>(
        "DefinitionListed",
    );
    kept.holds::<forms::DefinitionSeen, pack_agent_definitions::forms::DefinitionSeen>(
        "DefinitionSeen",
    );
    kept.holds::<forms::DialValue, pack_agent_definitions::forms::DialValue>("DialValue");
    kept.holds::<Vec<forms::Edit>, Vec<pack_agent_definitions::rules::tree::Edit>>(
        "Edit, every case",
    );
    kept.holds::<forms::Entry, pack_agent_definitions::rules::tree::Entry>("Entry");
    kept.holds::<forms::GetArgs, pack_agent_definitions::forms::GetArgs>("GetArgs");
    kept.holds::<forms::ListArgs, pack_agent_definitions::forms::ListArgs>("ListArgs");
    kept.holds::<Vec<forms::MadeAs>, Vec<pack_agent_definitions::forms::MadeAs>>(
        "MadeAs, every case",
    );
    kept.holds::<forms::MadeFromArgs, pack_agent_definitions::forms::MadeFromArgs>("MadeFromArgs");
    kept.holds::<forms::MadeSeen, pack_agent_definitions::forms::MadeSeen>("MadeSeen");
    kept.holds::<forms::Patch, definition_forms::Patch>("Patch");
    kept.holds::<Vec<forms::ResolveInput>, Vec<definition_forms::ResolveInput>>(
        "ResolveInput, every case",
    );
    kept.holds::<Vec<forms::ResolveInput>, Vec<definition_forms::ResolveInput>>(
        "ResolveInput, in context",
    );
    kept.holds::<forms::Resolved, definition_forms::Resolved>("Resolved");
    kept.holds::<forms::ResolvedInContext, definition_forms::ResolvedInContext>(
        "ResolvedInContext",
    );
    kept.holds::<forms::SeatOf, pack_agent_definitions::forms::SeatOf>("SeatOf");
    kept.holds::<forms::SeatOfArgs, pack_agent_definitions::forms::SeatOfArgs>("SeatOfArgs");
    kept.holds::<forms::SkillRef, pack_agent_definitions::forms::SkillRef>("SkillRef");
    kept.holds::<forms::VersionRef, pack_agent_definitions::forms::VersionRef>("VersionRef");
    kept.all_were_read();
}
