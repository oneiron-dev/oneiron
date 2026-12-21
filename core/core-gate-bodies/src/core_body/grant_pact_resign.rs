//! Only a direct Owner call can submit a new signed ceiling for a live pact.

use super::{args, effects, grant::grant_act, needs_root, pact_owner_write, write};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_base::register::{Name, Refusal};
use core_checkin::{classes, effects as guarded};
use core_decls::setting::Loss;
use core_grant::{Reach, act_kinds, fold, pact::PactSignedTerms, words};
use core_pack_api::{ActContext, Undo};
use core_rows::store::View;

pub const PACT_RESIGN: Name = Name::new("grant.pact_resign");

grant_group!(
    [CoreVerb {
        decl: write(
            PACT_RESIGN,
            "grant.pact_resign_args",
            "grant.nothing",
            classes::WIDEN_OTHERS_GRANT,
            Undo::OneWay,
            &[effects::GRANTS, guarded::WORLD_WIDENING],
            &[Loss::SecretLeaving],
            PACT_RESIGN,
        ),
        run: resign,
    }],
    ["grant.pact_resign_args" => PactSignedTerms]
);

fn resign(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    pact_owner_write(cx, facts)?;
    needs_root(&PACT_RESIGN, facts)?;
    let signed: PactSignedTerms = args(&PACT_RESIGN, input)?;
    let current = facts
        .folded
        .grant
        .pact_view(&signed.terms.pact_id())
        .ok_or_else(|| Refusal::new(words::UNKNOWN_PACT, "no such pact"))?;
    // Only a live pact signed by both Owners has a ceiling.
    if current.ceiling.is_none() {
        return Err(Refusal::new(
            words::PACT_NOT_STANDING,
            "only a live signed pact can be re-signed",
        ));
    }
    if signed.peer_vault != current.peer_vault {
        return Err(Refusal::new(
            words::PACT_TERMS_MALFORMED,
            "the pact names another vault",
        ));
    }
    // The fold accepts out-of-order acts. Only a new submission must beat the signed high.
    if signed.terms.epoch <= current.epoch {
        return Err(Refusal::new(
            words::PACT_TERMS_MALFORMED,
            "a re-signing must exceed the pact's highest signed epoch",
        ));
    }
    grant_act(
        cx,
        view,
        facts,
        act_kinds::PACT_RESIGN,
        fold::payload(&signed),
        &Reach::Vault,
    )
}
