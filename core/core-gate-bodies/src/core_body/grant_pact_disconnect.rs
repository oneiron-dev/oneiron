//! An Owner disconnects a known pact by signing its end, not by removing a link.

use super::{args, effects, grant::grant_act, needs_root, pact_owner_write, write};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_base::register::{Name, Refusal};
use core_checkin::classes;
use core_decls::grant::{PactEndKind, PactEnding, PactId};
use core_decls::setting::Loss;
use core_grant::{Reach, act_kinds, fold, pact::PactEndV2, words};
use core_pack_api::{ActContext, Undo};
use core_rows::store::View;

pub const PACT_DISCONNECT: Name = Name::new("grant.pact_disconnect");

grant_group!(
    [CoreVerb {
        decl: write(
            PACT_DISCONNECT,
            "grant.pact_disconnect_id",
            "grant.nothing",
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[effects::GRANTS],
            &[Loss::OwnerLockedOut],
            PACT_DISCONNECT,
        ),
        run: disconnect,
    }],
    ["grant.pact_disconnect_id" => PactId]
);

fn disconnect(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    pact_owner_write(cx, facts)?;
    needs_root(&PACT_DISCONNECT, facts)?;
    let id: PactId = args(&PACT_DISCONNECT, input)?;
    let pact = facts
        .folded
        .grant
        .pact(&id)
        .ok_or_else(|| Refusal::new(words::UNKNOWN_PACT, "no such pact in this vault"))?;
    let end = PactEndV2 {
        peer_vault: pact.peer_vault,
        ending: PactEnding {
            pact: id,
            kind: PactEndKind::Disconnect,
        },
        proof: None,
    };
    grant_act(
        cx,
        view,
        facts,
        act_kinds::PACT_END_V2,
        fold::payload(&end),
        &Reach::Vault,
    )
}
