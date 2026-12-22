//! Need G1, the doors of a port between packs with one filler per call: each through a rooted vault in a temporary
//! folder, by `open`, `call` and `tick` only. The packs are installed by `pack.install` and brought into force by
//! the tick's own test run; their Grants come with the install. Nothing here writes a row by hand.
//!
//! Three small packs. `board` offers the port `board.platform` and calls it; `alpha` and `beta` fill it, each with
//! one entry per operation. The filler of a call is named in the caller's input, which stands for a row of its own.

use crate::g1::{at, call, call_framed, done, refused};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{CallAnswer, CallId, Ports, Receipt, ReceiptEnd, Times};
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
    d.verbs.extend([shown(true, work(SHOW_COUNT)), work(COUNT)]);
    d.grant_asked.powers.insert(COUNT);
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

/// A second person, who holds no role: his reversible work goes by the Owner's row, his send asks.
fn second_person_whose_send_asks(gate: &mut Gate) -> (core_people::PersonId, Keystore, core_secret::KeyHandle) {
    let (second, device, key) = crate::g1::second_person(gate);
    crate::g1::never_asks(gate, second, core_checkin::classes::REVERSIBLE_WORK, at(1_450));
    (second, device, key)
}

/// The Owner gives the person these powers at the content's place.
fn give(gate: &mut Gate, to: core_people::PersonId, name: &str, powers: &[&Name], ms: u64) {
    let give = core_grant::fold::Give { holder: core_decls::grant::Holder::person(to), role: None, powers: powers.iter().map(|p| (*p).clone()).collect(), reach: core_grant::Reach::At(home()), kind: core_grant::GrantKind::Ordinary, line_maxima: Default::default(), widens: None };
    done(call(gate, name, "grant.give", &give, vault_place(), at(ms)));
}

/// The Owner's go for the one held act `inner`, and the tick that resumes it.
fn go_and_tick(gate: &mut Gate, inner: CallId, ms: u64) {
    let (row, _) = crate::call::read_held(&gate.store.snapshot(), &judge::held_of(inner)).expect("the held inner act is a row");
    let go = crate::core_body::part_b::checkin::AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
    done(call(gate, "go", "checkin.answer", &go, vault_place(), at(ms)));
    quiet_tick(gate, ms + 100);
}

/// The first door: the named filler runs and its answer returns to the caller's body; the entry is handed the
/// request and nothing else of the caller's. A second filler of the same port is reached by naming it, and only
/// it. The filler's view is its own act's: it shows no row of the caller pack, by scan or by key. An entry may be
/// a write or a read.
#[test]
fn g1_the_named_filler_runs_and_its_answer_returns_and_a_second_filler_is_reached_only_by_its_name() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha", "beta"]);
    assert_eq!(said(ask(&mut gate, "first", &SEND, "alpha", "first", 2_000)), answer_of("alpha.encode", "first", 0, 0));
    assert_eq!((marks(&gate, "alpha"), marks(&gate, "beta")), (1, 0), "alpha did the work, beta was not called");
    assert_eq!(gate.store.snapshot().scan(&NOTE, b"").len(), 1, "the caller's own row landed");

    // The caller now holds a row; the filler named next is the other one, and its view still shows none of it.
    assert_eq!(said(ask(&mut gate, "second", &SEND, "beta", "second", 2_100)), answer_of("beta.encode", "second", 0, 0));
    assert_eq!((marks(&gate, "alpha"), marks(&gate, "beta")), (1, 1), "beta did the work, and only beta");

    // An entry that only reads is declared as a read: it answers, and leaves nothing.
    assert_eq!(said(ask(&mut gate, "third", &SEND_DESCRIBE, "alpha", "what do you carry", 2_200)), answer_of("alpha.describe", "what do you carry", 0, 1));
    assert_eq!((marks(&gate, "alpha"), marks(&gate, "beta")), (1, 1));

    // A pack may fill its own port: the caller names itself, and its own entry for the operation answers.
    assert_eq!(said(ask(&mut gate, "fourth", &SEND_DESCRIBE, "board", "what do I carry", 2_300)), "board.describe_own was handed what do I carry");

    // The fill is an act of its own inside the caller's: its receipt names the entry, and it was applied once.
    let fills = receipts_of(&gate, &of("alpha", "encode"));
    assert_eq!(fills.iter().filter(|r| r.end == ReceiptEnd::Applied).count(), 1, "{fills:?}");
}

/// The second door: a call that names no filler, a pack that does not fill the operation, a pack that is not
/// installed, one that is switched off and one that was removed are each refused with a word that says what is
/// missing; the other filler, installed and on the whole time, never answers in their place.
#[test]
fn g1_a_filler_that_is_missing_is_refused_with_what_is_missing_and_no_other_filler_answers() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha", "beta"]);
    let missing = |gate: &mut Gate, name: &str, filler: &str, ms: u64| refused(ask(gate, name, &SEND, filler, "anyone", ms));

    let none = missing(&mut gate, "no filler", "", 2_000);
    assert_eq!(none.word, super::words::PORT_NAMES_NO_FILLER, "{none}");
    // `board` fills another operation of this port, and not this one.
    let not_one = missing(&mut gate, "a filler of another operation", "board", 2_010);
    assert_eq!(not_one.word, super::words::NOT_A_FILLER, "{not_one}");
    let nobody = missing(&mut gate, "nobody", "gamma", 2_020);
    assert_eq!(nobody.word, core_pack::words::ROUTE_HALTED);
    assert!(nobody.why.contains("gamma is not installed"), "{nobody}");

    done(call(&mut gate, "beta off", "pack.switch_off", &Name::new("beta"), vault_place(), at(2_100)));
    quiet_tick(&mut gate, 2_110);
    let off = missing(&mut gate, "beta is off", "beta", 2_120);
    assert_eq!(off.word, core_pack::words::ROUTE_HALTED);
    assert!(off.why.contains("beta is Off"), "{off}");

    done(call(&mut gate, "beta removed", "pack.remove", &Name::new("beta"), vault_place(), at(2_200)));
    quiet_tick(&mut gate, 2_210);
    let removed = missing(&mut gate, "beta was removed", "beta", 2_220);
    assert_eq!(removed.word, core_pack::words::ROUTE_HALTED);
    assert!(removed.why.contains("beta is Removed") || removed.why.contains("beta is not installed"), "{removed}");

    assert_eq!((marks(&gate, "alpha"), marks(&gate, "beta")), (0, 0), "no filler answered in the place of the one named");
    assert_eq!(said(ask(&mut gate, "alpha still fills", &SEND, "alpha", "after", 2_300)), answer_of("alpha.encode", "after", 0, 0));
}

