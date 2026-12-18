//! The Gate lists every verb in force, including those this caller cannot use. Decide
//! whether Code Mode is installed before looking at grants. Never infer it from a call.
use super::{CALL_SAYS, Failed, Forms, Server, granted, input_schema, not_here_says, tools_of};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const PAIR: [(&str, &str); 2] = [
    ("execute", "codemode.execute"),
    ("resume", "codemode.resume"),
];

pub(super) fn target(tool: &str) -> Option<&'static str> {
    PAIR.into_iter()
        .find(|(name, _)| *name == tool)
        .map(|(_, verb)| verb)
}

fn installed(list: &[Value]) -> bool {
    list.iter().any(|v| {
        v["name"]
            .as_str()
            .is_some_and(|n| n.starts_with("codemode."))
    })
}

pub(super) fn tools(list: &[Value], forms: &Forms, full: bool) -> BTreeMap<String, Value> {
    if !installed(list) {
        return tools_of(&granted(list), forms);
    }
    let visible = list.iter().filter(|v| v["granted"] == true);
    if full {
        return tools_of(&visible.cloned().collect::<Vec<_>>(), forms);
    }
    PAIR.into_iter()
        .filter_map(|(tool, name)| {
            let verb = visible.clone().find(|v| v["name"] == name)?;
            Some((tool.to_owned(), pair_tool(tool, verb, forms)))
        })
        .collect()
}

fn pair_tool(tool: &str, verb: &Value, forms: &Forms) -> Value {
    let mut schema = input_schema(verb, forms).unwrap_or_else(|| json!({"type":"object"}));
    let fields = &mut schema["properties"];
    fields["place"] = json!({"type":"object", "description":"the place (default: the server's)"});
    fields["call"] = json!({"type":"string", "description": CALL_SAYS});
    let purpose = if tool == "resume" {
        rename_run(&mut schema);
        "Resume a run by run_ref (the run id from the earlier answer)."
    } else {
        "Run code with your own grants. List the dotted verbs it calls in imports."
    };
    json!({
        "name": tool,
        "description": format!("{}{purpose}", not_here_says(verb)),
        "inputSchema": schema,
        "annotations": {"readOnlyHint": false},
        "_meta": {"verb": verb["name"], "power": verb["power"], "input": verb["input"]},
    })
}

fn rename_run(schema: &mut Value) {
    if let Some(fields) = schema["properties"].as_object_mut()
        && let Some(run) = fields.remove("run")
    {
        fields.insert("run_ref".into(), run);
    }
    if let Some(required) = schema["required"].as_array_mut()
        && let Some(run) = required.iter_mut().find(|field| **field == "run")
    {
        *run = json!("run_ref");
    }
}

/// The short tools take their walked fields directly. Accept the ordinary MCP verb
/// envelope too. Only these tools translate fields; direct calls retain their raw JSON.
pub(super) fn arguments(tool: &str, raw: String) -> Result<String, Failed> {
    if target(tool).is_none() {
        return Ok(raw);
    }
    let mut fields: serde_json::Map<String, Value> =
        serde_json::from_str(&raw).map_err(|e| (-32602, e.to_string()))?;
    let place = fields.remove("place");
    let call = fields.remove("call");
    let mut args = fields.remove("args").unwrap_or(Value::Object(fields));
    if tool == "resume"
        && let Some(fields) = args.as_object_mut()
        && let Some(run) = fields.remove("run_ref")
        && fields.insert("run".into(), run).is_some()
    {
        return Err((-32602, "give only one of run_ref and run".into()));
    }
    Ok(json!({"args":args, "place":place, "call":call}).to_string())
}

impl Server {
    /// Read as the seat and at the same place as tools/list. An unavailable setting
    /// can cost the seat detail, never a grant or a tool schema.
    pub(super) fn setup(&self, full: bool) -> String {
        let Ok(list) = self.verbs() else {
            return "The vault's door. Could not read the granted verbs; try tools/list.".into();
        };
        if !installed(&list) {
            return super::ordinary_tools() + &super::lead_instructions();
        }
        let setting = self
            .read_at("setting.read", json!("codemode.setup_detail"))
            .ok();
        let levels = setting.as_ref().and_then(|v| v.pointer("/value/Map"));
        let visible: BTreeMap<_, _> = list
            .iter()
            .filter(|v| v["granted"] == true)
            .filter_map(|v| Some((v["name"].as_str()?, v)))
            .collect();
        let mut setup = if full {
            super::ordinary_tools()
        } else {
            "The vault's door. Code Mode tools take their input fields directly, with optional \
             place and call. Calls use your key and remain subject to the Gate."
                .into()
        };
        if visible.contains_key("talk.turn.post") && visible.contains_key("notes.create") {
            setup += &super::lead_instructions();
        }
        setup += "\n\nCode Mode: use dotted verb names in imports. In JavaScript or TypeScript, \
                  await the verb with its input and return text with finish(text). Granted verbs:";
        for (name, verb) in visible {
            setup.push('\n');
            setup += name;
            setup += &details(name, verb, levels, &self.forms);
        }
        setup
    }
}

/// A more specific branch wins. Match whole dotted segments, never arbitrary prefixes.
fn level<'a>(mut name: &str, levels: &'a Value) -> Option<&'a str> {
    loop {
        if let Some(entry) = levels.get(name) {
            return entry["Text"].as_str();
        }
        name = name.rsplit_once('.')?.0;
    }
}

fn details(name: &str, verb: &Value, levels: Option<&Value>, forms: &Forms) -> String {
    let detail = levels.and_then(|levels| level(name, levels));
    if !matches!(detail, Some("lines" | "full")) {
        return String::new();
    }
    let action = if verb["writes"] == true {
        "writes"
    } else {
        "reads"
    };
    let mut line = format!(" ({action}): {} -> {}", verb["input"], verb["output"]);
    if detail == Some("full")
        && let Some(schema) = input_schema(verb, forms)
    {
        line += &format!(" input: {schema}");
    }
    line
}
