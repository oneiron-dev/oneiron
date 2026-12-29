//! Owner CLI commands for definition-backed residents:
//!
//! - `oneiron resident admit <ref-json>`: admit one keyless resident from a saved version at its
//!   own dedicated place (`{"place":PLACE,"definition":ID,"version":N}`), end and observe the end
//!   of the initial Vault-wide admission Grant while keyless, reissue only the bound powers
//!   roleless `At` the saved place, keep (or give) the resident agent role `delegate` `At` the
//!   saved place beside them (good defaults B3, 28 Dec 2026: the agent toolkit of the packs'
//!   presets, Code Mode, the board, folds, notes and recall), observe that cut, and print one JSON
//!   profile (including the 64-char lowercase hex admission digest, with no private key or
//!   instructions).
//! - `oneiron resident show <person> <place-json>`: read the resident's pinned profile at its
//!   saved place via `agentdef.seat_of`, `agentdef.made_from`, and `agentdef.get {definition,
//!   version}` (never newest), resolving the effective seat including `agentdef.default_seat` when
//!   omitted, without inferring the person id from the definition digest.

use core_gate::core_body::part_b::grant::{RoleArgs, Shown};
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Give, GrantId, GrantKind, Holder, Reach, roles};
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::scope::Place;
use host_node::door;
use pack_agent_definitions::forms::{
    AdmitArgs, Admitted, DefinitionSeen, DefinitionWithEntries, GetArgs, MadeAs, MadeFromArgs,
    MadeSeen, SeatOf, SeatOfArgs, VersionRef,
};
use pack_agent_definitions::verbs as adef_verbs;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str =
    "usage: oneiron resident admit <ref-json> | oneiron resident show <person> <place-json>";

/// Routes `oneiron resident ...`. Returns `None` for any other top-level command.
pub fn command(args: &[String]) -> Option<ExitCode> {
    if args.first().map(String::as_str) != Some("resident") {
        return None;
    }
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let outcome = match words.as_slice() {
        ["resident", "admit", ref_json] => admit_command(ref_json),
        ["resident", "show", person, place_json] => show_command(person, place_json),
        _ => Err(CommandError::usage(USAGE)),
    };
    Some(match outcome {
        Ok(profile) => {
            println!("{profile}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{}", err.message);
            ExitCode::from(err.code)
        }
    })
}

struct CommandError {
    code: u8,
    message: String,
}

impl CommandError {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            code: 2,
            message: message.into(),
        }
    }

    fn failed(message: impl Into<String>) -> Self {
        Self {
            code: 1,
            message: message.into(),
        }
    }
}

/// Validated input reference `{"place":PLACE,"definition":ID,"version":N}` with `version >= 1`.
struct AdmitRef {
    place: Place,
    definition: Id,
    version: u32,
}

impl AdmitRef {
    fn parse(text: &str) -> Result<Self, CommandError> {
        let value: Value = serde_json::from_str(text)
            .map_err(|e| CommandError::usage(format!("resident.ref: invalid JSON: {e}")))?;
        let Some(map) = value.as_object() else {
            return Err(CommandError::usage(
                "resident.ref: expected a JSON object {\"place\":...,\"definition\":...,\"version\":...}",
            ));
        };
        for key in map.keys() {
            if !matches!(key.as_str(), "place" | "definition" | "version") {
                return Err(CommandError::usage(format!(
                    "resident.ref: unexpected field `{key}`"
                )));
            }
        }
        let place_val = map
            .get("place")
            .ok_or_else(|| CommandError::usage("resident.ref: missing `place`"))?;
        let place = parse_place_value(place_val, "resident.ref: `place`")?;

        let def_str = map
            .get("definition")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                CommandError::usage("resident.ref: `definition` must be a full door id string")
            })?;
        let definition = parse_door_id(def_str, "resident.ref: `definition`")?;

        let version_u64 = map.get("version").and_then(Value::as_u64).ok_or_else(|| {
            CommandError::usage(
                "resident.ref: `version` must be a saved version integer >= 1 (not a pack stamp)",
            )
        })?;
        let version = u32::try_from(version_u64)
            .ok()
            .filter(|&v| v >= 1)
            .ok_or_else(|| {
                CommandError::usage("resident.ref: `version` must be a saved version integer >= 1")
            })?;

        Ok(Self {
            place,
            definition,
            version,
        })
    }
}

