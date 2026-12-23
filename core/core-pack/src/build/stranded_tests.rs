//! Card T15's waits: a newcomer that offers a waited-for port without the operation the waiting verb calls is not
//! refused for it.
use super::{check_install, put_together};
use crate::declaration::{Declaration, PortCall, PortDecl, PortOperation, Reach, Version};
use crate::tests::{core, mail};
use core_base::register::Name;

fn calendar(operations: &[&'static str]) -> Declaration {
    let mut d = Declaration::new(Name::new("calendar"), Version::new(1, 0, 0));
    let mut port = PortDecl::new(Name::new("calendar.free"), Name::new("calendar.in"), Name::new("calendar.out"));
    let op = |name| {
        PortOperation::new(
            Name::new(name),
            Reach::Inside,
            Name::new("calendar.in"),
            Name::new("calendar.out"),
        )
    };
    port.operations = operations.iter().map(|o| op(*o)).collect();
    d.ports_offered = vec![port];
    d
}

#[test]
fn t15_a_newcomer_whose_port_lacks_the_operation_a_waiting_verb_calls_is_not_refused_for_it() {
    let mut caller = mail(Version::new(1, 0, 0));
    caller.verbs[2].ports = vec![PortCall::new(Name::new("calendar.free"), Name::new("calendar.free.busy"))];
    let tables = put_together(&core(), &[caller]).expect("a port of a pack not here waits");

    let without = calendar(&["calendar.free.slots"]);
    check_install(&tables, &without).expect("the newcomer is not refused for another pack's call");
}
