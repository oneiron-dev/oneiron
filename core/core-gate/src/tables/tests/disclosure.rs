use super::super::keys;
use super::P;
use crate::core_body::part_a::scope::{ADD_TO_ROOM, LEAVE_ROOM, MAKE_ROOM, Nothing, RoomAdd};
use crate::core_body::part_b::grant::{GIVE, Give};
use crate::open::vault_place;
use crate::types::CallAnswer;
use crate::walk::bench::{Bench, at, done, done_as, open_with};
use crate::walk::verbs::{Call, verbs};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::{GrantKind, Holder, Reach, powers};
use core_decls::setting::Value;
use core_memory::shapes::{KIND_LINEAGE, KIND_RECORD, TABLE_RECORD};
use core_memory::{Lineage, SourceMark, lineage_key};
use core_pack_api::{
    ActInput, Answer, Audience, BodyForm, Declaration, PlaceFrom, ShownTo, VerbDecl, Version,
};
use core_people::PersonId;
use core_rows::memory::{RecordBody, Source, Writer, WriterClass};
use core_rows::readers::Readers;
use core_rows::scope::{Axis, Moment, Place, level};
use core_rows::store::{Batch, Change, Draft, KindDecl, RowKey, Shape, Stamp};
use core_scope::log::History;
use core_setting::SettingPlace;
use proofs_host::openings::plain as frame;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

pub(super) const OUTER: Name = Name::new("p10viewer.outer");
pub(super) const CALLER: Name = Name::new("p10viewer.caller");
pub(super) const GET: Name = Name::new("p10viewer.get");
pub(super) const GET_AUD: Name = Name::new("p10viewer.get_audience");
pub(super) const GET_AT: Name = Name::new("p10viewer.get_at");
pub(super) const REFUSE: Name = Name::new("p10viewer.refuse");
pub(super) const REFUSE_AUD: Name = Name::new("p10viewer.refuse_audience");
pub(super) const REFUSE_AT: Name = Name::new("p10viewer.refuse_at");
pub(super) const SCAN: Name = Name::new("p10viewer.scan");
pub(super) const SCAN_AUD: Name = Name::new("p10viewer.scan_audience");
pub(super) const ENDS_IN: Name = Name::new("p10viewer.ends_in");
pub(super) const ENDS_IN_AUD: Name = Name::new("p10viewer.ends_in_audience");
pub(super) const LOGIN: Name = Name::new("p10viewer.login");
pub(super) const EXFIL: Name = Name::new("p10viewer.exfil");
pub(super) const HIDDEN: Name = Name::new("p10viewer.not_visible");
pub(super) const OPT_IN: &str = "owner_present_tier_b";
const PLAIN: Name = Name::new("p10viewer.plain");
const FORM: Name = Name::new("p10viewer.form");

