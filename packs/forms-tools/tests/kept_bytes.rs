//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-tool-connectors` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_tools as forms;
use pack_tool_connectors::forms as published;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::Catalog, published::Catalog>("Catalog");
    kept.holds::<forms::CatalogArgs, published::CatalogArgs>("CatalogArgs");
    kept.holds::<Vec<forms::DataClass>, Vec<published::DataClass>>("DataClass, every case");
    kept.holds::<forms::ModuleDescribe, published::ModuleDescribe>("ModuleDescribe");
    kept.holds::<forms::ModuleDescribed, published::ModuleDescribed>("ModuleDescribed");
    kept.holds::<forms::ModulePlan, published::ModulePlan>("ModulePlan");
    kept.holds::<forms::ModulePlanned, published::ModulePlanned>("ModulePlanned");
    kept.holds::<forms::ModuleReadBack, published::ModuleReadBack>("ModuleReadBack");
    kept.holds::<Vec<forms::ModuleReadBackAnswer>, Vec<published::ModuleReadBackAnswer>>(
        "ModuleReadBackAnswer, every case",
    );
    kept.holds::<forms::ModuleRequestShape, published::ModuleRequestShape>("ModuleRequestShape");
    kept.holds::<forms::ModuleTool, published::ModuleTool>("ModuleTool");
    kept.holds::<forms::PlannedRequest, published::PlannedRequest>("PlannedRequest");
    kept.holds::<forms::ServerSeen, published::ServerSeen>("ServerSeen");
    kept.holds::<Vec<forms::ServerState>, Vec<published::ServerState>>("ServerState, every case");
    kept.holds::<Vec<forms::ToolClass>, Vec<published::ToolClass>>("ToolClass, every case");
    kept.holds::<forms::ToolSeen, published::ToolSeen>("ToolSeen");
    kept.holds::<Vec<forms::ToolState>, Vec<published::ToolState>>("ToolState, every case");
    kept.holds::<Vec<forms::Transport>, Vec<published::Transport>>("Transport, every case");
    kept.all_were_read();
}
