//! A complete invalid reply fails. Only a lost reply allows retrying the named call.

use host_door_client::answers::{RawAnswer, raw_call};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixListener;

#[test]
fn complete_but_invalid_is_not_a_lost_reply() {
    let of =
        |body: &str| format!("  {{ \"id\" : 1, {body}, \"jsonrpc\":\"2.0\" }} \r\n").into_bytes();
    let bodies = [
        r#""result":{"answer":"done","receipt":{},"output_raw":"0x"}"#,
        r#""result":{"answer":"done","receipt":{},"output_raw":"a"}"#,
        r#""result":{"answer":"done","receipt":{},"output":"ff"}"#,
        r#""result":{"answer":"done","output_raw":"ff"}"#,
        r#""result":{"answer":"held","receipt":{}}"#,
        r#""result":null,"error":{"code":1,"message":"no"}"#,
        r#""error":{"code":1.5,"message":"no"}"#,
        r#""error":{"code":1,"message":false}"#,
    ];
    let wrong_id =
        b"{\"jsonrpc\":\"2.0\",\"id\":\"1\",\"error\":{\"code\":1,\"message\":\"no\"}}\n".to_vec();
    let lines =
        bodies
            .map(of)
            .into_iter()
            .chain([wrong_id, b"not JSON\n".to_vec(), b"\xff\n".to_vec()]);
    let good = of(r#""result":{"answer":"done","receipt":{},"output_raw":"ff"}"#);
    // The parameters are sent as they were written, on one line.
    let params = "{\"call\":\"a\\u0020name\",\r\n\"args\":{\"z\":1e2}}";
    let sent = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"call\",\"params\":{\"call\":\"a\\u0020name\",  \"args\":{\"z\":1e2}}}\n";
    let machine = proofs_host::Machine::new();
    let door = machine.folder().join("door");
    let listener = UnixListener::bind(&door).unwrap();
    let answer = |line: &[u8]| {
        std::thread::scope(|scope| {
            let client = scope.spawn(|| raw_call(&door, params));
            let mut stream = listener.accept().unwrap().0;
            let mut request = String::new();
            BufReader::new(&stream).read_line(&mut request).unwrap();
            assert_eq!(request, sent);
            stream.write_all(line).unwrap();
            if !line.ends_with(b"\n") {
                stream.shutdown(Shutdown::Write).unwrap();
            }
            client.join().unwrap()
        })
    };
    for line in lines {
        let result = answer(&line);
        assert!(
            matches!(&result, Err(error) if error.kind() == ErrorKind::InvalidData),
            "{line:?} yielded {result:?}"
        );
    }
    let RawAnswer::Reached { line, output } = answer(&good).unwrap() else {
        panic!("complete answer lost")
    };
    assert_eq!(line, good);
    assert_eq!(output, Some(vec![0xff]));
    let incomplete = &good[..good.len() - 1];
    assert!(matches!(answer(incomplete).unwrap(), RawAnswer::NotReached{call} if call=="a name"));
}
