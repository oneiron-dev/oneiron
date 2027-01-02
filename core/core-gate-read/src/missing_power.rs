//! What a direct call of a core write verb does when its caller holds no power for it: the ONE table that says which
//! calls park a Check-in (`Activity`, "Needs you") and which stay refused with `grant.missing_power`.
//!
//! Reads are not in the table: a read never opens an ask. A pack's write opts in by declaring an act power
//! (`x.power.y`), and the core's own act powers go the same way, so both are judged by their descriptor.
//!
//! Every core write verb stands in the table exactly once (`core_body` tests walk the registered verbs), so a new verb
//! is classified by its author and never held, nor refused, by accident.

use core_base::register::Name;

/// How a missing power of one core write verb is met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreWritePolicy {
    /// Judged by the verb's registered act power (`x.power.y`): always held, with Approve once and Always allow.
    ActPower,
    /// Held; the yes runs the frozen call as its requester, on a single-use `checkin.once_yes`.
    RunsAsRequester {
        /// Whether Always allow (a standing Grant of the verb's own power) is offered beside Approve once.
        always: bool,
        /// Whether only an Owner answers. `false`: a person who holds the power may answer too.
        risky: bool,
    },
    /// Held, Approve once only: the approving Owner commits the frozen call as their own act.
    /// The requester gains no standing, even for a verb they can already use on themselves.
    CommittedByOwner,
    /// A Setting write: a normal key's value runs as the requester (Approve once, Always allow); a risky key and a Pin
    /// are committed by the approving Owner.
    SettingWrite,
    /// Never held: refused with `grant.missing_power`. The text says why.
    NeverHeld(&'static str),
}

const ROOT_CUSTODY: &str = "root custody: an Owner signs it directly, never through an ask";
const OWN_ACT: &str =
    "a person's or machine's own act for itself: nobody approves it in their place";
const CARRIES_SECRET: &str = "its input or its answer is a secret, which is never frozen in an ask";
const CONTENT: &str = "ordinary content work: a yes would hand on memory.write";
const OUTSIDE_SIGN_IN: &str =
    "an outside client's sign-in: the person it signs in approves it on its own screen";
const CARD_CONFIRMED: &str = "a project needs a confirmed card and a Grant at every parent";
const AT_A_ROW: &str =
    "a value at one row of a pack stands on that row, which the Owner may not be shown";
const BANDED_GIVE: &str = "the banded permission screen: ask through grant.give instead";
const ASK_OF_ASKS: &str =
    "it answers or moves an ask itself: an ask about an ask would let the asker decide";
const INSIDE_ACT: &str =
    "called by a pack's body inside a person's act, which is what is asked about";
const WHOLE_AUDIENCE: &str = "a role or circle changes on its own preview screen";
const ANSWER_IS_THE_ACT: &str = "a single-use yes keeps no link, pass or archive";

const fn requester(always: bool, risky: bool) -> CoreWritePolicy {
    CoreWritePolicy::RunsAsRequester { always, risky }
}

