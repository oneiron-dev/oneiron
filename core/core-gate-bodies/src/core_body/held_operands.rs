//! What a held core write is asked for, as the Owner is shown it: the operands read from the frozen input alone, so the
//! preview and the act that a yes runs are made from the same bytes.
//!
//! Each operand is a `checkin.target.<what>` name and one text, the shape `checkin.open_asks` already shows a model
//! call's provider and route in (`OpenAskSeen::named`). An input that does not decode as its verb's own form has no
//! operands, and a core write with none is never held: no ask is opened for a call that could not run or be read.
//! Only names, ids and Setting values are shown; no verb whose input carries a secret is held at all.

use super::{part_a, part_b};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::{GrantKind, Holder, HolderKind, Reach};
use core_decls::setting::{SettingPlace, Value, WriteMode};
use core_gate_read::judge::{self, ProvedActor};
use core_gate_read::types::ReadState;
use core_gate_read::view::{BodyOf, NarrowedView};
use core_pack::{PackState, verbs as pack_verbs};
use core_pack_api::declaration::InstallConsent;
use core_pack_api::{ActInput, Declaration};
use core_people::person::{self, Face};
use core_rows::memory::TABLE_ENTITY;
use core_rows::scope::{Axis, Place};
use core_rows::store::{RowKey, View};
use serde::de::DeserializeOwned;

pub const TARGET_PACK: Name = Name::new("checkin.target.pack");
pub const TARGET_VERSION: Name = Name::new("checkin.target.version");
pub const TARGET_HASH: Name = Name::new("checkin.target.hash");
/// One power the pack asks for itself: one operand a power.
pub const TARGET_ASKS: Name = Name::new("checkin.target.asks");
pub const TARGET_VERDICT: Name = Name::new("checkin.target.verdict");
pub const TARGET_KEY: Name = Name::new("checkin.target.key");
pub const TARGET_AT: Name = Name::new("checkin.target.at");
pub const TARGET_VALUE: Name = Name::new("checkin.target.value");
pub const TARGET_MODE: Name = Name::new("checkin.target.mode");
pub const TARGET_PERSON: Name = Name::new("checkin.target.person");
pub const TARGET_CURRENT_LABEL: Name = Name::new("checkin.target.current_label");
pub const TARGET_LABEL: Name = Name::new("checkin.target.label");
pub const TARGET_ADD: Name = Name::new("checkin.target.add");
pub const TARGET_REMOVE: Name = Name::new("checkin.target.remove");
pub const TARGET_FACE: Name = Name::new("checkin.target.face");
pub const TARGET_FILE: Name = Name::new("checkin.target.file");
pub const TARGET_HOLDER: Name = Name::new("checkin.target.holder");
pub const TARGET_ROLE: Name = Name::new("checkin.target.role");
/// One Grant that ends with the act: one operand a Grant.
pub const TARGET_ENDS_GRANT: Name = Name::new("checkin.target.ends_grant");
/// One power a Grant gives or holds: one operand a power.
pub const TARGET_POWER: Name = Name::new("checkin.target.power");
pub const TARGET_REACH: Name = Name::new("checkin.target.reach");
pub const TARGET_KIND: Name = Name::new("checkin.target.kind");
pub const TARGET_ENDS_AFTER: Name = Name::new("checkin.target.ends_after");
pub const TARGET_GRANT: Name = Name::new("checkin.target.grant");
pub const TARGET_MAXIMUM: Name = Name::new("checkin.target.maximum");
pub const TARGET_INVITATION: Name = Name::new("checkin.target.invitation");
pub const TARGET_PUBLIC_KEY: Name = Name::new("checkin.target.public_key");
pub const TARGET_MACHINE: Name = Name::new("checkin.target.machine");
pub const TARGET_FROM_MACHINE: Name = Name::new("checkin.target.from_machine");
pub const TARGET_LINE: Name = Name::new("checkin.target.line");
pub const TARGET_HOLD: Name = Name::new("checkin.target.hold");
pub const TARGET_BASIS: Name = Name::new("checkin.target.basis");
pub const TARGET_SECRET: Name = Name::new("checkin.target.secret");
pub const TARGET_JOB: Name = Name::new("checkin.target.job");
pub const TARGET_SUBJECT: Name = Name::new("checkin.target.subject");

