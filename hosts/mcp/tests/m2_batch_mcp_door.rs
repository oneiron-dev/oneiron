//! The error codes of the MCP server for a line that is no request.

use host_mcp::Server;
use host_node::forms::Forms;
use serde_json::Value;

/// JSON-RPC 2.0 gives -32700 to text that is no JSON, and -32600 to a value that is no request.
#[test]
fn a_json_value_that_is_no_request_is_32600_not_a_parse_error() {
    let server = Server {
        door: "/no/door".into(),
        key: None,
        folder: None,
        place: None,
        forms: Forms::walked(&[]),
    };
    for (line, code) in [("true", -32600), ("not json at all", -32700)] {
        let answer: Value = serde_json::from_str(&server.answer(line).unwrap()).unwrap();
        assert_eq!(answer["error"]["code"], code, "{answer}");
    }
}