/// Every write verb of the core with its policy, by notion.
pub const CORE_WRITE_POLICIES: &[(&str, CoreWritePolicy)] = &{
    use CoreWritePolicy::{ActPower, CommittedByOwner, NeverHeld, SettingWrite};
    [
        // Pack.
        ("pack.install", requester(true, true)),
        ("pack.upgrade", requester(true, true)),
        ("pack.lift_hold", requester(true, true)),
        ("pack.switch_on", requester(true, true)),
        ("pack.switch_off", requester(true, true)),
        ("pack.record_verdict", requester(false, true)),
        ("pack.accept_upgrade", ActPower),
        ("pack.accept_non_widening_upgrades", ActPower),
        ("pack.replace", CommittedByOwner),
        ("pack.remove", CommittedByOwner),
        ("pack.give_grant", CommittedByOwner),
        ("pack.admit_agent", NeverHeld(INSIDE_ACT)),
        ("pack.admit_agent_of_act", NeverHeld(INSIDE_ACT)),
        // Setting.
        ("setting.set", SettingWrite),
        ("setting.clear", SettingWrite),
        ("setting.set_at_row", NeverHeld(AT_A_ROW)),
        ("setting.clear_at_row", NeverHeld(AT_A_ROW)),
        ("setting.move_mark", CommittedByOwner),
        ("setting.seat_slot", NeverHeld(INSIDE_ACT)),
        // Machine.
        ("machine.answer", CommittedByOwner),
        ("machine.remove", CommittedByOwner),
        ("machine.pick_home", CommittedByOwner),
        ("machine.set_residence", CommittedByOwner),
        ("machine.name_agent", requester(false, true)),
        ("machine.set_name", ActPower),
        ("machine.show_link", NeverHeld(ANSWER_IS_THE_ACT)),
        ("machine.redeem", NeverHeld(OWN_ACT)),
        ("machine.publish_key_record", NeverHeld(ROOT_CUSTODY)),
        ("machine.activate_key_record", NeverHeld(ROOT_CUSTODY)),
        ("machine.retire_key_record", NeverHeld(ROOT_CUSTODY)),
        // People.
        ("people.accept", requester(false, true)),
        ("people.decline", requester(false, true)),
        ("people.withdraw_invitation", requester(false, true)),
        ("people.put_out", requester(false, true)),
        ("people.enrol_key", requester(false, true)),
        ("people.remove_key", requester(false, true)),
        ("people.let_back_in", ActPower),
        ("people.invite", NeverHeld(ANSWER_IS_THE_ACT)),
        ("people.accept_invite", NeverHeld(OWN_ACT)),
        ("people.bind_own_key", NeverHeld(OWN_ACT)),
        ("people.set_recovery_root", NeverHeld(ROOT_CUSTODY)),
        ("people.start_way_back", NeverHeld(ROOT_CUSTODY)),
        ("people.cancel_way_back", NeverHeld(ROOT_CUSTODY)),
        ("people.set_own_face", CommittedByOwner),
        ("people.rename", CommittedByOwner),
        ("people.edit_aliases", CommittedByOwner),
        ("people.bind_companion", NeverHeld(OWN_ACT)),
        ("people.unbind_companion", NeverHeld(OWN_ACT)),
        // Grant.
        ("grant.give", CommittedByOwner),
        ("grant.give_role", CommittedByOwner),
        ("grant.take_back", CommittedByOwner),
        ("grant.resume", ActPower),
        ("grant.pact_disconnect", ActPower),
        ("grant.pact_resign", ActPower),
        ("grant.make_owner", NeverHeld(ROOT_CUSTODY)),
        ("grant.make_pass", NeverHeld(ANSWER_IS_THE_ACT)),
        ("grant.give_own_data", NeverHeld(OWN_ACT)),
        ("grant.give_v2", NeverHeld(BANDED_GIVE)),
        ("grant.set_power", NeverHeld(WHOLE_AUDIENCE)),
        ("grant.circle", NeverHeld(WHOLE_AUDIENCE)),
        ("grant.bind", NeverHeld(WHOLE_AUDIENCE)),
        ("grant.leave", NeverHeld(WHOLE_AUDIENCE)),
        ("grant.block", NeverHeld(WHOLE_AUDIENCE)),
        ("grant.move", NeverHeld(WHOLE_AUDIENCE)),
        ("grant.release", NeverHeld(WHOLE_AUDIENCE)),
        ("grant.materialize", NeverHeld(WHOLE_AUDIENCE)),
        // Check-in.
        ("checkin.handover", NeverHeld(ASK_OF_ASKS)),
        ("checkin.answer", NeverHeld(ASK_OF_ASKS)),
        ("checkin.let_go", NeverHeld(ASK_OF_ASKS)),
        ("checkin.withdraw", NeverHeld(ASK_OF_ASKS)),
        ("checkin.give_more_time", NeverHeld(ASK_OF_ASKS)),
        ("checkin.object", NeverHeld(ASK_OF_ASKS)),
        ("checkin.open_sudo", NeverHeld(ASK_OF_ASKS)),
        ("checkin.write_mode_row", NeverHeld(ASK_OF_ASKS)),
        ("checkin.request_opening", NeverHeld(ASK_OF_ASKS)),
        // Scope.
        ("scope.make_room", NeverHeld(CONTENT)),
        ("scope.archive_room", NeverHeld(CONTENT)),
        ("scope.restore_room", NeverHeld(CONTENT)),
        ("scope.link_room_project", ActPower),
        ("scope.add_to_room", ActPower),
        ("scope.set_room_role", ActPower),
        ("scope.remove_from_room", ActPower),
        ("scope.start_thread", ActPower),
        ("scope.add_to_thread", ActPower),
        ("scope.remove_from_thread", ActPower),
        ("scope.give_contact_scope", ActPower),
        ("scope.release", ActPower),
        ("scope.leave_room", NeverHeld(OWN_ACT)),
        ("scope.leave_thread", NeverHeld(OWN_ACT)),
        // Project.
        ("project.propose", NeverHeld(CONTENT)),
        ("project.dismiss", NeverHeld(CONTENT)),
        ("project.start", NeverHeld(CARD_CONFIRMED)),
        ("project.revise", NeverHeld(CONTENT)),
        ("project.set_goal_spec", NeverHeld(CONTENT)),
        ("project.rename", NeverHeld(CONTENT)),
        ("project.set_symbol", NeverHeld(CONTENT)),
        ("project.set_face", NeverHeld(CONTENT)),
        ("project.archive", NeverHeld(CONTENT)),
        ("project.restore", NeverHeld(CONTENT)),
        // Schedule.
        ("schedule.arm", NeverHeld(CONTENT)),
        ("schedule.disarm", NeverHeld(CONTENT)),
        ("schedule.run_now", requester(true, false)),
        // Line: money.
        ("line.open", requester(false, true)),
        ("line.give_back", requester(false, true)),
        ("line.write_off", requester(false, true)),
        ("line.move_issuer", requester(false, true)),
        // Secret.
        ("secret.take_back", requester(false, true)),
        ("secret.erase", requester(false, true)),
        ("secret.put", NeverHeld(CARRIES_SECRET)),
        ("secret.rotate", NeverHeld(CARRIES_SECRET)),
        ("secret.use", NeverHeld(CARRIES_SECRET)),
        ("secret.use_paid", NeverHeld(CARRIES_SECRET)),
        ("secret.lend", NeverHeld(CARRIES_SECRET)),
        ("secret.reveal", NeverHeld(CARRIES_SECRET)),
        // Replica.
        ("replica.export", NeverHeld(ANSWER_IS_THE_ACT)),
        ("replica.export_with_secrets", NeverHeld(ROOT_CUSTODY)),
        ("replica.import", NeverHeld(ROOT_CUSTODY)),
        ("replica.seal_image", NeverHeld(ANSWER_IS_THE_ACT)),
        ("replica.hand_over_home", NeverHeld(ROOT_CUSTODY)),
        ("replica.no_other_machine_left", NeverHeld(ROOT_CUSTODY)),
        ("replica.say_follows", NeverHeld(OWN_ACT)),
        ("replica.settle_versions", NeverHeld(CONTENT)),
        // Vault.
        ("vault.delete", NeverHeld(ROOT_CUSTODY)),
        ("vault.erase", NeverHeld(ROOT_CUSTODY)),
        ("vault.hand_root_on", NeverHeld(ROOT_CUSTODY)),
        // Outside clients' sign-ins.
        ("mcp.issuer.change", NeverHeld(ROOT_CUSTODY)),
        ("mcp.oauth.approve", NeverHeld(OUTSIDE_SIGN_IN)),
        ("mcp.oauth.consent_code", NeverHeld(OUTSIDE_SIGN_IN)),
        ("mcp.oauth.deny", NeverHeld(OUTSIDE_SIGN_IN)),
        ("mcp.oauth.revoke", NeverHeld(OUTSIDE_SIGN_IN)),
        ("mcp.oauth.rotate", NeverHeld(OUTSIDE_SIGN_IN)),
        ("mcp.oauth.update", NeverHeld(OUTSIDE_SIGN_IN)),
        // Memory.
        ("vault.commit", NeverHeld(CONTENT)),
        ("memory.put_record", NeverHeld(CONTENT)),
        ("memory.put_entity", NeverHeld(CONTENT)),
        ("memory.put_edge", NeverHeld(CONTENT)),
        ("memory.set_edge_weight", NeverHeld(CONTENT)),
        ("memory.edit_document", NeverHeld(CONTENT)),
        ("memory.state_claim", NeverHeld(CONTENT)),
        ("memory.supersede_claim", NeverHeld(CONTENT)),
        ("memory.withdraw_claim", NeverHeld(CONTENT)),
        ("memory.derive_batch", NeverHeld(CONTENT)),
        ("memory.revert_claim", NeverHeld(CONTENT)),
        ("memory.archive_claim_checked", NeverHeld(CONTENT)),
        ("memory.archive", NeverHeld(CONTENT)),
        ("memory.restore", NeverHeld(CONTENT)),
        ("memory.delete", NeverHeld(CONTENT)),
        ("memory.delete_own", NeverHeld(CONTENT)),
        ("memory.delete_picked", NeverHeld(CONTENT)),
        ("memory.redact", NeverHeld(CONTENT)),
        ("memory.erase", NeverHeld(ROOT_CUSTODY)),
        ("memory.erase_picked", NeverHeld(ROOT_CUSTODY)),
        ("memory.open_held", NeverHeld(OWN_ACT)),
    ]
};