/// Proof token constructed only after the initial Vault-wide admission Grant has been taken back
/// and observed as `Ended` (`TakenBack`, with timestamp and actor) in `grant.show`, with zero
/// standing grants remaining for the keyless person.
struct EndedVaultGrant {
    broad_id: GrantId,
    broad_powers: BTreeSet<Name>,
}

/// Proof token constructed only after the narrowed roleless `At(place)` Grant has been issued
/// from an [`EndedVaultGrant`] and observed as the sole standing roleless grant in `grant.show`,
/// beside the resident agent role `delegate` `At(place)`.
struct NarrowedCut {
    _sealed: (),
}

/// Public profile fields only: structurally excludes instructions and private keys.
struct ResidentProfile {
    agent: PersonId,
    place: Place,
    definition: Id,
    version: u32,
    name: String,
    seat: Name,
    models: Vec<String>,
    on: bool,
    retired: bool,
    max_powers: BTreeSet<Name>,
}

impl ResidentProfile {
    fn to_base_map(self) -> Result<Map<String, Value>, CommandError> {
        let mut obj = Map::new();
        obj.insert(
            "agent".into(),
            serde_json::to_value(self.agent)
                .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?,
        );
        obj.insert(
            "place".into(),
            serde_json::to_value(self.place)
                .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?,
        );
        obj.insert(
            "definition".into(),
            serde_json::to_value(self.definition)
                .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?,
        );
        obj.insert("version".into(), Value::from(self.version));
        obj.insert("name".into(), Value::String(self.name));
        obj.insert(
            "seat".into(),
            serde_json::to_value(self.seat)
                .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?,
        );
        obj.insert(
            "models".into(),
            serde_json::to_value(self.models)
                .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?,
        );
        obj.insert("on".into(), Value::Bool(self.on));
        obj.insert("retired".into(), Value::Bool(self.retired));
        obj.insert(
            "max_powers".into(),
            serde_json::to_value(self.max_powers)
                .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?,
        );
        Ok(obj)
    }

    fn into_admitted_json(
        self,
        _cut: NarrowedCut,
        digest: ContentHash,
    ) -> Result<Value, CommandError> {
        let mut obj = self.to_base_map()?;
        obj.insert("digest".into(), Value::String(hex::encode(&digest.0)));
        Ok(Value::Object(obj))
    }
}

fn admit_command(ref_json: &str) -> Result<Value, CommandError> {
    let req = AdmitRef::parse(ref_json)?;
    let door_path = owner_door()?;

    // 1. Call agentdef.admit once with the exact saved place and version. Never retry automatically.
    let admit_args = serde_json::to_value(AdmitArgs {
        definition: req.definition,
        version: req.version,
    })
    .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?;
    let admit_reply = call_door(
        &door_path,
        adef_verbs::ADMIT.as_str(),
        admit_args,
        req.place,
    )?;
    let admitted = decode_admitted(&admit_reply)?;
    let person = PersonId(admitted.agent);
    if let Some(word) = admitted.definition_stopped {
        best_effort_end_admission_grants(&door_path, person, req.place);
        return Err(CommandError::failed(format!(
            "resident.stopped: admission returned definition_stopped ({word})"
        )));
    }
    let expected_ref = VersionRef {
        definition: req.definition,
        version: req.version,
    };
    if admitted.from != expected_ref {
        best_effort_end_admission_grants(&door_path, person, req.place);
        return Err(CommandError::failed(
            "resident.mismatch: agentdef.admit returned a different definition or version",
        ));
    }

    // 2-4 narrow the admission; a failure there also ends the resident agent role the admission
    // gave `At` the place (B3), so no failed admit leaves the keyless agent a role.
    let narrowed = narrow_admission(&door_path, person, &req, expected_ref, admitted.digest);
    let (profile, cut) = match narrowed {
        Ok(done) => done,
        Err(e) => {
            best_effort_end_admission_grants(&door_path, person, req.place);
            return Err(e);
        }
    };

    // 5. Return a usable profile only after the narrowed cut is proven.
    profile.into_admitted_json(cut, admitted.digest)
}

