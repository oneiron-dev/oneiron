use super::*;

#[test]
fn a_frame_with_no_deadline_is_byte_for_byte_the_frame_of_before() {
    let filled = ActInput {
        place: Some(world()),
        audience: vec![Audience::Person(id("reader"))],
        payer: Some(id("line")),
        amount: Some(42),
        args: b"args".to_vec(),
        recipients: vec![Recipient { role: RecipientRole::To, address: "dest@example.test".into() }],
        binds: vec![RowKey::new(n("notes.item"), b"k1".to_vec())],
        ..ActInput::default()
    };
    for mut frame in [ActInput::default(), filled] {
        let legacy = postcard::to_allocvec(&(
            frame.place, &frame.audience, frame.payer, frame.amount,
            &frame.args, &frame.recipients, &frame.binds,
        )).unwrap();
        assert_eq!(frame.encode(), legacy);
        assert_eq!(postcard::from_bytes::<ActInput>(&legacy).unwrap(), frame);
        for deadline in [0, 1, 5, u64::MAX] {
            frame.deadline_ms = Some(deadline);
            assert_eq!(postcard::from_bytes::<ActInput>(&frame.encode()).unwrap(), frame);
        }
    }
}
