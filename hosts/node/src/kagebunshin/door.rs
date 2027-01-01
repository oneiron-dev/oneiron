//! The vault's door, spoken directly: a call is signed with the resident's own key and carried over the host's Unix
//! door by `host_door_client` (the same client the clock uses), so no `oneiron --as … call` subprocess and no
//! `nyx-seat-client` binary stand between a fork and its vault. [`KagebunshinDoor`] lets a test stand in for it.

use host_door_client::{OwnKey, call_as, fresh_name};
use serde_json::{Value, json};
use std::fmt;
use std::path::PathBuf;
use std::sync::Mutex;

/// How a call did not give an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DoorError {
    /// The door did not answer (or the answer did not read).
    Unreachable(String),
    /// The call waits for an approval in the vault.
    Held(String),
    /// The vault refused, with its word.
    Refusal {
        verb: String,
        word: String,
        why: String,
        actor: Option<String>,
    },
}

impl DoorError {
    pub fn word(&self) -> Option<&str> {
        match self {
            Self::Refusal { word, .. } => Some(word),
            _ => None,
        }
    }
}

impl fmt::Display for DoorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(why) => write!(f, "{why}"),
            Self::Held(verb) => write!(f, "{verb} waits for an approval"),
            Self::Refusal { verb, word, why, .. } => write!(f, "{verb}: {word}: {why}"),
        }
    }
}

impl std::error::Error for DoorError {}

pub type DoorResult<T> = Result<T, DoorError>;

/// One call at the vault: `verb` with `args` at `place` (the door's default place when `None`) under the idempotent
/// call name `call_id` (a fresh one when `None`). The answer is the whole `result` object: `answer`, `output`,
/// `receipt`.
pub trait KagebunshinDoor: Send + Sync {
    fn call(
        &self,
        verb: &str,
        args: &Value,
        place: Option<&Value>,
        call_id: Option<&str>,
    ) -> DoorResult<Value>;

    /// The `output` of a done call.
    fn output(
        &self,
        verb: &str,
        args: &Value,
        place: Option<&Value>,
        call_id: Option<&str>,
    ) -> DoorResult<Value> {
        Ok(self
            .call(verb, args, place, call_id)?
            .get("output")
            .cloned()
            .unwrap_or(Value::Null))
    }
}

