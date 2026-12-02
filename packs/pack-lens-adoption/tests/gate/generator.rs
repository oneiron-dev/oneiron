//! A test filler of `lensadopt.generator`: it writes a tree from the request it is handed (the intent, the kit and
//! the apps contract targeted, the read verbs it may name), and counts each call in a row of its own (so a test
//! sees whether it was called, and which filler). The intents name the cases of the gate's sentence 2.

use super::lens_files::{current, of_pair, tree, with_an_unknown_atom};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_lens_adoption::forms::{ActionDecl, GenerateRequest, Generated, ReadDecl, ReadRole};

pub const PACK: Name = Name::new("lensgen");
pub const OTHER_PACK: Name = Name::new("lensgen2");
/// A filler whose entry is an outbound send (as one that calls a model outside is): a member's call of it is held.
pub const SENDING_PACK: Name = Name::new("lensgen3");
pub const NOTES_ARCHIVE: Name = Name::new("notes.note.archive");
pub const NOTES_FIND: Name = Name::new("notes.note.find");
pub const TASKS_LIST: Name = Name::new("tasks.list");

fn under(pack: &Name, part: &str) -> Name {
    Name::parse(&format!("{pack}.{part}")).expect("a name")
}

/// The table a filler counts its calls in.
pub fn calls(pack: &Name) -> Name {
    under(pack, "calls")
}

/// A read of notes with a filter.
pub fn notes(filter: &str) -> ReadDecl {
    ReadDecl { handle: "notes".into(), role: ReadRole::EntitySet, verb: NOTES_FIND, args: filter.as_bytes().to_vec(), place_in_frame: false }
}

pub fn tasks() -> ReadDecl {
    ReadDecl { handle: "tasks".into(), role: ReadRole::Timeline, verb: TASKS_LIST, args: Vec::new(), place_in_frame: false }
}

/// The one action of the case "another action": a control that archives a note.
pub fn archive() -> ActionDecl {
    ActionDecl { command: "archive".into(), verb: NOTES_ARCHIVE, input: Vec::new() }
}

/// The tree and the reads for a request: the cases of the gate's sentence 2. The filler writes for the kit and the
/// contract it is handed ((0, 0), "not known yet": the installed lens's pair, as lens' wire states it) and names only
/// the read verbs it may name; the cases that break a rule say so.
pub fn generated_for(request: &GenerateRequest) -> Generated {
    let pair = if request.kit_version == 0 { current() } else { (request.kit_version, request.apps_contract_version) };
    let at = |leaf: &str, another_layout: bool| of_pair(&tree(leaf, another_layout), pair);
    let allowed = |reads: Vec<ReadDecl>| reads.into_iter().filter(|read| request.read_verbs.contains(&read.verb)).collect::<Vec<_>>();
    let (tree, reads) = match request.intent.as_str() {
        // An intent of a person's own words (the erase test's) gets the base view too.
        text if text == "the base view" || text.contains("lantern") => (at("a", false), allowed(vec![notes("a")])),
        "another action" => (at("a", false), allowed(vec![notes("a")])),
        "another layout" => (at("a", true), allowed(vec![notes("a")])),
        "a copy edit" => (at("other words", false), allowed(vec![notes("a")])),
        "one more read" => (at("a", false), allowed(vec![notes("a"), tasks()])),
        "another filter" => (at("a", false), allowed(vec![notes("b")])),
        "an unknown atom" => (with_an_unknown_atom(&at("a", false)), allowed(vec![notes("a")])),
        "a verb it may not name" => (at("a", false), vec![notes("a"), ReadDecl { verb: Name::new("mail.message.find"), ..tasks() }]),
        // A filler that writes for another pair than the one it was handed: not the installed lens's.
        "another apps contract" => (of_pair(&tree("a", false), (pair.0, pair.1 + 1)), allowed(vec![notes("a")])),
        "an older kit" => (of_pair(&tree("a", false), (pair.0 - 1, pair.1)), allowed(vec![notes("a")])),
        _ => (String::new(), Vec::new()),
    };
    let actions = if request.intent == "another action" { vec![archive()] } else { Vec::new() };
    Generated { tree, reads, actions }
}

pub fn declaration(pack: Name) -> Declaration {
    let (entry, calls, rows) = (under(&pack, "generate"), calls(&pack), under(&pack, "rows"));
    let mut d = Declaration::new(pack.clone(), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(calls.clone(), calls, Shape::Table)];
    d.effects = vec![EffectDecl { name: rows.clone(), guarded: false }];
    let (class, undo) = if pack == SENDING_PACK { (classes::OUTBOUND_SEND, Undo::OneWay) } else { (classes::REVERSIBLE_WORK, Undo::Unstated) };
    let verb = VerbDecl::write(entry.clone(), Name::new("lensadopt.form.generate_request"), Name::new("lensadopt.form.generated"), class, undo, &[rows]);
    d.verbs = vec![verb.filling(Name::new("lensadopt.generator"), Name::new("lensadopt.generator.generate"))];
    d.ports_filled = vec![Name::new("lensadopt.generator")];
    d.grant_asked.powers = [entry].into_iter().collect();
    d.words.error_words = vec![under(&pack, "unreadable")];
    d
}

pub struct Generator(Declaration);

pub fn body(pack: Name) -> Generator {
    Generator(declaration(pack))
}

impl CompiledBody for Generator {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(under(&self.0.name, "unreadable"), "the request does not read as the port's form");
        let request: GenerateRequest = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args).map_err(|_| unreadable())?;
        let table = calls(&self.0.name);
        let key = RowKey::new(table.clone(), b"count".to_vec());
        let before = view.get(&key);
        let count = before.as_ref().and_then(|row| row.read::<u64>()).unwrap_or(0) + 1;
        let expected = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let batch = Batch::new().expect(key.clone(), expected).put(Draft::of(key, table, cx.place, &count));
        Ok(Answer { output: postcard::to_allocvec(&generated_for(&request)).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