/// The third door: what guards the entry. An operation the caller's verb did not declare is still stopped, though
/// the filler named has an entry for it; and the entry is no verb for anyone's call of its name: not for a host,
/// and not for a body that calls it around the port with a frame of its own making. A filler named for an
/// operation that leaves the vault is refused.
#[test]
fn g1_an_undeclared_operation_is_stopped_and_the_entry_is_reached_through_the_port_alone() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let undeclared = refused(ask(&mut gate, "undeclared", &UNDECLARED, "alpha", "describe yourself", 2_000));
    assert_eq!(undeclared.word, crate::effect::words::OPERATION_NOT_DECLARED, "{undeclared}");

    let by_a_host = refused(call_framed(&mut gate, "the entry by its name", &of("alpha", "encode"), ActInput { args: b"by hand".to_vec(), ..ActInput::default() }, home(), at(2_100)));
    assert_eq!(by_a_host.word, crate::words::NO_SUCH_VERB, "{by_a_host}");
    let by_a_body = refused(ask(&mut gate, "around the port", &AROUND, "alpha", "around", 2_200));
    assert_eq!(by_a_body.word, crate::words::NO_SUCH_VERB, "{by_a_body}");
    // An operation that leaves the vault is a host's to fill: a pack named for it is not run in the host's place.
    let leaves = refused(ask(&mut gate, "a filler for an operation that leaves", &SEND_FETCH, "alpha", "fetch", 2_300));
    assert!(leaves.word == crate::words::NOT_AVAILABLE_HERE && leaves.why.contains("leaves the vault"), "{leaves}");
    assert_eq!(marks(&gate, "alpha"), 0, "the entry never ran");
}

/// The fourth door: a filler that is held holds the outer act. The caller is a second person with no role; the
/// filler's entry for `post` is a send, which asks him; his act is kept waiting on that one inner act. He
/// holds the power of the caller's verb and NOT the entry's: the declared port line lets him reach this one entry. The outer
/// body, run again after the go, is handed the filler's OWN output, made from a row of the filler's the caller
/// holds no read of: the same bytes it would have been handed had the entry not been held. After the Owner's go, one tick applies the inner
/// act and runs the outer act again as the same act, which is given the same inner act, done.
#[test]
fn g1_a_held_filler_holds_the_outer_act_which_resumes_as_the_same_act_with_the_same_inner_act() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let entry = of("alpha", "post");
    let (second, device, key) = second_person_whose_send_asks(&mut gate);
    // The filler holds one mark already, so that its entry is served a row of its own when it runs.
    done(ask(&mut gate, "a mark first", &SEND, "alpha", "earlier", 1_460));
    give(&mut gate, second, "the second person may post", &[&SEND_POST], 1_500);
    let post = |gate: &mut Gate, name: &str, ms: u64| {
        let args = postcard::to_allocvec(&("alpha".to_string(), "to the square".to_string())).expect("a test value encodes");
        crate::g1::call_signed_at(gate, &device, &key, name, &SEND_POST, ActInput { args, ..ActInput::default() }, home(), at(ms))
    };
    // The port line is what lets him reach the entry: he holds the caller's power and no power of the entry's, and no
    // role preset of the filler names it.
    let CallAnswer::Held { receipt: outer, .. } = post(&mut gate, "a post", 2_000) else { panic!("the outer act is kept waiting") };
    // The receipts of the entry that name this outer act (the attempt before the power left one of its own).
    let of_this_act = |gate: &Gate| receipts_of(gate, &entry).into_iter().filter(|r| r.outer == Some(outer.call)).collect::<Vec<Receipt>>();
    let held = of_this_act(&gate);
    assert_eq!(held.iter().map(|r| r.end.clone()).collect::<Vec<_>>(), [ReceiptEnd::Held], "the filler's act is held for its ask, once");
    let inner = held[0].call;
    let (waiting, _) = crate::call::read_waiting(&gate.store.snapshot(), &judge::held_of(inner)).expect("the outer act is a row that waits on the held inner act");
    assert_eq!(waiting.call, outer.call);
    assert_eq!((marks(&gate, "alpha"), gate.store.snapshot().scan(&NOTE, b"").len()), (1, 1), "nothing is written while it waits");

    go_and_tick(&mut gate, inner, 2_100);

    let inner_acts = of_this_act(&gate);
    assert!(inner_acts.iter().all(|r| r.call == inner), "every receipt of the entry is the same act: {inner_acts:?}");
    assert_eq!((inner_acts.iter().filter(|r| r.end == ReceiptEnd::Applied).count(), marks(&gate, "alpha")), (1, 2), "applied once");
    let outer_applied: Vec<CallId> = receipts_of(&gate, &SEND_POST).into_iter().filter(|r| r.end == ReceiptEnd::Applied).map(|r| r.call).collect();
    assert_eq!(outer_applied, [outer.call], "the tick ran the outer act again, as the same act, and it is done once");
    assert!(crate::call::read_waiting(&gate.store.snapshot(), &judge::held_of(inner)).is_none(), "the row that kept the outer act left with its commit");
    assert_eq!(said(post(&mut gate, "a post", 2_300)), answer_of("alpha.post", "to the square", 0, 1), "the same call again: its first answer");
    assert_eq!(marks(&gate, "alpha"), 2);
}

/// The fifth door: a filler cannot loop through the port it fills beyond the bound on calls inside calls. Every
/// act on the way ends refused with the word, and nothing is written.
#[test]
fn g1_a_filler_that_calls_the_port_it_fills_is_stopped_at_the_bound_on_calls_inside_calls() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let looped = refused(ask(&mut gate, "a loop", &SEND, "alpha", "loop", 2_000));
    assert_eq!(looped.word, super::words::NESTED_TOO_DEEP, "{looped}");
    assert_eq!((marks(&gate, "alpha"), gate.nested), (0, 0), "nothing was written, and the count of calls inside calls is back at none");
    assert_eq!(said(ask(&mut gate, "after the loop", &SEND, "alpha", "plain", 2_100)), answer_of("alpha.encode", "plain", 0, 0));
}

/// The sixth door: after close and reopen a repeated call of the same act does the filler's work once. First an
/// outer act that landed: its repeat gives the first answer. Then an outer act whose own body refuses AFTER its
/// filler answered, so that only the inner act landed: called again after another close and reopen, its body runs
/// again and is given the same inner act, done, with the same answer (it reads two marks by then, and the answer
/// still says one); the filler's entry does not run a second time.
#[test]
fn g1_after_close_and_reopen_a_repeated_call_of_the_same_act_does_the_fillers_work_once() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let first = said(ask(&mut gate, "landed", &SEND, "alpha", "once", 2_000));
    let refused_after = |gate: &mut Gate, ms: u64| {
        let refusal = refused(ask(gate, "refused after", &SEND, "alpha", "then refuse", ms));
        assert_eq!(refusal.word, Name::new("board.refused_after_the_answer"));
        refusal.why
    };
    // The outer act's refusal says what its filler answered: an answer made from a mark the filler read.
    let handed = refused_after(&mut gate, 2_100);
    assert!(handed.ends_with(&answer_of("alpha.encode", "then refuse", 0, 1)), "{handed}");
    assert_eq!(marks(&gate, "alpha"), 2, "one mark for each of the two inner acts");
    drop(gate);

    let mut gate = open(&dir, at(3_000));
    assert_eq!(said(ask(&mut gate, "landed", &SEND, "alpha", "once", 3_100)), first, "the first answer again");
    assert_eq!(refused_after(&mut gate, 3_200), handed, "the outer body, run again, is handed the same inner answer");
    drop(gate);
    let mut gate = open(&dir, at(4_000));
    assert_eq!(refused_after(&mut gate, 4_100), handed, "and again after another close and reopen");

    assert_eq!(marks(&gate, "alpha"), 2, "no inner act was done a second time");
    let applied = receipts_of(&gate, &of("alpha", "encode")).into_iter().filter(|r| r.end == ReceiptEnd::Applied).map(|r| r.call).collect::<std::collections::BTreeSet<CallId>>();
    assert_eq!(applied.len(), 2, "two inner acts, each applied once");
}

