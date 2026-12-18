//! The Owner's read of one pact, as folded by Grant.

use super::{args, output, pact_owner, read};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_base::register::{Name, Refusal};
use core_decls::grant::{PactId, PactView, powers};
use core_pack_api::ActContext;
use core_rows::store::View;

pub const PACT_SCOPED: Name = Name::new("grant.pact_scoped");

grant_group!(
    [CoreVerb {
        decl: read(PACT_SCOPED, "grant.pact_query", "grant.pact_view", powers::READ),
        run: pact_scoped,
    }],
    ["grant.pact_query" => PactId, "grant.pact_view" => Option<PactView>]
);

fn pact_scoped(
    cx: &ActContext,
    _view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    // A caller outside the Owner's own act must not learn whether the pact exists.
    let view = if pact_owner(cx, facts).is_ok() {
        let pact: PactId = args(&PACT_SCOPED, input)?;
        facts.folded.grant.pact_view(&pact)
    } else {
        None
    };
    Ok(CoreAnswer {
        output: output(&view),
        ..CoreAnswer::default()
    })
}
