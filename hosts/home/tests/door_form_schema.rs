//! The linked host serves the forms it walked on either socket, without consulting the vault.

use host_home as _;
use host_node::door::{ask_raw, door_in};
use host_node::forms::Forms;
use pack_tasks::forms::names::{ANSWER_ARGS, ARMED};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const ONEIRON: &str = env!("CARGO_BIN_EXE_oneiron");

struct Home {
    child: Child,
    owner: PathBuf,
    seats: PathBuf,
}

impl Home {
    fn start(root: &Path) -> Self {
        let data = root.join("data");
        let keys = root.join("keys");
        let seats = root.join("seats");
        let made = Command::new(ONEIRON)
            .arg("make")
            .args([&data, &keys])
            .output()
            .unwrap();
        assert!(made.status.success(), "make: {made:?}");
        let child = Command::new(ONEIRON)
            .arg("run")
            .args([&data, &keys])
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut home = Home {
            child,
            owner: door_in(&keys),
            seats,
        };
        let start = Instant::now();
        for socket in [&home.owner, &home.seats] {
            while UnixStream::connect(socket).is_err() {
                assert!(home.child.try_wait().unwrap().is_none(), "host exited");
                assert!(
                    start.elapsed() < Duration::from_secs(30),
                    "waiting for {socket:?}"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        home
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let stopped = ask_raw(&self.owner, "stop", "{}")
            .is_ok_and(|reply| reply["result"]["stopping"] == true);
        if !stopped {
            let _ = self.child.kill();
        }
        let exit = self.child.wait();
        if !std::thread::panicking() {
            assert!(stopped, "the Owner's stop failed");
            assert!(exit.unwrap().success());
        }
    }
}

fn check_form(socket: &Path, form: &str, schema: &Value) {
    let expected = json!({"form": form, "schema": schema});
    let params = json!({"form": form}).to_string();
    let reply = ask_raw(socket, "form_schema", &params).unwrap();
    assert!(reply.get("error").is_none(), "{reply}");
    assert_eq!(reply["result"], expected);

    let cli = Command::new(ONEIRON)
        .env("ONEIRON_DOOR", socket)
        .args(["form-schema", form])
        .output()
        .unwrap();
    assert!(cli.status.success(), "{cli:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&cli.stdout).unwrap(),
        expected
    );
}

#[test]
fn both_sides_return_walked_schemas_without_store_access() {
    let root = tempfile::tempdir().unwrap();
    let home = Home::start(root.path());
    let forms = Forms::walked(&[pack_tasks::forms]);
    let answer = forms.schema(&ANSWER_ARGS).unwrap();
    let armed = forms.schema(&ARMED).unwrap();
    let required = answer["required"].as_array().unwrap();
    for field in ["ask", "option", "evidence", "text"] {
        assert!(answer["properties"].get(field).is_some(), "missing {field}");
        assert_eq!(required.contains(&json!(field)), field != "text", "{field}");
    }

    let sockets = [&home.owner, &home.seats];
    let counters = |method: &str, field: &str| {
        sockets.map(|socket| {
            let reply = ask_raw(socket, method, "{}").unwrap();
            reply["result"][field].as_u64().unwrap()
        })
    };
    // Keep status itself outside the interval measured by rows_read.
    let commits = counters("status", "commit");
    let reads = counters("rows_read", "rows_read");
    for socket in sockets {
        check_form(socket, ANSWER_ARGS.as_str(), &answer);
        check_form(socket, ARMED.as_str(), &armed);
        for form in ["tasks.form.no_such_form", "not a form name", ""] {
            check_form(socket, form, &Value::Null);
        }
        let missing = ask_raw(socket, "form_schema", "{}").unwrap();
        assert!(missing.get("result").is_none());
        assert_eq!(missing["error"]["code"], -32602);
        assert_eq!(missing["error"]["message"], "form_schema names no form");
        assert!(missing["error"]["data"].is_null());
    }
    assert_eq!(counters("rows_read", "rows_read"), reads);
    assert_eq!(counters("status", "commit"), commits);
}

#[test]
fn form_schema_takes_exactly_one_name() {
    let root = tempfile::tempdir().unwrap();
    // A numeric extra argument must not select the <data> <keys> <turns> command.
    for args in [&[][..], &[ANSWER_ARGS.as_str(), "1"]] {
        let cli = Command::new(ONEIRON)
            .current_dir(root.path())
            .arg("form-schema")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(cli.status.code(), Some(2), "{cli:?}");
        assert!(String::from_utf8_lossy(&cli.stderr).contains("form-schema <form name>"));
    }
}
