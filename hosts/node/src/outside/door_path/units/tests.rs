use super::*;
use core_base::fingerprint::{Id, Purpose};

fn sender() -> MachineId {
    MachineId(Id::of(Purpose::new("test.peer"), &[b"sender"]))
}

#[test]
fn streamed_give_is_one_line_and_delivers_every_unit_in_order() {
    let messages = vec![vec![], vec![0, 255, 9], vec![0xab; 32_770]];
    let mut line = Vec::new();
    write(&mut line, sender(), &messages).unwrap();
    assert_eq!(line.last(), Some(&b'\n'));
    let request: Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(request["method"], "give");
    #[derive(serde::Deserialize)]
    struct Request<'a> {
        #[serde(borrow)]
        params: &'a RawValue,
    }
    let body = serde_json::from_slice::<Request>(&line).unwrap().params;
    let given = Given::default();
    assert_eq!(given.give_raw(Some(body)).unwrap(), json!({"taken": 3}));
    assert_eq!(
        given.take(),
        messages
            .into_iter()
            .map(|m| (sender(), m))
            .collect::<Vec<_>>()
    );
}

#[test]
fn escaped_hex_is_accepted_and_bad_batches_are_atomic() {
    let given = Given::default();
    let from = serde_json::to_string(&sender()).unwrap();
    let deliver = |units: &str| {
        let params =
            RawValue::from_string(format!(r#"{{"from":{from},"units":{units}}}"#)).unwrap();
        given.give_raw(Some(&params))
    };
    assert!(deliver(r#"["FF","xyz"]"#).is_err());
    assert!(given.take().is_empty());
    deliver(r#"["A\u0062"]"#).unwrap();
    assert_eq!(given.take(), vec![(sender(), vec![0xab])]);
}
