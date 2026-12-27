//! Need G1, the doors of a port between packs with one filler per call: each through a rooted vault in a temporary
//! folder, by `open`, `call` and `tick` only. The packs are installed by `pack.install` and brought into force by
//! the tick's own test run; their Grants come with the install. Nothing here writes a row by hand.
//!
//! Three small packs. `board` offers the port `board.platform` and calls it; `alpha` and `beta` fill it, each with
//! one entry per operation. The filler of a call is named in the caller's input, which stands for a row of its own.

use crate::g1::{at, call, call_framed, done, refused};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{CallAnswer, CallId, Ports, Receipt, Times};
use crate::{Gate, judge};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use std::sync::Arc;

const BOARD: Name = Name::new("board");
const NOTE: Name = Name::new("board.note");
const PLATFORM: Name = Name::new("board.platform");
const ENCODE: Name = Name::new("board.platform.encode");
const POST: Name = Name::new("board.platform.post");
const DESCRIBE: Name = Name::new("board.platform.describe");
/// An operation that leaves the vault: a host fills it, no pack.
const FETCH: Name = Name::new("board.platform.fetch");
const FORM: Name = Name::new("board.form");
/// The caller's verbs: one per operation it declares, one that declares none, one that calls the entry by name.
const SEND: Name = Name::new("board.send");
const SEND_POST: Name = Name::new("board.send_post");
const UNDECLARED: Name = Name::new("board.undeclared");
const AROUND: Name = Name::new("board.around");
const SEND_FETCH: Name = Name::new("board.send_fetch");
const SEND_DESCRIBE: Name = Name::new("board.send_describe");
/// A verb of the caller's own that asks (a send) and reads the caller's own rows, and one that calls it by name.
const PRESS: Name = Name::new("board.press");
const RELAY: Name = Name::new("board.relay");
/// The same send with a declaration that says its answer is not kept, and a verb that deletes one note of the pack's.
const PRESS_QUIET: Name = Name::new("board.press_quiet");
/// A verb that reads its place from its input's frame and asks a filler's read entry.
const DESCRIBE_AT_INPUT: Name = Name::new("board.describe_at_input");
const FORGET: Name = Name::new("board.forget");
/// Two jobs of the caller's own, each the verb of its name: one asks a filler's read entry, one its write entry.
const SWEEP_READ: Name = Name::new("board.sweep_read");
const SWEEP_WRITE: Name = Name::new("board.sweep_write");
const SWEEP_POST: Name = Name::new("board.sweep_post");
/// The caller's own entry for one operation of the port it offers: a pack may fill its own port.
const DESCRIBE_OWN: Name = Name::new("board.describe_own");
/// A verb that shows its answer to the people its input's frame lists, and asks a filler's read entry.
const SHOW: Name = Name::new("board.show");
/// The same audience with a filler's write entry, and with its send, which asks.
const SHOW_ENCODE: Name = Name::new("board.show_encode");
const SHOW_POST: Name = Name::new("board.show_post");
/// A verb that shows its answer to an audience and asks a VERB of its own pack, which counts the records it is given.
const SHOW_COUNT: Name = Name::new("board.show_count");
const COUNT: Name = Name::new("board.count");
/// A verb shown to an audience that calls `SHOW_COUNT`, which calls `COUNT`: the count is two levels down.
const DEEP_COUNT: Name = Name::new("board.deep_count");
/// A verb and a job of the caller's own that says whose act it is, and asks the same of a filler and of its own entry.
const WHOSE: Name = Name::new("board.whose");
/// The request an entry answers by saying whether the act is its own pack's.
const WHOSE_ACT: &str = "whose act is this";

mod handed_read;
mod own_act;

/// What a body says of its act, by the contract's one function.
fn whose(entry: &Name, cx: &ActContext, pack: &Name) -> String {
    format!("{entry}: {}", if cx.is_own_act_of(pack) { "my pack's own act" } else { "a call by hand" })
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.fill"), &[b"home world"]))
}

fn work(name: Name) -> VerbDecl {
    VerbDecl::write(name.clone(), FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: name }, &[Name::new("board.keep")])
}