fn narrow_admission(
    door_path: &Path,
    person: PersonId,
    req: &AdmitRef,
    expected_ref: VersionRef,
    digest: ContentHash,
) -> Result<(ResidentProfile, NarrowedCut), CommandError> {
    // 2. While keyless, always end the initial Vault-wide admission give and observe its end first.
    let ended = end_initial_vault_give(door_path, person, req.place)?;

    // 3. Read via seat_of -> made_from -> get(definition, version) and verify digest and bound.
    let profile = read_resident_profile(
        door_path,
        person,
        req.place,
        Some(expected_ref),
        Some(digest),
    )?;
    if !profile.on || profile.retired {
        let state = if profile.retired { "retired" } else { "off" };
        return Err(CommandError::failed(format!(
            "resident.stopped: definition became {state} before narrowing completed"
        )));
    }
    if profile.max_powers.is_empty() {
        return Err(CommandError::failed(
            "resident.invalid_bound: saved definition bound names no powers",
        ));
    }
    if ended.broad_powers != profile.max_powers {
        return Err(CommandError::failed(
            "resident.mismatch: admission grant powers did not match the saved definition bound",
        ));
    }

    // 4. Reissue only those powers, roleless, Ordinary, At(saved place), keep the resident agent
    // role `delegate` At(saved place) beside them, and observe the cut.
    let cut = reissue_at_place(door_path, person, req.place, &profile.max_powers, ended)?;
    Ok((profile, cut))
}

fn show_command(person_text: &str, place_json: &str) -> Result<Value, CommandError> {
    let person = PersonId(parse_door_id(person_text, "resident.show: `person`")?);
    let place = parse_place_str(place_json, "resident.show: `place`")?;
    let door_path = owner_door()?;
    let profile = read_resident_profile(&door_path, person, place, None, None)?;
    Ok(Value::Object(profile.to_base_map()?))
}

fn owner_door() -> Result<PathBuf, CommandError> {
    door::found_door().ok_or_else(|| {
        CommandError::usage(format!(
            "host.no_door: set {} to the socket that `run <data> <keys>` serves (<keys>/door)",
            door::DOOR_VAR
        ))
    })
}

fn parse_door_id(text: &str, what: &str) -> Result<Id, CommandError> {
    serde_json::from_value::<Id>(Value::String(text.to_owned()))
        .map_err(|_| CommandError::usage(format!("{what} must be a full door id")))
}

fn parse_place_str(text: &str, what: &str) -> Result<Place, CommandError> {
    let value: Value = serde_json::from_str(text)
        .map_err(|e| CommandError::usage(format!("{what}: invalid JSON: {e}")))?;
    parse_place_value(&value, what)
}

fn parse_place_value(value: &Value, what: &str) -> Result<Place, CommandError> {
    if !value.is_object() {
        return Err(CommandError::usage(format!(
            "{what} must be a place JSON object"
        )));
    }
    serde_json::from_value::<Place>(value.clone())
        .map_err(|e| CommandError::usage(format!("{what} is not a valid place object: {e}")))
}

fn call_door(
    door_path: &Path,
    verb: &str,
    args: Value,
    place: Place,
) -> Result<Value, CommandError> {
    let params = json!({
        "verb": verb,
        "args": args,
        "place": place,
        "call": door::fresh_name(),
    });
    let reply = door::ask(door_path, "call", &params).map_err(|e| {
        CommandError::failed(format!("resident.unknown: {verb} outcome unknown: {e}"))
    })?;
    if let Some(error) = reply.get("error") {
        let word = error.pointer("/data/word").and_then(Value::as_str);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("the door refused the call");
        let formatted = match word {
            Some(w) if !message.contains(w) => format!("{w}: {message}"),
            _ => message.to_owned(),
        };
        return Err(CommandError::failed(formatted));
    }
    let Some(result) = reply.get("result") else {
        return Err(CommandError::failed(format!(
            "resident.unknown: {verb} returned neither result nor error"
        )));
    };
    match result.get("answer").and_then(Value::as_str) {
        Some("done") => Ok(result.clone()),
        Some("held") => {
            let detail = result
                .get("held")
                .map(|v| format!(": {v}"))
                .unwrap_or_default();
            Err(CommandError::failed(format!(
                "resident.held: {verb} held by the vault{detail}"
            )))
        }
        Some(other) => Err(CommandError::failed(format!(
            "resident.unknown: {verb} answered unexpected outcome {other}"
        ))),
        None => Err(CommandError::failed(format!(
            "resident.unknown: {verb} returned no answer"
        ))),
    }
}

