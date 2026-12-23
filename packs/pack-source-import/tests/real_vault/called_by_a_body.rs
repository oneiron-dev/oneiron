//! A verb of the import that another pack's body calls inside an Owner's act. The Owner STARTED that chain, but the
//! arguments are the other pack's: "the Owner decided this call" is no longer true, so what is a person's stays
//! theirs.

use crate::fixtures::{documents_of, home, installed_with, zip_of};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, KindDecl, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version};
use pack_source_import::forms::{Adapter, Attach, Counts, Format, Ran, Run, SourceStated, UploadPut, Uploaded};
use pack_source_import::{verbs, words};
use proofs_host::{decode, done};

const CALL: Name = Name::new("run-caller.call");
const UNREADABLE: Name = Name::new("run-caller.unreadable");

/// A test pack whose one verb calls `import.run` with the arguments its caller hands in, and answers the inner
/// call's output, or the word it was refused with.
struct RunCaller(Declaration);

fn run_caller() -> (Declaration, RunCaller) {
    let mut d = Declaration::new(Name::new("run-caller"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(Name::new("run-caller.none"), Name::new("run-caller.none"), Shape::Table)];
    d.effects = vec![EffectDecl { name: Name::new("run-caller.rows"), guarded: false }];
    d.verbs = vec![VerbDecl::write(CALL, Name::new("run-caller.args"), Name::new("run-caller.called"), Name::new("checkin.class.reversible_work"), Undo::Unstated, &[Name::new("run-caller.rows")])];
    d.grant_asked = GrantAsked { powers: [CALL, verbs::RUN].into_iter().collect() };
    d.words.error_words = vec![UNREADABLE];
    (d.clone(), RunCaller(d))
}

impl CompiledBody for RunCaller {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = |_| Refusal::new(UNREADABLE, "the call does not read");
        let args: Vec<u8> = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(unreadable)?.args).map_err(unreadable)?;
        let called: Result<Vec<u8>, String> = match core.call_verb(&verbs::RUN, &ActInput { args, ..ActInput::default() }.encode()) {
            InnerCall::Done(output) => Ok(output),
            InnerCall::Refused(refusal) => Err(refusal.word.as_str().to_owned()),
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => Ok(Vec::new()),
        };
        Ok(Answer { output: postcard::to_allocvec(&called).expect("plain data"), batch: Batch::new(), ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The Owner's exception is the Owner's own call. Another pack's body that calls the run inside an Owner's act,
/// with arguments it chose, cannot run a member's source with the member's file: it is refused as another
/// importer's, and nothing lands. The Owner's own call of the same run, through the door, runs it.
#[test]
fn another_packs_body_calling_the_run_inside_an_owners_act_cannot_run_a_members_source_and_the_owners_own_call_can() {
    let (declaration, body) = run_caller();
    let mut vault = installed_with(declaration, body);
    let member = vault.let_in("a member of the place", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[verbs::UPLOAD_PUT, verbs::SOURCE_ATTACH], core_grant::Reach::At(home()));
    vault.never_ask_for_reversible_work();
    let attach = Attach { adapter: Adapter::Shipped(Format::TextFolder), standing: false };
    let source = decode::<SourceStated>(&done(vault.call_signed(&member.key, verbs::SOURCE_ATTACH, &attach, home()), &verbs::SOURCE_ATTACH).0).source;
    let bytes = zip_of(&[("dunlin.txt", b"a dunlin on the mud")], &[]);
    let handed = decode::<Uploaded>(&done(vault.call_signed(&member.key, verbs::UPLOAD_PUT, &UploadPut { bytes }, home()), &verbs::UPLOAD_PUT).0).upload;
    let asked = postcard::to_allocvec(&Run { source, upload: Some(handed), file_stem: None, lose_unlanded: false }).expect("plain data");

    let called: Result<Vec<u8>, String> = vault.owner(CALL, &asked, home());
    assert_eq!(
        called,
        Err(core_grant::words::MISSING_POWER.as_str().to_owned()),
        "a body's call in the Owner's act is refused at the Gate without import.power.run"
    );

    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: Some(handed), file_stem: None, lose_unlanded: false }, home());
    assert_eq!(ran.counts, Counts { seen: 1, landed: 1, ..Counts::default() }, "the Owner's own call runs the member's source");
    assert_eq!(documents_of(&mut vault, ran.batch).len(), 1);
}