/// The longest Setting value shown whole; a longer one is cut and named by the digest of its full text.
const VALUE_SHOWN: usize = 600;

/// One line of the preview.
pub type Operand = (Name, String);

/// The operands of the core write `verb` in its frozen `frame` (`ActInput`), or `None` when the frame or its arguments
/// do not decode as the verb's own input form, or the verb is none that is held.
pub fn held_operands(read: &ReadState, verb: &Name, frame: &[u8]) -> Option<Vec<Operand>> {
    held_operands_for(read, verb, frame, None)
}

/// At admission a picture must be readable by the requester, not just by the Owner
/// who will see the card and commit it. Later reads are bound to the admitted rows.
pub fn held_operands_for(
    read: &ReadState,
    verb: &Name,
    frame: &[u8],
    requester: Option<&ProvedActor>,
) -> Option<Vec<Operand>> {
    let (frame, rest) = postcard::take_from_bytes::<ActInput>(frame).ok()?;
    if !rest.is_empty() {
        return None;
    }
    let args = frame.args.as_slice();
    match verb.as_str().split_once('.')?.0 {
        "pack" => pack_operands(read, verb, args),
        "setting" => setting_operands(read, verb, args),
        "grant" => grant_operands(read, verb, args),
        "machine" => machine_operands(read, verb, args),
        "people" if is_profile_edit(verb) => {
            Some(profile_edit(read, verb, args, requester)?.operands)
        }
        "people" => people_operands(verb, args),
        "schedule" => schedule_operands(verb, args),
        "line" => line_operands(verb, args),
        "secret" => secret_operands(verb, args),
        _ => None,
    }
}

/// The declaration a `pack.install`, `pack.upgrade` or `pack.replace` brings: the bare declaration, or the one inside the
/// permissions screen's yes ([`InstallConsent`], `pack.install` alone). A declaration that also changes Settings is
/// `None`: those changes need powers of their own, which a yes to the install does not give.
pub fn declaration_brought(verb: &Name, args: &[u8]) -> Option<Declaration> {
    let approved = (*verb == pack_verbs::INSTALL)
        .then(|| core_rows::form::decode::<InstallConsent>(args).ok())
        .flatten();
    let decl = match approved {
        Some(yes) if yes.preview.rollback.is_some() => return None,
        Some(yes) => Declaration::decode(&yes.preview.declaration).ok()?,
        None => Declaration::decode(args).ok()?,
    };
    let changes_settings = decl.overrides().next().is_some();
    (!changes_settings).then_some(decl)
}

/// The rows whose content the operands show beside the frozen input: the installed pack an act names, whose version and
/// asked powers are its catalogue row's, the Grant an act takes back, or the person and picture being edited.
/// The hold binds each at the version shown.
pub fn rows_shown(read: &ReadState, verb: &Name, frame: &[u8]) -> Vec<(RowKey, Id)> {
    let Ok(frame) = postcard::from_bytes::<ActInput>(frame) else {
        return Vec::new();
    };
    let args = frame.args.as_slice();
    if is_profile_edit(verb) {
        return profile_edit(read, verb, args, None)
            .map(|edit| edit.rows)
            .unwrap_or_default();
    }
    let of_pack = if *verb == part_a::pack::GIVE_GRANT {
        whole::<part_a::pack::PackGrantArgs>(args).map(|a| a.pack)
    } else if *verb == part_a::pack::RECORD_VERDICT {
        whole::<part_a::pack::VerdictArgs>(args).map(|a| a.pack)
    } else if [
        pack_verbs::LIFT_HOLD,
        pack_verbs::SWITCH_ON,
        pack_verbs::SWITCH_OFF,
        pack_verbs::REMOVE,
    ]
    .contains(verb)
    {
        whole::<Name>(args)
    } else if *verb == pack_verbs::REPLACE || *verb == pack_verbs::UPGRADE {
        declaration_brought(verb, args).map(|decl| decl.name)
    } else {
        None
    };
    let key = if let Some(pack) = of_pack {
        core_pack::catalogue::row_key(&pack)
    } else if *verb == part_b::grant::TAKE_BACK {
        match whole::<part_b::grant::TakeBack>(args) {
            Some(a) => RowKey::by_id(core_grant::rows::TABLE_GRANT, a.grant.0),
            None => return Vec::new(),
        }
    } else {
        return Vec::new();
    };
    let version = read.snapshot.get(&key).map(|row| row.version());
    version.map(|version| (key, version)).into_iter().collect()
}