fn decode_raw_bytes<T>(
    hex_str: &str,
    verb: &str,
    from_raw: impl for<'a> FnOnce(&'a [u8]) -> Result<(T, &'a [u8]), postcard::Error>,
) -> Result<T, CommandError> {
    let bytes = hex::decode_vec_any_case(hex_str).ok_or_else(|| {
        CommandError::failed(format!("resident.decode: {verb} output_raw is invalid hex"))
    })?;
    let (value, rest) = from_raw(&bytes).map_err(|e| {
        CommandError::failed(format!(
            "resident.decode: {verb} output_raw failed to decode: {e}"
        ))
    })?;
    if !rest.is_empty() {
        return Err(CommandError::failed(format!(
            "resident.decode: {verb} output_raw had trailing bytes"
        )));
    }
    Ok(value)
}

fn decode_result<T: PartialEq>(
    result: &Value,
    verb: &str,
    from_raw: impl for<'a> FnOnce(&'a [u8]) -> Result<(T, &'a [u8]), postcard::Error>,
    from_json: impl FnOnce(Value) -> Result<T, serde_json::Error>,
) -> Result<T, CommandError> {
    match result.get("output_raw") {
        Some(Value::String(hex_str)) => {
            let raw = decode_raw_bytes(hex_str, verb, from_raw)?;
            if let Some(json_out) = result.get("output").filter(|v| !v.is_null()) {
                let parsed = from_json(json_out.clone()).map_err(|e| {
                    CommandError::failed(format!(
                        "resident.decode: {verb} JSON output failed to decode: {e}"
                    ))
                })?;
                if parsed != raw {
                    return Err(CommandError::failed(format!(
                        "resident.inconsistent: {verb} JSON output disagreed with output_raw"
                    )));
                }
            }
            Ok(raw)
        }
        Some(other) if !other.is_null() => Err(CommandError::failed(format!(
            "resident.decode: {verb} output_raw is not a hex string"
        ))),
        _ => {
            let json_out = result
                .get("output")
                .filter(|v| !v.is_null())
                .ok_or_else(|| {
                    CommandError::failed(format!("resident.decode: {verb} returned no output"))
                })?;
            from_json(json_out.clone()).map_err(|e| {
                CommandError::failed(format!(
                    "resident.decode: {verb} JSON output failed to decode: {e}"
                ))
            })
        }
    }
}

fn parse_admitted_json(json_out: &Value, verb: &str) -> Result<Admitted, CommandError> {
    let mut normalized = json_out.clone();
    if let Some(obj) = normalized.as_object_mut()
        && let Some(digest_hex) = obj.get("digest").and_then(Value::as_str).map(str::to_owned)
    {
        let bytes = hex::decode::<32>(&digest_hex).ok_or_else(|| {
            CommandError::failed(format!(
                "resident.decode: {verb} digest hex must be 64 lowercase hex characters"
            ))
        })?;
        obj.insert(
            "digest".into(),
            serde_json::to_value(bytes.to_vec()).unwrap(),
        );
    }
    serde_json::from_value::<Admitted>(normalized).map_err(|e| {
        CommandError::failed(format!(
            "resident.decode: {verb} JSON output failed to decode: {e}"
        ))
    })
}

fn decode_admitted(result: &Value) -> Result<Admitted, CommandError> {
    let verb_name = adef_verbs::ADMIT;
    let verb = verb_name.as_str();
    let json_stopped = result
        .pointer("/output/definition_stopped")
        .and_then(Value::as_str)
        .map(Name::parse)
        .transpose()
        .map_err(|e| {
            CommandError::failed(format!(
                "resident.decode: {verb} invalid definition_stopped: {e}"
            ))
        })?;

    let mut admitted = match result.get("output_raw") {
        Some(Value::String(hex_str)) => {
            let raw =
                decode_raw_bytes::<Admitted>(hex_str, verb, |b| postcard::take_from_bytes(b))?;
            if let Some(json_out) = result.get("output").filter(|v| !v.is_null()) {
                let parsed = parse_admitted_json(json_out, verb)?;
                if parsed != raw {
                    if let Some(word) = json_stopped {
                        return Ok(Admitted {
                            definition_stopped: Some(word),
                            ..raw
                        });
                    }
                    return Err(CommandError::failed(format!(
                        "resident.inconsistent: {verb} JSON output disagreed with output_raw"
                    )));
                }
            }
            raw
        }
        Some(other) if !other.is_null() => {
            return Err(CommandError::failed(format!(
                "resident.decode: {verb} output_raw is not a hex string"
            )));
        }
        _ => {
            let json_out = result
                .get("output")
                .filter(|v| !v.is_null())
                .ok_or_else(|| {
                    CommandError::failed(format!("resident.decode: {verb} returned no output"))
                })?;
            parse_admitted_json(json_out, verb)?
        }
    };
    if admitted.definition_stopped.is_none() && json_stopped.is_some() {
        admitted.definition_stopped = json_stopped;
    }
    Ok(admitted)
}

