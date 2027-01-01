use crate::outside::{HttpPort, Network, Resolver};
use core_base::register::{Name, Refusal};
use core_gate::effect::words::DESTINATION_REFUSED;
use core_pack_api::decls::{checkin::classes::REVERSIBLE_WORK, secret::RequestShape};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, FarAnswer,
    HookOutcome, HookPoint, Pin, PortCall, PortDecl, PortOperation, Reach, RequestFrame, Undo,
    VerbDecl, Version,
};
use core_rows::store::View;
use core_setting::{CompareRule, KeyDecl, Value};
use proofs_host::{Build, Route, Service, Vault, done, refused};
use std::sync::Arc;
use std::time::Duration;

const FETCH: Name = Name::new("pages.fetch");
const WIRE: Name = Name::new("pages.wire");
const FLOOR: Name = Name::new("pages.floor");
const SITE: &str = "pages.example";

struct Pages(Pin, u16);

impl CompiledBody for Pages {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let request = RequestFrame {
            method: "GET".into(),
            host: format!("{SITE}:{}", self.1),
            path: "/".into(),
            ..Default::default()
        };
        let get = PortCall::new(WIRE, FETCH).in_the_clear();
        let output = core.call_port(&get, &request.encode(), None).answered()?;
        Ok(Answer {
            output,
            ..Default::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!()
    }
}

#[test]
fn a_name_that_leads_into_the_floor_is_refused_until_the_owner_shortens_it() {
    let mut pages = Declaration::new(Name::new("pages"), Version::new(1, 0, 0));
    pages.body = BodyForm::Compiled;
    const VISIT: Name = Name::new("pages.visit");
    const PAGE: Name = Name::new("pages.page");
    let get = PortOperation::new(FETCH, Reach::ReadOutside, PAGE, PAGE);
    pages.ports_offered = vec![PortDecl::new(WIRE, PAGE, PAGE).with(get)];
    pages.verbs = vec![
        VerbDecl::write(FETCH, PAGE, PAGE, REVERSIBLE_WORK, Undo::OneWay, &[VISIT])
            .calling(WIRE, FETCH),
    ];
    pages.effects = vec![EffectDecl {
        name: VISIT,
        guarded: false,
    }];
    pages.grant_asked.powers.insert(FETCH);
    let floor = Value::List(vec![Value::Text("::1".into())]);
    pages.keys = vec![KeyDecl::new(
        FLOOR,
        floor.clone(),
        floor,
        CompareRule::SupersetIsStricter,
    )];
    pages.requests.shapes = vec![RequestShape::a_plain_read_of_any_host_under(&FLOOR)];

    // The first address is reachable. The second must veto the entire read before the first connect.
    let site = Service::start(vec![Route::new("GET", "/", |_| {
        proofs_host::Answer::new(200, "page")
    })]);
    let addresses = vec![site.address().ip(), "::1".parse().unwrap()];
    let network = Network {
        deadline: Duration::from_secs(5),
        largest_answer: 1024,
        resolver: Resolver::Fixed([(SITE.to_owned(), addresses)].into()),
        ..Network::reaching_nothing()
    };
    let build = Build::default()
        .with_pack(pages.clone(), Pages(pages.pin(), site.address().port()))
        .with_outside(WIRE, Arc::new(HttpPort::new(network)));
    let mut vault = Vault::open(build);
    vault.install(&pages);
    let fetch = |vault: &mut Vault| vault.owner_answer(FETCH, &(), core_vault::log::log_place());
    let refusal = refused(fetch(&mut vault));
    assert_eq!(refusal.word, DESTINATION_REFUSED);
    assert!(refusal.why.contains("leads into the floor pages.floor"));
    assert!(!refusal.why.contains("::1"));
    assert!(site.seen().is_empty());

    vault.put_setting(FLOOR, Value::List(vec![]));
    let (output, _) = done(fetch(&mut vault), &FETCH);
    assert_eq!(FarAnswer::read(&output).unwrap().body, b"page");
    assert_eq!(site.seen().len(), 1);
}
