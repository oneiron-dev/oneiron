//! The compiled body. Every verb acts at the call's place: it writes there and reads only rows inside it; a slate
//! out of reach answers as one that is not there. A write answers ids, counts and states, never the rows' words.
//! The one yes writes the slate's own state only: the core's writes it names (a Grant, mode rows, Setting values,
//! a line) wait for need G6.

use crate::charter;
use crate::declaration::declaration;
use crate::delta::{self, Unfit};
use crate::draft::{DraftKeys, Rulings, draft};
use crate::forms::*;
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The id of a slate: a fingerprint of the act that drafted it (a repeat of the act meets the same row).
const SLATE_ID: Purpose = Purpose::new("slate.slate.id");

/// A slate as stored in `slate.slate`, by name (`Draft::in_form`): a field added later takes a default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredSlate {
    pub description: Description,
    pub description_hash: Id,
    pub rows: Vec<SlateRow>,
    pub rows_hash: Id,
    pub state: SlateState,
    pub revises: Option<Id>,
    pub dropped: Vec<Subject>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub powers_widened: bool,
}

/// A charter's compiled rows and stamp, keyed `<the charter entity's key>/rows`, erased with the charter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredCharterRows {
    pub agent: Id,
    pub rows: Vec<CharterRow>,
    pub text_hash: Id,
    pub rows_hash: Id,
    /// The two hashes the Owner's yes bound; `None` while staged.
    pub stamped: Option<(Id, Id)>,
}

#[derive(Clone, Debug)]
pub struct SlateBody {
    declaration: Declaration,
    pin: Pin,
}