fn fetch_grants(door_path: &Path, place: Place) -> Result<Shown, CommandError> {
    let reply = call_door(door_path, "grant.show", Value::Null, place)?;
    decode_result(
        &reply,
        "grant.show",
        |b| postcard::take_from_bytes(b),
        serde_json::from_value,
    )
}

fn is_standing(state: &impl std::fmt::Debug) -> bool {
    format!("{state:?}") == "Standing"
}

fn is_ended(state: &impl std::fmt::Debug) -> bool {
    format!("{state:?}") == "Ended"
}

/// Ends what an admission that is not used gave the agent: every standing Vault-wide Grant, and
/// the resident agent role the admission gives `At` the place (B3).
fn best_effort_end_admission_grants(door_path: &Path, person: PersonId, place: Place) {
    let Ok(shown) = fetch_grants(door_path, place) else {
        return;
    };
    let holder = Holder::person(person);
    for (grant, state) in &shown.grants {
        if grant.holder == holder
            && is_standing(state)
            && (grant.reach == Reach::Vault
                || is_resident_role(
                    grant.role.as_ref(),
                    &grant.reach,
                    &grant.powers,
                    &grant.kind,
                    place,
                ))
        {
            let _ = call_door(
                door_path,
                "grant.take_back",
                json!({ "grant": grant.id }),
                place,
            );
        }
    }
}

fn end_initial_vault_give(
    door_path: &Path,
    person: PersonId,
    place: Place,
) -> Result<EndedVaultGrant, CommandError> {
    let shown = fetch_grants(door_path, place)?;
    let holder = Holder::person(person);
    // The resident agent role the admission gives `At` the place (B3) is not the admission's
    // Vault-wide give: it stays, and the cut below proves it. A role shown wider than the place is
    // ended here with the broad give; the reissue gives the role again at the place and proves it.
    let (roles_at_vault, standing): (Vec<_>, Vec<_>) = shown
        .grants
        .iter()
        .filter(|(g, s)| {
            g.holder == holder
                && is_standing(s)
                && !is_resident_role(g.role.as_ref(), &g.reach, &g.powers, &g.kind, place)
        })
        .map(|(g, _)| g)
        .partition(|g| g.role.is_some() && g.reach == Reach::Vault);
    for grant in &roles_at_vault {
        let _ = call_door(
            door_path,
            "grant.take_back",
            json!({ "grant": grant.id }),
            place,
        )?;
    }

    let (broad_id, broad_powers) = match standing.as_slice() {
        [only]
            if only.reach == Reach::Vault
                && only.role.is_none()
                && only.kind == GrantKind::Ordinary
                && !only.powers.is_empty() =>
        {
            (only.id, only.powers.clone())
        }
        _ => {
            for grant in &standing {
                if grant.reach == Reach::Vault {
                    let _ = call_door(
                        door_path,
                        "grant.take_back",
                        json!({ "grant": grant.id }),
                        place,
                    );
                }
            }
            return Err(CommandError::failed(format!(
                "resident.narrow: expected 1 roleless ordinary Vault admission grant, found {}",
                standing.len()
            )));
        }
    };

    // Always take back the broad Vault give and prove its end before checking or reissuing.
    let _ = call_door(
        door_path,
        "grant.take_back",
        json!({ "grant": broad_id }),
        place,
    )?;

    let after_end = fetch_grants(door_path, place)?;
    let still_standing = after_end.grants.iter().any(|(g, s)| {
        g.holder == holder
            && is_standing(s)
            && !is_resident_role(g.role.as_ref(), &g.reach, &g.powers, &g.kind, place)
    });
    if still_standing {
        return Err(CommandError::failed(
            "resident.narrow: a grant remained standing after taking back the broad Vault admission give",
        ));
    }
    let ended_present = after_end
        .grants
        .iter()
        .any(|(g, s)| g.id == broad_id && is_ended(s));
    if !ended_present {
        return Err(CommandError::failed(
            "resident.narrow: broad Vault admission grant was not observed as Ended in grant.show",
        ));
    }
    let Some(end) = after_end.ends.iter().find(|e| e.grant == broad_id) else {
        return Err(CommandError::failed(
            "resident.narrow: grant.show recorded no end details for the taken-back Vault admission give",
        ));
    };
    if format!("{:?}", end.cause) != "TakenBack" || end.ended_at.is_none() || end.ended_by.is_none()
    {
        return Err(CommandError::failed(
            "resident.narrow: taken-back Vault admission grant did not prove TakenBack with timestamp and actor",
        ));
    }

    Ok(EndedVaultGrant {
        broad_id,
        broad_powers,
    })
}