fn whole<T: DeserializeOwned>(args: &[u8]) -> Option<T> {
    let (value, rest) = postcard::take_from_bytes::<T>(args).ok()?;
    rest.is_empty().then_some(value)
}

fn id_text(id: impl Into<Id>) -> String {
    id.into().to_hex()
}

fn holder_text(holder: &Holder) -> String {
    let kind = match holder.kind {
        HolderKind::Person => "person",
        HolderKind::Machine => "machine",
        HolderKind::Pack => "pack",
    };
    format!("{kind} {}", holder.id.to_hex())
}

fn place_text(place: &Place) -> String {
    if *place == core_vault::log::log_place() {
        return "vault".into();
    }
    let axis = |name: &str, axis: &Axis| match axis {
        Axis::One(id) => format!(" {name} {}", id.to_hex()),
        Axis::Whole => String::new(),
    };
    format!(
        "world {}{}{}{}",
        place.world.to_hex(),
        axis("project", &place.project),
        axis("facet", &place.facet),
        axis("relationship", &place.relationship),
    )
}

fn reach_text(reach: &Reach) -> String {
    match reach {
        Reach::Vault => "vault".into(),
        Reach::At(place) => place_text(place),
    }
}

fn setting_place_text(place: &SettingPlace) -> String {
    match place {
        SettingPlace::Vault => "vault".into(),
        SettingPlace::Project(id) => format!("project {}", id.to_hex()),
        SettingPlace::Person(id) => format!("person {}", id.to_hex()),
        SettingPlace::Machine(id) => format!("machine {}", id.to_hex()),
        SettingPlace::Item(id) => format!("item {}", id.to_hex()),
        SettingPlace::Row(id) => format!("row {}", id.to_hex()),
        SettingPlace::PersonAtRow { row, person } => {
            format!("row {} person {}", row.to_hex(), person.to_hex())
        }
        SettingPlace::Circle(id) => format!("circle {}", id.to_hex()),
    }
}

fn value_text(value: &Value) -> String {
    let text = match value {
        Value::Bool(b) => b.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Text(t) => t.clone(),
        Value::Name(n) => n.to_string(),
        Value::Absent => "absent".into(),
        Value::List(_) | Value::Map(_) => format!("{value:?}"),
    };
    match text.char_indices().nth(VALUE_SHOWN) {
        None => text,
        Some((cut, _)) => format!(
            "{} ... (cut; {} bytes, hash {})",
            &text[..cut],
            text.len(),
            core_base::hex::encode(&core_base::fingerprint::file_hash(text.as_bytes())),
        ),
    }
}

/// The Grants `holder` holds, each of which the act ends.
fn grants_ended(read: &ReadState, holder: &Holder) -> Vec<Operand> {
    let standing = read.folded.grant.standing_of(holder);
    let of = |grant: &core_grant::Grant| {
        let role = grant.role.iter().map(|role| format!("role {role}"));
        let held = role.chain(grant.powers.iter().map(Name::to_string));
        format!(
            "{} at {}",
            held.collect::<Vec<_>>().join(", "),
            reach_text(&grant.reach)
        )
    };
    standing
        .into_iter()
        .map(|g| (TARGET_ENDS_GRANT, of(g)))
        .collect()
}

fn pin_operands(pin: &core_pack_api::Pin) -> Vec<Operand> {
    vec![
        (TARGET_PACK, pin.name.to_string()),
        (TARGET_VERSION, pin.version.to_string()),
        (TARGET_HASH, core_base::hex::encode(&pin.hash.0)),
    ]
}

