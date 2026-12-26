//! Proving a made resident over its own proved reads and a protected reference.

use core_gate::core_body::part_b::grant::Shown;
use core_gate::core_body::part_b::vault::VaultSeen;
use core_gate::types::{CallId, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::people::PersonId;
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::rows::scope::{Place, Relation};
use core_pack_api::{AdmitOfActArgs, ContentHash, GrantAsked};
use host_node::door::{self, OwnKey};
use pack_agent_definitions::forms::{
    DefinitionSeen, DefinitionWithEntries, DialValue, GetArgs, MadeAs, MadeFromArgs, MadeSeen,
    SeatOf, SeatOfArgs, VersionRef,
};
use pack_agent_definitions::{
    DEFAULT_SEAT, admitted_agent_id, agent_name, powers as adef_powers, verbs, version_key,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;

const OWN_KEY_PROVED: &str = "proved by a key of their own";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub vault: Id,
    pub place: Place,
    pub person: PersonId,
    pub definition: Id,
    pub version: u32,
    pub digest: ContentHash,
    pub max_powers: BTreeSet<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proved {
    pub person: PersonId,
    pub instructions: String,
    pub models: Vec<String>,
    /// The powers its definition names and its standing Grants at the place give it, both.
    pub powers: BTreeSet<Name>,
    /// The verbs its definition names, whether a Grant gives them or not.
    pub named: BTreeSet<Name>,
    pub line: Line,
}

/// What one reply of a resident is, as its definition turns three dials. Each has two words, and the first of them is
/// what a definition says that leaves the dial alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub act: Act,
    pub reply: Reply,
    pub language: Language,
}

/// `loop.act`: whether a reply is a program, or picks one action of the harness's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Program,
    OneActionAStep,
}

/// `loop.act.reply`: whether the program is the whole reply, or what stands in its one fence pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Bare,
    OneFencedBlock,
}

/// `loop.act.language`: what the program is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    TypeScript,
    JavaScript,
}

impl Line {
    pub(crate) fn of(dials: &[DialValue]) -> Result<Line, String> {
        Ok(Line {
            act: turned(
                dials,
                Name::new("loop.act"),
                [
                    ("program", Act::Program),
                    ("one_action_a_step", Act::OneActionAStep),
                ],
            )?,
            reply: turned(
                dials,
                Name::new("loop.act.reply"),
                [
                    ("bare", Reply::Bare),
                    ("one_fenced_block", Reply::OneFencedBlock),
                ],
            )?,
            language: turned(
                dials,
                Name::new("loop.act.language"),
                [
                    ("typescript", Language::TypeScript),
                    ("javascript", Language::JavaScript),
                ],
            )?,
        })
    }
}

/// What the dial `key` is turned to, of its two words.
fn turned<T: Copy>(dials: &[DialValue], key: Name, words: [(&str, T); 2]) -> Result<T, String> {
    let mut turned = dials.iter().filter(|dial| dial.key == key);
    let Some(dial) = turned.next() else {
        return Ok(words[0].1);
    };
    if turned.next().is_some() {
        return Err(format!("definition turns the dial {key} twice"));
    }
    let Setting::Text(said) = &dial.value else {
        return Err(format!("definition turns the dial {key} to no text"));
    };
    let meant = words.iter().find(|(word, _)| word == said);
    meant.map(|(_, means)| *means).ok_or_else(|| {
        let [(one, _), (other, _)] = words;
        format!("definition turns the dial {key} to neither {one} nor {other}")
    })
}

/// Whether proving a resident failed because no answer came from the door (`Lost`) or because
/// the vault answered and refused / showed a changed resident (`Refused`).
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProveError {
    Lost(String),
    Refused(String),
}

impl ProveError {
    pub fn into_string(self) -> String {
        match self {
            ProveError::Lost(s) | ProveError::Refused(s) => s,
        }
    }
}

pub fn prove(door: &Path, key: &OwnKey, reference: &Reference) -> Result<Proved, String> {
    prove_at_door(door, key, reference).map_err(ProveError::into_string)
}

