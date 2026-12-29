//! The rooting commit (step 2, 4.5 starts A and B; step 3, 1.4 "made, not rooted -> root it":
//! "One commit: the first signed act, whose fingerprint is the vault's id; the first person bound
//! to that key and the first way back in; this machine's profile; the default Grants and the
//! Settings that travel, as signed acts, for the rows it holds. The Gate folds them in the same
//! commit"). The same function roots a vault of start C later, over the rows it holds.
//!
//! The acts, in the order G4's fold needs them, each signed by the key that roots the vault, each
//! the child of the one before:
//! 1. Vault's first act (`core_vault::start::start_a` / `start_b`);
//! 2. People's admissions of the persons the rows hold (`core_people::start::root_self_hosted` /
//!    `root_hosted`, first part);
//! 3. Grant's first Grants (`core_grant::fold::FirstGrants`): before the enrolment, because
//!    People's rule for it is handed "the first person is an Owner", which only these make true;
//!    with one line beside the build's defaults: this machine's Grant to hold the whole vault (the
//!    power `machine.hold`, as pairing gives a later machine);
//! 4. start A only: the owner key's enrolment, bound in the same write, and the first recovery
//!    root (People's list, second part);
//! 5. this machine's profile (`core_machine::pairing::first_machine_draft`);
//! 6. Setting's moves of the marks held as rows (`core_setting::rooting_mark_moves`), then its batch act for the rows that
//!    travel (`core_setting::rooting_payload`), with this
//!    machine's residence level: a full copy (it is the home, and the only copy);
//!
//! then, in the same commit, the views the fold step gives for them, the root's seal of every
//! project whose history was unsigned (both starts; Project's notes), and the Gate's local row with
//! this machine's id. The acts go through the commit door (`CommitPlan::acts`), which folds them
//! as one run; the rooting folds them once before, for the seals, which are made on the views.

use super::first_commit::{default_grants, default_grants_digest};
use super::overlay::Overlay;
use super::{LocalRow, OpenExtra, RecoveryRoot, Start, VERB_ROOTING, local_batch, plan_of, read_local, words};
use crate::fold::{FoldOutcome, fold_run};
use crate::types::{Origin, Receipt, ReceiptEnd, Times};
use crate::{CallId, Gate, commit};
use core_decls::grant::Holder;
use core_grant::fold::{DefaultLine, FirstGrants, act_kinds as grant_kinds, payload as grant_payload};
use core_machine::{KEY_RESIDENCE, MachineClass, MachineId, ResidenceLevel};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_project::ProjectId;
use core_base::register::{Name, Refusal};
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_setting::{SettingPlace, SlotWrite};
use core_rows::store::{Batch, View};
use core_vault::{ActBody, SignedAct};
use std::collections::BTreeSet;

/// Who roots the vault.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Root {
    OwnersKey,
    OurHost,
}

fn no_key(what: &str) -> Refusal {
    Refusal::new(crate::words::NO_KEY_HERE, format!("the keystore does not hold {what}"))
}

fn public_of(keystore: &Keystore, key: &KeyHandle, what: &str) -> Result<PublicKey, Refusal> {
    keystore.public(key).ok_or_else(|| no_key(what))
}

