//! Large bytes uploaded over several acts of a pack (`CoreCalls::begin_blob_upload` and its kin), through a rooted
//! vault in a folder, by `open`, `call` and `tick` only. Two packs with one body, `shelf` and `bin`: a call is a list
//! of steps, and a finished upload may be bound to a row of the pack.
use core_base::register::{Name, Refusal};
use core_base::{Id, Purpose};
use core_decls::grant::{Holder, powers};
use core_gate::core_body::part_b::{checkin, people};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Times, tick::TickBudget};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{
    Batch, BlobHash, BlobUploadFinished, ByteRange, Draft, KindDecl, RowKey, Shape, View,
};
use core_secret::{KeyHandle, Keystore};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::sync::Arc;

const KIB: usize = 1024;
const TTL_MS: u64 = 30 * 60 * 1000;
const NO_SUCH: &str = "gate.no_such_large_bytes";
const OVER_BOUND: &str = "gate.large_bytes_over_bound";

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Step {
    Begin,
    Append(Id, u64, Vec<u8>),
    /// Finish, and bind the bytes to the row of this name.
    Keep(Id, String),
    Finish(Id),
    Cancel(Id),
    Stage(Vec<u8>),
    /// The body changes its mind: the act ends refused.
    Refuse,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Did {
    Opened(Id),
    At(u64),
    Finished(BlobUploadFinished),
    Cancelled(bool),
    Nothing,
}

#[derive(Serialize, Deserialize)]
struct Stretch {
    name: String,
    hash: BlobHash,
    from: u64,
    len: u64,
}

fn of(pack: &str, item: &str) -> Name {
    Name::parse(&format!("{pack}.{item}")).unwrap()
}

struct Uploader(&'static str);

impl Uploader {
    fn declaration(&self) -> Declaration {
        let pack = self.0;
        let mut d = Declaration::new(Name::new(pack), Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(
            of(pack, "file"),
            of(pack, "file"),
            Shape::Table,
        )];
        d.grant_asked.powers.extend([powers::READ, powers::WORK]);
        d.effects = vec![EffectDecl {
            name: of(pack, "keep"),
            guarded: false,
        }];
        let form = of(pack, "form");
        let upload = of(pack, "upload");
        d.verbs = vec![
            VerbDecl::write(
                upload.clone(),
                form.clone(),
                form.clone(),
                core_checkin::classes::REVERSIBLE_WORK,
                Undo::ByVerb { verb: upload },
                &[of(pack, "keep")],
            ),
            VerbDecl::read(of(pack, "peek"), form.clone(), form.clone()),
            VerbDecl::read(of(pack, "read"), form.clone(), form),
        ];
        d
    }
}

impl CompiledBody for Uploader {
    fn pin(&self) -> Pin {
        self.declaration().pin()
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        let table = of(self.0, "file");
        if *name == of(self.0, "read") {
            let ask: Stretch = decode(&args);
            let row = RowKey::new(table, ask.name.into_bytes());
            let range = ByteRange {
                from: ask.from,
                len: ask.len,
            };
            return core
                .read_blob(view, &row, &ask.hash, range)
                .map(|output| Answer {
                    output,
                    ..Answer::default()
                });
        }
        let (mut did, mut batch) = (Vec::new(), Batch::new());
        for step in decode::<Vec<Step>>(&args) {
            did.push(match step {
                Step::Begin => Did::Opened(core.begin_blob_upload()?),
                Step::Append(id, offset, bytes) => {
                    Did::At(core.append_blob_upload(id, offset, &bytes)?)
                }
                Step::Keep(id, row) => {
                    let done = core.finish_blob_upload(id)?;
                    let key = RowKey::new(table.clone(), row.into_bytes());
                    let file = Draft::of(
                        key.clone(),
                        table.clone(),
                        cx.place,
                        &(done.hash, done.bytes),
                    );
                    batch = batch.put(file).use_blob(key, done.hash);
                    Did::Finished(done)
                }
                Step::Finish(id) => Did::Finished(core.finish_blob_upload(id)?),
                Step::Cancel(id) => Did::Cancelled(core.cancel_blob_upload(id)?),
                Step::Stage(bytes) => core.stage_blob(&bytes).map(|_| Did::Nothing)?,
                Step::Refuse => {
                    return Err(Refusal::new(
                        of(self.0, "changed_its_mind"),
                        "the body refused",
                    ));
                }
            });
        }
        Ok(Answer {
            output: encode(&did),
            batch,
            ..Answer::default()
        })
    }
}

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.gate.uploads"), &[s.as_bytes()])
}
fn at(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms),
    }
}
fn home() -> Place {
    Place::whole_world(id("home"))
}
fn elsewhere() -> Place {
    Place::whole_world(id("elsewhere"))
}
fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}
fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).unwrap()
}
fn done(answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        other => panic!("{other:?}"),
    }
}
fn refused(answer: CallAnswer) -> Refusal {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("{other:?}"),
    }
}

