//! Pack-declared pure functions and one-turn definitions. The wire can select an
//! implementation, never supply one. A surface advertises name -> implementation pin.
use super::{GeneratedUiComponentSchema, GeneratedUiSurfaceCapabilities};
use crate::wire::bounds::LensLimits;
use crate::wire::wire_ids::GeneratedUiComponentName;
use crate::{Error, Result};
use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PureFunction {
    Add,
    Subtract,
    Multiply,
    Divide,
    Clamp,
    Round,
    Min,
    Max,
    Scale,
    Interpolate,
    Format,
    PathFromPoints,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FunctionType {
    Number,
    Text,
}

#[derive(Debug, Clone, Serialize)]
pub struct ComputedDeclaration {
    pub name: &'static str,
    pub implementation: PureFunction,
    pub parameters: Vec<FunctionType>,
    pub result: FunctionType,
    pub digest: String,
    pub work: usize,
    pub golden: (Vec<Value>, Value),
}

fn invalid(message: &str) -> Error {
    Error::InvalidConfig(format!("ui.define: {message}"))
}

impl PureFunction {
    pub fn declaration(self) -> &'static ComputedDeclaration {
        &REGISTRY[&self]
    }

    fn declare(self) -> ComputedDeclaration {
        use PureFunction::*;
        let (name, args, expected) = match self {
            Add => ("add", vec![2, 3], json!(5.0)),
            Subtract => ("subtract", vec![5, 3], json!(2.0)),
            Multiply => ("multiply", vec![2, 3], json!(6.0)),
            Divide => ("divide", vec![6, 2], json!(3.0)),
            Clamp => ("clamp", vec![9, 0, 5], json!(5.0)),
            Round => ("round", vec![2], json!(2.0)),
            Min => ("min", vec![2, 3], json!(2.0)),
            Max => ("max", vec![2, 3], json!(3.0)),
            Scale => ("scale", vec![2, 0, 4, 0, 10], json!(5.0)),
            Interpolate => ("interpolate", vec![2, 5, 0], json!(2.0)),
            Format => ("format", vec![42], json!("42")),
            PathFromPoints => ("path_from_points", vec![0, 1, 2, 3], json!("M0 1 L2 3")),
        };
        let parameters = vec![FunctionType::Number; args.len()];
        let result = if expected.is_string() {
            FunctionType::Text
        } else {
            FunctionType::Number
        };
        let work = args.len() + 1;
        let golden = (
            args.into_iter().map(Value::from).collect::<Vec<_>>(),
            expected,
        );
        // The implementation revision is part of the pin, as are the signature,
        // cost and normative example. Never negotiate just by the display name.
        let contract = serde_json::to_vec(&(self, &parameters, result, work, &golden))
            .expect("the registry contains only finite literals");
        let digest = Id::of(crate::PURPOSE_FINGERPRINT, &[b"lens.pure.v1", &contract]).to_hex();
        ComputedDeclaration {
            name,
            implementation: self,
            digest,
            parameters,
            result,
            work,
            golden,
        }
    }

    pub(super) fn apply(self, args: &[Value]) -> Result<Value> {
        let a = args
            .iter()
            .map(|v| v.as_f64().ok_or_else(|| invalid("expected number")))
            .collect::<Result<Vec<_>>>()?;
        use PureFunction::*;
        let result = match (self, a.as_slice()) {
            (Add, [x, y]) => x + y,
            (Subtract, [x, y]) => x - y,
            (Multiply, [x, y]) => x * y,
            (Divide, [x, y]) => x / y,
            (Clamp, [x, l, h]) if l <= h => x.clamp(*l, *h),
            (Round, [x]) => x.round(),
            (Min, [x, y]) => x.min(*y),
            (Max, [x, y]) => x.max(*y),
            (Scale, [x, l, h, a, b]) => a + (x - l) * (b - a) / (h - l),
            (Interpolate, [x, y, t]) => x + (y - x) * t,
            (Format, [x]) => return Ok(Value::String(x.to_string())),
            (PathFromPoints, [a, b, c, d]) => {
                return Ok(Value::String(format!("M{a} {b} L{c} {d}")));
            }
            _ => return Err(invalid("bad function arguments")),
        };
        if !result.is_finite() {
            return Err(invalid("non-finite function result"));
        }
        Ok(Value::from(result))
    }
}