/// The same promise for a nested verb call (`CoreCalls::call_verb`: "the same call from the same outer act gives
/// `Done` or `Refused` for that same inner act"): after a hold and a go, the outer body is handed the inner act's
/// own output. The inner verb read a row of its pack's own; the answer kept for the inner act is the outer body's
/// to have, as it was when the act ran. The person who called holds the read at the place: the outer act's kept
/// answer remembers the row its inner act read (the second reading's fourth heavy finding), and a repeat gives it
/// again to a caller who may read that row.
#[test]
fn g1_after_a_hold_and_a_go_a_nested_verb_call_hands_the_outer_body_the_inner_acts_own_output() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let (second, device, key) = second_person_whose_send_asks(&mut gate);
    // The caller's pack holds one note already, so that the inner verb is served a row of its own.
    done(ask(&mut gate, "a note first", &SEND, "alpha", "earlier", 1_460));
    give(&mut gate, second, "the second person may relay", &[&RELAY, &PRESS, &core_decls::grant::powers::READ], 1_500);
    let relay = |gate: &mut Gate, ms: u64| {
        let args = postcard::to_allocvec(&(String::new(), "the bell".to_string())).expect("a test value encodes");
        crate::g1::call_signed_at(gate, &device, &key, "a relay", &RELAY, ActInput { args, ..ActInput::default() }, home(), at(ms))
    };
    let CallAnswer::Held { receipt: outer, .. } = relay(&mut gate, 2_000) else { panic!("the outer act is kept waiting") };
    let held: Vec<Receipt> = receipts_of(&gate, &PRESS).into_iter().filter(|r| r.outer == Some(outer.call)).collect();
    assert_eq!(held.iter().map(|r| r.end.clone()).collect::<Vec<_>>(), [ReceiptEnd::Held], "the inner act is held for its ask, once");
    go_and_tick(&mut gate, held[0].call, 2_100);
    assert_eq!(said(relay(&mut gate, 2_300)), "board.press was handed \"the bell\" and read 1 notes of its own", "the outer act answered with its inner act's own output");
    let pressed = receipts_of(&gate, &PRESS).into_iter().filter(|r| r.end == ReceiptEnd::Applied).count();
    assert_eq!(pressed, 1, "the inner act was applied once");
}

/// The second reading of need G1, its second heavy finding: a filler's own onward call is judged under EVERY holder
/// on the way, the pack that called the filler among them (the design's A16). `board` asked the power of
/// `beta.stamp` for itself and not of `alpha.stamp`; each filler asked the power of the other's `stamp`. Through
/// `alpha` the onward call of `beta.stamp` runs under three Grants; through `beta` the onward call of `alpha.stamp`
/// is refused, because the calling pack may not reach that verb, and the port is no way around its limits.
#[test]
fn g1_a_fillers_onward_call_is_judged_under_every_holder_on_the_way_the_calling_pack_among_them() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha", "beta"]);
    assert!(board().grant_asked.powers.contains(&of("beta", "stamp")) && !board().grant_asked.powers.contains(&of("alpha", "stamp")));
    assert_eq!(said(ask(&mut gate, "onward", &SEND, "alpha", "stamp at the other", 2_000)), answer_of("beta.stamp", "stamped", 0, 0));
    assert_eq!((marks(&gate, "alpha"), marks(&gate, "beta")), (0, 1), "beta's verb did the work");
    let stamped = receipts_of(&gate, &of("beta", "stamp"));
    let fill = receipts_of(&gate, &of("alpha", "encode"));
    assert_eq!((stamped.len(), fill.len()), (1, 1));
    assert_eq!((stamped[0].end.clone(), stamped[0].outer, stamped[0].under.len()), (ReceiptEnd::Applied, Some(fill[0].call), 3), "under the Owner's Grant, the calling pack's and the filler's, inside the fill: {stamped:?}");
    // The entry itself is the filler's alone to hold: the port line let the others reach it.
    assert_eq!(fill[0].under.len(), 2, "the fill cites the Owner's Grant, which the outer act stood under, and the filler's own: {fill:?}");

    let not_reached = refused(ask(&mut gate, "onward the other way", &SEND, "beta", "stamp at the other", 2_100));
    assert_eq!(not_reached.word, core_grant::words::MISSING_POWER, "the calling pack holds no power of alpha.stamp: {not_reached}");
    assert_eq!((marks(&gate, "alpha"), marks(&gate, "beta")), (0, 1), "nothing of the refused onward call was written");
}

/// A fill started by a pack's own job, with no person on the way: the calling pack stays the first holder, and its
/// Grant is cited beside the filler's own (two Grants). An entry that only reads answers the job at once (a read never waits, GA-8). The lead's
/// ruling on need G1: a fill inside an act that itself went with no ask as a pack's own job follows the rule of
/// the job's own work, judged on the ENTRY. The filler's reversible work goes with no ask and tells; its send
/// (one-way, no reversible work) waits for an ask as before, the job's act is kept waiting on it, and nothing of
/// that entry is written.
#[test]
fn g1_a_fill_started_by_a_packs_own_job_answers_a_read_at_once_and_holds_a_write_for_an_ask() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let fire = |gate: &mut Gate, name: &str, job: &Name, ms: u64| {
        let input = ActInput { args: postcard::to_allocvec(&()).expect("a test value encodes"), ..ActInput::default() }.encode();
        let req = crate::types::CallReq { call: CallId::of(&[name.as_bytes()]), verb: job.clone(), input, presented: core_people::Presented::OneMachine, for_whom: None, place: home() };
        let origin = crate::types::Origin::Job { pack: BOARD, job: job.clone(), work: Id::of(Purpose::new("test.gate.fill"), &[name.as_bytes()]) };
        crate::call::run(gate, req, origin, at(ms))
    };
    assert_eq!(said(fire(&mut gate, "the job reads", &SWEEP_READ, 2_000)), answer_of("alpha.describe", "by the job", 0, 0));
    let read = receipts_of(&gate, &of("alpha", "describe"));
    assert_eq!(read.iter().map(|r| (r.actor, r.under.len())).collect::<Vec<_>>(), [(judge::pack_holder(&BOARD), 2)], "the calling pack stays the first holder, and its Grant is cited beside the filler's own: {read:?}");

    assert_eq!(said(fire(&mut gate, "the job writes", &SWEEP_WRITE, 2_100)), answer_of("alpha.encode", "by the job", 0, 0), "the filler's reversible work goes with no ask");
    let wrote = receipts_of(&gate, &of("alpha", "encode"));
    assert_eq!(wrote.iter().map(|r| (r.end.clone(), r.actor, r.under.len())).collect::<Vec<_>>(), [(ReceiptEnd::Applied, judge::pack_holder(&BOARD), 2)], "applied once, under the calling pack's Grant and the filler's: {wrote:?}");
    assert_eq!(marks(&gate, "alpha"), 1, "the entry's own row landed");

    let CallAnswer::Held { .. } = fire(&mut gate, "the job sends", &SWEEP_POST, 2_200) else { panic!("the job's act is kept waiting on its filler's send") };
    let sent = receipts_of(&gate, &of("alpha", "post"));
    assert_eq!(sent.iter().map(|r| r.end.clone()).collect::<Vec<_>>(), [ReceiptEnd::Held], "the filler's send waits for an ask: {sent:?}");
    assert_eq!(marks(&gate, "alpha"), 1, "nothing is written while it waits");

    // The same entry reached by a person who is asked about reversible work is still held: the rule is the job's.
    let (second, device, key) = crate::g1::second_person(&mut gate);
    give(&mut gate, second, "the second person may send", &[&SEND, &of("alpha", "encode")], 2_300);
    crate::g1::always_asks(&mut gate, second, core_checkin::classes::REVERSIBLE_WORK, at(2_350));
    let args = postcard::to_allocvec(&("alpha".to_string(), "by the second person".to_string())).expect("a test value encodes");
    let by_the_second = crate::g1::call_signed_at(&mut gate, &device, &key, "the second person sends", &SEND, ActInput { args, ..ActInput::default() }, home(), at(2_400));
    let held = matches!(by_the_second, CallAnswer::Held { .. });
    assert!(held, "a person whose work asks is asked, outside a pack's job: {by_the_second:?}");
}