impl SlateBody {
    pub fn new() -> SlateBody {
        let declaration = declaration();
        let pin = declaration.pin();
        SlateBody { declaration, pin }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("every kind the body writes is declared")
    }

    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its form")))
    }

    /// The drafter's keys from the values in force; a value that does not read takes the key's strictest.
    fn draft_keys(&self, cx: &ActContext) -> DraftKeys {
        let value = |key: &Name| {
            let decl = self.declaration.keys.iter().find(|k| &k.name == key);
            cx.settings.get(key).cloned().or_else(|| decl.map(|k| k.default.clone()))
        };
        let strict = DraftKeys::default();
        DraftKeys {
            default_mode: match value(&keys::DEFAULT_MODE) {
                Some(Value::Name(n)) => mode_named(n.as_str()).unwrap_or(strict.default_mode),
                _ => strict.default_mode,
            },
            offer_never_ask: matches!(value(&keys::OFFER_NEVER_ASK), Some(Value::Bool(true))),
            min_actors: match value(&keys::RULINGS_MIN_ACTORS) {
                Some(Value::Int(n)) => u32::try_from(n.max(1)).unwrap_or(u32::MAX),
                _ => u32::MAX,
            },
            private_ceiling: match value(&keys::PRIVATE_CLASS_CEILING) {
                Some(Value::Name(n)) => class_named(n.as_str()).unwrap_or(DataClass::Public),
                _ => DataClass::Public,
            },
        }
    }

    /// Every slate inside the call's place, as the view gives them.
    fn slates(&self, cx: &ActContext, view: &dyn View) -> Vec<(Id, Row, StoredSlate)> {
        view.scan(&kinds::TABLE_SLATE, b"")
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::SLATE && row.place.is_inside(&cx.place))
            .filter_map(|(key, row)| Some((Id::from_stored(&key)?, row.clone(), row.read_in_form::<StoredSlate>().ok()?)))
            .collect()
    }

    fn slate(&self, cx: &ActContext, view: &dyn View, id: Id) -> Result<(Row, StoredSlate), Refusal> {
        let no_such = || Refusal::new(words::NO_SUCH_SLATE, "no slate with that id is shown at this place");
        let row = view.get(&slate_key(id)).ok_or_else(no_such)?;
        if row.kind != kinds::SLATE || !row.place.is_inside(&cx.place) {
            return Err(no_such());
        }
        let stored = row.read_in_form::<StoredSlate>().map_err(|_| no_such())?;
        Ok((row, stored))
    }

    /// The Owner's earlier answers: the newest accepted slate of each actor but `except`, inside the call's place.
    fn rulings(&self, cx: &ActContext, view: &dyn View, except: Option<Id>) -> Rulings {
        let mut newest: BTreeMap<Id, (u64, StoredSlate)> = BTreeMap::new();
        for (_, row, s) in self.slates(cx, view) {
            if s.state != SlateState::Accepted || Some(s.description.actor) == except {
                continue;
            }
            let at = row.stamp.when.0;
            if newest.get(&s.description.actor).is_none_or(|(held, _)| at > *held) {
                newest.insert(s.description.actor, (at, s));
            }
        }
        Rulings::count(newest.values().map(|(_, s)| (&s.description, s.rows.as_slice())))
    }

    fn put_slate(&self, cx: &ActContext, id: Id, expected: Expected, stored: &StoredSlate) -> Result<Batch, Refusal> {
        let key = slate_key(id);
        let draft = Draft::in_form(key.clone(), kinds::SLATE, cx.place, stored)
            .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the slate does not encode in its stored form"))?;
        Ok(Batch::new().expect(key, expected).put(draft))
    }

    fn draft_verb(&self, cx: &ActContext, view: &dyn View, args: DraftArgs) -> Result<Answer, Refusal> {
        fit(&args.description)?;
        let rows = draft(&args.description, &self.rulings(cx, view, Some(args.description.actor)), &self.draft_keys(cx));
        let id = Id::of(SLATE_ID, &[&cx.act.to_stored()]);
        let stored = StoredSlate {
            description_hash: delta::description_hash(&args.description),
            rows_hash: delta::rows_hash(&rows),
            description: args.description,
            rows,
            state: SlateState::Drafted,
            revises: None,
            dropped: Vec::new(),
            powers_widened: false,
        };
        let batch = self.put_slate(cx, id, Expected::Absent, &stored)?;
        answered(id, &stored, batch)
    }

    fn edit(&self, cx: &ActContext, view: &dyn View, args: EditArgs) -> Result<Answer, Refusal> {
        if args.changes.len() > bounds::CHANGES {
            return Err(Refusal::new(words::TOO_LARGE, format!("an edit holds at most {} changes", bounds::CHANGES)));
        }
        let (row, mut s) = self.slate(cx, view, args.slate)?;
        drafted(&s)?;
        if s.rows_hash != args.rows_hash {
            return Err(hash_differs("the rows"));
        }
        for (subject, mode) in args.changes {
            let r = s.rows.iter_mut().find(|r| r.subject == subject).ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "the slate has no row for that thing"))?;
            r.mode = mode;
            r.changed_by_owner = true;
        }
        s.rows_hash = delta::rows_hash(&s.rows);
        let batch = self.put_slate(cx, args.slate, Expected::Version(row.version()), &s)?;
        answered(args.slate, &s, batch)
    }

    fn discard(&self, cx: &ActContext, view: &dyn View, args: SlateRef) -> Result<Answer, Refusal> {
        let (row, mut s) = self.slate(cx, view, args.slate)?;
        drafted(&s)?;
        s.state = SlateState::Discarded;
        let batch = self.put_slate(cx, args.slate, Expected::Version(row.version()), &s)?;
        answered(args.slate, &s, batch)
    }

    /// The one yes. FIX 988, FIX 9304: it names both hashes; a description that drifted since the draft, or rows
    /// edited since, are refused. SLATE-I8: the actor the slate bounds does not accept it.
    // G6: the core's writes the yes names (the give of a Grant, a mode row for each thing, Setting values, a maximum
    // on a line) are not reachable from a body as one list under one ask; this verb writes the slate's state only.
    fn accept(&self, cx: &ActContext, view: &dyn View, args: AcceptArgs) -> Result<Answer, Refusal> {
        let (row, mut s) = self.slate(cx, view, args.slate)?;
        drafted(&s)?;
        if s.description_hash != args.description_hash {
            return Err(hash_differs("the description"));
        }
        if s.rows_hash != args.rows_hash {
            return Err(hash_differs("the rows"));
        }
        if cx.actor.id == s.description.actor {
            return Err(Refusal::new(words::OWN_REACH, "nobody accepts a slate that widens their own reach"));
        }
        s.state = SlateState::Accepted;
        let mut batch = self.put_slate(cx, args.slate, Expected::Version(row.version()), &s)?;
        // The yes on our own agent's slate stamps its charter as it reads now (FIX 8753).
        if s.description.kind == ActorKind::OwnAgent
            && let Some((key, crow, mut c)) = self.charter_rows(cx, view, s.description.actor)
        {
            c.stamped = Some((c.text_hash, c.rows_hash));
            let d = Draft::in_form(key.clone(), kinds::CHARTER_ROWS, crow.place, &c)
                .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the charter rows do not encode"))?;
            batch = batch.expect(key, Expected::Version(crow.version())).put(d);
        }
        answered(args.slate, &s, batch)
    }

    fn diff(&self, cx: &ActContext, view: &dyn View, args: DiffArgs) -> Result<Answer, Refusal> {
        fit(&args.description)?;
        let (_, from) = self.slate(cx, view, args.from)?;
        if from.state != SlateState::Accepted {
            return Err(Refusal::new(words::NOT_ACCEPTED, "a diff is made against an accepted slate"));
        }
        if from.description.actor != args.description.actor {
            return Err(Refusal::new(words::NO_SUCH_SLATE, "that slate bounds another actor"));
        }
        let keys = self.draft_keys(cx);
        let drafted_rows = draft(&args.description, &self.rulings(cx, view, Some(args.description.actor)), &keys);
        let d = delta::diff(&from.description, &from.rows, &args.description, drafted_rows);
        let id = Id::of(SLATE_ID, &[&cx.act.to_stored()]);
        let (asked_again, carried, dropped) = (d.count(RowAsk::AskedAgain), d.count(RowAsk::Carried), d.dropped.len() as u32);
        let powers_widened = delta::powers_widen(&from.description, &args.description);
        let state = if d.reaches_no_further(powers_widened) { SlateState::Accepted } else { SlateState::Drafted };
        let stored = StoredSlate {
            description_hash: delta::description_hash(&args.description),
            rows_hash: delta::rows_hash(&d.rows),
            description: args.description,
            rows: d.rows,
            // FIX 8681, FIX 6041: reaching no further, it stands under his yes on the slate it revises.
            state,
            revises: Some(args.from),
            dropped: d.dropped,
            powers_widened,
        };
        let batch = self.put_slate(cx, id, Expected::Absent, &stored)?;
        let out = DiffAnswer { slate: id, state: stored.state, description_hash: stored.description_hash, rows_hash: stored.rows_hash, asked_again, carried, dropped, powers_widened };
        Ok(Answer { output: encode(&out), batch, ..Answer::default() })
    }

    fn charter_origin(agent: Id) -> Vec<u8> {
        let mut o = b"charter/".to_vec();
        o.extend_from_slice(&agent.to_stored());
        o
    }

    /// The compiled rows of an agent's charter inside the call's place.
    fn charter_rows(&self, cx: &ActContext, view: &dyn View, agent: Id) -> Option<(RowKey, Row, StoredCharterRows)> {
        view.scan(&kinds::TABLE_CHARTER_ROWS, b"")
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::CHARTER_ROWS && row.place.is_inside(&cx.place))
            .filter_map(|(key, row)| Some((RowKey::new(kinds::TABLE_CHARTER_ROWS, key), row.clone(), row.read_in_form::<StoredCharterRows>().ok()?)))
            .find(|(_, _, c)| c.agent == agent)
    }

    /// The text into rows by the grammar, staged for the Owner: the text is the charter entity's document; the rows
    /// and both hashes sit beside it, unstamped until the yes.
    fn charter_compile(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: CharterArgs) -> Result<Answer, Refusal> {
        if args.text.len() > bounds::CHARTER_BYTES || args.text.lines().count() > bounds::CHARTER_LINES {
            return Err(Refusal::new(words::TOO_LARGE, format!("a charter has at most {} bytes and {} lines", bounds::CHARTER_BYTES, bounds::CHARTER_LINES)));
        }
        let compiled = charter::compile(&args.text).map_err(|i| Refusal::new(words::CHARTER_UNREADABLE, format!("line {}: {}", i.line, i.why)))?;
        // The text is stated by the person who calls, or written by an agent.
        let (class, source) = if cx.actor.kind == HolderKind::Person { (WriterClass::Human, Source::UserStated) } else { (WriterClass::Agent, Source::Generated) };
        let new = NewEntity {
            origin: Self::charter_origin(args.agent),
            place: cx.place,
            label: "charter".into(),
            fields: Default::default(),
            level: level::PRIVATE,
            document: Some(args.text),
            source,
            written_from: Vec::new(),
        };
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class }, at: cx.at };
        let (EntityId(entity), mut batch) = core.memory().put_entity(view, self.kind(&kinds::CHARTER), &writer, new)?;
        let mut key = entity.to_stored().to_vec();
        key.extend_from_slice(b"/rows");
        let key = RowKey::new(kinds::TABLE_CHARTER_ROWS, key);
        let before = view.get(&key);
        let expected = before.as_ref().map_or(Expected::Absent, |r| Expected::Version(r.version()));
        // The earlier stamp is kept as it was: after a change of the text or the rows it no longer matches (FIX 8753).
        let stamped = before.and_then(|r| r.read_in_form::<StoredCharterRows>().ok()).and_then(|c| c.stamped);
        let stored = StoredCharterRows { agent: args.agent, rows: compiled.rows.clone(), text_hash: compiled.text_hash, rows_hash: compiled.rows_hash, stamped };
        let d = Draft::in_form(key.clone(), kinds::CHARTER_ROWS, cx.place, &stored)
            .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the charter rows do not encode"))?;
        batch = batch.expect(key, expected).put(d);
        let out = CharterAnswer { charter: entity, text_hash: compiled.text_hash, rows_hash: compiled.rows_hash, rows: compiled.rows.len() as u32 };
        Ok(Answer { output: encode(&out), batch, ..Answer::default() })
    }

    fn read(&self, cx: &ActContext, view: &dyn View, args: ReadArgs) -> Result<Answer, Refusal> {
        let seen = |(id, _, s): (Id, Row, StoredSlate)| SlateSeen {
            slate: id,
            actor: s.description.actor,
            kind: s.description.kind,
            state: s.state,
            description_hash: s.description_hash,
            rows_hash: s.rows_hash,
            rows: s.rows,
            powers: s.description.powers,
            revises: s.revises,
            dropped: s.dropped,
            powers_widened: s.powers_widened,
        };
        let answer = match args {
            ReadArgs::Slate { slate } => ReadAnswer::Slates(self.slates(cx, view).into_iter().filter(|(id, ..)| *id == slate).map(seen).collect()),
            ReadArgs::SlatesOf { actor } => {
                ReadAnswer::Slates(self.slates(cx, view).into_iter().filter(|(_, _, s)| s.description.actor == actor).map(seen).collect())
            }
            ReadArgs::Charter { agent } => ReadAnswer::Charter(self.charter_seen(cx, view, agent)),
            ReadArgs::Rulings => ReadAnswer::Rulings(
                self.rulings(cx, view, None)
                    .by_trait
                    .into_iter()
                    .flat_map(|(t, counts)| {
                        counts.into_iter().filter_map(move |(mode, n)| mode.map(|m| RulingSeen { trait_of_row: t, chose: m, answers: n, actors: n }))
                    })
                    .collect(),
            ),
        };
        Ok(Answer { output: encode(&answer), batch: Batch::new(), ..Answer::default() })
    }

    fn charter_seen(&self, cx: &ActContext, view: &dyn View, agent: Id) -> Option<CharterSeen> {
        let (key, _, c) = self.charter_rows(cx, view, agent)?;
        let entity = Id::from_stored(key.key.strip_suffix(b"/rows")?)?;
        core_pack_api::rows::memory::read_entity(view, &EntityId(entity))?;
        // SLATE-CR-1: the contract gives a body no read of an entity's document, so the text is not answered and the
        // stamp is checked against the hashes kept at the compile, not against the document as it reads now.
        let in_force = c.stamped == Some((c.text_hash, c.rows_hash)) && c.rows_hash == charter::rows_hash(&c.rows);
        Some(CharterSeen { charter: entity, agent, text: String::new(), rows: c.rows, text_hash: c.text_hash, rows_hash: c.rows_hash, in_force })
    }
}

