//! Proposal-only Grant basis checks (`GrantKind::Proposal`), Check-in wait strengthening
//! (`proposal_wait`), pass-on prevention, and GA-2 write-time recheck.

use super::{Judged, Power, parent_chain_of, role_table_in_force};
use crate::types::ReadState;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{DecideIn, Decision, Guards, Mode, ModeInForce, decide_with_guards};
use core_decls::grant::Holder;
use core_grant::fold::Give;
use core_grant::{Allowed, Basis, GrantPart, Reach, RoleTable, Verdict, judge_with};
use core_pack::CORE;
use core_pack_api::{InputRead, VerbDecl};
use core_scope::ParentChain;

const GRANT_GIVE: Name = Name::new("grant.give");
const GRANT_GIVE_ROLE: Name = Name::new("grant.give_role");
const GRANT_MAKE_PASS: Name = Name::new("grant.make_pass");

/// True when any cited Grant basis in `allowed` is a `GrantKind::Proposal`.
pub(super) fn cites_proposal_grant(grants: &GrantPart, allowed: &Allowed) -> bool {
    allowed.under.iter().any(|u| match u.basis {
        Basis::Grant(id) => grants.grant(&id).is_some_and(|(g, _)| g.kind.is_proposal()),
        Basis::Owner(_) | Basis::Itself | Basis::OwnData(_) => false,
    })
}

/// True when `power` carries a proposal-grant basis, either recorded at power judgement or present
/// in the live folded Grants cited by `power.allowed`.
pub(super) fn is_proposal_basis(grants: &GrantPart, power: &Power) -> bool {
    power.is_proposal_grant() || cites_proposal_grant(grants, &power.allowed)
}

/// Holder ids whose cited Grant in `allowed` is a `GrantKind::Proposal`, so Check-in never places
/// them on the approval ladder for their own proposal chain.
pub(super) fn proposal_holders(grants: &GrantPart, allowed: &Allowed) -> Vec<Id> {
    allowed
        .under
        .iter()
        .filter(|u| match u.basis {
            Basis::Grant(id) => grants.grant(&id).is_some_and(|(g, _)| g.kind.is_proposal()),
            Basis::Owner(_) | Basis::Itself | Basis::OwnData(_) => false,
        })
        .map(|u| u.holder.id)
        .collect()
}

/// True when a candidate's Grant verdict qualifies them to approve a call without asking: on a
/// write, a holder whose power stands only on a `GrantKind::Proposal` cannot act automatically
/// and therefore cannot approve on the Check-in ladder.
pub(super) fn candidate_holds_power(
    grants: &GrantPart,
    reads_only: bool,
    verdict: &Verdict,
) -> bool {
    match verdict {
        Verdict::Yes(allowed) => reads_only || !cites_proposal_grant(grants, allowed),
        Verdict::No(_) => false,
    }
}

/// Forces `Mode::AlwaysAsk` and clears any loosening rows whenever a write stands on a
/// `GrantKind::Proposal` basis, so Check-in neither queries a sureness model nor runs `NeverAsk`.
pub(super) fn mode_for(mut mode: ModeInForce, proposal_basis: bool) -> ModeInForce {
    if proposal_basis {
        mode.mode = Mode::AlwaysAsk;
        mode.bypassed_by.clear();
    }
    mode
}

/// Evaluates Check-in for one call, strengthening the decision on any write whose cited Grant
/// basis includes a `GrantKind::Proposal` so that automatic go, standing consent, standing yes,
/// silent undo, or a Setting cannot substitute for an explicit independent Check-in.
pub(super) fn proposal_wait(
    input: &DecideIn<'_>,
    guards: &Guards,
    proposal_basis: bool,
) -> Decision {
    let decision = decide_with_guards(input, guards);
    if proposal_basis && !input.act.reads_only {
        core_checkin::decide::require_proposal_ask(input, decision)
    } else {
        decision
    }
}

