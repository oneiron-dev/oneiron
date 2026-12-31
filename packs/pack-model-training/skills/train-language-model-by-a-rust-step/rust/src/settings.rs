//! The settings of a run: row 3's settings file, read as row 3's `train.py` reads it (what the file leaves out
//! takes row 3's default; a name that is not known is refused), and what this recipe's step takes of them.

use serde_json::{Map, Value, json};

use crate::plan::{Moments, Sizes};
use crate::reference;

/// How the files of the data become tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tokenizer {
    /// A token is a byte; the vocabulary has 256 tokens.
    Bytes,
    /// The files are token ids already, of so many bits each, every id under `size`.
    Ids { size: usize, bits: u32 },
}

/// The shape of the rate after the warmup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Constant,
    Linear,
    Cosine,
}

/// The settings of a run.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub seed: u64,
    pub tokenizer: Tokenizer,
    /// The model's sizes as the file gives them: `config.json` of the result holds them as they are.
    pub model: Map<String, Value>,
    pub context: usize,
    pub layers: usize,
    pub heads: usize,
    pub width: usize,
    pub dropout: f64,
    pub batch: usize,
    pub steps: usize,
    pub rate: f64,
    pub beta_one: f64,
    pub beta_two: f64,
    pub decay: f64,
    pub epsilon: f64,
    pub shape: Shape,
    pub warmup: usize,
    pub floor: f64,
    pub every: usize,
    pub keep: usize,
    pub predicts_next_token: bool,
    /// The settings as they are used, every default filled in: the report holds them.
    pub used: Value,
}

/// Row 3's defaults (`DEFAULTS` of its `train.py`).
fn defaults() -> Value {
    json!({
        "seed": 0,
        "threads": 0,
        "deterministic": true,
        "half_precision": false,
        "tokenizer": {"method": "bytes", "size": 512, "bits": 16},
        "model": {"context": 256, "layers": 4, "heads": 4, "width": 256, "dropout": 0.0},
        "batch": 32,
        "steps": 1000,
        "optimizer": {"name": "AdamW", "lr": 0.001},
        "schedule": {"name": "cosine", "warmup": 100, "floor": 0.1},
        "checkpoints": {"every": 100, "keep": 2},
        "predicts_next_token": true,
    })
}

fn count(value: &Value, name: &str, least: u64) -> Result<usize, String> {
    value
        .as_u64()
        .filter(|number| *number >= least)
        .map(|number| number as usize)
        .ok_or_else(|| format!("\"{name}\" must be a whole number of {least} or more"))
}

fn number(value: &Value, name: &str) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or_else(|| format!("\"{name}\" must be a number"))
}