/// The lead's mend of need G1: an outer body that runs again after its inner act was held and decided is told
/// when the inner act is done and its answer is not at hand, and why; it is never handed empty bytes in its
/// place. Reason one: the inner verb's own declaration says its answer is not kept.
/// The condition changed with the packs' needs SUM-HELD-UNKEPT and MR-6 (the chief's ruling, option A): the act
/// that WAITED on such an inner act is handed its answer ONCE, at its next run after the yes: the request left
/// and nobody else can ask for its answer again. After that hand-over the answer is on no row of the Gate's: the
/// waiting row is gone, and the inner act's own call keeps none, so a repeat of the inner call is still told
/// "done, not kept".
#[test]
fn g1_an_inner_act_whose_verb_keeps_no_answer_is_told_as_done_and_not_at_hand() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let (second, device, key) = second_person_whose_send_asks(&mut gate);
    give(&mut gate, second, "the second person may relay", &[&RELAY, &PRESS_QUIET], 1_500);
    let relay = |gate: &mut Gate, ms: u64| {
        let args = postcard::to_allocvec(&(String::new(), "quietly, the bell".to_string())).expect("a test value encodes");
        crate::g1::call_signed_at(gate, &device, &key, "a quiet relay", &RELAY, ActInput { args, ..ActInput::default() }, home(), at(ms))
    };
    let CallAnswer::Held { receipt: outer, .. } = relay(&mut gate, 2_000) else { panic!("the outer act is kept waiting") };
    let held: Vec<Receipt> = receipts_of(&gate, &PRESS_QUIET).into_iter().filter(|r| r.outer == Some(outer.call)).collect();
    go_and_tick(&mut gate, held[0].call, 2_100);
    assert!(said(relay(&mut gate, 2_300)).starts_with("board.press was handed \"quietly, the bell\""), "the act that waited was handed the inner act's answer at its run after the yes");
    assert_eq!(receipts_of(&gate, &PRESS_QUIET).into_iter().filter(|r| r.end == ReceiptEnd::Applied).count(), 1, "the inner act was applied once");
    // Handed once: no row of the Gate's keeps it for a second hand-over or for a repeat.
    let view = gate.store.snapshot();
    assert!(view.scan(&crate::kinds::TABLE_WAITING, &[]).is_empty(), "the row that carried the answer left with the wait");
    let inner_kept = view.get(&RowKey::by_id(crate::kinds::TABLE_CALL, held[0].call.0)).and_then(|row| row.read::<crate::commit::KeptCall>()).expect("the key of the inner call stands");
    assert_eq!(inner_kept.answer, None, "the inner act's own row keeps no answer");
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

/// Reason two: the answer is kept, and the row the inner act read is gone (its own batch deleted it), so the rule of
/// the view that served it withholds the answer whole. The outer body is told that, not handed an empty answer.
#[test]
fn g1_a_kept_inner_answer_the_views_rule_withholds_is_told_as_done_and_not_at_hand() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let (second, device, key) = second_person_whose_send_asks(&mut gate);
    done(ask(&mut gate, "a note first", &SEND, "alpha", "earlier", 1_460));
    give(&mut gate, second, "the second person may relay", &[&RELAY, &PRESS], 1_500);
    let relay = |gate: &mut Gate, ms: u64| {
        let args = postcard::to_allocvec(&(String::new(), "use up the note".to_string())).expect("a test value encodes");
        crate::g1::call_signed_at(gate, &device, &key, "a relay", &RELAY, ActInput { args, ..ActInput::default() }, home(), at(ms))
    };
    let CallAnswer::Held { receipt: outer, .. } = relay(&mut gate, 2_000) else { panic!("the outer act is kept waiting") };
    let held: Vec<Receipt> = receipts_of(&gate, &PRESS).into_iter().filter(|r| r.outer == Some(outer.call)).collect();
    go_and_tick(&mut gate, held[0].call, 2_100);
    assert!(gate.store.snapshot().get(&RowKey::new(NOTE, b"earlier".to_vec())).is_none(), "the inner act deleted the note it read");
    assert_eq!(said(relay(&mut gate, 2_300)), "the inner act is done and its answer is not at hand: Withheld");
    assert_eq!(receipts_of(&gate, &PRESS).into_iter().filter(|r| r.end == ReceiptEnd::Applied).count(), 1, "the inner act was applied once");
}

/// The second reading of need G1, its first heavy finding: a fill runs at the JUDGED place of the outer act. A verb
/// that reads its place from its input is judged there; the request names another place, and the filler's entry
/// is judged and receipted at the place the outer act was judged at, never at the raw place of the request.
#[test]
fn g1_a_fill_runs_at_the_judged_place_of_the_outer_act_and_not_at_the_requests_raw_place() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let call = CallId::of(&[b"at the input's place"]);
    let args = postcard::to_allocvec(&("alpha".to_string(), "where".to_string())).expect("a test value encodes");
    let input = ActInput { place: Some(home()), args, ..ActInput::default() }.encode();
    let presented = gate.present_signing_key(call, at(2_000)).expect("this machine keeps the key that signs for the Owner");
    let raw = Place::whole_world(Id::of(Purpose::new("test.gate.fill"), &[b"another world"]));
    let answer = gate.call(crate::types::CallReq { call, verb: DESCRIBE_AT_INPUT, input, presented, for_whom: None, place: raw }, at(2_000));
    assert_eq!(said(answer), answer_of("alpha.describe", "where", 0, 0));
    let fills = receipts_of(&gate, &of("alpha", "describe"));
    assert_eq!(fills.iter().map(|r| r.place).collect::<Vec<_>>(), [home()], "the filler's act is at the judged place of the outer act");
}