fn reissue_at_place(
    door_path: &Path,
    person: PersonId,
    place: Place,
    bound: &BTreeSet<Name>,
    ended: EndedVaultGrant,
) -> Result<NarrowedCut, CommandError> {
    if bound.is_empty() {
        return Err(CommandError::failed(
            "resident.narrow: refusing empty power set on reissue",
        ));
    }
    let give = Give::new(
        Holder::person(person),
        None,
        bound.clone(),
        Reach::At(place),
        GrantKind::Ordinary,
    );
    let give_args = serde_json::to_value(&give)
        .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?;
    let _ = call_door(door_path, "grant.give", give_args, place)?;

    let after_give = fetch_grants(door_path, place)?;
    let broad_still_ended = after_give
        .grants
        .iter()
        .any(|(g, s)| g.id == ended.broad_id && is_ended(s));
    if !broad_still_ended {
        return Err(CommandError::failed(
            "resident.narrow: initial Vault admission grant is no longer observed as Ended",
        ));
    }
    let holder = Holder::person(person);
    let standing: Vec<_> = after_give
        .grants
        .iter()
        .filter(|(g, s)| g.holder == holder && is_standing(s) && g.role.is_none())
        .map(|(g, _)| g)
        .collect();
    let [narrowed] = standing.as_slice() else {
        return Err(CommandError::failed(format!(
            "resident.narrow: expected 1 standing narrowed grant after reissue, found {}",
            standing.len()
        )));
    };
    let is_ordinary = matches!(
        narrowed.kind,
        GrantKind::Ordinary | GrantKind::OrdinaryEnding { .. }
    );
    if narrowed.role.is_some()
        || narrowed.reach != Reach::At(place)
        || !is_ordinary
        || &narrowed.powers != bound
    {
        return Err(CommandError::failed(
            "resident.narrow: reissued grant did not match roleless ordinary bound at saved place",
        ));
    }

    // B3: the resident agent role `delegate` `At` the saved place stands beside the bound. A core
    // that gave it with the admission left it standing above; a caller without the role power at
    // admission, or an older core, did not, and the Owner's door gives it here.
    let role_standing = |shown: &Shown| {
        shown.grants.iter().any(|(g, s)| {
            g.holder == holder
                && is_standing(s)
                && is_resident_role(g.role.as_ref(), &g.reach, &g.powers, &g.kind, place)
        })
    };
    let other_role_standing = |shown: &Shown| {
        shown.grants.iter().any(|(g, s)| {
            g.holder == holder
                && is_standing(s)
                && g.role.is_some()
                && !is_resident_role(g.role.as_ref(), &g.reach, &g.powers, &g.kind, place)
        })
    };
    if other_role_standing(&after_give) {
        return Err(CommandError::failed(
            "resident.narrow: a role other than delegate at the saved place stands for the resident",
        ));
    }
    if !role_standing(&after_give) {
        let role_args = serde_json::to_value(RoleArgs {
            holder,
            role: roles::DELEGATE,
            reach: Reach::At(place),
        })
        .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?;
        let _ = call_door(door_path, "grant.give_role", role_args, place)?;
        let after_role = fetch_grants(door_path, place)?;
        if !role_standing(&after_role) || other_role_standing(&after_role) {
            return Err(CommandError::failed(
                "resident.narrow: the resident agent role delegate is not standing at the saved place",
            ));
        }
    }

    Ok(NarrowedCut { _sealed: () })
}

/// The resident agent role an admission gives (B3): `delegate`, `At` the place, ordinary, naming
/// no power of its own. Takes the Grant's fields as `grant.show` shows them.
fn is_resident_role(
    role: Option<&Name>,
    reach: &Reach,
    powers: &BTreeSet<Name>,
    kind: &GrantKind,
    place: Place,
) -> bool {
    role == Some(&roles::DELEGATE)
        && *reach == Reach::At(place)
        && powers.is_empty()
        && matches!(kind, GrantKind::Ordinary | GrantKind::OrdinaryEnding { .. })
}