fn pack_operands(read: &ReadState, verb: &Name, args: &[u8]) -> Option<Vec<Operand>> {
    if [
        pack_verbs::INSTALL,
        pack_verbs::UPGRADE,
        pack_verbs::REPLACE,
    ]
    .contains(verb)
    {
        let decl = declaration_brought(verb, args)?;
        let mut out = pin_operands(&decl.pin());
        let asks = decl.grant_asked.powers.iter();
        out.extend(asks.map(|power| (TARGET_ASKS, power.to_string())));
        if *verb == pack_verbs::REPLACE {
            let (_, row) = core_pack::read_row(&read.snapshot, &decl.name).ok()??;
            // Only a candidate is replaced (Pack's table of moves); the Grants it holds end with it.
            if !matches!(
                row.state,
                PackState::Candidate | PackState::RefusedCandidate
            ) {
                return None;
            }
            out.extend(grants_ended(
                read,
                &core_decls::grant::pack_holder(&decl.name),
            ));
        }
        return Some(out);
    }
    if *verb == part_a::pack::RECORD_VERDICT {
        let a: part_a::pack::VerdictArgs = whole(args)?;
        let verdict = if a.passed { "passed" } else { "failed" };
        return Some(vec![
            (TARGET_PACK, a.pack.to_string()),
            (TARGET_HASH, core_base::hex::encode(&a.hash.0)),
            (TARGET_VERDICT, verdict.into()),
        ]);
    }
    if *verb == part_a::pack::GIVE_GRANT {
        let a: part_a::pack::PackGrantArgs = whole(args)?;
        let (mut out, asks) = installed(read, &a.pack)?;
        // A pack that asks for no power is given none.
        if asks.is_empty() {
            return None;
        }
        out.push((TARGET_REACH, reach_text(&a.reach)));
        out.extend(asks);
        return Some(out);
    }
    if [
        pack_verbs::LIFT_HOLD,
        pack_verbs::SWITCH_ON,
        pack_verbs::SWITCH_OFF,
        pack_verbs::REMOVE,
    ]
    .contains(verb)
    {
        let pack: Name = whole(args)?;
        let (mut out, _) = installed(read, &pack)?;
        // Pack's own move from the state the pack stands in, made on nothing: one it refuses is not asked for.
        let (view, place) = (&read.snapshot, core_vault::log::log_place());
        if *verb == pack_verbs::REMOVE {
            out.extend(grants_ended(read, &core_decls::grant::pack_holder(&pack)));
        } else if *verb == pack_verbs::SWITCH_ON {
            core_pack::switch_on(view, &pack, place).ok()?;
        } else if *verb == pack_verbs::SWITCH_OFF {
            core_pack::switch_off(view, &pack, place).ok()?;
        } else {
            core_pack::lift_hold(view, &pack, place).ok()?;
        }
        return Some(out);
    }
    None
}

/// An installed pack as its catalogue row stands, and the powers its declaration in force asks. `None`: no such pack.
fn installed(read: &ReadState, pack: &Name) -> Option<(Vec<Operand>, Vec<Operand>)> {
    let (_, row) = core_pack::read_row(&read.snapshot, pack).ok()??;
    if matches!(row.state, PackState::Absent | PackState::Removed) {
        return None;
    }
    let Some(pin) = row.pin_in_force() else {
        return Some((vec![(TARGET_PACK, pack.to_string())], Vec::new()));
    };
    let asks = row
        .declaration(&pin.hash)
        .map(|decl| {
            let powers = decl.grant_asked.powers.iter();
            powers.map(|p| (TARGET_ASKS, p.to_string())).collect()
        })
        .unwrap_or_default();
    Some((pin_operands(&pin), asks))
}

/// Setting's own checks of the key, the place and the value, asked before anybody is.
fn setting_admits(
    read: &ReadState,
    key: &Name,
    place: SettingPlace,
    value: Option<&Value>,
    mode: WriteMode,
) -> bool {
    use core_setting::{ChangeSigner::Owner, clear_as, clear_pin_as, pin_as, set_as};
    let (view, keys) = (&read.snapshot, &read.tables.keys);
    let moved = match (mode, value.cloned()) {
        (WriteMode::Value, Some(v)) => set_as(view, keys, key, place, v, Owner, None),
        (WriteMode::Value, None) => clear_as(view, keys, key, place, Owner, None),
        (WriteMode::Pin, Some(v)) => pin_as(view, keys, key, place, v, Owner, None),
        (WriteMode::Pin, None) => clear_pin_as(view, keys, key, place, Owner, None),
    };
    moved.is_ok()
}