#[allow(dead_code)]
pub fn prove_at_door(
    door: &Path,
    key: &OwnKey,
    reference: &Reference,
) -> Result<Proved, ProveError> {
    check_reference(reference).map_err(ProveError::Refused)?;
    let mut machine = None;
    let mut used_grants = BTreeSet::new();

    let vault_seen: VaultSeen = proved_read(
        door,
        key,
        reference,
        &mut machine,
        "vault.read",
        &(),
        &mut used_grants,
    )?;
    check_vault_seen(&vault_seen, reference.vault).map_err(ProveError::Refused)?;

    let me: PersonId = proved_read(
        door,
        key,
        reference,
        &mut machine,
        "people.read_own",
        &(),
        &mut used_grants,
    )?;
    if me != reference.person {
        return Err(ProveError::Refused(
            "proving key does not speak for reference person".into(),
        ));
    }

    let seat_args = SeatOfArgs { agent: me.0 };
    let seat: SeatOf = proved_read(
        door,
        key,
        reference,
        &mut machine,
        verbs::SEAT_OF.as_str(),
        &seat_args,
        &mut used_grants,
    )?;
    check_seat(&seat, reference).map_err(ProveError::Refused)?;

    let get_args = GetArgs {
        definition: reference.definition,
        version: Some(reference.version),
    };
    let seen: DefinitionSeen<DefinitionWithEntries> = proved_read(
        door,
        key,
        reference,
        &mut machine,
        verbs::GET.as_str(),
        &get_args,
        &mut used_grants,
    )?;
    check_definition(&seen, reference).map_err(ProveError::Refused)?;

    let made_args = MadeFromArgs {
        definition: reference.definition,
    };
    let made: Vec<MadeSeen> = proved_read(
        door,
        key,
        reference,
        &mut machine,
        verbs::MADE_FROM.as_str(),
        &made_args,
        &mut used_grants,
    )?;
    check_made_from(&made, reference).map_err(ProveError::Refused)?;

    let shown: Shown = proved_read(
        door,
        key,
        reference,
        &mut machine,
        "grant.show",
        &(),
        &mut used_grants,
    )?;
    let mut powers =
        check_live_grants(&shown, reference, &used_grants).map_err(ProveError::Refused)?;

    let (fields, _) = seen.fields.into_parts();
    let line = Line::of(&fields.dials).map_err(ProveError::Refused)?;
    powers.retain(|power| fields.bound.verbs.contains(power));
    Ok(Proved {
        person: me,
        instructions: fields.instructions,
        models: fields.models,
        powers,
        named: fields.bound.verbs.into_iter().collect(),
        line,
    })
}

fn check_reference(reference: &Reference) -> Result<(), String> {
    if reference.version == 0 {
        return Err("reference version must be at least 1".into());
    }
    if reference.max_powers.is_empty() {
        return Err("reference max_powers must not be empty".into());
    }
    let asked = AdmitOfActArgs {
        agent: agent_name(&reference.definition),
        digest: reference.digest,
        label: String::new(),
        grant: GrantAsked::default(),
    };
    if admitted_agent_id(&asked) != reference.person {
        return Err("reference person is not the admitted agent of definition and digest".into());
    }
    Ok(())
}

fn check_vault_seen(seen: &VaultSeen, expected_vault: Id) -> Result<(), String> {
    if !seen.rooted {
        return Err("proved vault.read says vault is not rooted".into());
    }
    if seen.vault.map(|v| v.0) != Some(expected_vault) {
        return Err("proved vault.read does not match reference vault".into());
    }
    if !matches!(
        format!("{:?}", seen.state).as_str(),
        "Rooted" | "RootedNoOwnerKey"
    ) {
        return Err(format!("vault state {:?} is not rooted", seen.state));
    }
    Ok(())
}