/// The second reading of need G1, its fifth heavy finding: a held fill passes the door of a fresh port call again
/// before it resumes. A second person's send through the port is held at the filler's entry; the pack that offers
/// the port (and whose verb declared the line) is then switched off; the Owner's go comes after. The entry does
/// not run: the route it was reached by is no longer open.
#[test]
fn g1_a_held_fill_does_not_resume_after_the_pack_that_offers_its_port_is_switched_off() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let entry = of("alpha", "post");
    let (second, device, key) = second_person_whose_send_asks(&mut gate);
    give(&mut gate, second, "the second person may post", &[&SEND_POST], 1_500);
    let args = postcard::to_allocvec(&("alpha".to_string(), "to the square".to_string())).expect("a test value encodes");
    let CallAnswer::Held { receipt: outer, .. } = crate::g1::call_signed_at(&mut gate, &device, &key, "a post", &SEND_POST, ActInput { args, ..ActInput::default() }, home(), at(2_000)) else { panic!("the outer act is kept waiting") };
    let held: Vec<Receipt> = receipts_of(&gate, &entry).into_iter().filter(|r| r.outer == Some(outer.call)).collect();
    let inner = held[0].call;

    done(call(&mut gate, "board off", "pack.switch_off", &BOARD, vault_place(), at(2_050)));
    gate.tick(at(2_060), TickBudget::default());
    let (row, _) = crate::call::read_held(&gate.store.snapshot(), &judge::held_of(inner)).expect("the filler's held act is still a row: its own pack is on");
    let go = crate::core_body::part_b::checkin::AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
    done(call(&mut gate, "go", "checkin.answer", &go, vault_place(), at(2_100)));
    gate.tick(at(2_200), TickBudget::default());

    assert_eq!(marks(&gate, "alpha"), 0, "the entry did not run after its route closed");
    let ends: Vec<ReceiptEnd> = receipts_of(&gate, &entry).into_iter().map(|r| r.end).collect();
    assert!(!ends.contains(&ReceiptEnd::Applied), "the held fill was not applied: {ends:?}");
    assert!(crate::call::read_held(&gate.store.snapshot(), &judge::held_of(inner)).is_none(), "the held fill ended with a word, it does not wait for ever");
}

/// The second reading of need G1, its third heavy finding: the readers of the OUTER act's audience narrow the
/// filler's view too. The Owner keeps a record that a second person, who holds no Grant at the place, may not
/// see. A filler's read entry counts the records its view shows. Asked by the Owner for himself it counts the
/// record; asked inside an act that shows its answer to the second person it counts none, so the answer that
/// person is shown holds nothing of a row he may not see.
#[test]
fn g1_the_outer_acts_audience_narrows_the_fillers_view() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let (second, _, _) = crate::g1::second_person(&mut gate);
    let record = crate::core_body::part_a::memory::PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "for the Owner".into(), fields: Default::default(), source: core_rows::memory::Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"record 1".to_vec() };
    done(call(&mut gate, "a record", "memory.put_record", &record, home(), at(1_500)));

    assert_eq!(said(ask(&mut gate, "for the caller alone", &SEND_DESCRIBE, "alpha", "count the records", 2_000)), "1 records", "the filler's view shows the record to an act shown to its caller alone");
    let args = postcard::to_allocvec(&("alpha".to_string(), "count the records".to_string())).expect("a test value encodes");
    let frame = ActInput { audience: vec![core_pack_api::Audience::Person(second.0)], args, ..ActInput::default() };
    assert_eq!(said(call_framed(&mut gate, "shown to the second person", &SHOW, frame, home(), at(2_100))), "0 records", "the outer audience narrows the filler's view");
}

/// A second person who may read the record the Owner wrote and whose send asks, his device and key, and a contact
/// who was given no scope: an answer shown to that contact is made from no record.
fn a_reader_whose_send_asks_and_a_contact(gate: &mut Gate) -> (Keystore, core_secret::KeyHandle, core_pack_api::Audience) {
    let (second, device, key) = second_person_whose_send_asks(gate);
    give(gate, second, "the second person may show and read", &[&SHOW_ENCODE, &SHOW_POST, &core_decls::grant::powers::READ], 1_500);
    let record = crate::core_body::part_a::memory::PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "for the two of us".into(), fields: Default::default(), source: core_rows::memory::Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"record 1".to_vec() };
    done(call(gate, "a record", "memory.put_record", &record, home(), at(1_550)));
    (device, key, core_pack_api::Audience::Contact(Id::of(Purpose::new("test.gate.fill"), &[b"a contact with no scope"])))
}

/// One call by the second person of a verb of `board` that shows its answer to `audience`, with `alpha` as filler.
fn show(gate: &mut Gate, by: &(Keystore, core_secret::KeyHandle, core_pack_api::Audience), verb: &Name, audience: Vec<core_pack_api::Audience>, text: &str, ms: u64) -> CallAnswer {
    let args = postcard::to_allocvec(&("alpha".to_string(), text.to_string())).expect("a test value encodes");
    crate::g1::call_signed_at(gate, &by.0, &by.1, &format!("{verb} {text} at {ms}"), verb, ActInput { audience, args, ..ActInput::default() }, home(), at(ms))
}

/// The kept answer of the applied act `call`, as text.
fn kept_answer(gate: &Gate, call: &CallId) -> String {
    let kept = crate::commit::find_call(&gate.store.snapshot(), call).and_then(|kept| kept.answer).expect("the act was applied and keeps its answer");
    String::from_utf8(kept).expect("the filler's answer is text")
}

/// The outer audience travels with a fill across a hold (the open line `cw2-g1p2-L1` of the mend of need G1, its
/// first case). A person's act is shown to a contact; its filler's send is held. The condition changed with the
/// packs' need SUM-HELD-ORPHAN (an inner held act ends with its outer act): a held fill that NO act waits on does
/// not stand any more, so the calling body that does not wait leaves no held fill and no ask; the fill that
/// resumes is the one its calling act WAITS on, and after the Owner's go its view is still narrowed by the
/// contact: the people and contacts of the outer audience are kept in the fill's origin.
#[test]
fn g1_a_held_fill_no_act_waits_on_is_still_narrowed_by_the_outer_audience_when_it_resumes() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let by = a_reader_whose_send_asks_and_a_contact(&mut gate);
    assert_eq!(said(show(&mut gate, &by, &SHOW_ENCODE, Vec::new(), "count the records", 2_000)), "1 records", "shown to its caller alone, the filler's answer is made from the record");
    assert_eq!(said(show(&mut gate, &by, &SHOW_ENCODE, vec![by.2], "count the records", 2_050)), "0 records", "shown to the contact, it is made from none");

    let not_waiting = refused(show(&mut gate, &by, &SHOW_POST, vec![by.2], "do not wait, count the records", 2_100));
    assert_eq!(not_waiting.word, Name::new("board.would_not_wait"));
    let alone = receipts_of(&gate, &of("alpha", "post")).into_iter().find(|r| r.end == ReceiptEnd::Held).expect("the filler's send was held").call;
    assert!(crate::call::read_held(&gate.store.snapshot(), &judge::held_of(alone)).is_none(), "the held fill ended with the act that did not wait on it");
    assert!(receipts_of(&gate, &of("alpha", "post")).into_iter().any(|r| r.call == alone && r.end == ReceiptEnd::Dropped && r.word == Some(crate::words::OUTER_ACT_ENDED)), "dropped with the word of an outer act that ended");

    let CallAnswer::Held { .. } = show(&mut gate, &by, &SHOW_POST, vec![by.2], "count the records", 2_150) else { panic!("the calling act waits on its held filler") };
    let inner = receipts_of(&gate, &of("alpha", "post")).into_iter().find(|r| r.end == ReceiptEnd::Held && r.call != alone).expect("the filler's send is held").call;
    go_and_tick(&mut gate, inner, 2_200);
    assert_eq!(kept_answer(&gate, &inner), "0 records", "the fill that resumed was narrowed by the outer audience");
}

