//! Card T15's waits: a newcomer that offers a waited-for port without the operation the waiting verb calls strands that
//! verb, and is not refused for it.
use super::{check_install, put_together};
use crate::declaration::{Declaration, PortCall, PortDecl, PortOperation, Reach, Version};
use crate::tests::{core, mail};
use core_base::register::Name;

fn n(s: &'static str) -> Name {
    Name::new(s)
}

fn calendar(operations: &[&'static str]) -> Declaration {
    let mut d = Declaration::new(n("calendar"), Version::new(1, 0, 0));
    let mut port = PortDecl::new(n("calendar.free"), n("calendar.in"), n("calendar.out"));
    let op = |name| PortOperation { name: n(name), reach: Reach::Inside, request: n("calendar.in"), answer: n("calendar.out"), look_up: false, safe_to_repeat: false };
    port.operations = operations.iter().map(|o| op(*o)).collect();
    d.ports_offered = vec![port];
    d
}

#[test]
fn t15_a_newcomer_whose_port_lacks_the_operation_a_waiting_verb_calls_strands_that_verb() {
    let mut caller = mail(Version::new(1, 0, 0));
    let verb = caller.verbs[2].name.clone();
    caller.verbs[2].ports = vec![PortCall { port: n("calendar.free"), operation: n("calendar.free.busy") }];
    let tables = put_together(&core(), &[caller]).expect("a port of a pack not here waits");

    let without = calendar(&["calendar.free.slots"]);
    check_install(&tables, &without).expect("the newcomer is not refused for another pack's call");
    let stranded = tables.stranded_by(&without);
    assert_eq!(stranded.iter().map(|u| (u.name.to_string(), u.by.clone())).collect::<Vec<_>>(), [("calendar.free".to_string(), verb)]);

    assert!(tables.stranded_by(&calendar(&["calendar.free.busy"])).is_empty(), "the operation it calls is offered: nothing strands");
}