fn proof_for_read(
    door: &Path,
    key: &OwnKey,
    call_name: &str,
    verb: &str,
) -> Result<Value, ProveError> {
    let mut proofs = door::proofs_as(door, key, &[call_name.to_string()])
        .map_err(|e| ProveError::Lost(format!("{verb}: caller proof failed: {e}")))?;
    if proofs.len() != 1 {
        return Err(ProveError::Refused(format!(
            "{verb}: expected 1 caller proof, got {}",
            proofs.len()
        )));
    }
    let proof = proofs.remove(0);
    if proof.get("second").is_some_and(|v| !v.is_null()) {
        return Err(ProveError::Refused(format!(
            "{verb}: recovery kit is not a resident own key"
        )));
    }
    let expected_key = serde_json::to_value(key.public())
        .map_err(|e| ProveError::Refused(format!("{verb}: public key failed to encode: {e}")))?;
    if proof.get("key") != Some(&expected_key) {
        return Err(ProveError::Refused(format!("{verb}: proof key mismatch")));
    }
    Ok(proof)
}

fn proved_read<A: Serialize, O: for<'de> Deserialize<'de>>(
    door: &Path,
    key: &OwnKey,
    reference: &Reference,
    machine: &mut Option<Id>,
    verb: &str,
    args: &A,
    used_grants: &mut BTreeSet<Id>,
) -> Result<O, ProveError> {
    let call_name = door::fresh_name();
    let expected_call = CallId::of(&[call_name.as_bytes()]);
    let proof = proof_for_read(door, key, &call_name, verb)?;
    let bytes = postcard::to_allocvec(args)
        .map_err(|e| ProveError::Refused(format!("{verb}: args failed to encode: {e}")))?;
    let params = json!({
        "call": call_name,
        "as": proof,
        "verb": verb,
        "args_raw": hex::encode(&bytes),
        "place": reference.place,
    });
    let reply = door::ask(door, "call", &params)
        .map_err(|e| ProveError::Lost(format!("{verb}: door call failed: {e}")))?;
    if let Some(error) = reply.get("error") {
        return Err(ProveError::Refused(format!("{verb}: refused: {error}")));
    }
    let result = reply
        .get("result")
        .ok_or_else(|| ProveError::Refused(format!("{verb}: missing result")))?;
    if result.get("answer").and_then(Value::as_str) != Some("done") {
        return Err(ProveError::Refused(format!(
            "{verb}: call did not finish done: {result}"
        )));
    }
    let under = check_receipt(result, verb, expected_call, machine, reference)
        .map_err(ProveError::Refused)?;
    used_grants.extend(under);
    decode_raw(result, verb).map_err(ProveError::Refused)
}

fn check_receipt(
    result: &Value,
    verb: &str,
    expected_call: CallId,
    machine: &mut Option<Id>,
    reference: &Reference,
) -> Result<Vec<Id>, String> {
    let raw = result
        .get("receipt")
        .ok_or_else(|| format!("{verb}: missing receipt"))?;
    let receipt: Receipt = serde_json::from_value(raw.clone())
        .map_err(|e| format!("{verb}: receipt unreadable: {e}"))?;
    let expected_machine = *machine.get_or_insert(receipt.machine);
    let expected = Holder::person(reference.person);
    let identity_ok = receipt.call == expected_call
        && receipt.verb.as_str() == verb
        && receipt.actor == expected
        && receipt.for_whom == expected
        && receipt.place == reference.place
        && receipt.machine == expected_machine;
    let under_ok = if verb == "people.read_own" {
        receipt.under.is_empty()
    } else {
        !receipt.under.is_empty()
    };
    let read_ok = receipt.end == ReceiptEnd::Applied
        && receipt.acts.is_empty()
        && receipt.changed.is_empty()
        && receipt.outer.is_none()
        && receipt.proved.as_deref() == Some(OWN_KEY_PROVED)
        && under_ok;
    if !identity_ok || !read_ok {
        return Err(format!("{verb}: receipt does not match proved read"));
    }
    Ok(receipt.under)
}

fn decode_raw<T: for<'de> Deserialize<'de>>(result: &Value, verb: &str) -> Result<T, String> {
    let raw = result
        .get("output_raw")
        .and_then(Value::as_str)
        .and_then(hex::decode_vec_any_case)
        .ok_or_else(|| format!("{verb}: missing or invalid output_raw"))?;
    let (value, rest) = postcard::take_from_bytes(&raw)
        .map_err(|e| format!("{verb}: output_raw failed to decode: {e}"))?;
    if !rest.is_empty() {
        return Err(format!("{verb}: output_raw had trailing bytes"));
    }
    Ok(value)
}