fn setting_operands(read: &ReadState, verb: &Name, args: &[u8]) -> Option<Vec<Operand>> {
    use core_decls::setting::{Slot, SlotValue};
    use part_a::setting::{CLEAR, MOVE_MARK, MarkMove, SET};
    let mode_shown =
        |mode: WriteMode| (mode == WriteMode::Pin).then(|| (TARGET_MODE, "pin".into()));
    if *verb == SET {
        let (a, proof, mode) = core_setting::decode_write_args::<SlotValue>(args).ok()?;
        // A governed write is its governor's own signed edit; a value or a place the key refuses is no change to ask for.
        if proof.is_some() || !setting_admits(read, &a.key, a.place, Some(&a.value), mode) {
            return None;
        }
        let mut out = vec![
            (TARGET_KEY, a.key.to_string()),
            (TARGET_AT, setting_place_text(&a.place)),
            (TARGET_VALUE, value_text(&a.value)),
        ];
        out.extend(mode_shown(mode));
        return Some(out);
    }
    if *verb == CLEAR {
        let (a, proof, mode) = core_setting::decode_write_args::<Slot>(args).ok()?;
        if proof.is_some() || !setting_admits(read, &a.key, a.place, None, mode) {
            return None;
        }
        let mut out = vec![
            (TARGET_KEY, a.key.to_string()),
            (TARGET_AT, setting_place_text(&a.place)),
        ];
        out.extend(mode_shown(mode));
        return Some(out);
    }
    if *verb == MOVE_MARK {
        let a: MarkMove = whole(args)?;
        let to = if a.to.is_normal() { "normal" } else { "risky" };
        return Some(vec![
            (TARGET_KEY, a.key.to_string()),
            (TARGET_VALUE, to.into()),
        ]);
    }
    None
}

/// The end the vault's default writes on an ordinary give to a person, counted from the yes; nothing where none does.
fn ends_by_default(read: &ReadState, kind: &GrantKind, holder: &Holder) -> Option<Operand> {
    if *kind != GrantKind::Ordinary || holder.kind != HolderKind::Person {
        return None;
    }
    let key = core_decls::grant::keys::PERSON_ACCESS_ENDS_AFTER_MS;
    let at = core_setting::ReadAt::vault();
    let after = core_setting::value_in_force(&read.snapshot, &read.tables.keys, &key, &at).ok()?;
    let ms = after.value.as_int()?;
    Some((
        TARGET_ENDS_AFTER,
        format!("{ms} ms after the yes, by {key}"),
    ))
}

fn grant_operands(read: &ReadState, verb: &Name, args: &[u8]) -> Option<Vec<Operand>> {
    use part_b::grant::{GIVE, GIVE_ROLE, Give, RoleArgs, TAKE_BACK, TakeBack};
    if *verb == GIVE {
        let a: Give = whole(args)?;
        let mut out = vec![
            (TARGET_HOLDER, holder_text(&a.holder)),
            (TARGET_REACH, reach_text(&a.reach)),
            (TARGET_KIND, format!("{:?}", a.kind)),
        ];
        out.extend(ends_by_default(read, &a.kind, &a.holder));
        out.extend(a.role.iter().map(|role| (TARGET_ROLE, role.to_string())));
        out.extend(a.powers.iter().map(|p| (TARGET_POWER, p.to_string())));
        let maxima = a.line_maxima.iter();
        out.extend(maxima.map(|(line, most)| {
            (
                TARGET_MAXIMUM,
                format!("line {} at most {most}", line.to_hex()),
            )
        }));
        out.extend(
            a.widens
                .iter()
                .map(|grant| (TARGET_GRANT, id_text(grant.0))),
        );
        return Some(out);
    }
    if *verb == GIVE_ROLE {
        let a: RoleArgs = whole(args)?;
        let mut out = vec![
            (TARGET_HOLDER, holder_text(&a.holder)),
            (TARGET_ROLE, a.role.to_string()),
            (TARGET_REACH, reach_text(&a.reach)),
        ];
        out.extend(ends_by_default(read, &GrantKind::Ordinary, &a.holder));
        return Some(out);
    }
    if *verb == TAKE_BACK {
        let a: TakeBack = whole(args)?;
        // The Grant as it stands now; one this vault does not hold is asked about with nobody.
        let (grant, _) = read.folded.grant.grant(&a.grant)?;
        let mut out = vec![
            (TARGET_GRANT, id_text(a.grant.0)),
            (TARGET_HOLDER, holder_text(&grant.holder)),
            (TARGET_REACH, reach_text(&grant.reach)),
        ];
        out.extend(
            grant
                .role
                .iter()
                .map(|role| (TARGET_ROLE, role.to_string())),
        );
        out.extend(grant.powers.iter().map(|p| (TARGET_POWER, p.to_string())));
        return Some(out);
    }
    None
}