/// The second case of `cw2-g1p2-L1`: a middle fill that waited on an inner act of its own and is run again. A
/// person's act is shown to a contact; its filler's entry asks a send of its own through the port, which is held,
/// and waits on it. After the go the middle fill's body runs again, and its view is narrowed as at its first run.
#[test]
fn g1_a_middle_fill_that_is_run_again_is_still_narrowed_by_the_outer_audience() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let by = a_reader_whose_send_asks_and_a_contact(&mut gate);
    // The condition changed with the packs' need MR-5: the outer act is kept waiting on the middle fill (a wait two
    // deep); it was refused before, and the middle fill and the send stood on with nobody waiting.
    let CallAnswer::Held { .. } = show(&mut gate, &by, &SHOW_ENCODE, vec![by.2], "count after a held post", 2_100) else { panic!("the outer act waits on the middle fill") };
    let middle = receipts_of(&gate, &of("alpha", "encode")).into_iter().find(|r| r.end == ReceiptEnd::Held).expect("the middle fill waits on its inner act").call;
    let inner = receipts_of(&gate, &of("alpha", "post")).into_iter().find(|r| r.end == ReceiptEnd::Held).expect("the inner send is held").call;
    assert!(crate::call::read_waiting(&gate.store.snapshot(), &judge::held_of(inner)).is_some_and(|(row, _)| row.call == middle), "the middle fill waits on the inner send");

    go_and_tick(&mut gate, inner, 2_200);
    quiet_tick(&mut gate, 2_400);
    assert_eq!(kept_answer(&gate, &middle), "0 records", "the middle fill that ran again was narrowed by the outer audience");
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
    let record = crate::core_body::part_a::memory::PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "for the two of us".into(), fields: Default::default(), source: core_rows::memory::Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"record 1".to_vec() };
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

/// Need MR-8: `fill_outcome` hands nothing `call_port` would withhold on a run again. A fill whose entry was served a
/// row is answered only after the caller is judged again and the view proves every row. Need MR-9 turned the
/// condition: that view is now made for the fill's own request (the read hands no request: an empty frame), so the
/// kept answer is handed by `fill_outcome` itself, judged as `call_port` judges it, and nothing runs a second time.
#[test]
fn a_fill_outcome_made_from_a_row_the_fill_was_served_is_told_as_withheld() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    // The filler holds one mark already, so that its entry is served a row of its own when it runs.
    done(ask(&mut gate, "a mark first", &SEND, "alpha", "earlier", 1_460));
    refused(ask(&mut gate, "read the fill", &SEND, "alpha", "outcome first", 2_000));
    assert_eq!(marks(&gate, "alpha"), 2, "the fill was done in the first run");
    let again = said(ask(&mut gate, "read the fill", &SEND, "alpha", "outcome first", 2_200));
    assert_eq!(again, "alpha.encode was handed \"outcome first\", sees 0 rows of the caller and read 1 marks of its own", "the kept answer of the fill's own request");
    assert_eq!(marks(&gate, "alpha"), 2, "the read ran no fill again");
}

/// The outer audience narrows a nested VERB call as it narrows a fill (a `FOUND` line of the mend of need G1): a
/// verb shown to a contact calls a verb of its own pack, which counts the records its view gives. Shown to its
/// caller alone the inner verb is given the record; shown to the contact it is given none.
#[test]
fn g1_the_outer_acts_audience_narrows_the_view_of_a_verb_its_body_calls() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let record = crate::core_body::part_a::memory::PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "for the Owner".into(), fields: Default::default(), source: core_rows::memory::Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"record 1".to_vec() };
    done(call(&mut gate, "a record", "memory.put_record", &record, home(), at(1_500)));
    let contact = core_pack_api::Audience::Contact(Id::of(Purpose::new("test.gate.fill"), &[b"a contact with no scope"]));
    let shown = |gate: &mut Gate, name: &str, audience: Vec<core_pack_api::Audience>, ms: u64| {
        let args = postcard::to_allocvec(&(String::new(), String::new())).expect("a test value encodes");
        said(call_framed(gate, name, &SHOW_COUNT, ActInput { audience, args, ..ActInput::default() }, home(), at(ms)))
    };
    assert_eq!(shown(&mut gate, "to its caller alone", Vec::new(), 2_000), "1 records");
    assert_eq!(shown(&mut gate, "to a contact", vec![contact], 2_100), "0 records", "the inner verb's view was not narrowed by the outer audience");
}

/// The second reading of the mend of need G1, a LOW line: the caller is told that its filler changed only when
/// the fill's own slot was bound to another filler or request. A refusal of that word that comes up from the
/// filler's own body (an onward call of its own) is handed on as it is.
#[test]
fn g1_a_refusal_from_the_fillers_own_body_is_not_told_as_a_changed_fill() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let from_the_body = refused(ask(&mut gate, "further in", &SEND, "alpha", "a reused id further in", 2_000));
    assert_eq!(from_the_body.word, crate::words::CALL_ID_REUSED, "{from_the_body}");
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
    let carrying = Origin::Nested { outer, chain: Vec::new(), fills: None, in_fill: 3, audience: audience.clone(), bound: Vec::new(), read: Vec::new(), carried: None };
    let stored = postcard::to_allocvec(&FrozenOrigin::freeze(&carrying)).expect("the frozen origin encodes");
    let thawed = postcard::from_bytes::<FrozenOrigin>(&stored).expect("and reads").thaw();
    assert!(matches!(&thawed, Origin::Nested { outer: o, fills: None, in_fill: 3, audience: a, .. } if *o == outer && *a == audience), "{thawed:?}");
    let plain = Origin::Nested { outer, chain: Vec::new(), fills: None, in_fill: 0, audience: Vec::new(), bound: Vec::new(), read: Vec::new(), carried: None };
    assert_eq!(FrozenOrigin::freeze(&plain), FrozenOrigin::Nested { outer, chain: Vec::new() }, "nothing carried: the case that stood before");
}

/// The limits of the first caller travel with a fill across a hold. A second person's send through the port is held
/// at the filler's entry; the Owner then takes back the Grant that person called under, and says go to the ask. The
/// held fill is judged again with the act that waits on it: that act no longer stands, so the entry does not run.
#[test]
fn g1_a_held_fill_does_not_resume_after_a_grant_on_the_way_was_taken_back() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let entry = of("alpha", "post");
    let (second, device, key) = second_person_whose_send_asks(&mut gate);
    give(&mut gate, second, "the second person may post", &[&SEND_POST], 1_500);
    let args = postcard::to_allocvec(&("alpha".to_string(), "to the square".to_string())).expect("a test value encodes");
    let CallAnswer::Held { receipt: outer, .. } = crate::g1::call_signed_at(&mut gate, &device, &key, "a post", &SEND_POST, ActInput { args, ..ActInput::default() }, home(), at(2_000)) else { panic!("the outer act is kept waiting") };
    let held: Vec<Receipt> = receipts_of(&gate, &entry).into_iter().filter(|r| r.outer == Some(outer.call)).collect();
    let inner = held[0].call;

    let shown: crate::core_body::part_b::grant::Shown = postcard::from_bytes(&done(call(&mut gate, "show", "grant.show", &(), vault_place(), at(2_040))).0).expect("Grant's own list");
    let person = core_decls::grant::Holder::person(second);
    for (grant, _) in shown.grants.into_iter().filter(|(g, state)| g.holder == person && *state == core_grant::GrantState::Standing) {
        done(call(&mut gate, &format!("take back {:?}", grant.id), "grant.take_back", &core_grant::fold::TakeBack { grant: grant.id }, vault_place(), at(2_050)));
    }
    let (row, _) = crate::call::read_held(&gate.store.snapshot(), &judge::held_of(inner)).expect("the filler's held act is still a row");
    let go = crate::core_body::part_b::checkin::AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
    done(call(&mut gate, "go", "checkin.answer", &go, vault_place(), at(2_100)));
    gate.tick(at(2_200), TickBudget::default());

    assert_eq!(marks(&gate, "alpha"), 0, "the entry did not run for a caller whose Grant was taken back");
    let ends: Vec<ReceiptEnd> = receipts_of(&gate, &entry).into_iter().map(|r| r.end).collect();
    assert!(!ends.contains(&ReceiptEnd::Applied), "the held fill was not applied: {ends:?}");
}