fn check_seat(seat: &SeatOf, reference: &Reference) -> Result<(), String> {
    if seat.definition != reference.definition || seat.version != reference.version {
        return Err("seat_of does not match reference definition and version".into());
    }
    if !seat.on || seat.retired {
        return Err("resident definition is off or retired".into());
    }
    if seat.seat != DEFAULT_SEAT {
        return Err(format!(
            "resident effective seat is {}, expected {DEFAULT_SEAT}",
            seat.seat
        ));
    }
    Ok(())
}

fn check_definition(
    seen: &DefinitionSeen<DefinitionWithEntries>,
    reference: &Reference,
) -> Result<(), String> {
    let expected_ref = VersionRef {
        definition: reference.definition,
        version: reference.version,
    };
    if seen.place != reference.place {
        return Err("definition place does not match reference place".into());
    }
    if seen.made != expected_ref || seen.newest != reference.version {
        return Err("definition version is not the admitted newest version".into());
    }
    if seen.version_id.to_stored().as_slice() != version_key(&expected_ref).key.as_slice() {
        return Err("definition version_id does not match reference version".into());
    }
    if !seen.on || seen.retired {
        return Err("definition is no longer on".into());
    }
    if seen
        .fields
        .seat
        .as_ref()
        .is_some_and(|s| s != &DEFAULT_SEAT)
    {
        return Err("definition names a non-loop seat".into());
    }
    check_digest_and_capabilities(&seen.fields, reference)
}

fn check_digest_and_capabilities(
    fields: &DefinitionWithEntries,
    reference: &Reference,
) -> Result<(), String> {
    let encoded = postcard::to_allocvec(fields)
        .map_err(|e| format!("definition fields failed to encode: {e}"))?;
    if ContentHash::of(&encoded) != reference.digest {
        return Err("definition digest does not match reference".into());
    }
    // A program calls a connector's tools by their own verbs, and the Gate and the connector judge each call. The
    // harness's menu has no act for one.
    let line = Line::of(&fields.dials)?;
    if line.act == Act::OneActionAStep && !fields.connectors.is_empty() {
        return Err("definition names unserved connectors".into());
    }
    if !fields.bound.places.is_empty() || fields.bound.propose_only {
        return Err("definition bound is not admissible".into());
    }
    if fields.bound.verbs.is_empty() {
        return Err("definition bound names no powers".into());
    }
    Ok(())
}

fn check_made_from(made: &[MadeSeen], reference: &Reference) -> Result<(), String> {
    let expected_ref = VersionRef {
        definition: reference.definition,
        version: reference.version,
    };
    let mut matched = made.iter().filter(|m| m.made == reference.person.0);
    let Some(entry) = matched.next() else {
        return Err("definition made_from does not name reference person".into());
    };
    if matched.next().is_some() {
        return Err("definition made_from has duplicate entries for reference person".into());
    }
    if entry.from != expected_ref || entry.made_as != MadeAs::Resident {
        return Err("reference person is not a resident made from reference version".into());
    }
    Ok(())
}

/// The powers the standing Grants give at the place itself.
fn check_live_grants(
    shown: &Shown,
    reference: &Reference,
    used_grants: &BTreeSet<Id>,
) -> Result<BTreeSet<Name>, String> {
    let holder = Holder::person(reference.person);
    let mut valid_p_grants = BTreeSet::new();
    let mut p_powers = BTreeSet::new();
    for (grant, state) in &shown.grants {
        if grant.holder != holder || format!("{state:?}") != "Standing" {
            continue;
        }
        let place = check_grant_reach(grant.role.as_ref(), grant.reach, reference)?;
        let effective = effective_grant_powers(
            &grant.powers,
            place,
            grant.narrowings.iter().map(|n| (n.at, &n.removes)),
        );
        if effective.is_empty() {
            continue;
        }
        if let Some(extra) = effective.difference(&reference.max_powers).next() {
            return Err(format!("live grant power {extra} exceeds max_powers"));
        }
        if place == reference.place {
            valid_p_grants.insert(grant.id.0);
            p_powers.extend(effective);
        }
    }
    check_required_p_grants(&valid_p_grants, &p_powers, used_grants)?;
    Ok(p_powers)
}

