//! The packs `trust` leans on, declared from their published names only (`egress`, `channels`, `persona`) and from
//! `briefs/talk.md` section 2 (`talk`, NAMES[talk]). Their bodies refuse every call but `egress.judge`, which answers a route to help.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape, View};
use pack_trusted_contact::forms::Verdict;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PlaceFrom, Undo, VerbDecl, Version};

const REFUSED: &str = "stand_in.refused";

pub struct Refusing(pub Declaration);

impl CompiledBody for Refusing {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, name: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        // `egress.judge` answers as egress-policy publishes it: a route to help, with no row (the caller named none).
        if name.as_str() == "egress.judge" {
            let verdict = Verdict { word: n("egress.route_to_help"), rule: Some("crisis".into()), deliver: false, matched: Vec::new(), not_judged: Vec::new(), help: None };
            return Ok(Answer { output: postcard::to_allocvec(&verdict).expect("plain data"), ..Answer::default() });
        }
        Err(Refusal::new(Name::parse(&format!("{}.{REFUSED}", self.0.name)).expect("a word"), format!("the stand-in does not answer {name}")))
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn pack(name: &str, verbs: Vec<VerbDecl>, kinds: Vec<KindDecl>) -> Declaration {
    let mut d = Declaration::new(Name::parse(name).expect("a name"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: Name::parse(&format!("{name}.rows")).expect("a name"), guarded: false }];
    d.words.error_words = vec![Name::parse(&format!("{name}.{REFUSED}")).expect("a word")];
    d.verbs = verbs;
    d.kinds = kinds;
    d
}

fn n(text: &str) -> Name {
    Name::parse(text).expect("a name")
}

fn write(name: &str, class: Name, undo: Undo, place: PlaceFrom) -> VerbDecl {
    let pack = name.split('.').next().expect("a pack");
    VerbDecl { place, ..VerbDecl::write(n(name), n(&format!("{pack}.form.in")), n(&format!("{pack}.form.out")), class, undo, &[n(&format!("{pack}.rows"))]) }
}

fn read(name: &str, place: PlaceFrom) -> VerbDecl {
    let pack = name.split('.').next().expect("a pack");
    VerbDecl { place, ..VerbDecl::read(n(name), n(&format!("{pack}.form.in")), n(&format!("{pack}.form.out"))) }
}

/// Every pack `trust` leans on, with its body.
pub fn packs() -> Vec<(Declaration, Refusing)> {
    let egress = pack(
        "egress",
        vec![write("egress.judge", REVERSIBLE_WORK, Undo::OneWay, PlaceFrom::Call), read("egress.help.read", PlaceFrom::Call)],
        vec![KindDecl::new(n("egress.help"), n("egress.help"), Shape::Table).read_by(ReaderRule::ReadersOfSources)],
    );
    let channels = pack("channels", vec![write("channels.send", OUTBOUND_SEND, Undo::OneWay, PlaceFrom::Input), read("channels.read", PlaceFrom::Call)], Vec::new());
    let persona = pack("persona", vec![read("persona.expression.get", PlaceFrom::Input)], Vec::new());
    // NAMES[talk]: the verb `talk.turn.post`, its power its own name.
    let post = write("talk.turn.post", REVERSIBLE_WORK, Undo::Unstated, PlaceFrom::Input);
    let talk = pack("talk", vec![post], Vec::new());
    [egress, channels, persona, talk].into_iter().map(|d| (d.clone(), Refusing(d))).collect()
}