fn read_resident_profile(
    door_path: &Path,
    person: PersonId,
    place: Place,
    expected_ref: Option<VersionRef>,
    expected_digest: Option<ContentHash>,
) -> Result<ResidentProfile, CommandError> {
    // 1. Start with agentdef.seat_of {agent} to get the exact version and effective seat.
    let seat_args = serde_json::to_value(SeatOfArgs { agent: person.0 })
        .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?;
    let seat_reply = call_door(door_path, adef_verbs::SEAT_OF.as_str(), seat_args, place)?;
    let seat_of: SeatOf = decode_result(
        &seat_reply,
        adef_verbs::SEAT_OF.as_str(),
        |b| postcard::take_from_bytes(b),
        serde_json::from_value,
    )?;
    let made_ref = VersionRef {
        definition: seat_of.definition,
        version: seat_of.version,
    };
    if let Some(expected) = expected_ref
        && made_ref != expected
    {
        return Err(CommandError::failed(
            "resident.mismatch: agentdef.seat_of did not match admitted definition and version",
        ));
    }

    // 2. Match the resident and exact version in agentdef.made_from {definition}.
    let made_args = serde_json::to_value(MadeFromArgs {
        definition: seat_of.definition,
    })
    .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?;
    let made_reply = call_door(door_path, adef_verbs::MADE_FROM.as_str(), made_args, place)?;
    let made: Vec<MadeSeen> = decode_result(
        &made_reply,
        adef_verbs::MADE_FROM.as_str(),
        |b| postcard::take_from_bytes(b),
        serde_json::from_value,
    )?;
    let mut matched = made.iter().filter(|entry| entry.made == person.0);
    let Some(entry) = matched.next() else {
        return Err(CommandError::failed(
            "resident.mismatch: agentdef.made_from does not name this person",
        ));
    };
    if matched.next().is_some() {
        return Err(CommandError::failed(
            "resident.mismatch: agentdef.made_from has duplicate entries for this person",
        ));
    }
    if entry.made_as != MadeAs::Resident || entry.from != made_ref {
        return Err(CommandError::failed(
            "resident.mismatch: agentdef.made_from entry is not a Resident of the exact version",
        ));
    }

    // 3. Read the exact saved version via agentdef.get {definition, version} (never newest).
    let get_args = serde_json::to_value(GetArgs {
        definition: seat_of.definition,
        version: Some(seat_of.version),
    })
    .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?;
    let get_reply = call_door(door_path, adef_verbs::GET.as_str(), get_args, place)?;
    let seen: DefinitionSeen<DefinitionWithEntries> = decode_result(
        &get_reply,
        adef_verbs::GET.as_str(),
        |b| postcard::take_from_bytes(b),
        serde_json::from_value,
    )?;
    if seen.made != made_ref {
        return Err(CommandError::failed(
            "resident.mismatch: agentdef.get returned a different definition or version",
        ));
    }
    if seen.place != place {
        return Err(CommandError::failed(
            "resident.mismatch: definition place does not match the requested place",
        ));
    }
    if seen.on != seat_of.on || seen.retired != seat_of.retired {
        return Err(CommandError::failed(
            "resident.mismatch: definition state disagreed between agentdef.seat_of and agentdef.get",
        ));
    }
    if let Some(expected_digest) = expected_digest {
        let encoded = postcard::to_allocvec(&seen.fields)
            .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?;
        if ContentHash::of(&encoded) != expected_digest {
            return Err(CommandError::failed(
                "resident.mismatch: saved definition digest does not match admission digest",
            ));
        }
        if !seen.fields.bound.places.is_empty() || seen.fields.bound.propose_only {
            return Err(CommandError::failed(
                "resident.invalid_bound: saved definition bound names places or propose_only",
            ));
        }
    }

    let max_powers: BTreeSet<Name> = seen.fields.bound.verbs.iter().cloned().collect();
    let (fields, _) = seen.fields.into_parts();
    Ok(ResidentProfile {
        agent: person,
        place: seen.place,
        definition: seat_of.definition,
        version: seat_of.version,
        name: fields.name,
        seat: seat_of.seat,
        models: fields.models,
        on: seat_of.on,
        retired: seat_of.retired,
        max_powers,
    })
}