fn machine_operands(read: &ReadState, verb: &Name, args: &[u8]) -> Option<Vec<Operand>> {
    use part_b::machine as m;
    if *verb == m::ANSWER {
        let a: m::AnswerArgs = whole(args)?;
        return Some(vec![
            (TARGET_MACHINE, id_text(a.machine.0)),
            (TARGET_PERSON, id_text(a.owner.0)),
            (TARGET_KIND, format!("{:?}", a.class)),
        ]);
    }
    if *verb == m::REMOVE || *verb == m::PICK_HOME {
        let a: m::MachineArgs = whole(args)?;
        let mut out = vec![(TARGET_MACHINE, id_text(a.machine.0))];
        if *verb == m::REMOVE {
            out.extend(grants_ended(read, &Holder::machine(a.machine.0)));
        }
        return Some(out);
    }
    if *verb == m::SET_RESIDENCE {
        let a: m::ResidenceArgs = whole(args)?;
        return Some(vec![
            (TARGET_MACHINE, id_text(a.machine.0)),
            (TARGET_VALUE, format!("{:?}", a.level)),
        ]);
    }
    if *verb == m::NAME_AGENT {
        let a: core_machine::acts::AgentNamed = whole(args)?;
        let mut out = vec![
            (TARGET_PERSON, id_text(a.agent.0)),
            (TARGET_MACHINE, id_text(a.machine.0)),
        ];
        out.extend(
            a.moved_from
                .map(|from| (TARGET_FROM_MACHINE, id_text(from.0))),
        );
        return Some(out);
    }
    None
}

fn is_profile_edit(verb: &Name) -> bool {
    [person::RENAME, person::EDIT_ALIASES, person::SET_OWN_FACE].contains(verb)
}

struct ProfileEdit {
    operands: Vec<Operand>,
    rows: Vec<(RowKey, Id)>,
}

/// Validate the exact edit with People's own rules, without applying the resulting batch.
fn profile_edit(
    read: &ReadState,
    verb: &Name,
    args: &[u8],
    requester: Option<&ProvedActor>,
) -> Option<ProfileEdit> {
    let view = &read.snapshot;
    let people = &read.folded.people;
    let place = core_vault::log::log_place();
    let mut operands = Vec::new();
    let mut rows = Vec::new();
    let target = if *verb == person::RENAME {
        let a: person::RenameArgs = whole(args)?;
        person::rename(view, people, a.person, &a.label, place).ok()?;
        operands.push((TARGET_LABEL, a.label));
        a.person
    } else if *verb == person::EDIT_ALIASES {
        let a: person::EditAliasesArgs = whole(args)?;
        person::edit_aliases(view, people, a.person, &a.add, &a.remove, place).ok()?;
        // Keep order, duplicates, empty lists and embedded delimiters unambiguous.
        operands.push((TARGET_ADD, format!("{:?}", a.add)));
        operands.push((TARGET_REMOVE, format!("{:?}", a.remove)));
        a.person
    } else {
        let a: person::SetFaceArgs = whole(args)?;
        let target = a.person?;
        person::set_person_face(view, people, target, a.face, place).ok()?;
        match a.face {
            Some(Face::File { file, version }) => {
                rows.extend(picture_rows(read, file, version, requester)?);
                operands.push((TARGET_FILE, file.to_hex()));
                operands.push((TARGET_VERSION, version.to_string()));
            }
            Some(Face::Number(n)) => operands.push((TARGET_FACE, n.to_string())),
            None => operands.push((TARGET_FACE, "clear".into())),
        }
        target
    };
    let key = RowKey::by_id(TABLE_ENTITY, target.0);
    let current = person::read_person(view, &target)?;
    let version = view.get(&key)?.version();
    rows.push((key, version));
    operands.push((TARGET_PERSON, id_text(target.0)));
    operands.push((TARGET_CURRENT_LABEL, current.label));
    Some(ProfileEdit { operands, rows })
}