/// The caller the vault proved for a done call (`/receipt/actor/id` of its result).
pub fn actor_of(result: &Value) -> Option<String> {
    result
        .pointer("/receipt/actor/id")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Read one door reply: `{"result": {"answer": "done", …}}`, a held answer, or `{"error": {"data": {"word": …}}}`.
pub fn classify(verb: &str, reply: &Value) -> DoorResult<Value> {
    if let Some(result) = reply.get("result") {
        return match result.get("answer").and_then(Value::as_str) {
            Some("done") => Ok(result.clone()),
            Some("held") | Some("pending") => Err(DoorError::Held(verb.into())),
            _ => Err(refusal(verb, result.get("data").unwrap_or(result), result)),
        };
    }
    if let Some(error) = reply.get("error") {
        return Err(refusal(verb, error.get("data").unwrap_or(&Value::Null), error));
    }
    Err(DoorError::Unreachable(format!("{verb}: the answer does not read")))
}

fn refusal(verb: &str, data: &Value, outer: &Value) -> DoorError {
    DoorError::Refusal {
        verb: verb.into(),
        word: data["word"].as_str().unwrap_or("unknown").into(),
        why: data["why"]
            .as_str()
            .or_else(|| outer["message"].as_str())
            .unwrap_or("no reason given")
            .into(),
        actor: data
            .pointer("/receipt/actor/id")
            .and_then(Value::as_str)
            .map(str::to_owned),
    }
}

/// The real door: the host's Unix door (`seats`) and the folder of the resident's key. The key is opened for each
/// call, as the clock does, so the door holds no key material between calls and is freely shared between threads.
#[derive(Clone, Debug)]
pub struct HostDoor {
    pub seats: PathBuf,
    pub key_folder: PathBuf,
    pub place: Value,
}

impl HostDoor {
    pub fn new(seats: PathBuf, key_folder: PathBuf, place: Value) -> Self {
        Self {
            seats,
            key_folder,
            place,
        }
    }
}

impl KagebunshinDoor for HostDoor {
    fn call(
        &self,
        verb: &str,
        args: &Value,
        place: Option<&Value>,
        call_id: Option<&str>,
    ) -> DoorResult<Value> {
        let key = OwnKey::open(&self.key_folder)
            .map_err(|e| DoorError::Unreachable(format!("{verb}: {e}")))?;
        let name = call_id.map_or_else(fresh_name, str::to_owned);
        let params = json!({
            "place": place.unwrap_or(&self.place),
            "verb": verb,
            "args": args,
            "call": name,
        });
        let (reply, _) = call_as(&self.seats, &key, &params.to_string())
            .map_err(|e| DoorError::Unreachable(format!("{verb}: {e}")))?;
        classify(verb, &reply)
    }
}

/// A door that answers from a script, recording every call: for tests and for dry runs of a cutover.
pub struct ScriptedDoor {
    #[allow(clippy::type_complexity)]
    answer: Box<dyn Fn(&str, &Value) -> DoorResult<Value> + Send + Sync>,
    calls: Mutex<Vec<(String, Value, Option<String>)>>,
}

impl ScriptedDoor {
    pub fn new(answer: impl Fn(&str, &Value) -> DoorResult<Value> + Send + Sync + 'static) -> Self {
        Self {
            answer: Box::new(answer),
            calls: Mutex::new(Vec::new()),
        }
    }

    /// A done answer with this output.
    pub fn done(output: Value) -> DoorResult<Value> {
        Ok(json!({"answer": "done", "output": output}))
    }

    pub fn calls(&self) -> Vec<(String, Value, Option<String>)> {
        self.calls.lock().unwrap().clone()
    }

    pub fn verbs(&self) -> Vec<String> {
        self.calls().into_iter().map(|c| c.0).collect()
    }

    pub fn count(&self, verb: &str) -> usize {
        self.calls().iter().filter(|c| c.0 == verb).count()
    }
}

impl KagebunshinDoor for ScriptedDoor {
    fn call(
        &self,
        verb: &str,
        args: &Value,
        _place: Option<&Value>,
        call_id: Option<&str>,
    ) -> DoorResult<Value> {
        self.calls
            .lock()
            .unwrap()
            .push((verb.into(), args.clone(), call_id.map(str::to_owned)));
        (self.answer)(verb, args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_classify_into_done_held_and_refusals_with_actor() {
        let done = json!({"result": {"answer": "done", "output": 7, "receipt": {"id": "r"}}});
        assert_eq!(classify("v", &done).unwrap()["output"], 7);
        let held = json!({"result": {"answer": "held"}});
        assert_eq!(classify("v", &held), Err(DoorError::Held("v".into())));
        let refused = json!({"error": {"message": "m", "data": {"word": "grant.missing_power",
            "receipt": {"actor": {"kind": "Person", "id": "abc"}}}}});
        let e = classify("v", &refused).unwrap_err();
        assert_eq!(e.word(), Some("grant.missing_power"));
        assert!(matches!(e, DoorError::Refusal { ref actor, ref why, .. } if actor.as_deref() == Some("abc") && why == "m"));
        assert!(matches!(classify("v", &json!(3)), Err(DoorError::Unreachable(_))));
    }

    #[test]
    fn the_host_door_reports_an_absent_door_or_key_as_unreachable() {
        let dir = tempfile::tempdir().unwrap();
        let door = HostDoor::new(dir.path().join("seats"), dir.path().join("keys"), Value::Null);
        assert!(matches!(
            door.call("scope.read_rooms", &Value::Null, None, None),
            Err(DoorError::Unreachable(_))
        ));
    }

    #[test]
    fn a_scripted_door_records_calls() {
        let door = ScriptedDoor::new(|verb, _| match verb {
            "a" => ScriptedDoor::done(json!(1)),
            _ => Err(DoorError::Held(verb.into())),
        });
        assert_eq!(door.output("a", &json!({}), None, Some("c1")).unwrap(), 1);
        assert!(door.output("b", &json!({}), None, None).is_err());
        assert_eq!(door.verbs(), ["a", "b"]);
        assert_eq!(door.calls()[0].2.as_deref(), Some("c1"));
    }
}