/// The policy of the core write `verb`; `None` for a read, for a pack's verb and for no verb of the core.
pub fn core_write_policy(verb: &Name) -> Option<CoreWritePolicy> {
    CORE_WRITE_POLICIES
        .iter()
        .find(|(name, _)| *name == verb.as_str())
        .map(|(_, policy)| *policy)
}

/// Whether `power` is the one a root-custody act is done by (`vault.erase`, `vault.delete`, the recovery root). No card
/// gives such a power away either: an ask about a Grant that holds one would be the refused act with one step between.
pub fn is_power_of_root_custody(power: &Name) -> bool {
    core_write_policy(power) == Some(CoreWritePolicy::NeverHeld(ROOT_CUSTODY))
}

/// The powers of held core writes that are not the verb's own name: `people.put_out`, `people.withdraw_invitation`,
/// `grant.give_role`, and the line's writes. (`core_body` tests hold this list to the declarations.)
const POWERS_SHARED_BY_HELD_WRITES: [Name; 4] = [
    core_decls::grant::powers::REMOVE,
    core_decls::grant::powers::INVITE,
    core_decls::grant::powers::ASSIGN_ROLE,
    core_decls::grant::powers::BILLING,
];

/// Whether `power` is the ordinary power a held core write is asked for under: no act power (`x.power.y`), no power of
/// a pack's verb. Such an ask is reserved by its frozen call, not by the power alone.
pub fn is_power_of_a_held_core_write(power: &Name) -> bool {
    POWERS_SHARED_BY_HELD_WRITES.contains(power)
        || matches!(
            core_write_policy(power),
            Some(
                CoreWritePolicy::RunsAsRequester { .. }
                    | CoreWritePolicy::CommittedByOwner
                    | CoreWritePolicy::SettingWrite
            )
        )
}

