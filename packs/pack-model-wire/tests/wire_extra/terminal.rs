use pack_model_wire::forms::{Part, Role, StreamEvent, Terminal};

pub fn check_end(events: &[StreamEvent], parts: Vec<Part>, expected: Terminal) -> Terminal {
    let Some((StreamEvent::Done { message, terminal }, earlier)) = events.split_last() else {
        panic!("stream did not end in Done");
    };
    assert!(!earlier.iter().any(|e| matches!(e, StreamEvent::Done { .. })));
    assert_eq!(message.role, Role::Assistant);
    assert_eq!(message.parts, parts);
    assert_eq!(terminal, &expected);
    expected
}