fn board() -> Declaration {
    let mut d = Declaration::new(BOARD, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(NOTE, NOTE, Shape::Table)];
    d.effects = vec![EffectDecl { name: Name::new("board.keep"), guarded: false }];
    let inside = |name: Name| PortOperation::new(name, Reach::Inside, FORM, FORM);
    d.ports_offered = vec![PortDecl::new(PLATFORM, FORM, FORM).with(inside(ENCODE)).with(inside(POST)).with(inside(DESCRIBE)).with(PortOperation::new(FETCH, Reach::ReadOutside, FORM, FORM))];
    d.verbs = vec![work(SEND).calling(PLATFORM, ENCODE), work(SEND_POST).calling(PLATFORM, POST), work(UNDECLARED), work(AROUND), work(SEND_FETCH).calling(PLATFORM, FETCH), work(SEND_DESCRIBE).calling(PLATFORM, DESCRIBE), work(RELAY)];
    d.verbs.push(VerbDecl::write(PRESS, FORM, FORM, core_checkin::classes::OUTBOUND_SEND, Undo::OneWay, &[Name::new("board.keep")]));
    d.verbs.push(VerbDecl { place: core_pack_api::PlaceFrom::Input, ..work(DESCRIBE_AT_INPUT).calling(PLATFORM, DESCRIBE) });
    d.verbs.push(VerbDecl { answer_not_kept: true, ..VerbDecl::write(PRESS_QUIET, FORM, FORM, core_checkin::classes::OUTBOUND_SEND, Undo::OneWay, &[Name::new("board.keep")]) });
    d.verbs.push(work(FORGET));
    // A call from the pack's own body is judged under every holder on the way, the pack among them.
    d.grant_asked.powers.extend([PRESS, PRESS_QUIET]);
    // The jobs run under a power of the Grant the pack asks for itself; a test fires them through the door the tick uses.
    d.verbs.extend([work(SWEEP_READ).calling(PLATFORM, DESCRIBE), work(SWEEP_WRITE).calling(PLATFORM, ENCODE), work(SWEEP_POST).calling(PLATFORM, POST)]);
    d.verbs.push(work(WHOSE).calling(PLATFORM, DESCRIBE));
    d.jobs = [SWEEP_READ, SWEEP_WRITE, SWEEP_POST, WHOSE].into_iter().map(|job| core_decls::schedule::JobDecl { power: Some(core_decls::grant::powers::WORK), ..core_decls::schedule::JobDecl::new(job, core_decls::schedule::When::PerArming) }).collect();
    d.grant_asked.powers.insert(core_decls::grant::powers::WORK);
    d.verbs.push(VerbDecl::read(DESCRIBE_OWN, FORM, FORM).filling(PLATFORM, DESCRIBE));
    d.ports_filled = vec![PLATFORM];
    d.grant_asked.powers.insert(DESCRIBE_OWN);
    let shown = |contacts: bool, verb: VerbDecl| VerbDecl { shows_to: core_pack_api::ShownTo::Input { people: true, contacts }, ..verb };
    d.verbs.extend([shown(false, work(SHOW).calling(PLATFORM, DESCRIBE)), shown(true, work(SHOW_ENCODE).calling(PLATFORM, ENCODE)), shown(true, work(SHOW_POST).calling(PLATFORM, POST))]);
    d.verbs.extend([shown(true, work(SHOW_COUNT)), shown(true, work(DEEP_COUNT)), work(COUNT)]);
    d.grant_asked.powers.insert(COUNT);
    d.grant_asked.powers.insert(SHOW_COUNT);
    // Memory's read, so that a record Memory keeps is in the sights of every pack on the way.
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    // The calling pack holds the power of ONE verb its fillers call onward (`beta.stamp`), and not of the other.
    d.grant_asked.powers.insert(of("beta", "stamp"));
    d
}

fn of(pack: &str, item: &str) -> Name {
    Name::parse(&format!("{pack}.{item}")).expect("a name of a test pack")
}

