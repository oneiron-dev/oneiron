//! Check the local type against both columns of each kept fixture. The first type checks
//! JSON ↔ Postcard; the second reads and re-encodes the Postcard bytes exactly.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_tools::*;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds_postcard_of_publisher::<Catalog, Catalog>("Catalog");
    kept.holds_postcard_of_publisher::<CatalogArgs, CatalogArgs>("CatalogArgs");
    kept.holds_postcard_of_publisher::<Vec<DataClass>, Vec<DataClass>>("DataClass, every case");
    kept.holds_postcard_of_publisher::<ModuleDescribe, ModuleDescribe>("ModuleDescribe");
    kept.holds_postcard_of_publisher::<ModuleDescribed, ModuleDescribed>("ModuleDescribed");
    kept.holds_postcard_of_publisher::<ModulePlan, ModulePlan>("ModulePlan");
    kept.holds_postcard_of_publisher::<ModulePlanned, ModulePlanned>("ModulePlanned");
    kept.holds_postcard_of_publisher::<ModuleReadBack, ModuleReadBack>("ModuleReadBack");
    kept.holds_postcard_of_publisher::<Vec<ModuleReadBackAnswer>, Vec<ModuleReadBackAnswer>>(
        "ModuleReadBackAnswer, every case",
    );
    kept.holds_postcard_of_publisher::<ModuleRequestShape, ModuleRequestShape>(
        "ModuleRequestShape",
    );
    kept.holds_postcard_of_publisher::<ModuleTool, ModuleTool>("ModuleTool");
    kept.holds_postcard_of_publisher::<PlannedRequest, PlannedRequest>("PlannedRequest");
    kept.holds_postcard_of_publisher::<ServerSeen, ServerSeen>("ServerSeen");
    kept.holds_postcard_of_publisher::<Vec<ServerState>, Vec<ServerState>>(
        "ServerState, every case",
    );
    kept.holds_postcard_of_publisher::<Vec<ToolClass>, Vec<ToolClass>>("ToolClass, every case");
    kept.holds_postcard_of_publisher::<ToolSeen, ToolSeen>("ToolSeen");
    kept.holds_postcard_of_publisher::<Vec<ToolState>, Vec<ToolState>>("ToolState, every case");
    kept.holds_postcard_of_publisher::<Vec<Transport>, Vec<Transport>>("Transport, every case");
    kept.all_were_read();
}