pub fn computed_registry() -> impl Iterator<Item = &'static ComputedDeclaration> {
    REGISTRY.values()
}

static REGISTRY: std::sync::LazyLock<BTreeMap<PureFunction, ComputedDeclaration>> =
    std::sync::LazyLock::new(|| {
        use PureFunction::*;
        [
            Add,
            Subtract,
            Multiply,
            Divide,
            Clamp,
            Round,
            Min,
            Max,
            Scale,
            Interpolate,
            Format,
            PathFromPoints,
        ]
        .into_iter()
        .map(|function| (function, function.declare()))
        .collect()
    });

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ComputeInput {
    Number(f64),
    Dependency { reference: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComputeCall {
    pub function: PureFunction,
    pub inputs: Vec<ComputeInput>,
}

impl GeneratedUiSurfaceCapabilities {
    pub fn negotiates(&self, function: PureFunction) -> bool {
        let declaration = function.declaration();
        self.functions.get(declaration.name) == Some(&declaration.digest)
    }

    /// Plan the entire dependency graph first, so a cycle is reported even if
    /// evaluating a different node would fail. No recursive calls or retries.
    pub fn compute(
        &self,
        calls: &BTreeMap<String, ComputeCall>,
        limits: &LensLimits,
    ) -> Result<BTreeMap<String, Value>> {
        let mut left = limits.expression_work_max;
        let mut waiting = BTreeMap::new();
        let mut consumers: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let mut ready = Vec::new();
        for (name, call) in calls {
            let decl = call.function.declaration();
            if !self.negotiates(call.function) || decl.parameters.len() != call.inputs.len() {
                return Err(invalid("unnegotiated function or wrong arity"));
            }
            left = left
                .checked_sub(decl.work)
                .ok_or_else(|| invalid("lens.expression.work_max exceeded"))?;
            let mut count = 0usize;
            for input in &call.inputs {
                if let ComputeInput::Dependency { reference } = input {
                    let dependency = calls
                        .get(reference)
                        .ok_or_else(|| invalid("missing dependency"))?;
                    if dependency.function.declaration().result != FunctionType::Number {
                        return Err(invalid("dependency type mismatch"));
                    }
                    consumers.entry(reference).or_default().push(name);
                    count += 1;
                }
            }
            if count == 0 {
                ready.push(name);
            }
            waiting.insert(name, count);
        }
        let mut plan = Vec::new();
        while let Some(name) = ready.pop() {
            plan.push(name);
            for next in consumers.remove(name).unwrap_or_default() {
                let count = waiting.get_mut(next).expect("declared consumer");
                *count -= 1;
                if *count == 0 {
                    ready.push(next);
                }
            }
        }
        if plan.len() != calls.len() {
            return Err(invalid("computed dependency cycle"));
        }
        let mut values = BTreeMap::<String, Value>::new();
        for name in plan {
            let call = &calls[name];
            let args = call
                .inputs
                .iter()
                .map(|arg| match arg {
                    ComputeInput::Number(v) => Value::from(*v),
                    ComputeInput::Dependency { reference } => values[reference].clone(),
                })
                .collect::<Vec<_>>();
            values.insert(name.clone(), call.function.apply(&args)?);
        }
        Ok(values)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum DefinitionBody {
    Compose(Vec<super::GeneratedUiComponentAtom>),
    Compute(BTreeMap<String, ComputeCall>),
    Island {
        artifact: String,
        #[serde(default)]
        bridge: Vec<String>,
    },
}

/// Deserializing a definition only creates local data. Installation is a separate
/// host operation, not a field on the authored document.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiDefine {
    pub name: GeneratedUiComponentName,
    pub body: DefinitionBody,
    #[serde(default)]
    pub schema: Option<Value>,
    #[serde(default)]
    pub fallback: Option<String>,
    #[serde(default)]
    pub token_roles: Option<Vec<String>>,
}

/// Local output is data only. An island produces a request, never a profile
/// or a renderer installation; the host resolves it against byte provenance.
#[derive(Debug, PartialEq)]
pub enum LocalDefinition {
    Compose(Vec<(GeneratedUiComponentName, Value)>),
    Compute(BTreeMap<String, Value>),
    Island(super::ExecutionRequest),
}

impl UiDefine {
    pub fn resolve(
        &self,
        surface: &GeneratedUiSurfaceCapabilities,
        state: &super::GeneratedUiStateSnapshot,
    ) -> Result<LocalDefinition> {
        let limits = surface.limits();
        limits.check(self)?;
        match &self.body {
            DefinitionBody::Compose(children) => {
                let mut inputs = Vec::with_capacity(children.len());
                for child in children {
                    child.validate()?;
                    if child.execution.is_some() {
                        return Err(invalid("execution requires an island definition"));
                    }
                    let props = surface
                        .component_inputs(child, state)
                        .ok_or_else(|| invalid("unsupported composition input"))?;
                    inputs.push((child.name.clone(), props));
                }
                Ok(LocalDefinition::Compose(inputs))
            }
            DefinitionBody::Compute(calls) => {
                surface.compute(calls, limits).map(LocalDefinition::Compute)
            }
            DefinitionBody::Island { artifact, bridge } => {
                if artifact.trim().is_empty() {
                    return Err(invalid("missing island artifact"));
                }
                Ok(LocalDefinition::Island(super::ExecutionRequest {
                    artifact: artifact.clone(),
                    bridge: bridge.iter().cloned().collect(),
                    exports: Default::default(),
                    replace_renderer: None,
                    profile: None,
                }))
            }
        }
    }

    pub fn component(&self) -> GeneratedUiComponentSchema {
        let schema = self.schema.clone().unwrap_or_else(|| {
            let mut properties = serde_json::Map::new();
            match &self.body {
                DefinitionBody::Compose(children) => {
                    // Expose each state input once, even if several children bind it.
                    for key in children.iter().flat_map(|child| child.bindings.values()) {
                        properties.insert(key.as_str().into(), json!({"bindable":true}));
                    }
                }
                DefinitionBody::Compute(calls) => {
                    for (name, call) in calls {
                        let kind = match call.function.declaration().result {
                            FunctionType::Number => "number",
                            FunctionType::Text => "string",
                        };
                        properties.insert(name.clone(), json!({"type":kind,"readOnly":true}));
                    }
                }
                DefinitionBody::Island { .. } => {}
            }
            json!({"type":"object","properties":properties,"additionalProperties":false})
        });
        GeneratedUiComponentSchema {
            name: self.name.clone(),
            schema,
        }
    }
    pub fn fallback_text(&self) -> &str {
        self.fallback
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(self.name.as_str())
    }
    pub fn roles(&self) -> Vec<String> {
        self.token_roles.clone().unwrap_or_else(|| {
            let mut roles = std::collections::BTreeSet::new();
            if let DefinitionBody::Compose(children) = &self.body {
                for child in children {
                    let mut stack = vec![&child.props];
                    while let Some(v) = stack.pop() {
                        match v {
                            Value::String(s) if s.starts_with("token:") => {
                                roles.insert(s[6..].to_owned());
                            }
                            Value::Array(a) => stack.extend(a),
                            Value::Object(o) => stack.extend(o.values()),
                            _ => {}
                        }
                    }
                }
            }
            roles.into_iter().collect()
        })
    }
}