/// The second reading of need G1, its fourth heavy finding: an outer act's kept answer remembers what its INNER
/// act read. The outer body hands on its filler's answer, which was made from a row of the filler's; the outer
/// body itself read nothing. While that row is there a repeat of the call gives the first answer; after the row
/// is gone the repeat gives no bytes of it. The same for a nested verb call: the inner verb read a note, the note
/// is deleted, and the repeat of the outer call does not give the old answer.
#[test]
fn g1_a_repeat_after_a_row_the_inner_act_read_is_gone_does_not_give_the_old_answer() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    done(ask(&mut gate, "a mark first", &SEND, "alpha", "earlier", 2_000));
    let first = said(ask(&mut gate, "made from a mark", &SEND, "alpha", "second", 2_100));
    assert_eq!(first, answer_of("alpha.encode", "second", 0, 1), "the filler's answer was made from a mark of its own");
    assert_eq!(said(ask(&mut gate, "made from a mark", &SEND, "alpha", "second", 2_200)), first, "the row is there: the first answer again");
    done(call_framed(&mut gate, "the marks go", &of("alpha", "stamp"), ActInput { args: b"forget the marks".to_vec(), ..ActInput::default() }, home(), at(2_300)));
    assert_eq!(marks(&gate, "alpha"), 0);
    assert_eq!(said(ask(&mut gate, "made from a mark", &SEND, "alpha", "second", 2_400)), "", "the row the filler read is gone: the kept answer is withheld");

    // A nested verb call: `board.relay` hands on what `board.press` answered, which read the note `earlier`.
    let relayed = said(ask(&mut gate, "a relay", &RELAY, "", "the bell", 3_000));
    assert_eq!(relayed, "board.press was handed \"the bell\" and read 2 notes of its own");
    assert_eq!(said(ask(&mut gate, "a relay", &RELAY, "", "the bell", 3_100)), relayed, "the notes are there: the first answer again");
    done(ask(&mut gate, "a note goes", &FORGET, "", "earlier", 3_200));
    assert_eq!(said(ask(&mut gate, "a relay", &RELAY, "", "the bell", 3_300)), "", "a note the inner verb read is gone: the kept answer is withheld");
}

/// The second reading of need G1, a medium finding: a fill has a stable slot, bound to the first filler and request
/// that landed in it. An outer act whose body refuses AFTER its filler answered is called again WITH THE SAME
/// REQUEST, and this time its body names the other filler (a note of its own changed between the two tries; a
/// retry with another request is another act, whose fills are its own). The same logical fill is not done a second
/// time by another pack: the changed binding is refused with a word, and the first filler, named again, is found done.
#[test]
fn g1_a_fill_whose_filler_changed_on_a_retry_of_the_outer_act_is_refused_and_not_done_twice() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha", "beta"]);
    let name_the_filler = |gate: &mut Gate, from: &str, to: &str, ms: u64| {
        if !from.is_empty() {
            done(ask(gate, &format!("forget {from} {ms}"), &FORGET, "", &format!("pressed filler {from}"), ms));
        }
        done(ask(gate, &format!("press {to} {ms}"), &PRESS, "", &format!("filler {to}"), ms + 1));
    };
    name_the_filler(&mut gate, "", "alpha", 1_900);
    let first = refused(ask(&mut gate, "a retried act", &SEND, "as pressed", "then refuse", 2_000));
    assert_eq!((first.word.clone(), marks(&gate, "alpha"), marks(&gate, "beta")), (Name::new("board.refused_after_the_answer"), 1, 0), "the fill landed and the outer act ended refused");

    name_the_filler(&mut gate, "alpha", "beta", 2_050);
    let changed = refused(ask(&mut gate, "a retried act", &SEND, "as pressed", "then refuse", 2_100));
    assert_eq!(changed.word, super::words::FILL_CHANGED, "{changed}");
    assert_eq!((marks(&gate, "alpha"), marks(&gate, "beta")), (1, 0), "the other filler did not do the same fill a second time");

    name_the_filler(&mut gate, "beta", "alpha", 2_150);
    let again = refused(ask(&mut gate, "a retried act", &SEND, "as pressed", "then refuse", 2_200));
    assert_eq!((again.word, again.why, marks(&gate, "alpha")), (first.word, first.why, 1), "the first filler, named again, is found done with its first answer");
}

/// The second reading of need G1, a medium finding: the bound on calls inside calls holds across holds. A filler's
/// send calls the port it fills and names itself, and every such fill is held for its own ask. The condition
/// changed with the packs' need SUM-HELD-ORPHAN: a go lets one fill run, which opens the next and cannot wait on
/// it (it was itself held and an act waits on it); it ends refused, and the fill it opened ENDS WITH IT. So the
/// chain ends at the first go, well inside the bound: no held fill and no ask is left, however often someone
/// says go, and nothing is applied.
#[test]
fn g1_a_self_fill_that_is_held_at_each_hop_ends_at_the_bound_on_calls_inside_calls() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let entry = of("alpha", "post");
    let (second, device, key) = second_person_whose_send_asks(&mut gate);
    give(&mut gate, second, "the second person may post", &[&SEND_POST], 1_500);
    let args = postcard::to_allocvec(&("alpha".to_string(), "loop held".to_string())).expect("a test value encodes");
    let CallAnswer::Held { .. } = crate::g1::call_signed_at(&mut gate, &device, &key, "a loop of holds", &SEND_POST, ActInput { args, ..ActInput::default() }, home(), at(2_000)) else { panic!("the outer act is kept waiting") };

    let mut answered = std::collections::BTreeSet::new();
    for hop in 0..(2 * super::nested::MAX_NESTED as u64) {
        // The one held fill nobody answered yet, if the last go opened one.
        // Ruling R2: an act that WAITS has a "held" receipt too and no held row; a go is said to a held fill alone.
        let waiting: Vec<CallId> = receipts_of(&gate, &entry).into_iter().filter(|r| r.end == ReceiptEnd::Held).map(|r| r.call).filter(|call| !answered.contains(call) && crate::call::read_held(&gate.store.snapshot(), &judge::held_of(*call)).is_some()).collect();
        let Some(next) = waiting.first().copied() else { break };
        answered.insert(next);
        // A fill whose outer act ended is no row any more: it was dropped with that act, and nobody can say go to it.
        let Some((row, _)) = crate::call::read_held(&gate.store.snapshot(), &judge::held_of(next)) else { break };
        let go = crate::core_body::part_b::checkin::AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
        done(call(&mut gate, &format!("go {hop}"), "checkin.answer", &go, vault_place(), at(3_000 + hop * 100)));
        gate.tick(at(3_050 + hop * 100), TickBudget::default());
    }
    assert!(answered.len() <= super::nested::MAX_NESTED as usize, "the chain ends inside the bound: {}", answered.len());
    assert!(gate.store.snapshot().scan(&crate::kinds::TABLE_HELD, &[]).is_empty(), "no held fill is left for a go");
    assert_eq!(marks(&gate, "alpha"), 0, "no fill of the loop was applied");
}