impl Settings {
    /// Reads the text of a settings file.
    pub fn read(text: &str) -> Result<Settings, String> {
        let given: Value = serde_json::from_str(text).map_err(|why| why.to_string())?;
        let Value::Object(mut given) = given else {
            return Err("not a JSON object".into());
        };
        let Value::Object(defaults) = defaults() else {
            return Err("no defaults".into());
        };
        let mut used = Map::new();
        for (name, default) in defaults {
            let mut value = given.remove(&name).unwrap_or_else(|| default.clone());
            if let Value::Object(default) = default {
                let Value::Object(mut named) = value else {
                    return Err(format!("\"{name}\" must be a JSON object"));
                };
                let unknown: Vec<&str> = named
                    .keys()
                    .filter(|key| name != "optimizer" && !default.contains_key(*key))
                    .map(String::as_str)
                    .collect();
                if !unknown.is_empty() {
                    return Err(format!("\"{name}\" has no setting {}", unknown.join(", ")));
                }
                for (key, default) in default {
                    named.entry(key).or_insert(default);
                }
                value = Value::Object(named);
            }
            used.insert(name, value);
        }
        if !given.is_empty() {
            let unknown: Vec<&str> = given.keys().map(String::as_str).collect();
            return Err(format!("there is no setting {}", unknown.join(", ")));
        }

        let seed = used["seed"]
            .as_u64()
            .ok_or("\"seed\" must be a whole number of 0 or more")?;
        if used["half_precision"] != Value::Bool(false) {
            return Err(
                "\"half_precision\" must be false: this recipe's step computes in fp32".into(),
            );
        }
        let Value::Bool(predicts_next_token) = used["predicts_next_token"] else {
            return Err("\"predicts_next_token\" must be true or false".into());
        };
        let tokenizer = match used["tokenizer"]["method"].as_str() {
            Some("bytes") => Tokenizer::Bytes,
            Some("ids") => {
                let bits = used["tokenizer"]["bits"].as_u64().unwrap_or(0);
                if bits != 16 && bits != 32 {
                    return Err("token ids take \"bits\" 16 or 32".into());
                }
                Tokenizer::Ids {
                    size: count(&used["tokenizer"]["size"], "tokenizer.size", 1)?,
                    bits: bits as u32,
                }
            }
            Some("merges") => {
                return Err(
                    "a learned vocabulary is tokenized before the run, by row 3's scripts/tokenizer.py: \
                     hand this program the token ids, with {\"method\": \"ids\"}"
                        .into(),
                );
            }
            _ => {
                return Err(
                    "\"tokenizer\" must be {\"method\": \"bytes\"} or {\"method\": \"ids\"}".into(),
                );
            }
        };
        let Value::Object(model) = used["model"].clone() else {
            return Err("\"model\" must be a JSON object".into());
        };
        let width = count(&model["width"], "model.width", 1)?;
        let heads = count(&model["heads"], "model.heads", 1)?;
        if width % heads != 0 {
            return Err(format!(
                "the model's width {width} is not a multiple of its heads {heads}"
            ));
        }
        let dropout = number(&model["dropout"], "model.dropout")?;
        if !(0.0..1.0).contains(&dropout) {
            return Err("\"model.dropout\" must be 0 or more and under 1".into());
        }
        let optimizer = &used["optimizer"];
        if optimizer["name"] != "AdamW" {
            return Err("the optimizer must be AdamW: this recipe's step has that one".into());
        }
        let known = ["name", "lr", "betas", "weight_decay", "eps"];
        if let Some(unknown) = optimizer
            .as_object()
            .and_then(|named| named.keys().find(|key| !known.contains(&key.as_str())))
        {
            return Err(format!(
                "the optimizer's settings: this step's AdamW takes no {unknown}"
            ));
        }
        // What the oracle's AdamW takes when the settings leave it out.
        let or = |name: &str, default: f64| match &optimizer[name] {
            Value::Null => Ok(default),
            value => number(value, name),
        };
        let betas = match &optimizer["betas"] {
            Value::Null => [0.9, 0.999],
            Value::Array(pair) if pair.len() == 2 => {
                [number(&pair[0], "betas")?, number(&pair[1], "betas")?]
            }
            _ => return Err("the optimizer's \"betas\" must be two numbers".into()),
        };
        let shape = match used["schedule"]["name"].as_str() {
            Some("constant") => Shape::Constant,
            Some("linear") => Shape::Linear,
            Some("cosine") => Shape::Cosine,
            _ => return Err("the schedule must be one of constant, linear, cosine".into()),
        };
        Ok(Settings {
            seed,
            tokenizer,
            context: count(&model["context"], "model.context", 1)?,
            layers: count(&model["layers"], "model.layers", 0)?,
            heads,
            width,
            dropout,
            model,
            batch: count(&used["batch"], "batch", 1)?,
            steps: count(&used["steps"], "steps", 1)?,
            rate: number(&optimizer["lr"], "lr")?,
            beta_one: betas[0],
            beta_two: betas[1],
            decay: or("weight_decay", 0.01)?,
            epsilon: or("eps", 1e-8)?,
            shape,
            warmup: count(&used["schedule"]["warmup"], "schedule.warmup", 0)?,
            floor: number(&used["schedule"]["floor"], "schedule.floor")?,
            every: count(&used["checkpoints"]["every"], "checkpoints.every", 1)?,
            keep: count(&used["checkpoints"]["keep"], "checkpoints.keep", 1)?,
            predicts_next_token,
            used: Value::Object(used),
        })
    }

    /// The sizes of the step for a vocabulary of that size.
    pub fn sizes(&self, vocabulary: usize) -> Sizes {
        Sizes {
            vocabulary,
            context: self.context,
            layers: self.layers,
            heads: self.heads,
            width: self.width,
            dropout: self.dropout as f32,
            batch: self.batch,
        }
    }

    /// What the optimizer keeps the same at every step.
    pub fn moments(&self) -> Moments {
        Moments {
            beta_one: self.beta_one as f32,
            beta_two: self.beta_two as f32,
            epsilon: self.epsilon as f32,
        }
    }

    /// The share of the optimizer's rate that step `step` (counted from 0) takes: a climb over the warmup, then the
    /// schedule's own shape, as row 3's `share_of_rate`.
    pub fn share_of_rate(&self, step: usize) -> f64 {
        if step < self.warmup {
            return (step + 1) as f64 / self.warmup as f64;
        }
        let done =
            (step - self.warmup) as f64 / self.steps.saturating_sub(self.warmup).max(1) as f64;
        match self.shape {
            Shape::Constant => 1.0,
            Shape::Linear => self.floor + (1.0 - self.floor) * (1.0 - done),
            Shape::Cosine => {
                self.floor + (1.0 - self.floor) * (1.0 + (std::f64::consts::PI * done).cos()) / 2.0
            }
        }
    }

    /// The optimizer's three numbers at step `step` (counted from 0).
    pub fn numbers(&self, step: usize) -> [f32; 3] {
        reference::adamw_numbers(
            self.rate * self.share_of_rate(step),
            self.beta_one,
            self.beta_two,
            self.decay,
            step as u64 + 1,
        )
    }
}
