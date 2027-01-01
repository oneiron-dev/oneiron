use host_mcp::http::books::{MAX_HTTP_REPLY_BUDGET, canonical_place_json};
use host_mcp::validate_exposed_tool_names;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

pub(crate) struct CommandError {
    code: u8,
    message: String,
}

impl CommandError {
    pub(crate) fn usage(message: impl Into<String>) -> Self {
        Self {
            code: 2,
            message: message.into(),
        }
    }

    pub(crate) fn failed(message: impl Into<String>) -> Self {
        Self {
            code: 1,
            message: message.into(),
        }
    }

    pub(crate) fn report(self) -> ExitCode {
        eprintln!("{}", self.message);
        ExitCode::from(self.code)
    }
}

pub(crate) fn print_result(outcome: Result<Value, CommandError>) -> ExitCode {
    match outcome {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err(err) => err.report(),
    }
}

/// Both MCP entry points accept the same seat description. Their key-folder checks differ.
#[derive(Default)]
pub(crate) struct SeatOptions<'a> {
    pub subject: Option<&'a str>,
    key: Option<&'a Path>,
    place: Option<&'a str>,
    pub tools: Option<Vec<String>>,
    pub reply_budget: Option<usize>,
    pub reply_view: Option<String>,
}

impl<'a> SeatOptions<'a> {
    pub fn set(
        &mut self,
        command: &str,
        usage: &str,
        flag: &str,
        value: &'a str,
    ) -> Result<(), CommandError> {
        let error = |why: &str| CommandError::usage(format!("{command}: {why}"));
        match flag {
            "--subject" => self.subject = Some(value),
            "--as" => self.key = Some(Path::new(value)),
            "--place" => self.place = Some(value),
            "--tools" => {
                if self.tools.is_some() {
                    return Err(error("--tools may only be specified once"));
                }
                self.tools = Some(parse_tools(value).map_err(|why| error(&why))?);
            }
            "--reply-budget" => {
                let budget = value.parse::<usize>().map_err(|_| {
                    error(&format!(
                        "--reply-budget must be an integer in 1..={MAX_HTTP_REPLY_BUDGET}"
                    ))
                })?;
                if !(1..=MAX_HTTP_REPLY_BUDGET).contains(&budget) {
                    return Err(error(&format!(
                        "--reply-budget must be in 1..={MAX_HTTP_REPLY_BUDGET} bytes"
                    )));
                }
                self.reply_budget = Some(budget);
            }
            "--reply-view" => {
                if !matches!(value, "model" | "whole") {
                    return Err(error("--reply-view must be \"model\" or \"whole\""));
                }
                self.reply_view = Some(value.to_owned());
            }
            _ => return Err(CommandError::usage(usage)),
        }
        Ok(())
    }

    pub fn location(&self, command: &str) -> Result<(&'a Path, String), CommandError> {
        let key = required(self.key, command, "--as")?;
        let place = required(self.place, command, "--place")?;
        let canonical = canonical_place_json(place)
            .map_err(|e| CommandError::usage(format!("{command}: {e}")))?;
        Ok((key, canonical))
    }
}

pub(crate) fn required<T>(value: Option<T>, command: &str, flag: &str) -> Result<T, CommandError> {
    value.ok_or_else(|| CommandError::usage(format!("{command}: {flag} is required")))
}

fn parse_tools(raw: &str) -> Result<Vec<String>, String> {
    if raw.trim().is_empty() {
        return Err(
            "--tools must be a non-empty comma-separated list of verb or pack names".into(),
        );
    }
    let mut tools = Vec::new();
    let mut seen = BTreeSet::new();
    for item in raw.split(',').map(str::trim) {
        if item.is_empty() {
            return Err("--tools must not contain empty items".into());
        }
        if !seen.insert(item) {
            return Err(format!("--tools contains duplicate selector {item:?}"));
        }
        tools.push(item.to_owned());
    }
    validate_exposed_tool_names(&tools)?;
    Ok(tools)
}