/// Bind both the file entity and the particular edition, using the installed file pack's
/// declared read verb, version table, archive flag and blob binding.
fn picture_rows(
    read: &ReadState,
    file: Id,
    version: u64,
    requester: Option<&ProvedActor>,
) -> Option<[(RowKey, Id); 2]> {
    let key = RowKey::by_id(TABLE_ENTITY, file);
    let row = read.snapshot.get(&key)?;
    let (pack, kept) = read.tables.file_kinds.get(&row.kind)?;
    let kind = read.tables.kinds.get(&kept.version_kind)?;
    let edition = core_pack_api::file_version_key(kind.table.clone(), file, version);
    let verb = &read.verbs.get(&kept.read_verb)?.entry.decl;
    if let Some(actor) = requester {
        let holder = actor.holder();
        let power = judge::judge_power(read, verb, actor, Some(holder), &row.place).ok()?;
        let reader = judge::scope_of(read, &holder, &power.role_table);
        let shown = NarrowedView::new(read, BodyOf::Pack(pack.clone()), reader, Vec::new())
            .kept_rows_from(core_vault::log::log_place());
        shown.get(&key)?;
        shown.get(&edition)?;
    }
    let value = read.snapshot.get(&edition)?;
    if value.kind != kept.version_kind
        || !part_b::people::file_version_stands(kept, &edition, &value, version, &|k| {
            read.snapshot.blobs_of_row(k)
        })
    {
        return None;
    }
    Some([(key, row.version()), (edition, value.version())])
}

fn people_operands(verb: &Name, args: &[u8]) -> Option<Vec<Operand>> {
    use part_b::people as p;
    if [p::ACCEPT, p::DECLINE, p::WITHDRAW].contains(verb) {
        let a: p::InvitationArgs = whole(args)?;
        return Some(vec![(TARGET_INVITATION, id_text(a.invitation.0))]);
    }
    if *verb == p::PUT_OUT {
        let a: p::PutOutArgs = whole(args)?;
        return Some(vec![
            (TARGET_PERSON, id_text(a.person.0)),
            (TARGET_KIND, format!("{:?}", a.how)),
        ]);
    }
    let public_key = |key: &core_secret::PublicKey| core_base::hex::encode(&key.to_stored());
    if *verb == p::ENROL_KEY {
        let a = match whole::<p::EnrolPinnedKeyArgs>(args) {
            Some(a) => (a.person, a.key, a.class),
            None => whole::<p::EnrolKeyArgs>(args).map(|a| (a.person, a.key, a.class))?,
        };
        return Some(vec![
            (TARGET_PERSON, id_text(a.0.0)),
            (TARGET_PUBLIC_KEY, public_key(&a.1)),
            (TARGET_KIND, format!("{:?}", a.2)),
        ]);
    }
    if *verb == p::REMOVE_KEY {
        let a: p::RemoveKeyArgs = whole(args)?;
        return Some(vec![
            (TARGET_PERSON, id_text(a.person.0)),
            (TARGET_PUBLIC_KEY, public_key(&a.key)),
        ]);
    }
    None
}