/// Who calls, where and for whom.
#[derive(Clone, Copy)]
struct Seat<'k> {
    key: Option<(&'k Keystore, &'k KeyHandle)>,
    for_whom: Option<Holder>,
    place: Place,
}

fn owner() -> Seat<'static> {
    Seat {
        key: None,
        for_whom: None,
        place: home(),
    }
}

struct Vault {
    root: tempfile::TempDir,
    gate: Gate,
    ms: u64,
}

impl Vault {
    fn new() -> Vault {
        let root = tempfile::tempdir().unwrap();
        let args = OpenArgs {
            store: StoreAt::Folder(root.path().join("vault")),
            keystore: Keystore::open(&root.path().join("keys")).unwrap(),
            compiled: vec![
                Uploader("shelf").declaration(),
                Uploader("bin").declaration(),
            ],
            bodies: vec![Arc::new(Uploader("shelf")), Arc::new(Uploader("bin"))],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Anne".into(),
            times: at(1_000),
        };
        let mut vault = Vault {
            root,
            gate: args.open().unwrap(),
            ms: 1_000,
        };
        for pack in ["shelf", "bin"] {
            vault.host("pack.install", Uploader(pack).declaration().encode());
        }
        vault.tick();
        vault
    }

    fn tick(&mut self) {
        self.ms += 10;
        let report = self.gate.tick(at(self.ms), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    fn call(&mut self, seat: Seat<'_>, verb: Name, args: Vec<u8>) -> CallAnswer {
        self.ms += 10;
        let t = at(self.ms);
        let call = CallId::of(&[b"call", &self.ms.to_le_bytes()]);
        let presented = match seat.key {
            None => self.gate.present_signing_key(call, t).unwrap(),
            Some((keys, key)) => core_people::Presented::Key {
                key: keys.public(key).unwrap(),
                signature: keys
                    .sign(
                        key,
                        core_people::proof::PURPOSE_CALLER_PROOF,
                        &self.gate.challenge_for(call, t).message(),
                    )
                    .unwrap(),
            },
        };
        let input = ActInput {
            args,
            ..ActInput::default()
        }
        .encode();
        self.gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: seat.for_whom,
                place: seat.place,
            },
            t,
        )
    }

    /// The Owner's call of a core verb, at the vault.
    fn host(&mut self, verb: &str, args: Vec<u8>) -> Vec<u8> {
        let seat = Seat {
            place: core_vault::log::log_place(),
            ..owner()
        };
        done(self.call(seat, Name::parse(verb).unwrap(), args))
    }

    fn steps(&mut self, seat: Seat<'_>, pack: &str, steps: &[Step]) -> CallAnswer {
        self.call(seat, of(pack, "upload"), encode(&steps))
    }

    fn did(&mut self, seat: Seat<'_>, steps: &[Step]) -> Vec<Did> {
        decode(&done(self.steps(seat, "shelf", steps)))
    }

    fn begin(&mut self, seat: Seat<'_>) -> Id {
        match self.did(seat, &[Step::Begin])[..] {
            [Did::Opened(id)] => id,
            ref other => panic!("{other:?}"),
        }
    }