fn check_grant_reach(
    role: Option<&Name>,
    reach: Reach,
    reference: &Reference,
) -> Result<Place, String> {
    if role.is_some() {
        return Err("resident must not hold a role grant".into());
    }
    let place = match reach {
        Reach::Vault => return Err("resident still holds a vault-wide grant".into()),
        Reach::At(place) => place,
    };
    if place.relation(&reference.place) == Relation::Contains {
        return Err("resident holds a grant wider than reference place".into());
    }
    Ok(place)
}

fn effective_grant_powers<'a>(
    powers: &BTreeSet<Name>,
    place: Place,
    removed: impl Iterator<Item = (Reach, &'a BTreeSet<Name>)>,
) -> BTreeSet<Name> {
    let mut effective = powers.clone();
    for (at, removes) in removed {
        let covers = match at {
            Reach::Vault => true,
            Reach::At(narrow_place) => place.is_inside(&narrow_place),
        };
        if covers {
            for power in removes {
                effective.remove(power);
            }
        }
    }
    effective
}

fn check_required_p_grants(
    valid_p_grants: &BTreeSet<Id>,
    p_powers: &BTreeSet<Name>,
    used_grants: &BTreeSet<Id>,
) -> Result<(), String> {
    if valid_p_grants.is_empty() {
        return Err("resident holds no standing grant at reference place".into());
    }
    for required in [powers::READ, adef_powers::SEAT_OF, adef_powers::READ] {
        if !p_powers.contains(&required) {
            return Err(format!(
                "resident lacks standing grant for {required} at reference place"
            ));
        }
    }
    if used_grants.iter().any(|id| !valid_p_grants.contains(id)) {
        return Err("proved read ran under a grant outside reference place".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use serde_json::json;

    fn grant(id: &Id, person: &Id, reach: Value, powers: &[&str]) -> Value {
        json!({
            "id": serde_json::to_value(id).unwrap(),
            "holder": {"kind": "Person", "id": serde_json::to_value(person).unwrap()},
            "role": null,
            "powers": powers,
            "reach": reach,
            "giver": "Root",
            "parent": null,
            "kind": "Ordinary",
            "line_maxima": {},
            "narrowings": []
        })
    }

    // A resident still holding vault-wide reach beside its at-place grant must not be proved.
    #[test]
    fn a_resident_still_holding_a_vault_wide_grant_is_not_proved_over_its_grants() {
        let person = Id::of(Purpose::new("host.tests.resident_grants"), &[b"person"]);
        let place = Place::whole_world(Id::of(
            Purpose::new("host.tests.resident_grants"),
            &[b"world"],
        ));
        let required = ["memory.read", "agentdef.seat_of", "agentdef.get"];
        let reference = Reference {
            vault: Id::of(Purpose::new("host.tests.resident_grants"), &[b"vault"]),
            place,
            person: PersonId(person),
            definition: Id::of(Purpose::new("host.tests.resident_grants"), &[b"definition"]),
            version: 1,
            digest: ContentHash::of(b"digest"),
            max_powers: required.iter().map(|power| Name::new(power)).collect(),
        };
        let shown = |vault_wide: bool| -> Shown {
            let at_place = Id::of(Purpose::new("host.tests.resident_grants"), &[b"at-place"]);
            let mut grants = vec![grant(
                &at_place,
                &person,
                json!({"At": serde_json::to_value(place).unwrap()}),
                &required,
            )];
            if vault_wide {
                let wide = Id::of(Purpose::new("host.tests.resident_grants"), &[b"vault-wide"]);
                grants.push(grant(&wide, &person, json!("Vault"), &["memory.read"]));
            }
            serde_json::from_value(json!({
                "grants": grants.iter().map(|grant| json!([grant, "Standing"])).collect::<Vec<_>>()
            }))
            .expect("the shown grants read as grant.show reads them")
        };
        assert!(
            check_live_grants(&shown(false), &reference, &BTreeSet::new()).is_ok(),
            "a resident with only its at-place grant proves over its grants"
        );
        let refused = check_live_grants(&shown(true), &reference, &BTreeSet::new()).unwrap_err();
        assert!(refused.contains("vault-wide"), "{refused}");
    }
}