/// A pack that fills the three operations of `board.platform`: `encode` is reversible work, `post` is a send, which
/// asks, and `describe` only reads. Its `encode` may call the port it fills. It asks the powers of its entries for
/// itself.
fn filler(pack: &'static str) -> Declaration {
    let mut d = Declaration::new(Name::new(pack), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(of(pack, "mark"), of(pack, "mark"), Shape::Table)];
    d.effects = vec![EffectDecl { name: of(pack, "keep"), guarded: false }];
    let entry = |item: &str, class: Name, undo: Undo, operation: Name| VerbDecl::write(of(pack, item), FORM, FORM, class, undo, &[of(pack, "keep")]).filling(PLATFORM, operation);
    d.verbs = vec![
        entry("encode", core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: of(pack, "encode") }, ENCODE).calling(PLATFORM, ENCODE).calling(PLATFORM, POST),
        entry("post", core_checkin::classes::OUTBOUND_SEND, Undo::OneWay, POST).calling(PLATFORM, POST),
        VerbDecl::read(of(pack, "describe"), FORM, FORM).filling(PLATFORM, DESCRIBE),
    ];
    // A plain verb of its own, which the OTHER filler may call: each asks the power of the other's for itself.
    d.verbs.push(VerbDecl::write(of(pack, "stamp"), FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: of(pack, "stamp") }, &[of(pack, "keep")]).calling(PLATFORM, POST));
    d.ports_filled = vec![PLATFORM];
    d.grant_asked.powers = d.verbs.iter().map(|v| v.power.clone()).collect();
    d.grant_asked.powers.insert(of(other_filler(pack), "stamp"));
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    d
}

fn other_filler(pack: &str) -> &'static str {
    if pack == "alpha" { "beta" } else { "alpha" }
}

fn args_of(input: &[u8]) -> Result<Vec<u8>, Refusal> {
    postcard::from_bytes::<ActInput>(input).map(|frame| frame.args).map_err(|_| Refusal::new(Name::new("board.bad_input"), "no frame"))
}

struct BoardBody;