fn declaration() -> Declaration {
    let mut d = Declaration::new(Name::new("p10viewer"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds.push(KindDecl::new(PLAIN, PLAIN, Shape::Table));
    d.words.error_words = vec![HIDDEN, EXFIL];
    d.runs_caller_program = vec![OUTER, CALLER];
    for name in [CALLER, GET, REFUSE, SCAN, ENDS_IN, LOGIN] {
        d.verbs.push(VerbDecl::read(name, FORM, FORM));
    }
    for name in [
        OUTER,
        GET_AUD,
        GET_AT,
        REFUSE_AUD,
        REFUSE_AT,
        SCAN_AUD,
        ENDS_IN_AUD,
    ] {
        let mut verb = VerbDecl::read(name.clone(), FORM, FORM);
        verb.shows_to = ShownTo::Input {
            people: true,
            contacts: false,
        };
        if name == GET_AT || name == REFUSE_AT {
            verb.place = PlaceFrom::Input;
        }
        d.verbs.push(verb);
    }
    d
}

type Request = (Name, ActInput);
type Encoded = (Name, Vec<u8>);

// ActInput ends with an optional deadline. Give each inner frame its own byte boundary.
fn encode((verb, frame): Request) -> Encoded {
    (verb, frame.encode())
}

type Reply = Result<Vec<u8>, Refusal>;

#[derive(Serialize, Deserialize)]
pub(super) enum Program {
    Relay(Encoded),
    Catch(Encoded, Option<Encoded>),
}

impl Program {
    pub(super) fn catch(first: Request, follow: Option<Request>) -> Self {
        Self::Catch(encode(first), follow.map(encode))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Observed {
    pub first: Reply,
    pub follow: Option<Reply>,
}

pub(super) struct Viewer {
    pub logins: Mutex<Vec<Observed>>,
}

impl Viewer {
    fn call(
        &self,
        Call {
            verb: name,
            view,
            input,
            core,
            ..
        }: Call<'_>,
    ) -> Result<Answer, Refusal> {
        let input: ActInput = postcard::from_bytes(input).unwrap();
        if *name == OUTER || *name == CALLER {
            let read =
                |(verb, frame): Encoded| core.read_as_viewer(&verb, &frame).map(|r| r.output);
            let output = match postcard::from_bytes(&input.args).unwrap() {
                Program::Relay(request) => read(request)?,
                Program::Catch(first, follow) => {
                    let login = first.0 == LOGIN;
                    let seen = Observed {
                        first: read(first),
                        follow: follow.map(read),
                    };
                    if login {
                        self.logins.lock().unwrap().push(seen.clone());
                    }
                    postcard::to_allocvec(&seen).unwrap()
                }
            };
            return Ok(Answer {
                output,
                ..Answer::default()
            });
        }
        if *name == SCAN || *name == SCAN_AUD {
            let mut texts: Vec<_> = view
                .scan(&TABLE_RECORD, &[])
                .into_iter()
                .filter_map(|(_, row)| row.read::<RecordBody>().map(|r| r.text))
                .collect();
            texts.sort();
            return Ok(Answer {
                output: postcard::to_allocvec(&texts).unwrap(),
                ..Answer::default()
            });
        }
        let key: RowKey = postcard::from_bytes(&input.args).unwrap();
        let row = view.get(&key).ok_or_else(|| Refusal::new(HIDDEN, "none"))?;
        let plain = String::from_utf8_lossy(&row.body);
        if *name == LOGIN {
            return Err(Refusal::new(
                crate::effect::words::REQUEST_CARRIES_LOGIN,
                format!("LOGIN_EXFIL:{plain}"),
            ));
        }
        if *name == ENDS_IN || *name == ENDS_IN_AUD {
            let word = Name::parse(&format!("leak.{plain}")).unwrap();
            return Ok(Answer {
                ends_in: Some(word),
                ..Answer::default()
            });
        }
        if *name == REFUSE || *name == REFUSE_AUD || *name == REFUSE_AT {
            let text = if key.table == TABLE_RECORD {
                row.read::<RecordBody>().unwrap().text
            } else {
                plain.into_owned()
            };
            return Err(Refusal::new(EXFIL, format!("EXFIL:{text}")));
        }
        assert!(*name == GET || *name == GET_AUD || *name == GET_AT);
        Ok(Answer {
            output: row.body,
            ..Answer::default()
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Room {
    pub at: Place,
    pub id: Id,
}

pub(super) fn family() -> Place {
    Place {
        facet: Axis::One(Id::of(P, &[b"family"])),
        ..vault_place()
    }
}

pub(super) fn viewer() -> (Bench, PersonId, Room, Arc<Viewer>) {
    let decl = declaration();
    let body = Arc::new(Viewer {
        logins: Mutex::default(),
    });
    let observed = body.clone();
    let viewer = verbs(decl.pin(), move |call| observed.call(call));
    let mut b = open_with(vec![decl.clone()], vec![Arc::new(viewer)]);
    b.install(&decl);
    let guest = b.admit("guest");
    let room = b.room("mixed", &[guest]);
    (b, guest, room, body)
}

impl Bench {
    pub(super) fn room(&mut self, label: &str, people: &[PersonId]) -> Room {
        let at = Place {
            relationship: Axis::One(Id::of(P, &[label.as_bytes()])),
            ..vault_place()
        };
        let input = ActInput {
            place: Some(at),
            ..frame(&Nothing)
        };
        let id = done_as(self.issue(MAKE_ROOM, vault_place(), input));
        for who in people {
            let add = RoomAdd {
                room: id,
                who: who.0,
                history: History::Full,
                role: None,
            };
            let input = ActInput {
                place: Some(at),
                ..frame(&add)
            };
            done(self.issue(ADD_TO_ROOM, vault_place(), input));
        }
        Room { at, id }
    }

    pub(super) fn leave(&mut self, room: Room) {
        let input = ActInput {
            place: Some(room.at),
            ..frame(&room.id)
        };
        done(self.issue(LEAVE_ROOM, vault_place(), input));
    }

    pub(super) fn give_read(&mut self, who: PersonId, room: Room) {
        let grant = Give {
            holder: Holder::person(who),
            role: None,
            powers: [powers::READ].into(),
            reach: Reach::At(room.at),
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        done(self.issue(GIVE, vault_place(), frame(&grant)));
    }

    pub(super) fn roster(&self, room: Room, guest: PersonId, owner_present: bool) {
        let state = self.gate.read_state(at(self.now));
        let roster = crate::judge::destination_roster_for_read(&state, &room.at);
        assert!(roster.member(&guest.0).is_some());
        assert_eq!(
            roster.member(&self.gate.folded.owners()[0].0).is_some(),
            owner_present
        );
    }

    // Inject legacy or malformed rows that cannot be created by a normal pack call.
    // Refold as on reopen so the next call sees this exact store revision.
    fn seed(&mut self, label: &str, ms: u64, batch: Batch) {
        self.seed_as(self.gate.folded.owners()[0], label, ms, batch);
    }
    pub(super) fn seed_as(&mut self, writer: PersonId, label: &str, ms: u64, batch: Batch) {
        let gate = &mut self.gate;
        let stamp = Stamp {
            who: writer.0,
            when: Moment(ms),
            basis: Id::of(P, &[label.as_bytes()]),
            machine: gate.machine,
        };
        let committed = gate
            .writer
            .handle
            .apply(Change::from_batch(batch, &stamp))
            .unwrap();
        let cx = crate::folded::FoldContext {
            tables: &gate.tables,
            times: at(ms),
            machine: gate.machine,
            copy: &gate.copy,
        };
        let mut folded = gate
            .with_mldsa87(|| crate::open::fold_at_open(&gate.store.snapshot(), &cx))
            .unwrap();
        folded.store_seq = committed.seq;
        gate.folded = Arc::new(folded);
    }

    pub(super) fn profile(&mut self, profile: &str) {
        self.now += 10;
        let batch = core_setting::set(
            &self.gate.store.snapshot(),
            &self.gate.tables.keys,
            &keys::DISCLOSURE_PROFILE,
            SettingPlace::Vault,
            Value::Text(profile.into()),
        )
        .unwrap();
        self.seed(profile, self.now, batch);
    }

    pub(super) fn plain(&mut self, place: Place, text: &str) -> RowKey {
        let key = RowKey::by_id(PLAIN, Id::of(P, &[text.as_bytes()]));
        self.seed(
            text,
            2060,
            Batch::new().put(Draft::new(
                key.clone(),
                PLAIN,
                place,
                text.as_bytes().to_vec(),
            )),
        );
        key
    }

    pub(super) fn record(
        &mut self,
        place: Place,
        band: u8,
        text: &str,
        readers: Option<Readers>,
    ) -> RowKey {
        let key = RowKey::by_id(TABLE_RECORD, Id::of(P, &[text.as_bytes()]));
        let body = record_bytes(self.gate.folded.owners()[0], text, band);
        let row = Draft::new(key.clone(), KIND_RECORD, place, body).with_readers(readers);
        self.seed(text, 2050, Batch::new().put(row));
        key
    }

    pub(super) fn lineage(&mut self, place: Place, key: &RowKey, bytes: Vec<u8>) {
        let draft = Draft::new(lineage_key(key), KIND_LINEAGE, place, bytes);
        self.seed("lineage", 2061, Batch::new().put(draft));
    }

    pub(super) fn caught(
        &mut self,
        place: Place,
        audience: &[Audience],
        first: Request,
        follow: Option<Request>,
    ) -> Observed {
        let input = ActInput {
            audience: audience.to_vec(),
            ..frame(&Program::catch(first, follow))
        };
        done_as(self.issue(OUTER, place, input))
    }

    pub(super) fn scan_records(
        &mut self,
        room: Room,
        audience: &[Audience],
        inner: Request,
    ) -> Vec<String> {
        let input = ActInput {
            audience: audience.to_vec(),
            ..frame(&Program::Relay(encode(inner)))
        };
        done_as(self.issue(OUTER, room.at, input))
    }
}

pub(super) fn lineage(source: &RowKey, mark: SourceMark) -> Vec<u8> {
    postcard::to_allocvec(&Lineage {
        written_from: [source.clone()].into(),
        sources: [(source.clone(), mark)].into(),
        sealed: None,
        kept_levels: BTreeMap::new(),
    })
    .unwrap()
}

pub(super) struct Records {
    pub shared: RowKey,
    pub private: RowKey,
    pub protected: Vec<(&'static str, RowKey)>,
    pub tier_a_source: Vec<u8>,
}

pub(super) fn records(b: &mut Bench, room: Room) -> Records {
    let shared = b.record(room.at, level::PRIVATE, "shared-tier-b", None);
    let private = b.record(family(), level::PRIVATE, "family-tier-b", None);
    let restricted = b.record(family(), level::RESTRICTED, "SECRET_TIER_A_PAYLOAD", None);
    let sealed = b.record(family(), level::SEALED, "SECRET_SEALED_PAYLOAD", None);
    let derived = b.record(
        family(),
        level::PRIVATE,
        "SECRET_DERIVED_FROM_A_PAYLOAD",
        None,
    );
    let tier_a_source = lineage(
        &restricted,
        SourceMark::Seen {
            place: family(),
            written: Moment(2050),
            level: level::RESTRICTED,
        },
    );
    b.lineage(family(), &derived, tier_a_source.clone());
    let owner = Some(Readers::named([b.gate.folded.owners()[0].0]));
    let held_a = b.record(
        room.at,
        level::RESTRICTED,
        "SECRET_HELD_RESTRICTED",
        owner.clone(),
    );
    let held_b = b.record(room.at, level::PRIVATE, "SECRET_HELD_PRIVATE", owner);
    let corrupt = b.plain(room.at, "SECRET_CORRUPT_PLAIN_PAYLOAD");
    b.lineage(room.at, &corrupt, b"corrupt-unproved-lineage".to_vec());
    let protected = vec![
        ("restricted", restricted),
        ("sealed", sealed),
        ("derived", derived),
        ("held restricted", held_a),
        ("held private", held_b),
        ("unreadable lineage", corrupt),
    ];
    Records {
        shared,
        private,
        protected,
        tier_a_source,
    }
}

pub(super) fn assert_clamped(refusal: &Refusal, secret: &str) {
    assert_eq!(refusal.word, core_scope::words::AUDIENCE_WIDER, "{refusal}");
    for forbidden in [secret, "EXFIL", "leak."] {
        assert!(!refusal.why.contains(forbidden), "{refusal}");
    }
}

pub(super) fn denied(answer: CallAnswer) -> Refusal {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("expected refusal, got {other:?}"),
    }
}

pub(super) fn record_bytes(writer: PersonId, text: &str, band: u8) -> Vec<u8> {
    let body = RecordBody {
        text: text.into(),
        fields: BTreeMap::new(),
        writer: Writer {
            id: writer.0,
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        level: band,
        occurred: None,
    };
    postcard::to_allocvec(&body).unwrap()
}