    /// Opens an upload of `plain` as `seat` and appends it in pieces, one act each.
    fn uploaded(&mut self, seat: Seat<'_>, plain: &[u8], piece: usize) -> Id {
        let upload = self.begin(seat);
        for (n, bytes) in plain.chunks(piece).enumerate() {
            let offset = (n * piece) as u64;
            let did = self.did(seat, &[Step::Append(upload, offset, bytes.to_vec())]);
            assert_eq!(did, [Did::At(offset + bytes.len() as u64)]);
        }
        upload
    }

    fn blob_folder(&self) -> Vec<String> {
        let names = std::fs::read_dir(self.root.path().join("vault/blobs")).unwrap();
        names
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    fn bound(&mut self, key: &str, bytes: i64) {
        let slot = core_decls::setting::SlotValue {
            key: Name::parse(key).unwrap(),
            place: core_setting::SettingPlace::Vault,
            value: core_setting::Value::Int(bytes),
        };
        self.host("setting.set", encode(&slot));
    }

    /// Bob: a person of the vault with a key of his own, who may upload with both packs in every place.
    fn invite_bob(&mut self) -> (core_people::PersonId, Keystore, KeyHandle) {
        let invitation = people::InviteArgs {
            kind: core_people::PersonKind::Human,
            label: "Bob".into(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: false,
        };
        let link: core_gate::call::HandedValue =
            decode(&self.host("people.invite", encode(&invitation)));
        let bob: people::Invited = decode(&link.answer);
        let secret = link.value.try_into().unwrap();
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        self.ms += 10;
        let t = at(self.ms);
        let call = CallId::of(&[b"accept"]);
        let message = core_people::invitee::invitee_message(
            &self.gate.challenge_for(call, t),
            &bob.invitation,
        );
        let presented = core_people::Presented::Key {
            key: keys.public(&key).unwrap(),
            signature: keys
                .sign(&key, core_people::invitee::PURPOSE_INVITEE_PROOF, &message)
                .unwrap(),
        };
        let accept = |signed| {
            let class = core_people::acts::KeyClass::Device;
            let with = people::AcceptWith::Key { class, signed };
            let args = encode(&people::AcceptArgs {
                invitation: bob.invitation,
                secret,
                with,
            });
            CallReq {
                call,
                verb: people::ACCEPT_INVITE,
                presented: presented.clone(),
                input: ActInput {
                    args,
                    ..ActInput::default()
                }
                .encode(),
                for_whom: None,
                place: core_vault::log::log_place(),
            }
        };
        let body = self.gate.prepare_invitee_accept(&accept(None), t).unwrap();
        let signed = core_vault::SignedAct::sign(body, &keys, &key).unwrap();
        done(self.gate.call(accept(Some(signed)), t));
        let give = core_grant::fold::Give {
            holder: Holder::person(bob.person),
            role: None,
            powers: [of("shelf", "upload"), of("bin", "upload")]
                .into_iter()
                .collect(),
            reach: core_grant::Reach::Vault,
            kind: core_grant::GrantKind::Ordinary,
            line_maxima: Default::default(),
            widens: None,
        };
        self.host_confirmed("grant.give", encode(&give));
        (bob.person, keys, key)
    }

    /// [`Vault::host`], with the Owner's yes when the act waits for one.
    fn host_confirmed(&mut self, verb: &str, args: Vec<u8>) {
        let seat = Seat {
            place: core_vault::log::log_place(),
            ..owner()
        };
        if let CallAnswer::Done { .. } = self.call(seat, Name::parse(verb).unwrap(), args) {
            return;
        }
        let asks: Vec<checkin::OpenAskSeen> = decode(&self.host("checkin.open_asks", vec![]));
        let yes = checkin::AnswerArgs {
            ask: asks[0].ask,
            effect: asks[0].effect,
            reply: core_checkin::Reply::ApproveOnce,
            proof: core_checkin::ProofKind::ConfirmByHand,
        };
        self.host("checkin.answer", encode(&yes));
        self.tick();
    }
}

/// Bytes with no period, none of them a pattern of Secret's scan.
fn bytes_of(len: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_u32;
    let next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        // No letter and no digit: nothing a pattern could begin with.
        128 | state as u8
    };
    std::iter::repeat_with(next).take(len).collect()
}

/// The whole way: pieces over several acts, a finish bound to a row in one commit, and the row's bytes read back.
#[test]
fn an_upload_over_several_acts_is_bound_to_a_row_and_read_back() {
    let mut vault = Vault::new();
    let plain = bytes_of(1_400 * KIB + 11);
    let upload = vault.uploaded(owner(), &plain, 300 * KIB);
    let Did::Finished(kept) = vault.did(owner(), &[Step::Keep(upload, "film".into())])[0] else {
        panic!()
    };
    assert_eq!(
        (kept.hash, kept.bytes),
        (BlobHash::of(&plain), plain.len() as u64)
    );
    assert_eq!(
        vault.blob_folder(),
        [kept.hash.to_hex()],
        "the upload's own file is gone"
    );

    for (from, len) in [
        (0, 64),
        (262_100, 90),
        (700_001, 400_000),
        (plain.len() - 5, 5),
    ] {
        let ask = Stretch {
            name: "film".into(),
            hash: kept.hash,
            from: from as u64,
            len: len as u64,
        };
        let read = done(vault.call(owner(), of("shelf", "read"), encode(&ask)));
        assert!(read == plain[from..from + len], "from {from}, {len} bytes");
    }
    // It is over: its id opens nothing any more.
    let over = refused(vault.steps(
        owner(),
        "shelf",
        &[Step::Append(upload, plain.len() as u64, b"more".to_vec())],
    ));
    assert_eq!(over.word.as_str(), NO_SUCH);

    // All of it in one act, beside a staging of the same bytes.
    let small = bytes_of(100);
    let upload = vault.begin(owner());
    let steps = [
        Step::Stage(small.clone()),
        Step::Append(upload, 0, small.clone()),
        Step::Keep(upload, "note".into()),
    ];
    vault.did(owner(), &steps);
    assert_eq!(vault.blob_folder().len(), 2);
}

/// A piece at a wrong offset refuses its act, and the upload goes on from where it stands.
#[test]
fn a_piece_at_a_wrong_offset_refuses_its_act_alone() {
    let mut vault = Vault::new();
    let plain = bytes_of(600 * KIB);
    let upload = vault.uploaded(owner(), &plain[..400 * KIB], 400 * KIB);
    let wrong = refused(vault.steps(
        owner(),
        "shelf",
        &[Step::Append(upload, 7, b"lost".to_vec())],
    ));
    assert_eq!(wrong.word, core_rows::store::words::STAGING_NOT_WRITTEN);
    let rest = Step::Append(upload, 400 * KIB as u64, plain[400 * KIB..].to_vec());
    let did = vault.did(owner(), &[rest, Step::Keep(upload, "whole".into())]);
    assert!(matches!(did[1], Did::Finished(kept) if kept.hash == BlobHash::of(&plain)));
}

/// Another person, the same person for somebody else, another place and another pack: none goes on with, finishes or
/// cancels the upload, and each is told what an id nobody ever gave out is told.
#[test]
fn an_upload_is_its_own_acts_alone() {
    let mut vault = Vault::new();
    let (bob, keys, key) = vault.invite_bob();
    let bobs = Seat {
        key: Some((&keys, &key)),
        ..owner()
    };
    let plain = bytes_of(300 * KIB);
    let upload = vault.uploaded(owner(), &plain, 300 * KIB);

    let made_up = refused(vault.steps(owner(), "shelf", &[Step::Cancel(id("never given out"))]));
    assert_eq!(made_up.word.as_str(), NO_SUCH);
    let others = [
        ("another person", bobs, "shelf"),
        (
            "for another person",
            Seat {
                for_whom: Some(Holder::person(bob)),
                ..owner()
            },
            "shelf",
        ),
        (
            "another place",
            Seat {
                place: elsewhere(),
                ..owner()
            },
            "shelf",
        ),
        ("another pack", owner(), "bin"),
    ];
    for (who, seat, pack) in others {
        // They may upload: what they are refused is this upload.
        assert!(
            matches!(
                vault.steps(seat, pack, &[Step::Begin]),
                CallAnswer::Done { .. }
            ),
            "{who}"
        );
        let steps = [
            Step::Append(upload, plain.len() as u64, b"not mine".to_vec()),
            Step::Append(upload, 0, Vec::new()),
            Step::Keep(upload, "taken".into()),
            Step::Finish(upload),
            Step::Cancel(upload),
        ];
        for step in steps {
            let told = refused(vault.steps(seat, pack, std::slice::from_ref(&step)));
            assert_eq!(
                (&told.word, &told.why),
                (&made_up.word, &made_up.why),
                "{who}: {step:?}"
            );
        }
    }
    // Nothing of it changed.
    let did = vault.did(owner(), &[Step::Keep(upload, "mine".into())]);
    assert!(matches!(did[0], Did::Finished(kept) if kept.hash == BlobHash::of(&plain)));

    // And the other way round: the Owner has no more right to Bob's than Bob to the Owner's.
    let of_bob = vault.begin(bobs);
    assert_eq!(
        refused(vault.steps(owner(), "shelf", &[Step::Cancel(of_bob)])).why,
        made_up.why
    );
    assert_eq!(
        vault.did(bobs, &[Step::Cancel(of_bob)]),
        [Did::Cancelled(true)]
    );
}

/// A secret cut in two by the edge of two pieces refuses the act that would bind it, and no file is left.
#[test]
fn a_secret_across_two_pieces_refuses_the_commit_and_leaves_no_file() {
    // Put together here, so that no file of the repository holds a value of a pattern.
    let label = ["PRIVATE", " KEY"].concat();
    let line = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7VJTUt9Us8cKj\n";
    let secrets = [
        ("aws", ["AK", "IA", "QWERTYUIOP234567"].concat()),
        ("github", ["gh", "p_", &"a1B2".repeat(9)].concat()),
        (
            "private key",
            format!(
                "-----BEGIN {label}-----\n{}-----END {label}-----",
                line.repeat(20)
            ),
        ),
        // Longer than the overlap of the scan's windows.
        (
            "long private key",
            format!(
                "-----BEGIN {label}-----\n{}-----END {label}-----",
                line.repeat(600)
            ),
        ),
        (
            "phrase",
            "legal winner thank year wave sausage worth useful legal winner thank yellow".into(),
        ),
    ];
    let mut vault = Vault::new();
    for (name, secret) in secrets {
        // Both as one sealed piece and as blocks on the disk.
        for before in [1_000, 300 * KIB] {
            let all = [
                bytes_of(before),
                b" ".to_vec(),
                secret.clone().into_bytes(),
                b" ".to_vec(),
                bytes_of(50_000),
            ]
            .concat();
            let cut = before + 1 + secret.len() / 2;
            let upload = vault.begin(owner());
            vault.did(owner(), &[Step::Append(upload, 0, all[..cut].to_vec())]);
            vault.did(
                owner(),
                &[Step::Append(upload, cut as u64, all[cut..].to_vec())],
            );
            let refusal =
                refused(vault.steps(owner(), "shelf", &[Step::Keep(upload, name.into())]));
            assert_eq!(
                refusal.word,
                core_secret::words::CONTENT_HOLDS_A_SECRET,
                "{name}: {refusal}"
            );
            assert!(
                vault.blob_folder().is_empty(),
                "{name}: {:?}",
                vault.blob_folder()
            );
        }
    }
}

/// Configured large-bytes bounds hold on the whole finished upload AND on the finishing act's sum,
/// so every locally committed version can replicate to an identically configured FullCopy peer.
/// (With bounds left absent — the default — multi-megabyte uploads remain unbounded.)
#[test]
fn a_piece_and_an_acts_pieces_are_within_the_bounds_on_large_bytes() {
    let mut vault = Vault::new();
    vault.bound("gate.large_bytes_one_max_bytes", 1_000);
    vault.bound("gate.large_bytes_act_max_bytes", 1_500);
    let piece = |upload, offset, len| Step::Append(upload, offset, bytes_of(len));
    let upload = vault.begin(owner());

    // Cumulative length past one_max is refused even across multiple pieces/acts.
    let over = refused(vault.steps(owner(), "shelf", &[piece(upload, 0, 1_001)]));
    assert_eq!(over.word.as_str(), OVER_BOUND);
    assert!(
        over.why.contains("gate.large_bytes_one_max_bytes"),
        "{over}"
    );

    assert_eq!(vault.did(owner(), &[piece(upload, 0, 600)]), [Did::At(600)]);
    let over_cumulative = refused(vault.steps(owner(), "shelf", &[piece(upload, 600, 401)]));
    assert_eq!(over_cumulative.word.as_str(), OVER_BOUND);
    assert!(
        over_cumulative
            .why
            .contains("gate.large_bytes_one_max_bytes"),
        "{over_cumulative}"
    );

    // Complete to 1,000 bytes across two acts.
    assert_eq!(
        vault.did(owner(), &[piece(upload, 600, 400)]),
        [Did::At(1_000)]
    );

    // Finishing the 1,000-byte upload alongside another 600-byte staging in the same act exceeds act_max (1,500).
    let over_finish_act = refused(vault.steps(
        owner(),
        "shelf",
        &[
            Step::Stage(bytes_of(600)),
            Step::Keep(upload, "too-much-together".into()),
        ],
    ));
    assert_eq!(over_finish_act.word.as_str(), OVER_BOUND);
    assert!(
        over_finish_act
            .why
            .contains("gate.large_bytes_act_max_bytes"),
        "{over_finish_act}"
    );

    // Finishing with 500 bytes staged beside it fits within act_max (1,000 + 500 == 1,500).
    let did = vault.did(
        owner(),
        &[
            Step::Stage(bytes_of(500)),
            Step::Keep(upload, "fits".into()),
        ],
    );
    assert!(matches!(did[1], Did::Finished(kept) if kept.bytes == 1_000));

    // Tightening one_max after append but before finish is also enforced at finish.
    let late = vault.begin(owner());
    assert_eq!(vault.did(owner(), &[piece(late, 0, 900)]), [Did::At(900)]);
    vault.bound("gate.large_bytes_one_max_bytes", 800);
    let tightened = refused(vault.steps(owner(), "shelf", &[Step::Keep(late, "tightened".into())]));
    assert_eq!(tightened.word.as_str(), OVER_BOUND);
    assert!(
        tightened.why.contains("gate.large_bytes_one_max_bytes"),
        "{tightened}"
    );
    assert_eq!(
        vault.did(owner(), &[Step::Cancel(late)]),
        [Did::Cancelled(true)]
    );

    // Also prove act_max < one_max caps cumulative upload length.
    vault.bound("gate.large_bytes_one_max_bytes", 2_000);
    vault.bound("gate.large_bytes_act_max_bytes", 1_200);
    let u2 = vault.begin(owner());
    assert_eq!(vault.did(owner(), &[piece(u2, 0, 800)]), [Did::At(800)]);
    let over_act_whole = refused(vault.steps(owner(), "shelf", &[piece(u2, 800, 401)]));
    assert_eq!(over_act_whole.word.as_str(), OVER_BOUND);
    assert!(
        over_act_whole
            .why
            .contains("gate.large_bytes_act_max_bytes"),
        "{over_act_whole}"
    );
    assert_eq!(
        vault.did(owner(), &[Step::Cancel(u2)]),
        [Did::Cancelled(true)]
    );
}

#[test]
fn a_read_verb_uploads_nothing() {
    let mut vault = Vault::new();
    let upload = vault.uploaded(owner(), &bytes_of(10), 10);
    for step in [
        Step::Begin,
        Step::Append(upload, 10, b"more".to_vec()),
        Step::Finish(upload),
        Step::Cancel(upload),
    ] {
        let refusal = refused(vault.call(owner(), of("shelf", "peek"), encode(&vec![&step])));
        assert_eq!(
            refusal.word.as_str(),
            "gate.large_bytes_use_refused",
            "{step:?}"
        );
    }
    assert_eq!(
        vault.did(owner(), &[Step::Cancel(upload)]),
        [Did::Cancelled(true)]
    );
}

/// An upload nobody goes on with for half an hour ends, by the tick and by the next call on any upload, and its file
/// goes; one that is asked for stays.
#[test]
fn an_idle_upload_runs_out_and_leaves_no_file() {
    let mut vault = Vault::new();
    let plain = bytes_of(300 * KIB);
    let idle = vault.uploaded(owner(), &plain, 300 * KIB);
    let last = vault.ms;
    vault.ms = last + TTL_MS - 1_000;
    vault.tick();
    assert_eq!(vault.blob_folder().len(), 1, "its time is not up");
    vault.ms = last + TTL_MS;
    vault.tick();
    assert!(vault.blob_folder().is_empty());
    assert_eq!(
        refused(vault.steps(owner(), "shelf", &[Step::Keep(idle, "late".into())]))
            .word
            .as_str(),
        NO_SUCH
    );

    let (idle, asked) = (
        vault.uploaded(owner(), &plain, 300 * KIB),
        vault.uploaded(owner(), &plain, 300 * KIB),
    );
    let begun = vault.ms;
    vault.ms = begun + TTL_MS / 2;
    // An empty piece is a sign of life.
    vault.did(
        owner(),
        &[Step::Append(asked, plain.len() as u64, Vec::new())],
    );
    vault.ms = begun + TTL_MS;
    let did = vault.did(
        owner(),
        &[Step::Append(asked, plain.len() as u64, b"!".to_vec())],
    );
    assert_eq!(did, [Did::At(plain.len() as u64 + 1)]);
    assert_eq!(vault.blob_folder().len(), 1, "the call ended the idle one");
    assert_eq!(
        refused(vault.steps(owner(), "shelf", &[Step::Cancel(idle)]))
            .word
            .as_str(),
        NO_SUCH
    );
}

/// A finish whose act refuses, and one whose act binds the bytes to no row, leave no byte; bytes a row uses stay.
#[test]
fn a_finish_that_no_row_uses_leaves_no_file() {
    let mut vault = Vault::new();
    for plain in [bytes_of(100), bytes_of(600 * KIB)] {
        let upload = vault.uploaded(owner(), &plain, 200 * KIB);
        refused(vault.steps(
            owner(),
            "shelf",
            &[Step::Keep(upload, "never".into()), Step::Refuse],
        ));
        assert!(vault.blob_folder().is_empty(), "{:?}", vault.blob_folder());
        let upload = vault.uploaded(owner(), &plain, 200 * KIB);
        vault.did(owner(), &[Step::Finish(upload)]);
        assert!(vault.blob_folder().is_empty(), "{:?}", vault.blob_folder());
    }
    // The same with bytes a row already uses: the row keeps them.
    let plain = bytes_of(600 * KIB);
    let upload = vault.uploaded(owner(), &plain, 200 * KIB);
    vault.did(owner(), &[Step::Keep(upload, "stays".into())]);
    let upload = vault.uploaded(owner(), &plain, 200 * KIB);
    refused(vault.steps(owner(), "shelf", &[Step::Finish(upload), Step::Refuse]));
    assert_eq!(vault.blob_folder(), [BlobHash::of(&plain).to_hex()]);
}

/// One actor has at most 32 uploads open, over all packs and places; others still open theirs, and an end makes room.
#[test]
fn an_actor_has_a_bounded_number_of_uploads_open() {
    let mut vault = Vault::new();
    let (_, keys, key) = vault.invite_bob();
    let bobs = Seat {
        key: Some((&keys, &key)),
        ..owner()
    };
    let opened = vault.did(owner(), &vec![Step::Begin; 31]);
    done(vault.steps(
        Seat {
            place: elsewhere(),
            ..owner()
        },
        "bin",
        &[Step::Begin],
    ));
    let over = refused(vault.steps(owner(), "shelf", &[Step::Begin]));
    assert_eq!(over.word.as_str(), OVER_BOUND);
    vault.begin(bobs);
    let Did::Opened(first) = opened[0] else {
        panic!("{opened:?}")
    };
    vault.did(owner(), &[Step::Cancel(first), Step::Begin]);
    vault.ms += TTL_MS;
    vault.did(owner(), &vec![Step::Begin; 32]);
}