/// Write-time GA-2 recheck for proposal-grant authority: a write judged under non-proposal
/// authority must not commit if live re-judgement at the write now stands on a proposal Grant.
pub(super) fn recheck_at_write(
    read: &ReadState,
    judged: &Judged,
    allowed: &Allowed,
) -> Result<(), Refusal> {
    if judged.verb.is_write()
        && !judged.power.is_proposal_grant()
        && cites_proposal_grant(&read.folded.grant, allowed)
    {
        return Err(Refusal::new(
            crate::words::POWER_ENDED,
            "the write now stands on a proposal Grant and must wait as a proposal",
        ));
    }
    Ok(())
}

/// Refuses core Grant pass-on calls (`grant.give`, `grant.give_role`, `grant.make_pass`) when
/// either the passing-on power or any explicit power being given is held only under a
/// `GrantKind::Proposal`.
pub(super) fn forbid_proposal_pass_on(
    read: &ReadState,
    verb: &VerbDecl,
    input: &InputRead,
    power: &Power,
) -> Result<(), Refusal> {
    if !is_core_pass_on_verb(read, verb) {
        return Ok(());
    }
    if is_proposal_basis(&read.folded.grant, power) {
        return Err(Refusal::new(
            core_grant::words::GIVER_LACKS_POWER,
            format!("the giver does not hold {} there to pass on", verb.power),
        ));
    }
    if verb.name != GRANT_GIVE {
        return Ok(());
    }
    let Ok(give) = postcard::from_bytes::<Give>(&input.args) else {
        return Ok(());
    };
    check_give_powers_pass_on(read, &give, &power.asked)
}

fn is_core_pass_on_verb(read: &ReadState, verb: &VerbDecl) -> bool {
    (verb.name == GRANT_GIVE || verb.name == GRANT_GIVE_ROLE || verb.name == GRANT_MAKE_PASS)
        && read
            .verbs
            .get(&verb.name)
            .is_some_and(|row| row.owner == CORE)
}

fn check_give_powers_pass_on(
    read: &ReadState,
    give: &Give,
    asked: &[Holder],
) -> Result<(), Refusal> {
    let grants = &read.folded.grant;
    let proposal_holders: Vec<&Holder> = asked
        .iter()
        .filter(|h| grants.standing_of(h).iter().any(|g| g.kind.is_proposal()))
        .collect();
    if proposal_holders.is_empty() {
        return Ok(());
    }
    let chain = match give.reach {
        Reach::Vault => ParentChain::default(),
        Reach::At(place) => parent_chain_of(read, &place)?,
    };
    let role_table_val = role_table_in_force(read, &chain)?;
    let table = RoleTable::read(&role_table_val);
    let role_powers = give
        .role
        .as_ref()
        .and_then(|r| table.as_ref().ok().and_then(|t| t.powers_of(r)));
    for holder in proposal_holders {
        for p in give.powers.iter().chain(role_powers.into_iter().flatten()) {
            check_holder_power_not_proposal_only(
                read,
                holder,
                p,
                &give.reach,
                table.as_ref(),
                &chain,
            )?;
        }
    }
    Ok(())
}

fn check_holder_power_not_proposal_only(
    read: &ReadState,
    holder: &Holder,
    power: &Name,
    reach: &Reach,
    table: Result<&RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Result<(), Refusal> {
    let grants = &read.folded.grant;
    let named_in_proposal = grants
        .standing_of(holder)
        .iter()
        .any(|g| g.kind.is_proposal() && g.powers.contains(power));
    if !named_in_proposal {
        return Ok(());
    }
    let verdict = judge_with(
        holder,
        power,
        reach,
        grants,
        table,
        &read.folded.people,
        chain,
        read.times.authority,
    );
    let holds_non_proposal =
        matches!(verdict, Verdict::Yes(a) if !cites_proposal_grant(grants, &a));
    if !holds_non_proposal {
        return Err(Refusal::new(
            core_grant::words::GIVER_LACKS_POWER,
            format!("the giver does not hold {power} there to pass on"),
        ));
    }
    Ok(())
}
