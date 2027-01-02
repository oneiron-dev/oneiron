//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-agent-definitions` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;
include!("../../test_form_pairs.rs");

use forms_agentdef as forms;
use pack_agent_definitions::definition_forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    matching_forms! { kept, forms, pack_agent_definitions::forms;
        Bound, Definition, DefinitionListed, DefinitionSeen, DialValue,
    }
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
    matching_forms! { kept, forms, pack_agent_definitions::forms;
        SeatOf, SeatOfArgs, SkillRef, VersionRef,
    }
    matching_forms! { kept, forms, pack_agent_definitions::forms;
        FacetAvatar, FacetErasePersonArgs, FacetEraseReport, FacetGetArgs, FacetListArgs,
        FacetListOut, FacetRecord, FacetResolveArgs, FacetResolvedOut, FacetSaveArgs, FacetStamp,
        FacetStateArgs, FacetStateOut, FacetTombstone,
    }
    kept.holds::<Vec<forms::FacetState>, Vec<pack_agent_definitions::forms::FacetState>>(
        "FacetState, every case",
    );
    kept.all_were_read();
}