/// Whether a missing-power ask about `verb` may be answered Always allow. A pack's verb and an act power keep the offer;
/// a core write offers it only where [`core_write_policy`] says so, so no root-custody act, no Owner-signed act and no
/// once-only act ever turns into a standing Grant.
pub fn may_approve_always(verb: &Name) -> bool {
    match core_write_policy(verb) {
        None | Some(CoreWritePolicy::ActPower | CoreWritePolicy::SettingWrite) => true,
        Some(CoreWritePolicy::RunsAsRequester { always, .. }) => always,
        Some(CoreWritePolicy::CommittedByOwner | CoreWritePolicy::NeverHeld(_)) => false,
    }
}

/// Whether `checkin.request_opening` may name `key` as a standing power beside the registered act powers: a write of
/// the core, asked for by the power that is its own name, that [`may_approve_always`] lets an Owner give for good.
pub fn is_standing_core_power(read: &crate::types::ReadState, key: &Name) -> bool {
    let asked_for = matches!(
        core_write_policy(key),
        Some(CoreWritePolicy::RunsAsRequester { .. } | CoreWritePolicy::SettingWrite)
    );
    asked_for
        && may_approve_always(key)
        && read
            .verbs
            .get(key)
            .is_some_and(|row| row.owner == core_pack::CORE && row.entry.decl.power == *key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn each_core_write_stands_in_the_table_once() {
        let names: BTreeSet<&str> = CORE_WRITE_POLICIES.iter().map(|(n, _)| *n).collect();
        assert_eq!(names.len(), CORE_WRITE_POLICIES.len());
    }

    #[test]
    fn no_root_custody_act_is_held_or_always_allowed() {
        for verb in [
            "vault.erase",
            "vault.delete",
            "vault.hand_root_on",
            "grant.make_owner",
            "people.set_recovery_root",
            "people.start_way_back",
            "people.cancel_way_back",
            "replica.export_with_secrets",
            "replica.hand_over_home",
        ] {
            let verb = Name::parse(verb).unwrap();
            assert!(
                matches!(
                    core_write_policy(&verb),
                    Some(CoreWritePolicy::NeverHeld(_))
                ),
                "{verb}"
            );
            assert!(!may_approve_always(&verb), "{verb}");
            assert!(is_power_of_root_custody(&verb), "{verb}");
        }
    }
}
