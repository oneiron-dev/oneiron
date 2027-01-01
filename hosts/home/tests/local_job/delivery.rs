use core_pack_api::base::hex;
use proofs_host::{program::read, seats::Company};
use serde_json::{Value, json};

pub struct JobEnd(Value);

impl JobEnd {
    pub fn read(c: &Company, order: &Value) -> Self {
        let report = c.by(
            &c.team.carrier,
            "gpu.result.delivery",
            json!({"order":order}),
        );
        let bytes = hex::encode(&read::<Vec<u8>>(&report["args"]));
        Self(json!({
            "verb":"talk.turn.job_end", "place":c.place,
            "args_raw":bytes, "call":report["call"],
        }))
    }

    pub fn post(&self, c: &Company) -> Value {
        let result = c.tell_as(&c.team.carrier, self.0.clone());
        assert_eq!(result["result"]["answer"], "done", "{result}");
        let receipt = result["result"]["receipt"]["id"].clone();
        assert!(receipt.is_string(), "{result}");
        receipt
    }
}
