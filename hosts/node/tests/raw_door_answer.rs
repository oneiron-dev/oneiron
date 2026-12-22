//! A named call hands over the door's answer as it is, and tells a line that is no answer from a reply that was lost.

use host_door_client::answers::raw_call;
use std::io::{BufRead, BufReader, ErrorKind, Write};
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
    for (line, reads) in lines.map(|line| (line, false)).chain([(good, true)]) {
        let folder = tempfile::tempdir().unwrap();
        let door = folder.path().join("door");
        let listener = UnixListener::bind(&door).unwrap();
        let answer = std::thread::scope(|scope| {
            let client = scope.spawn(|| raw_call(&door, params));
            let mut stream = listener.accept().unwrap().0;
            let mut request = String::new();
            BufReader::new(&stream).read_line(&mut request).unwrap();
            assert_eq!(request, sent);
            stream.write_all(&line).unwrap();
            drop(stream);
            client.join().unwrap()
        });
        assert_eq!(
            answer.map(drop).map_err(|error| error.kind()),
            if reads {
                Ok(())
            } else {
                Err(ErrorKind::InvalidData)
            }
        );
    }
}