/// The second reading of the mend of need G1, a MED line: the bound holds with a VERB between two fills. A
/// filler's send asks a verb of its own pack, which calls the port its pack fills; every such fill is held for its
/// own ask. The condition changed with the packs' need SUM-HELD-ORPHAN, as in the test above: the fill that a go
/// lets run ends refused and the acts it opened end with it, so the chain ends inside the bound and leaves no
/// held fill, however often someone says go.
#[test]
fn g1_a_fill_reached_again_through_a_verb_of_the_fillers_pack_ends_at_the_bound() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha", "beta"]);
    let entry = of("beta", "post");
    let (second, device, key) = second_person_whose_send_asks(&mut gate);
    give(&mut gate, second, "the second person may post and stamp", &[&SEND_POST, &of("beta", "stamp")], 1_500);
    let args = postcard::to_allocvec(&("beta".to_string(), "loop held by a verb".to_string())).expect("a test value encodes");
    let CallAnswer::Held { .. } = crate::g1::call_signed_at(&mut gate, &device, &key, "a loop through a verb", &SEND_POST, ActInput { args, ..ActInput::default() }, home(), at(2_000)) else { panic!("the outer act is kept waiting") };

    let mut answered = std::collections::BTreeSet::new();
    for hop in 0..(3 * super::nested::MAX_NESTED as u64) {
        // Ruling R2: an act that WAITS has a "held" receipt too and no held row; a go is said to a held fill alone.
        let waiting: Vec<CallId> = receipts_of(&gate, &entry).into_iter().filter(|r| r.end == ReceiptEnd::Held).map(|r| r.call).filter(|call| !answered.contains(call) && crate::call::read_held(&gate.store.snapshot(), &judge::held_of(*call)).is_some()).collect();
        let Some(next) = waiting.first().copied() else { break };
        answered.insert(next);
        // A fill whose outer act ended is no row any more: it was dropped with that act, and nobody can say go to it.
        let Some((row, _)) = crate::call::read_held(&gate.store.snapshot(), &judge::held_of(next)) else { break };
        let go = crate::core_body::part_b::checkin::AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
        done(call(&mut gate, &format!("go {hop}"), "checkin.answer", &go, vault_place(), at(3_000 + hop * 100)));
        gate.tick(at(3_050 + hop * 100), TickBudget::default());
    }
    assert!(answered.len() <= super::nested::MAX_NESTED as usize, "the chain ends inside the bound: {}", answered.len());
    assert!(gate.store.snapshot().scan(&crate::kinds::TABLE_HELD, &[]).is_empty(), "no held fill is left for a go");
}

/// The second reading of need G1, its second heavy finding, the door of the place: the limits of a pack on the way
/// travel with the fill. The Owner takes back the Grant the calling pack came with and gives it the same powers at
/// ONE place. At that place its port call is filled. At another place the Owner may call the pack's verb, and the
/// filler holds its entry's power there, but the calling pack's Grant does not reach it: the filler does not act.
#[test]
fn g1_a_calling_pack_limited_to_one_place_cannot_have_a_filler_act_at_another() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let pack = judge::pack_holder(&BOARD);
    let shown: crate::core_body::part_b::grant::Shown = postcard::from_bytes(&done(call(&mut gate, "show", "grant.show", &(), vault_place(), at(1_200))).0).expect("Grant's own list");
    for (grant, _) in shown.grants.into_iter().filter(|(g, state)| g.holder == pack && *state == core_grant::GrantState::Standing) {
        done(call(&mut gate, &format!("take back {:?}", grant.id), "grant.take_back", &core_grant::fold::TakeBack { grant: grant.id }, vault_place(), at(1_250)));
    }
    let give = core_grant::fold::Give { holder: pack, role: None, powers: board().grant_asked.powers, reach: core_grant::Reach::At(home()), kind: core_grant::GrantKind::Ordinary, line_maxima: Default::default(), widens: None };
    done(call(&mut gate, "the calling pack at one place", "grant.give", &give, vault_place(), at(1_300)));

    assert_eq!(said(ask(&mut gate, "at its place", &SEND, "alpha", "at its place", 2_000)), answer_of("alpha.encode", "at its place", 0, 0));
    let elsewhere = Place::whole_world(Id::of(Purpose::new("test.gate.fill"), &[b"another world"]));
    let not_there = refused(call(&mut gate, "at another place", SEND.as_str(), &("alpha".to_string(), "at another place".to_string()), elsewhere, at(2_100)));
    assert_eq!(not_there.word, core_grant::words::MISSING_POWER, "{not_there}");
    assert_eq!(marks(&gate, "alpha"), 1, "the filler did not act at the place the calling pack's Grant does not reach");
}

/// A held fill that NO act waits on: the calling body did not wait on its held filler and ended refused. The
/// condition changed with the packs' need SUM-HELD-ORPHAN: such a fill is not held on its own any more, it ends
/// with its outer act and its ask is withdrawn, so there is nothing for the Owner to say go to, before or after a
/// Grant on the way is taken back: it does not run.
#[test]
fn g1_a_held_fill_no_act_waits_on_does_not_resume_after_a_grant_on_the_way_was_taken_back() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let entry = of("alpha", "post");
    let (second, device, key) = second_person_whose_send_asks(&mut gate);
    give(&mut gate, second, "the second person may post", &[&SEND_POST], 1_500);
    let args = postcard::to_allocvec(&("alpha".to_string(), "do not wait for it".to_string())).expect("a test value encodes");
    let not_waiting = refused(crate::g1::call_signed_at(&mut gate, &device, &key, "a post", &SEND_POST, ActInput { args, ..ActInput::default() }, home(), at(2_000)));
    assert_eq!(not_waiting.word, Name::new("board.would_not_wait"));
    let held: Vec<Receipt> = receipts_of(&gate, &entry).into_iter().filter(|r| r.end == ReceiptEnd::Held).collect();
    let inner = held[0].call;
    assert!(crate::call::read_waiting(&gate.store.snapshot(), &judge::held_of(inner)).is_none(), "no act waits on the held fill");

    let shown: crate::core_body::part_b::grant::Shown = postcard::from_bytes(&done(call(&mut gate, "show", "grant.show", &(), vault_place(), at(2_040))).0).expect("Grant's own list");
    let person = core_decls::grant::Holder::person(second);
    for (grant, _) in shown.grants.into_iter().filter(|(g, state)| g.holder == person && *state == core_grant::GrantState::Standing) {
        done(call(&mut gate, &format!("take back {:?}", grant.id), "grant.take_back", &core_grant::fold::TakeBack { grant: grant.id }, vault_place(), at(2_050)));
    }
    assert!(crate::call::read_held(&gate.store.snapshot(), &judge::held_of(inner)).is_none(), "the filler's held act ended with the act that did not wait on it");
    assert!(receipts_of(&gate, &entry).into_iter().any(|r| r.call == inner && r.end == ReceiptEnd::Dropped && r.word == Some(crate::words::OUTER_ACT_ENDED)), "dropped with the word of an outer act that ended");
    gate.tick(at(2_200), TickBudget::default());

    assert_eq!(marks(&gate, "alpha"), 0, "the entry did not run for a caller whose Grant was taken back");
    let ends: Vec<ReceiptEnd> = receipts_of(&gate, &entry).into_iter().map(|r| r.end).collect();
    assert!(!ends.contains(&ReceiptEnd::Applied), "the held fill was not applied: {ends:?}");
}
