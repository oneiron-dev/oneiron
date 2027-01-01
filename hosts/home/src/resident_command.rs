//! A keyless resident receives a Vault-wide grant at admission. The owner must observe its
//! end before issuing the saved bound at the resident's dedicated place. Both commands
//! read the exact version named by the seat, even if a newer one has been saved.

use crate::owner_cli::{CommandError, print_result};
use core_gate::core_body::part_b::grant::{self, RoleArgs, Shown, TakeBack};
use core_grant::{EndCause, Grant, GrantState};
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
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str =
    "usage: oneiron resident admit <ref-json> | oneiron resident show <person> <place-json>";

pub fn command(args: &[String]) -> Option<ExitCode> {
    let (verb, rest) = args.split_first()?;
    if verb != "resident" {
        return None;
    }
    Some(print_result(match rest {
        [action, reference] if action == "admit" => admit_command(reference),
        [action, person, place] if action == "show" => show_command(person, place),
        _ => Err(CommandError::usage(USAGE)),
    }))
}

fn parse_reference(text: &str) -> Result<(Place, AdmitArgs), CommandError> {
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

    Ok((
        place,
        AdmitArgs {
            definition,
            version,
        },
    ))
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

fn encode(value: impl Serialize) -> Result<Value, CommandError> {
    serde_json::to_value(value).map_err(|e| CommandError::failed(format!("resident.encode: {e}")))
}

struct OwnerDoor {
    path: PathBuf,
    place: Place,
}

impl OwnerDoor {
    fn at(place: Place) -> Result<Self, CommandError> {
        let path = door::found_door().ok_or_else(|| {
            CommandError::usage(format!(
                "host.no_door: set {} to the socket that `run <data> <keys>` serves (<keys>/door)",
                door::DOOR_VAR
            ))
        })?;
        Ok(Self { path, place })
    }

    fn call(&self, verb: &Name, args: impl Serialize) -> Result<Value, CommandError> {
        let params = json!({
            "verb": verb,
            "args": encode(args)?,
            "place": self.place,
            "call": door::fresh_name(),
        });
        let mut reply = door::ask(&self.path, "call", &params).map_err(|e| {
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
        let Some(result) = reply.get_mut("result") else {
            return Err(CommandError::failed(format!(
                "resident.unknown: {verb} returned neither result nor error"
            )));
        };
        match result.get("answer").and_then(Value::as_str) {
            Some("done") => Ok(result.take()),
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

    fn read<T: DeserializeOwned + PartialEq>(
        &self,
        verb: &Name,
        args: impl Serialize,
    ) -> Result<T, CommandError> {
        let mut reply = self.call(verb, args)?;
        agree(
            verb,
            raw_output(verb, &reply)?,
            json_output(verb, &mut reply)?,
        )
    }
}

fn raw_output<T: DeserializeOwned>(verb: &Name, reply: &Value) -> Result<Option<T>, CommandError> {
    let hex_str = match reply.get("output_raw") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(s)) => s,
        Some(_) => {
            return Err(CommandError::failed(format!(
                "resident.decode: {verb} output_raw is not a hex string"
            )));
        }
    };
    let bytes = hex::decode_vec_any_case(hex_str).ok_or_else(|| {
        CommandError::failed(format!("resident.decode: {verb} output_raw is invalid hex"))
    })?;
    let (value, rest) = postcard::take_from_bytes(&bytes).map_err(|e| {
        CommandError::failed(format!(
            "resident.decode: {verb} output_raw failed to decode: {e}"
        ))
    })?;
    if !rest.is_empty() {
        return Err(CommandError::failed(format!(
            "resident.decode: {verb} output_raw had trailing bytes"
        )));
    }
    Ok(Some(value))
}

fn json_output<T: DeserializeOwned>(
    verb: &Name,
    reply: &mut Value,
) -> Result<Option<T>, CommandError> {
    let Some(output) = reply.get_mut("output").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    serde_json::from_value(output.take())
        .map(Some)
        .map_err(|e| {
            CommandError::failed(format!(
                "resident.decode: {verb} JSON output failed to decode: {e}"
            ))
        })
}

fn agree<T: PartialEq>(verb: &Name, raw: Option<T>, json: Option<T>) -> Result<T, CommandError> {
    match (raw, json) {
        (Some(raw), Some(json)) if raw != json => Err(CommandError::failed(format!(
            "resident.inconsistent: {verb} JSON output disagreed with output_raw"
        ))),
        (Some(output), _) | (None, Some(output)) => Ok(output),
        (None, None) => Err(CommandError::failed(format!(
            "resident.decode: {verb} returned no output"
        ))),
    }
}

fn decode_admitted(mut result: Value) -> Result<Admitted, CommandError> {
    let verb = &adef_verbs::ADMIT;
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

    let raw: Option<Admitted> = raw_output(verb, &result)?;
    if let Some(digest) = result.pointer_mut("/output/digest")
        && let Some(text) = digest.as_str()
    {
        let bytes = hex::decode::<32>(text).ok_or_else(|| {
            CommandError::failed(format!(
                "resident.decode: {verb} digest hex must be 64 lowercase hex characters"
            ))
        })?;
        *digest = json!(bytes);
    }
    let json = json_output(verb, &mut result)?;

    // Even a conflicting JSON stop must trigger cleanup for the identity from the wire.
    match (raw, json_stopped) {
        (Some(wire), Some(word)) => Ok(Admitted {
            definition_stopped: Some(word),
            ..wire
        }),
        (raw, _) => agree(verb, raw, json),
    }
}

#[derive(Serialize)]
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

#[derive(Serialize)]
struct Narrowed {
    #[serde(flatten)]
    profile: ResidentProfile,
    digest: String,
}

fn show_command(person_text: &str, place_json: &str) -> Result<Value, CommandError> {
    let person = PersonId(parse_door_id(person_text, "resident.show: `person`")?);
    let place = parse_place_str(place_json, "resident.show: `place`")?;
    let resident = Resident {
        person,
        door: OwnerDoor::at(place)?,
    };
    encode(resident.profile(None)?)
}

fn admit_command(ref_json: &str) -> Result<Value, CommandError> {
    let (place, request) = parse_reference(ref_json)?;
    let door = OwnerDoor::at(place)?;
    // Admission creates a person. Never retry an unknown outcome.
    let admitted = decode_admitted(door.call(&adef_verbs::ADMIT, &request)?)?;
    let resident = Resident {
        door,
        person: PersonId(admitted.agent),
    };
    let narrowed = resident
        .narrow(&request, admitted)
        .inspect_err(|_| resident.end_admission_grants())?;
    encode(narrowed)
}

struct Resident {
    door: OwnerDoor,
    person: PersonId,
}

/// Evidence required for reissue, observed while the resident is still keyless.
struct EndedVaultGrant {
    id: GrantId,
    powers: BTreeSet<Name>,
}

enum Roles {
    None,
    Delegate,
    Other,
}

impl Resident {
    fn narrow(&self, request: &AdmitArgs, admitted: Admitted) -> Result<Narrowed, CommandError> {
        if let Some(word) = admitted.definition_stopped {
            return Err(CommandError::failed(format!(
                "resident.stopped: admission returned definition_stopped ({word})"
            )));
        }
        if admitted.from.definition != request.definition
            || admitted.from.version != request.version
        {
            return Err(CommandError::failed(
                "resident.mismatch: agentdef.admit returned a different definition or version",
            ));
        }

        let ended = self.end_initial_vault_give()?;
        let profile = self.profile(Some(&admitted))?;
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
        if ended.powers != profile.max_powers {
            return Err(CommandError::failed(
                "resident.mismatch: admission grant powers did not match the saved definition bound",
            ));
        }

        self.reissue_at_place(ended, &profile.max_powers)?;
        Ok(Narrowed {
            profile,
            digest: hex::encode(&admitted.digest.0),
        })
    }

    fn profile(&self, admission: Option<&Admitted>) -> Result<ResidentProfile, CommandError> {
        let seat_of: SeatOf = self.door.read(
            &adef_verbs::SEAT_OF,
            SeatOfArgs {
                agent: self.person.0,
            },
        )?;
        let made_ref = VersionRef {
            definition: seat_of.definition,
            version: seat_of.version,
        };
        if admission.is_some_and(|a| made_ref != a.from) {
            return Err(CommandError::failed(
                "resident.mismatch: agentdef.seat_of did not match admitted definition and version",
            ));
        }

        let made: Vec<MadeSeen> = self.door.read(
            &adef_verbs::MADE_FROM,
            MadeFromArgs {
                definition: seat_of.definition,
            },
        )?;
        let mut matched = made.iter().filter(|entry| entry.made == self.person.0);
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

        let seen: DefinitionSeen<DefinitionWithEntries> = self.door.read(
            &adef_verbs::GET,
            GetArgs {
                definition: seat_of.definition,
                version: Some(seat_of.version),
            },
        )?;
        if seen.made != made_ref {
            return Err(CommandError::failed(
                "resident.mismatch: agentdef.get returned a different definition or version",
            ));
        }
        if seen.place != self.door.place {
            return Err(CommandError::failed(
                "resident.mismatch: definition place does not match the requested place",
            ));
        }
        if seen.on != seat_of.on || seen.retired != seat_of.retired {
            return Err(CommandError::failed(
                "resident.mismatch: definition state disagreed between agentdef.seat_of and agentdef.get",
            ));
        }
        if let Some(admission) = admission {
            let encoded = postcard::to_allocvec(&seen.fields)
                .map_err(|e| CommandError::failed(format!("resident.encode: {e}")))?;
            if ContentHash::of(&encoded) != admission.digest {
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

        let (fields, _) = seen.fields.into_parts();
        Ok(ResidentProfile {
            agent: self.person,
            place: seen.place,
            definition: seat_of.definition,
            version: seat_of.version,
            name: fields.name,
            seat: seat_of.seat,
            models: fields.models,
            on: seat_of.on,
            retired: seat_of.retired,
            max_powers: fields.bound.verbs.into_iter().collect(),
        })
    }

    fn grants(&self) -> Result<Shown, CommandError> {
        self.door.read(&grant::SHOW, ())
    }

    fn standing<'a>(&self, shown: &'a Shown) -> impl Iterator<Item = &'a Grant> {
        let holder = Holder::person(self.person);
        shown
            .grants
            .iter()
            .filter_map(move |(grant, state)| match state {
                GrantState::Standing if grant.holder == holder => Some(grant),
                GrantState::Standing | GrantState::Ended | GrantState::None => None,
            })
    }

    fn delegate(&self, grant: &Grant) -> bool {
        grant.role == Some(roles::DELEGATE)
            && grant.powers.is_empty()
            && grant.reach == Reach::At(self.door.place)
            && ordinary(grant)
    }

    fn roles(&self, shown: &Shown) -> Roles {
        let mut roles = Roles::None;
        for grant in self.standing(shown).filter(|g| g.role.is_some()) {
            if !self.delegate(grant) {
                return Roles::Other;
            }
            roles = Roles::Delegate;
        }
        roles
    }

    fn take_back(&self, grant: GrantId) -> Result<(), CommandError> {
        self.door
            .call(&grant::TAKE_BACK, TakeBack { grant })
            .map(|_| ())
    }

    // On an unused admission, attempt every revocation even if the door refuses one.
    fn end_admission_grants(&self) {
        if let Ok(shown) = self.grants() {
            for grant in self.standing(&shown) {
                if grant.reach == Reach::Vault || self.delegate(grant) {
                    let _ = self.take_back(grant.id);
                }
            }
        }
    }

    fn end_initial_vault_give(&self) -> Result<EndedVaultGrant, CommandError> {
        let shown = self.grants()?;
        // The place-local delegate can stand throughout. Any Vault role must end first.
        let mut standing = Vec::new();
        for grant in self.standing(&shown).filter(|g| !self.delegate(g)) {
            if grant.role.is_some() && grant.reach == Reach::Vault {
                self.take_back(grant.id)?;
            } else {
                standing.push(grant);
            }
        }
        let broad = match standing.as_slice() {
            [only]
                if only.reach == Reach::Vault
                    && only.role.is_none()
                    && only.kind == GrantKind::Ordinary
                    && !only.powers.is_empty() =>
            {
                *only
            }
            _ => {
                for grant in standing.iter().filter(|g| g.reach == Reach::Vault) {
                    let _ = self.take_back(grant.id);
                }
                return Err(CommandError::failed(format!(
                    "resident.narrow: expected 1 roleless ordinary Vault admission grant, found {}",
                    standing.len()
                )));
            }
        };

        self.take_back(broad.id)?;
        let after_end = self.grants()?;
        if self.standing(&after_end).any(|g| !self.delegate(g)) {
            return Err(CommandError::failed(
                "resident.narrow: a grant remained standing after taking back the broad Vault admission give",
            ));
        }
        if !ended(&after_end, broad.id) {
            return Err(CommandError::failed(
                "resident.narrow: broad Vault admission grant was not observed as Ended in grant.show",
            ));
        }
        let Some(end) = after_end.ends.iter().find(|e| e.grant == broad.id) else {
            return Err(CommandError::failed(
                "resident.narrow: grant.show recorded no end details for the taken-back Vault admission give",
            ));
        };
        if end.cause != EndCause::TakenBack || end.ended_at.is_none() || end.ended_by.is_none() {
            return Err(CommandError::failed(
                "resident.narrow: taken-back Vault admission grant did not prove TakenBack with timestamp and actor",
            ));
        }

        Ok(EndedVaultGrant {
            id: broad.id,
            powers: broad.powers.clone(),
        })
    }

    fn reissue_at_place(
        &self,
        ended_grant: EndedVaultGrant,
        bound: &BTreeSet<Name>,
    ) -> Result<(), CommandError> {
        if bound.is_empty() {
            return Err(CommandError::failed(
                "resident.narrow: refusing empty power set on reissue",
            ));
        }
        let holder = Holder::person(self.person);
        let place = self.door.place;
        let give = Give::new(
            holder,
            None,
            ended_grant.powers,
            Reach::At(place),
            GrantKind::Ordinary,
        );
        self.door.call(&grant::GIVE, give)?;
        let after_give = self.grants()?;
        if !ended(&after_give, ended_grant.id) {
            return Err(CommandError::failed(
                "resident.narrow: initial Vault admission grant is no longer observed as Ended",
            ));
        }
        let roleless: Vec<_> = self
            .standing(&after_give)
            .filter(|g| g.role.is_none())
            .collect();
        let [narrowed] = roleless.as_slice() else {
            return Err(CommandError::failed(format!(
                "resident.narrow: expected 1 standing narrowed grant after reissue, found {}",
                roleless.len()
            )));
        };
        if !ordinary(narrowed) || narrowed.reach != Reach::At(place) || &narrowed.powers != bound {
            return Err(CommandError::failed(
                "resident.narrow: reissued grant did not match roleless ordinary bound at saved place",
            ));
        }

        match self.roles(&after_give) {
            Roles::Delegate => return Ok(()),
            Roles::Other => {
                return Err(CommandError::failed(
                    "resident.narrow: a role other than delegate at the saved place stands for the resident",
                ));
            }
            // Older cores and callers lacking the role power may omit the delegate.
            Roles::None => self.door.call(
                &grant::GIVE_ROLE,
                RoleArgs {
                    holder,
                    role: roles::DELEGATE,
                    reach: Reach::At(place),
                },
            )?,
        };
        if !matches!(self.roles(&self.grants()?), Roles::Delegate) {
            return Err(CommandError::failed(
                "resident.narrow: the resident agent role delegate is not standing at the saved place",
            ));
        }
        Ok(())
    }
}

fn ended(shown: &Shown, id: GrantId) -> bool {
    shown
        .grants
        .iter()
        .any(|(grant, state)| grant.id == id && *state == GrantState::Ended)
}

fn ordinary(grant: &Grant) -> bool {
    matches!(
        grant.kind,
        GrantKind::Ordinary | GrantKind::OrdinaryEnding { .. }
    )
}