fn schedule_operands(verb: &Name, args: &[u8]) -> Option<Vec<Operand>> {
    use part_a::schedule as s;
    if *verb != s::RUN_NOW {
        return None;
    }
    let a: s::JobRef = whole(args)?;
    let mut out = vec![(TARGET_JOB, a.job.to_string())];
    out.extend(a.subject.map(|id| (TARGET_SUBJECT, id.to_hex())));
    Some(out)
}

fn line_operands(verb: &Name, args: &[u8]) -> Option<Vec<Operand>> {
    use part_b::line as l;
    if *verb == l::OPEN {
        let a: core_line::LineSpec = whole(args)?;
        let mut out = vec![
            (TARGET_HOLDER, a.payer.to_hex()),
            (TARGET_KIND, format!("{:?} {}", a.unit.class, a.unit.name)),
            (TARGET_AT, place_text(&a.place)),
        ];
        out.extend(a.issuer.map(|m| (TARGET_MACHINE, id_text(m.0))));
        return Some(out);
    }
    if *verb == l::GIVE_BACK {
        let a: l::GiveBackArgs = whole(args)?;
        return Some(vec![
            (TARGET_HOLD, id_text(a.hold.0)),
            (TARGET_BASIS, format!("{:?}", a.why)),
        ]);
    }
    if *verb == l::WRITE_OFF {
        let a: l::WriteOffArgs = whole(args)?;
        return Some(vec![
            (TARGET_HOLD, id_text(a.hold.0)),
            (TARGET_VALUE, a.bound.to_string()),
        ]);
    }
    if *verb == l::MOVE_ISSUER {
        let a: l::MoveIssuerArgs = whole(args)?;
        return Some(vec![
            (TARGET_LINE, id_text(a.line.0)),
            (TARGET_MACHINE, id_text(a.to.0)),
            (TARGET_BASIS, format!("{:?}", a.basis)),
        ]);
    }
    None
}

fn secret_operands(verb: &Name, args: &[u8]) -> Option<Vec<Operand>> {
    use part_b::secret as s;
    if *verb == s::TAKE_BACK || *verb == s::ERASE {
        let a: s::SecretArgs = whole(args)?;
        return Some(vec![(TARGET_SECRET, id_text(a.secret.0))]);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::all;
    use core_gate_read::missing_power::{
        CORE_WRITE_POLICIES, CoreWritePolicy, core_write_policy, is_power_of_a_held_core_write,
        may_approve_always,
    };
    use std::collections::BTreeSet;

    /// Loss: a new write of the core is refused, or held, by nobody's decision.
    #[test]
    fn every_core_write_has_one_policy_and_no_read_has_any() {
        let verbs = all();
        let writes: BTreeSet<String> = verbs
            .iter()
            .filter(|v| v.decl.is_write())
            .map(|v| v.decl.name.to_string())
            .collect();
        let table: BTreeSet<String> = CORE_WRITE_POLICIES
            .iter()
            .map(|(n, _)| n.to_string())
            .collect();
        assert_eq!(writes, table);
        for read in verbs.iter().filter(|v| !v.decl.is_write()) {
            assert_eq!(
                core_write_policy(&read.decl.name),
                None,
                "{}",
                read.decl.name
            );
        }
    }

    /// Loss: a yes to one act hands on the everyday power over a whole place, or an ask is reserved by the wrong key.
    #[test]
    fn a_standing_yes_never_gives_a_power_other_work_shares() {
        use core_decls::grant::powers;
        for v in all().iter().filter(|v| v.decl.is_write()) {
            let decl = &v.decl;
            let held = matches!(
                core_write_policy(&decl.name),
                Some(
                    CoreWritePolicy::RunsAsRequester { .. }
                        | CoreWritePolicy::CommittedByOwner
                        | CoreWritePolicy::SettingWrite
                )
            );
            if !held {
                continue;
            }
            assert!(
                is_power_of_a_held_core_write(&decl.power),
                "{} asks {}",
                decl.name,
                decl.power
            );
            let broad = [powers::WORK, powers::READ, powers::GIVE, powers::SHARE_OWN];
            assert!(
                !(may_approve_always(&decl.name) && broad.contains(&decl.power)),
                "Always allow of {} would give {}",
                decl.name,
                decl.power
            );
        }
    }
}