impl CompiledBody for BoardBody {
    fn pin(&self) -> Pin {
        board().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &DESCRIBE_OWN && args_of(input)? == WHOSE_ACT.as_bytes() {
            return Ok(Answer { output: whose(name, cx, &BOARD).into_bytes(), ..Answer::default() });
        }
        if name == &WHOSE {
            let asked = |pack: &'static str| core.call_port(&PortCall::new(PLATFORM, DESCRIBE).filled_by(Name::new(pack)), WHOSE_ACT.as_bytes(), None).answered().map(|said| String::from_utf8_lossy(&said).into_owned());
            return Ok(Answer { output: [whose(name, cx, &BOARD), asked("alpha")?, asked("board")?].join("; ").into_bytes(), ..Answer::default() });
        }
        if name == &DESCRIBE_OWN {
            // The entry is handed the request alone, as the arguments of the Gate's frame.
            return Ok(Answer { output: [b"board.describe_own was handed ".as_slice(), &args_of(input)?].concat(), ..Answer::default() });
        }
        if name == &COUNT {
            return Ok(Answer { output: format!("{} records", view.scan(&core_rows::memory::TABLE_RECORD, b"").len()).into_bytes(), ..Answer::default() });
        }
        if name == &DEEP_COUNT {
            return match core.call_verb(&SHOW_COUNT, &ActInput::default().encode()) {
                InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
                InnerCall::Refused(refusal) => Err(refusal),
                _ => Err(Refusal::new(Name::new("board.bad_input"), "the count did not answer")),
            };
        }
        if name == &SHOW_COUNT {
            // A nested VERB call inside an act that is shown to an audience.
            return match core.call_verb(&COUNT, &ActInput::default().encode()) {
                InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
                InnerCall::Refused(refusal) => Err(refusal),
                _ => Err(Refusal::new(Name::new("board.bad_input"), "the count did not answer")),
            };
        }
        let by_a_job = name == &SWEEP_READ || name == &SWEEP_WRITE || name == &SWEEP_POST;
        // A job has no input: it asks the filler `alpha`, as a pack would read from a row of its own.
        let (filler, text): (String, String) = if by_a_job { ("alpha".into(), "by the job".into()) } else { postcard::from_bytes(&args_of(input)?).map_err(|_| Refusal::new(Name::new("board.bad_input"), "no filler and text"))? };
        if name == &FORGET {
            return Ok(Answer { batch: Batch::new().delete(RowKey::new(NOTE, text.into_bytes())), ..Answer::default() });
        }
        if name == &PRESS || name == &PRESS_QUIET {
            let read = view.scan(&NOTE, b"").len();
            let pressed = Draft::of(RowKey::new(NOTE, format!("pressed {text}").into_bytes()), NOTE, cx.place, &text);
            // A send that uses up the note it read: its own batch deletes the row its view served.
            let batch = if text.starts_with("use up") { Batch::new().put(pressed).delete(RowKey::new(NOTE, b"earlier".to_vec())) } else { Batch::new().put(pressed) };
            return Ok(Answer { output: format!("board.press was handed {text:?} and read {read} notes of its own").into_bytes(), batch, ..Answer::default() });
        }
        if name == &RELAY {
            // A nested verb call: the outer body answers with what its inner act answered.
            let inner = if text.starts_with("quietly") { PRESS_QUIET } else { PRESS };
            return match core.call_verb(&inner, &ActInput { args: args_of(input)?, ..ActInput::default() }.encode()) {
                InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
                InnerCall::DoneNotAtHand(why) => Ok(Answer { output: format!("the inner act is done and its answer is not at hand: {why:?}").into_bytes(), ..Answer::default() }),
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::Refused(refusal) => Err(refusal),
            };
        }
        if name == &SEND && text.starts_with("beta first") {
            // Two calls of one operation in one body: by `beta`, whose refusal the body passes over, then by `alpha`;
            // the act then ends refused, so it can be called again.
            let by = |pack: &'static str| core.call_port(&PortCall::new(PLATFORM, ENCODE).filled_by(Name::new(pack)), text.as_bytes(), None);
            let _ = by("beta");
            let second = by("alpha").answered()?;
            return Err(Refusal::new(Name::new("board.refused_after_the_answer"), format!("refused after {}", String::from_utf8_lossy(&second))));
        }
        if name == &SEND && text.starts_with("outcome first") {
            // Need MR-8: the body reads the fill its act started before it calls the port. The first run starts one by
            // `alpha` and ends refused, so the same call runs the body again and reads that fill by its outcome.
            let to = PortCall::new(PLATFORM, ENCODE).filled_by(Name::new("alpha"));
            return match core.fill_outcome(&to) {
                None => {
                    let first = core.call_port(&to, text.as_bytes(), None).answered()?;
                    Err(Refusal::new(Name::new("board.refused_after_the_answer"), format!("refused after {}", String::from_utf8_lossy(&first))))
                }
                // Withheld here: the body asks `call_port` with the request, which judges the kept fill again.
                Some(PortAnswer::DoneNotAtHand(why)) => {
                    let judged = core.call_port(&to, text.as_bytes(), None).answered()?;
                    Ok(Answer { output: format!("{why:?}, then call_port: {}", String::from_utf8_lossy(&judged)).into_bytes(), ..Answer::default() })
                }
                Some(other) => other.answered().map(|output| Answer { output, ..Answer::default() }),
            };
        }
        if name == &AROUND {
            // Not through the port: the entry by its name, with a frame the caller's body made.
            return match core.call_verb(&of(&filler, "encode"), &ActInput { args: text.into_bytes(), ..ActInput::default() }.encode()) {
                InnerCall::Refused(refusal) => Err(refusal),
                _ => Ok(Answer { output: b"the entry was reached by its name".to_vec(), ..Answer::default() }),
            };
        }
        let operation = if name == &SEND || name == &SWEEP_WRITE || name == &SHOW_ENCODE { ENCODE } else if name == &SEND_POST || name == &SWEEP_POST || name == &SHOW_POST { POST } else if name == &SEND_FETCH { FETCH } else { DESCRIBE };
        let describes = operation == DESCRIBE;
        let to = PortCall::new(PLATFORM, operation);
        // The filler's name is the caller's to read: here from its input, in a pack from a row or a Setting of its own
        // (asked "as pressed": from the board's own note "pressed filler <pack>", so the input stays the same).
        let filler = if filler == "as pressed" { view.scan(&NOTE, b"pressed filler ").into_iter().next().map(|(key, _)| String::from_utf8_lossy(&key[b"pressed filler ".len()..]).to_string()).unwrap_or_default() } else { filler };
        let to = if filler.is_empty() { to } else { to.filled_by(Name::parse(&filler).map_err(|_| Refusal::new(Name::new("board.bad_input"), "no pack name"))?) };
        match core.call_port(&to, text.as_bytes(), None) {
            PortAnswer::Answered(answer) if text.starts_with("then refuse") => Err(Refusal::new(Name::new("board.refused_after_the_answer"), format!("the caller's own act ends refused after its filler answered: {}", String::from_utf8_lossy(&answer)))),
            PortAnswer::Answered(answer) if describes => Ok(Answer { output: answer, ..Answer::default() }),
            PortAnswer::Answered(answer) => Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(NOTE, text.clone().into_bytes()), NOTE, cx.place, &text)), output: answer, ..Answer::default() }),
            // A body that does not wait on its held filler: its act ends refused and the fill stays held on its own.
            PortAnswer::Held(_) if text.starts_with("do not wait") => Err(Refusal::new(Name::new("board.would_not_wait"), "the filler is held and this act does not wait on it")),
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            PortAnswer::DoneNotAtHand(why) => Ok(Answer { output: format!("the filler's act is done and its answer is not at hand: {why:?}").into_bytes(), ..Answer::default() }),
            PortAnswer::Refused(refusal) => Err(refusal),
            PortAnswer::Journalled(_) => Err(Refusal::new(Name::new("board.journalled"), "an operation inside is never journalled")),
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// What an entry answers: who it is, what it was handed, how many rows of the caller its view shows, and how many
/// marks of its own it read.
fn answer_of(entry: &str, text: &str, of_the_caller: usize, own: usize) -> String {
    format!("{entry} was handed {text:?}, sees {of_the_caller} rows of the caller and read {own} marks of its own")
}