impl Default for SlateBody {
    fn default() -> Self {
        SlateBody::new()
    }
}

impl CompiledBody for SlateBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name {
            n if n == &verbs::DRAFT => self.draft_verb(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::EDIT => self.edit(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::DISCARD => self.discard(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::ACCEPT => self.accept(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::DIFF => self.diff(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::CHARTER_COMPILE => self.charter_compile(cx, view, core, self.args(n, cx, input)?),
            n if n == &verbs::READ => self.read(cx, view, self.args(n, cx, input)?),
            _ => Err(no_such_entry(name)),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

pub fn slate_key(id: Id) -> RowKey {
    RowKey::new(kinds::TABLE_SLATE, id.to_stored().to_vec())
}

fn fit(d: &Description) -> Result<(), Refusal> {
    delta::check(d).map_err(|u| match u {
        Unfit::TooLarge => Refusal::new(
            words::TOO_LARGE,
            format!(
                "a description has at most {} things and {} powers, a name 1 to {} bytes, a thing at most {} header parameters",
                bounds::THINGS,
                bounds::POWERS,
                bounds::NAME_BYTES,
                bounds::HEADER_PARAMETERS
            ),
        ),
        Unfit::DuplicateThing => Refusal::new(words::DUPLICATE_THING, "two things of the description share a name"),
        Unfit::NoThing => Refusal::new(words::NO_THING, "a tool server's description names at least one thing"),
    })
}

fn drafted(s: &StoredSlate) -> Result<(), Refusal> {
    if s.state == SlateState::Drafted { Ok(()) } else { Err(Refusal::new(words::NOT_DRAFTED, format!("the slate is {:?}", s.state))) }
}

fn hash_differs(what: &str) -> Refusal {
    Refusal::new(words::HASH_DIFFERS, format!("{what} named are not the slate's as stored"))
}

fn answered(id: Id, s: &StoredSlate, batch: Batch) -> Result<Answer, Refusal> {
    let out = SlateAnswer { slate: id, state: s.state, description_hash: s.description_hash, rows_hash: s.rows_hash, rows: s.rows.len() as u32 };
    Ok(Answer { output: encode(&out), batch, ..Answer::default() })
}

fn mode_named(n: &str) -> Option<Mode> {
    match n {
        "always_allow" => Some(Mode::AlwaysAllow),
        "ask_when_unsure" => Some(Mode::AskWhenUnsure),
        "always_ask" => Some(Mode::AlwaysAsk),
        "never_allow" => Some(Mode::NeverAllow),
        _ => None,
    }
}

fn class_named(n: &str) -> Option<DataClass> {
    match n {
        "public" => Some(DataClass::Public),
        "personal" => Some(DataClass::Personal),
        "secret" => Some(DataClass::Secret),
        _ => None,
    }
}

fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: plain data")
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the slate pack has no verb {name}"))
}