pub(super) fn root(gate: &mut Gate, start: Start, times: Times, extra: &OpenExtra) -> Result<Receipt, Refusal> {
    let root = match start {
        Start::OwnersKey => Root::OwnersKey,
        Start::HostedFor { .. } => Root::OurHost,
        Start::NoRootYet | Start::Joining => {
            return Err(Refusal::new(words::START_ROOTS_NOTHING, "only start A (the owner's key) or start B (our host) roots a vault"));
        }
    };
    let read = gate.read_state(times);
    let view = &read.snapshot;
    if read.folded.rooted || core_vault::log::identity(view).is_some() {
        return Err(Refusal::new(words::ALREADY_ROOTED, "this vault has an authority root already"));
    }
    let Some(local) = read_local(view) else {
        return Err(Refusal::new(words::NO_FIRST_PERSON, "this copy joins a vault made elsewhere; it makes no first signed act"));
    };
    // People's rows serve only to draft the rooting; its acts fold into empty parts (People's notes).
    let rows = core_people::person::part_from_rows(view);
    let first = rows
        .first_person()
        .ok_or_else(|| Refusal::new(words::NO_FIRST_PERSON, "the store holds no first person to root the vault for"))?;

    // The keys: our host's may be handed in (start B), the recovery root may be one the keystore
    // already holds (start A); the rest are made in the keystore handed in.
    // TRIAL[gate-g6-9]: when no host key is handed in, start B's "our host's key" is made in the keystore handed in, which on our host is the host's own.
    // TRIAL[gate-g6-10]: when no recovery root is handed in, it is made in the same keystore as the owner's key: a way back on the same disk as the key it recovers.
    let ks = &mut gate.keystore;
    let root_key = match (root, extra.host_key) {
        (Root::OurHost, Some(k)) if ks.holds(&k) => k,
        (Root::OurHost, Some(_)) => return Err(no_key("the host key handed in")),
        _ => ks.generate(),
    };
    // Card T26: the machine keeps the signing key it made before its first commit. Where the store names no such
    // key, or the keystore here does not hold the key it names, one is made here and its row is written in the
    // rooting's commit, so the row always names the key of this machine's profile.
    let kept = super::read_machine_key(view).map(|key| KeyHandle(key.id())).filter(|key| ks.holds(key));
    let machine_key_made_here = kept.is_none();
    let machine_key = kept.unwrap_or_else(|| ks.generate());
    // The recovery root is two real keys (card T24): the authority key, which the recovery box also holds, and
    // the kit's second key. Both are keys of the keystore: made here, or the printed kit's, put there before.
    let recovery_keys = match (root, extra.recovery_root) {
        (Root::OwnersKey, RecoveryRoot::MadeHere) => Some((ks.generate(), ks.generate())),
        (Root::OwnersKey, RecoveryRoot::Held { root, second }) if ks.holds(&root) && ks.holds(&second) => Some((root, second)),
        (Root::OwnersKey, RecoveryRoot::Held { .. }) => return Err(no_key("the recovery root handed in")),
        (Root::OurHost, _) => None,
    };
    let ks = &gate.keystore;
    let root_pub = public_of(ks, &root_key, "the key that roots the vault")?;
    let machine_pub = public_of(ks, &machine_key, "the key just made for this machine")?;
    let machine = MachineId::of_key(&machine_pub);

    // 1. Vault's first act: the vault's id is its fingerprint (VA-1: the nonce makes two vaults of
    // one key two vaults).
    let nonce = extra.fresh.draw(b"first act");
    let chain = match root {
        Root::OwnersKey => core_vault::start::start_a(ks, &root_key, nonce, times.authority)?,
        Root::OurHost => core_vault::start::start_b(ks, &root_key, nonce, times.authority)?,
    };
    let vault = chain.vault();

    // 2 and 4. People's acts: the admissions, then (start A) the enrolment and the recovery root.
    let admissions = core_people::person::rooting_admissions(&rows).len();
    let mut people = match (root, recovery_keys) {
        (Root::OwnersKey, Some((recovery, second))) => {
            let recovery_pub = public_of(ks, &recovery, "the recovery root")?;
            let second_pub = public_of(ks, &second, "the recovery root's second key")?;
            let message = possession_message(Some(vault), first, recovery_pub, KeyClass::RecoveryRoot);
            let possession = ks.sign(&recovery, PURPOSE_KEY_POSSESSION, &message).ok_or_else(|| no_key("the recovery root"))?;
            core_people::start::root_self_hosted_with_kit(&rows, root_pub, recovery_pub, second_pub, possession)?
        }
        _ => core_people::start::root_hosted(&rows)?,
    };
    // TRIAL[gate-g6-11]: People's `root_self_hosted` gives the enrolment right after the admissions, but its rule needs "the first person is an Owner", which only Grant's first Grants make true; the Gate puts Grant's act between People's two parts.
    let people_after = people.split_off(admissions);

    // 3. Grant's first Grants: the build's default lines the first commit's rows were made from,
    // and this machine's Grant to hold the vault. Without it the first machine carries nothing and
    // every row it sends a peer is refused (NOTES-G7-RECEIVE, "What a two-machine test needed").
    // "Whatever is 'on by default' is a line of the vault-creation batch" (ARCH-0093 1.5).
    // TRIAL[gate-g6-12]: Grant's batch act names the first commit's Grants only (`FirstGrants`); Grants given on the one machine since (start C) have no signed form at the rooting and stay rows the fold does not hold.
    // TRIAL[gate-j3-2]: step 2's rooting does not name the first machine's own Grant; built as a default line of the first Grants (a give signed by our host's key is refused by Grant in start B, `grant.signer_unknown`); the build table's digest covers the build's lines only.
    let mut lines = default_grants();
    let build_table = default_grants_digest(&lines);
    let mut hold = core_machine::pairing::pairing_give(machine, core_grant::Reach::Vault, None);
    // Card T23: on our host the machine at the vault's root signs people in, from the rooting on. On a
    // vault rooted by the Owner's key no machine holds that power: nothing changes on a person's own machines.
    if root == Root::OurHost {
        hold.powers.insert(core_decls::grant::powers::SIGN_PEOPLE_IN);
    }
    lines.push(DefaultLine { holder: hold.holder, role: None, powers: hold.powers, reach: hold.reach });
    let grants = grant_payload(&FirstGrants { first_person: first, defaults: lines, build_table });

    // 5. This machine's profile; on our host the machine is a hosted one.
    let class = match root {
        Root::OwnersKey => MachineClass::Yours,
        Root::OurHost => MachineClass::Hosted,
    };
    let profile = core_machine::pairing::first_machine_draft(ks, &machine_key, vault, first, class)
        .ok_or_else(|| no_key("this machine's key"))?;

    // 6. Setting's batch act for the rows that travel, with this machine's residence level. At the
    // default level ("shallow") a peer is sent no content (gate-g7r-11), and the first machine is
    // the home, which only a full copy can be (RP-8).
    let mut settings = core_setting::rooting_payload(view, &read.tables.keys);
    // Preserve standing historical `owner_open` Setting rows from unrooted vaults whose keys
    // were retired in this build (unless closed/taken back before rooting).
    for desc in &crate::fold::old_powers::active_descriptors_for(&read.folded, &read.tables) {
        let Some(key) = desc.legacy_key() else {
            continue;
        };
        if read.tables.keys.get(key).is_some()
            || settings
                .writes
                .iter()
                .any(|w| w.key == *key && w.place == SettingPlace::Vault)
            || read.folded.grant.is_legacy_opening_closed_for_key(key)
        {
            continue;
        }
        let row_key = core_setting::value_row_key(key, &SettingPlace::Vault);
        if let Some(row) = view.get(&row_key)
            && let Some(vr) = row.read::<core_setting::ValueRow>()
            && vr.key == *key
            && vr.place == SettingPlace::Vault
            && vr.standing == core_decls::setting::SlotStanding::Settled
            && matches!(
                vr.value,
                core_setting::RowValue::Set(core_decls::setting::Value::Bool(true))
            )
        {
            settings.writes.push(SlotWrite::set(
                key.clone(),
                SettingPlace::Vault,
                &core_decls::setting::Value::Bool(true),
                Vec::new(),
            ));
        }
    }
    // A legacy `owner_open` opening already closed/consumed on one machine must never spring back
    // when the vault is rooted later.
    settings.writes.retain(|w| !read.folded.grant.is_legacy_opening_closed_for_key(&w.key));
    settings.writes.push(SlotWrite::set(KEY_RESIDENCE, SettingPlace::Machine(machine.0), &ResidenceLevel::FullCopy.value(), Vec::new()));

    let mut drafts: Vec<(Name, Vec<u8>)> = people.into_iter().map(|d| (d.kind, d.payload)).collect();
    drafts.push((grant_kinds::FIRST_GRANTS, grants));
    drafts.extend(people_after.into_iter().map(|d| (d.kind, d.payload)));
    drafts.push((profile.kind, profile.payload));
    // The marks this vault holds as rows, each as the Owner's signed move, before the batch of values: the batch's writes
    // of a risky key are then judged against the mark they were made under, and the rooting changes no mark.
    drafts.extend(core_setting::rooting_mark_moves(view, &read.tables.keys).into_iter().map(|m| (core_setting::ACT_MOVE_MARK, m.encode())));
    // The batch act is never empty now (the residence is in it): TRIAL[gate-g6-15] no longer bites.
    drafts.push((core_setting::ACT_BATCH, settings.encode()));
    // Carry any start-C row-only RolePowerChange cells forward into the rooted log.
    for row in read.folded.grant.role_power_rows() {
        if let Ok(change) = core_grant::RolePowerChange::new(
            row.cell.role,
            row.cell.power,
            row.cell.reach,
            row.member,
            Vec::new(),
        ) {
            drafts.push((grant_kinds::ROLE_POWER_CHANGE, grant_payload(&change)));
        }
    }

    // The chain: each act the child of the one before, the signer's number the next one.
    // TRIAL[gate-g6-13]: Vault's `Chain::sign_next` encodes a payload it is handed, and every other notion hands its draft already encoded; the Gate frames the chain's bodies itself.
    let mut acts: Vec<SignedAct> = vec![chain.first().clone()];
    for (kind, payload) in drafts {
        let parent = acts.last().expect("the chain starts with the first act").id();
        let body = ActBody {
            vault: Some(vault),
            kind,
            payload,
            signer: root_pub,
            seq: acts.len() as u64 + 1,
            parents: vec![parent],
            at: times.authority,
            actor: None,
        };
        acts.push(SignedAct::sign(body, ks, &root_key).ok_or_else(|| no_key("the root's key"))?);
    }

    // The fold, once before the commit: the seals below are made on the views it gives, and a
    // rooting that does not count whole ends here with open's own word. The commit door folds the
    // same acts again, as one run, in the rooting's one commit (gate-g6-14 mended).
    let steps = gate.with_mldsa87(|| fold_run(&read, &acts))?;
    for (step, act) in steps.iter().zip(&acts) {
        if step.outcome != FoldOutcome::Counted {
            let word = commit::verdict_word(step).map_or_else(|| format!("{:?}", step.outcome), |w| w.to_string());
            return Err(Refusal::new(
                words::ROOTING_NOT_COUNTED,
                format!("the rooting's act {} did not count ({word}); nothing is written", act.body.kind),
            ));
        }
    }
    let after = steps.last().map(|s| s.next.clone()).expect("the rooting folds at least its first act");

    // TRIAL[secret-3]: a key from `generate` is on disk before a row names it.
    if !gate.keystore.is_saved() {
        gate.keystore.save()?;
    }

    // The fold's rows laid over the view; what the rooting adds is made on them.
    let mut laid = Overlay::new(view);
    for s in steps {
        laid.take_in(s.batch);
    }
    let mut batch = Batch::new();

    // Project's share (Project's notes, TRIAL[project-2]): from the rooting on, an unsigned
    // revision counts for nothing, so the fold's views leave the root project with no state in
    // force; the key that roots the vault seals every project whose history was unsigned, in the
    // same commit, for the first Owner. In start A that key is the Owner's own. In start B it is
    // our host's, which speaks for no person: Project counts its seal by People's first admission
    // (the act of this same chain that admitted the first person, and the key that signed it).
    {
        let handed = core_project::Handed::new(&after.people, after.owners().iter().copied(), true).with_rooting(after.rooting(), after.people.first_admission());
        let mut projects: BTreeSet<ProjectId> = core_project::read::links(&laid).into_keys().collect();
        projects.extend(core_project::read::root_project(&laid));
        for project in projects {
            let body = core_project::moves::draft_seal(&laid, project, times.recording, &handed)?;
            let signed = core_project::SignedRevision::sign(body, first, &gate.keystore, &root_key)
                .ok_or_else(|| no_key("the root's key"))?;
            let b = core_project::moves::seal(&laid, &signed, &handed)?;
            batch = batch.and(laid.take_in(b));
        }
    }

    // VA-12: from the rooting on every part is the log's. The first commit's Grant rows were the
    // state of the one machine; the fold's views replace them, and a row of a Grant the fold does
    // not hold goes (Grant's `rewrite_rows` writes the part's rows and never deletes).
    // TRIAL[gate-j3-7]: G6's rooting left the first commit's Owner Grant row beside the fold's views (a Grant no machine's fold holds, sent to every peer); the rooting deletes the rows of Grants the fold does not hold.
    for (k, row) in laid.scan(&core_grant::rows::TABLE_GRANT, b"") {
        if !core_grant::rows::is_wanted_grant_key(&after.grant, &k) {
            let key = core_rows::store::RowKey::new(core_grant::rows::TABLE_GRANT, k);
            let b = Batch::new().expect(key.clone(), core_rows::store::Expected::Version(row.version())).delete(key);
            batch = batch.and(laid.take_in(b));
        }
    }

    let b = local_batch(&laid, &LocalRow { machine: Some(machine.0), ..local });
    batch = batch.and(laid.take_in(b));
    if machine_key_made_here {
        let b = super::machine_key_batch(&laid, &machine_pub);
        batch = batch.and(laid.take_in(b));
    }
    let call = CallId::of(&[b"rooting", &vault.0.to_stored()]);
    let mut plan = plan_of(call, VERB_ROOTING, Holder::person(first), Origin::Rooting, ReceiptEnd::Applied, batch);
    plan.acts = acts;

    // The rows of the rooting are stamped by this machine, which the rooting gives a profile.
    let before = gate.machine;
    gate.machine = machine.0;
    let done = match commit::commit_at(gate, plan, times) {
        Ok(done) => done,
        Err(refusal) => {
            gate.machine = before;
            return Err(refusal);
        }
    };
    // The door moved the folded state with the commit; the copy and the key are this machine's.
    gate.copy = core_replica::copies::copy_state(&gate.store.snapshot());
    gate.signing_key = Some(root_key);
    gate.refresh_read_handle();
    Ok(done.receipt)
}