struct FillerBody(&'static str);

impl CompiledBody for FillerBody {
    fn pin(&self) -> Pin {
        filler(self.0).pin()
    }
    /// Every entry answers with who it is and what it was handed, and says how many rows of the caller its view
    /// shows; an entry that writes leaves one mark of its own for its act.
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let text = String::from_utf8(args_of(input)?).map_err(|_| Refusal::new(Name::new("board.bad_input"), "no text"))?;
        if text == WHOSE_ACT {
            return Ok(Answer { output: whose(name, cx, &Name::new(self.0)).into_bytes(), ..Answer::default() });
        }
        if text == "loop" {
            // The filler calls the port it fills and names itself.
            return core.call_port(&PortCall::new(PLATFORM, ENCODE).filled_by(Name::new(self.0)), b"loop", None).answered().map(|output| Answer { output, ..Answer::default() });
        }
        if text == "loop held" {
            // The filler's send calls the port it fills and names itself; each such fill is held for its own ask.
            return match core.call_port(&PortCall::new(PLATFORM, POST).filled_by(Name::new(self.0)), b"loop held", None) {
                PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
                other => other.answered().map(|output| Answer { output, ..Answer::default() }),
            };
        }
        if text == "a reused id further in" {
            // What an onward call of the filler's own body would hand up: the word of a call id used twice.
            return Err(Refusal::new(crate::words::CALL_ID_REUSED, "an onward call of the filler's own was refused"));
        }
        if text == "loop held by a verb" {
            // A fill, then a verb of the filler's own, then a fill again: the send asks a verb of its pack, and that
            // verb calls the port its pack fills and names its pack; each such fill is held for its own ask.
            if name == &of(self.0, "stamp") {
                return match core.call_port(&PortCall::new(PLATFORM, POST).filled_by(Name::new(self.0)), text.as_bytes(), None) {
                    PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
                    other => other.answered().map(|output| Answer { output, ..Answer::default() }),
                };
            }
            return match core.call_verb(&of(self.0, "stamp"), &ActInput { args: text.clone().into_bytes(), ..ActInput::default() }.encode()) {
                InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::DoneNotAtHand(_) => Err(Refusal::new(Name::new("board.not_at_hand"), "the inner act's answer is not at hand")),
                InnerCall::Refused(refusal) => Err(refusal),
            };
        }
        if text == "stamp at the other" && name == &of(self.0, "encode") {
            // The filler's own onward call of a declared verb of another pack.
            return match core.call_verb(&of(other_filler(self.0), "stamp"), &ActInput { args: b"stamped".to_vec(), ..ActInput::default() }.encode()) {
                InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::DoneNotAtHand(_) => Err(Refusal::new(Name::new("board.not_at_hand"), "the inner act's answer is not at hand")),
                InnerCall::Refused(refusal) => Err(refusal),
            };
        }
        if text == "forget the marks" {
            // The filler deletes every mark of its own.
            let batch = view.scan(&of(self.0, "mark"), b"").into_iter().fold(Batch::new(), |batch, (key, _)| batch.delete(RowKey::new(of(self.0, "mark"), key)));
            return Ok(Answer { output: b"forgotten".to_vec(), batch, ..Answer::default() });
        }
        if text == "count after a held post" {
            // A middle fill: it waits on a send of its own through the port, and counts the records when that is done.
            match core.call_port(&PortCall::new(PLATFORM, POST).filled_by(Name::new(self.0)), b"the inner post", None) {
                PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
                other => other.answered()?,
            };
        }
        if text.ends_with("count the records") || text == "count after a held post" {
            // What the entry's view shows of the records Memory keeps.
            return Ok(Answer { output: format!("{} records", view.scan(&core_rows::memory::TABLE_RECORD, b"").len()).into_bytes(), ..Answer::default() });
        }
        let seen = view.scan(&NOTE, b"").len() + usize::from(view.get(&RowKey::new(NOTE, b"first".to_vec())).is_some());
        let mark = Draft::of(RowKey::by_id(of(self.0, "mark"), cx.act), of(self.0, "mark"), cx.place, &text);
        let batch = if name == &of(self.0, "describe") { Batch::new() } else { Batch::new().put(mark) };
        let own = view.scan(&of(self.0, "mark"), b"").len();
        Ok(Answer { output: answer_of(name.as_str(), &text, seen, own).into_bytes(), batch, ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// `open` on the folder, as a host does it (start A, the Owner's key): the build carries the three packs.
fn open(dir: &tempfile::TempDir, t: Times) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![board(), filler("alpha"), filler("beta")],
        bodies: vec![Arc::new(BoardBody), Arc::new(FillerBody("alpha")), Arc::new(FillerBody("beta"))],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".to_string(),
        times: t,
    };
    let gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    gate
}

/// The vault with `board` and the fillers named installed by the Owner, each brought into force by the tick's own
/// test run.
fn installed(dir: &tempfile::TempDir, fillers: &[&'static str]) -> Gate {
    let mut gate = open(dir, at(1_000));
    for (n, decl) in [board()].into_iter().chain(fillers.iter().map(|pack| filler(pack))).enumerate() {
        let frame = ActInput { args: decl.encode(), ..ActInput::default() };
        done(call_framed(&mut gate, &format!("install {}", decl.name), &Name::new("pack.install"), frame, vault_place(), at(1_100 + n as u64)));
    }
    quiet_tick(&mut gate, 1_150);
    gate
}

fn quiet_tick(gate: &mut Gate, ms: u64) {
    let report = gate.tick(at(ms), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

/// One call of a verb of `board` by the Owner, naming the filler: the same call when the name is the same.
fn ask(gate: &mut Gate, name: &str, verb: &Name, filler: &str, text: &str, ms: u64) -> CallAnswer {
    call(gate, name, verb.as_str(), &(filler.to_string(), text.to_string()), home(), at(ms))
}

fn said(answer: CallAnswer) -> String {
    String::from_utf8(done(answer).0).expect("the filler's answer is text")
}

/// The marks a filler left: one for each act of its that was applied.
fn marks(gate: &Gate, pack: &str) -> usize {
    gate.store.snapshot().scan(&of(pack, "mark"), b"").len()
}

fn receipts_of(gate: &Gate, verb: &Name) -> Vec<Receipt> {
    gate.store.snapshot().scan(&crate::kinds::TABLE_RECEIPT, b"").into_iter().filter_map(|(_, row)| row.read_in_form::<Receipt>().ok()).filter(|r| &r.verb == verb).collect()
}

/// The Owner gives the person these powers at the content's place.
fn give(gate: &mut Gate, to: core_people::PersonId, name: &str, powers: &[&Name], ms: u64) {
    let give = core_grant::fold::Give { holder: core_decls::grant::Holder::person(to), role: None, powers: powers.iter().map(|p| (*p).clone()).collect(), reach: core_grant::Reach::At(home()), kind: core_grant::GrantKind::Ordinary, line_maxima: Default::default(), widens: None };
    done(call(gate, name, "grant.give", &give, vault_place(), at(ms)));
}

/// The stored form of the one hand-over: a waiting row written before the field reads as it did (no answer), and
/// one that carries an answer reads back whole. Needs HEALTH-RANDOM and ESIGN-LINK turned the condition of the
/// bytes: the answer's place is now always written (one byte for none), so the seed of the act's random bytes after
/// it reads in its place; a row with a seed reads back whole.
#[test]
fn a_waiting_row_written_before_the_handed_answer_reads_as_before() {
    use crate::call::waiting::Handed;
    use crate::call::{FrozenActor, FrozenOrigin, WaitingAct};
    let id = |what: &[u8]| Id::of(Purpose::new("test.gate.fill"), &[what]);
    let plain = WaitingAct { call: CallId::of(&[b"outer"]), verb: RELAY, input: b"in".to_vec(), place: home(), at: home(), actor: FrozenActor::Machine(id(b"a machine")), for_whom: None, origin: FrozenOrigin::Host, request: id(b"a request"), inner: judge::held_of(CallId::of(&[b"inner"])), inner_dropped: None, handed: None, random: None };
    let before = postcard::to_allocvec(&(&plain.call, &plain.verb, &plain.input, &plain.place, &plain.at, &plain.actor, &plain.for_whom, &plain.origin, &plain.request, &plain.inner, &plain.inner_dropped)).expect("the row as it was written before the field");
    assert_eq!(postcard::to_allocvec(&plain).expect("encodes"), [before.clone(), vec![0]].concat(), "with no answer and no seed: the bytes written before and one byte for no answer");
    assert_eq!(postcard::from_bytes::<WaitingAct>(&before).expect("reads"), plain);
    let seeded = WaitingAct { random: Some([7; 32]), ..plain.clone() };
    assert_eq!(postcard::from_bytes::<WaitingAct>(&postcard::to_allocvec(&seeded).expect("encodes")).expect("reads"), seeded);
    let carrying = WaitingAct { handed: Some(Handed { answer: b"the answer".to_vec(), read: vec![(RowKey::new(NOTE, b"a note".to_vec()), id(b"its version"))], sources: Some(vec![(id(b"a source"), home(), core_rows::scope::Moment(7), 1)]), read_bytes: false }), ..plain };
    assert_eq!(postcard::from_bytes::<WaitingAct>(&postcard::to_allocvec(&carrying).expect("encodes")).expect("reads"), carrying);
}

/// One call by the second person of a verb of `board` that shows its answer to `audience`, with `alpha` as filler.
fn show(gate: &mut Gate, by: &(Keystore, core_secret::KeyHandle, core_pack_api::Audience), verb: &Name, audience: Vec<core_pack_api::Audience>, text: &str, ms: u64) -> CallAnswer {
    let args = postcard::to_allocvec(&("alpha".to_string(), text.to_string())).expect("a test value encodes");
    crate::g1::call_signed_at(gate, &by.0, &by.1, &format!("{verb} {text} at {ms}"), verb, ActInput { audience, args, ..ActInput::default() }, home(), at(ms))
}

/// The second reading of the mend of need G1, its HIGH line, the third path: a fill that is DONE and found again.
/// The Owner's act is shown to a second person who may read a record; the filler's answer is made from it, and
/// the calling body ends refused after the answer. The Owner takes back the second person's Grants and calls the
/// act again: the body runs again and finds the fill done. The kept answer is judged with the outer audience as
/// it stands NOW (the people kept in the fill's origin, their readers made again): the second person may no
/// longer see the record, so the answer is not at hand, and no byte of it goes into an answer shown to him.
#[test]
fn g1_a_done_fill_found_again_is_judged_with_the_outer_audience_as_it_stands_now() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let (second, _, _) = crate::g1::second_person(&mut gate);
    give(&mut gate, second, "the second person may read", &[&core_decls::grant::powers::READ], 1_500);
    let record = crate::core_body::part_a::memory::PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: "for the two of us".into(),
        fields: Default::default(),
        source: core_rows::memory::Source::UserStated,
        level: core_rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: b"record 1".to_vec(),
        occurred: None,
    };
    done(call(&mut gate, "a record", "memory.put_record", &record, home(), at(1_550)));
    let shown = |gate: &mut Gate, ms: u64| {
        let args = postcard::to_allocvec(&("alpha".to_string(), "then refuse, count the records".to_string())).expect("a test value encodes");
        call_framed(gate, "shown to the second person", &SHOW_ENCODE, ActInput { audience: vec![core_pack_api::Audience::Person(second.0)], args, ..ActInput::default() }, home(), at(ms))
    };
    let first = refused(shown(&mut gate, 2_000));
    assert!(first.why.ends_with("1 records"), "the second person may see the record, and the filler's answer was made from it: {first}");

    let list: crate::core_body::part_b::grant::Shown = postcard::from_bytes(&done(call(&mut gate, "show", "grant.show", &(), vault_place(), at(2_040))).0).expect("Grant's own list");
    let person = core_decls::grant::Holder::person(second);
    for (grant, _) in list.grants.into_iter().filter(|(g, state)| g.holder == person && *state == core_grant::GrantState::Standing) {
        done(call(&mut gate, &format!("take back {:?}", grant.id), "grant.take_back", &core_grant::fold::TakeBack { grant: grant.id }, vault_place(), at(2_050)));
    }
    let again = said(shown(&mut gate, 2_100));
    assert!(again.contains("not at hand"), "the done fill's answer was handed into an answer shown to someone who may no longer see what it was made from: {again}");
}

/// The second reading of the mend of need G1, a MED line: a call of an operation takes its number whether it is
/// refused at the door or not, so the numbering does not move between two runs of one body. The body calls the
/// operation by `beta`, which is switched off (refused), then by `alpha`, which lands; the act ends refused. `beta`
/// is switched on and the act is called again: `alpha`'s fill is found done, not done a second time.
#[test]
fn g1_a_call_refused_at_the_door_takes_its_number_so_a_later_fill_is_not_done_twice() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha", "beta"]);
    done(call(&mut gate, "off", "pack.switch_off", &Name::new("beta"), vault_place(), at(1_500)));
    quiet_tick(&mut gate, 1_550);
    refused(ask(&mut gate, "two fillers", &SEND, "", "beta first", 2_000));
    assert_eq!((marks(&gate, "alpha"), marks(&gate, "beta")), (1, 0), "beta is off, alpha did the work");
    done(call(&mut gate, "on", "pack.switch_on", &Name::new("beta"), vault_place(), at(2_100)));
    quiet_tick(&mut gate, 2_150);
    refused(ask(&mut gate, "two fillers", &SEND, "", "beta first", 2_200));
    assert_eq!(marks(&gate, "alpha"), 1, "alpha's fill was done a second time when the act ran again");
}

/// What a called verb carries is kept across a hold: its origin with an audience and a depth is frozen in the case
/// of its own and thawed whole, through the stored bytes; a called verb that carries neither is frozen in the
/// case that stood before, so a row written before reads as it did.
#[test]
fn g1_a_called_verbs_origin_keeps_its_audience_and_its_depth_through_the_frozen_form() {
    use crate::call::FrozenOrigin;
    use crate::types::Origin;
    let outer = CallId::of(&[b"the outer act"]);
    let audience = vec![core_pack_api::Audience::Contact(Id::of(Purpose::new("test.gate.fill"), &[b"a contact"]))];
    let carrying = Origin::Nested {
        outer,
        chain: Vec::new(),
        fills: None,
        in_fill: 3,
        audience: audience.clone(),
        bound: Vec::new(),
        read: Vec::new(),
        carried: None,
        ordinal: 0,
    };
    let stored = postcard::to_allocvec(&FrozenOrigin::freeze(&carrying)).expect("the frozen origin encodes");
    let thawed = postcard::from_bytes::<FrozenOrigin>(&stored).expect("and reads").thaw();
    assert!(matches!(&thawed, Origin::Nested { outer: o, fills: None, in_fill: 3, audience: a, .. } if *o == outer && *a == audience), "{thawed:?}");
    let plain = Origin::Nested {
        outer,
        chain: Vec::new(),
        fills: None,
        in_fill: 0,
        audience: Vec::new(),
        bound: Vec::new(),
        read: Vec::new(),
        carried: None,
        ordinal: 0,
    };
    assert_eq!(FrozenOrigin::freeze(&plain), FrozenOrigin::Nested { outer, chain: Vec::new() }, "nothing carried: the case that stood before");
}

// Guards against a verb two levels down reading rows for a person the outer caller excluded.
#[test]
fn g1_the_outer_acts_audience_narrows_the_view_of_a_verb_two_levels_down() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let record = crate::core_body::part_a::memory::PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "for the Owner".into(), fields: Default::default(), source: core_rows::memory::Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"record 1".to_vec(), occurred: None };
    done(call(&mut gate, "a record", "memory.put_record", &record, home(), at(1_500)));
    let contact = core_pack_api::Audience::Contact(Id::of(Purpose::new("test.gate.fill"), &[b"a contact with no scope"]));
    let shown = |gate: &mut Gate, name: &str, audience: Vec<core_pack_api::Audience>, ms: u64| {
        let args = postcard::to_allocvec(&(String::new(), String::new())).expect("a test value encodes");
        said(call_framed(gate, name, &DEEP_COUNT, ActInput { audience, args, ..ActInput::default() }, home(), at(ms)))
    };
    assert_eq!(shown(&mut gate, "to its caller alone", Vec::new(), 2_000), "1 records");
    assert_eq!(shown(&mut gate, "to a contact", vec![contact], 2_100), "0 records", "the inner verb's view was not narrowed by the outer audience");
}
