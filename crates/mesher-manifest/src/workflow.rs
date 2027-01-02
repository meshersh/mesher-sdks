// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! A workflow's graph, as its manifest declares it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{ConnectorId, options};

/// The most steps a workflow may declare.
pub const MAX_STEPS: usize = 64;

/// The most characters a step name may have.
pub const STEP_NAME_MAX_LEN: usize = 64;

/// The most connectors a workflow may say it uses.
pub const MAX_USES: usize = 32;

/// The most bytes the `workflow.settings` schema may take, as JSON.
pub const SETTINGS_SCHEMA_MAX_BYTES: usize = 32 * 1024;

/// The most bytes a workflow's settings may take, as JSON: one object per
/// profile and workflow, checked by the host when it saves them.
pub const SETTINGS_MAX_BYTES: usize = 64 * 1024;

/// The most times a step may have a failed call made again.
pub const MAX_RETRIES: u8 = 3;

/// The seconds to wait before the call is made again for the `retry`th
/// time (from 1): one, then two, then four, doubling each time.
#[must_use]
pub fn retry_delay_secs(retry: u32) -> u64 {
    1 << retry.saturating_sub(1).min(u32::from(MAX_RETRIES))
}

/// The most characters of a step's summary: the line for people that says
/// what the step did, or why it failed.
pub const SUMMARY_MAX_CHARS: usize = 255;

/// `text` as a step's summary is kept: its first line that is not blank,
/// trimmed, with other control characters as spaces, and cut to
/// [`SUMMARY_MAX_CHARS`] characters (the last one `…`); `None` when it says
/// nothing.
#[must_use]
pub fn summary_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    let mut kept: String = line
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(SUMMARY_MAX_CHARS + 1)
        .collect();
    if let Some((cut, _)) = kept.char_indices().nth(SUMMARY_MAX_CHARS) {
        // One character too many: the last that fits makes room for `…`.
        let end = kept[..cut].char_indices().last().map_or(0, |(at, _)| at);
        kept.truncate(end);
        kept.truncate(kept.trim_end().len());
        kept.push('…');
    }
    Some(kept)
}

/// The `workflow` block of a manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowSpec {
    /// The step that gets the run's input first.
    pub start: String,
    /// JSON Schema of the input of a run, shown in the `run` tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    /// The step functions, each with the steps that may follow it.
    pub steps: Vec<StepSpec>,
    /// JSON Schema of the workflow's settings: an object kept per profile,
    /// which every run gets as `run.settings`, whatever started it. It may
    /// set `default`s, and holds no secrets ([`settings_violations`]):
    /// credentials belong to connectors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Value>,
    /// The connectors its steps call, as far as it knows them. The host
    /// may refuse to start a run while one of them can't be reached, such
    /// as one served by a machine that is offline. Optional: steps may
    /// call connectors not listed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<ConnectorId>,
}

/// Keywords whose values are data, not schemas: a property name in them is
/// not one the settings have.
const DATA_KEYWORDS: [&str; 5] = ["const", "enum", "examples", "default", options::KEYWORD];

/// Whether `name` looks like a credential's: it holds `token`, `secret`,
/// `password` or `api key` (`apikey`, `api_key`, `api-key`), in any case.
#[must_use]
pub fn is_secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "token", "secret", "password", "apikey", "api_key", "api-key",
    ]
    .iter()
    .any(|word| name.contains(word))
}

/// What in the `workflow.settings` schema `schema` could hold a secret, as
/// JSON pointers into it with a message each: `writeOnly: true`,
/// `format: "password"`, and a property whose name [`is_secret_name`],
/// anywhere in it. It is also at most [`SETTINGS_SCHEMA_MAX_BYTES`] as JSON.
/// Settings are shown and kept in the clear; a credential belongs to a
/// connector.
#[must_use]
pub fn settings_violations(schema: &Value) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let size = schema.to_string().len();
    if size > SETTINGS_SCHEMA_MAX_BYTES {
        found.push((
            String::new(),
            format!(
                "the settings schema takes {size} bytes as JSON, over the limit of {SETTINGS_SCHEMA_MAX_BYTES}"
            ),
        ));
    }
    secrets(schema, "", &mut found);
    found
}

fn secrets(schema: &Value, at: &str, found: &mut Vec<(String, String)>) {
    match schema {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                secrets(item, &crate::violation::pointer(at, index), found);
            }
        }
        Value::Object(object) => {
            if object.get("writeOnly") == Some(&Value::Bool(true)) {
                found.push((
                    crate::violation::pointer(at, "writeOnly"),
                    "settings are not secret: a write-only value belongs to a connector's \
                     credentials"
                        .to_owned(),
                ));
            }
            if object.get("format").and_then(Value::as_str) == Some("password") {
                found.push((
                    crate::violation::pointer(at, "format"),
                    "settings are not secret: a password belongs to a connector's credentials"
                        .to_owned(),
                ));
            }
            for (key, value) in object {
                if DATA_KEYWORDS.contains(&key.as_str()) {
                    continue;
                }
                let child = crate::violation::pointer(at, key);
                if matches!(key.as_str(), "properties" | "patternProperties")
                    && let Value::Object(properties) = value
                {
                    for name in properties.keys().filter(|name| is_secret_name(name)) {
                        found.push((
                            crate::violation::pointer(&child, name),
                            format!(
                                "{name:?} looks like a credential (token, secret, password or \
                                 API key): settings are not secret, so it belongs to a connector"
                            ),
                        ));
                    }
                }
                secrets(value, &child, found);
            }
        }
        _ => {}
    }
}

/// One step function and what may follow it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StepSpec {
    /// The name the guest routes on: lowercase letters, digits and
    /// underscores, as a Rust function is named.
    pub name: String,
    /// A display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What the step does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The steps the ok path may lead to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ok: Vec<String>,
    /// The steps the error path may lead to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub err: Vec<String>,
    /// How many times a call this step asked for is made again when it
    /// fails, up to [`MAX_RETRIES`], after one second, two, four. None by
    /// default: a failed call goes to the step's `catch` at once.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub retries: u8,
}

// serde hands the field by reference.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// Whether `name` is a step name.
fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    name.len() <= STEP_NAME_MAX_LEN
        && chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

impl WorkflowSpec {
    /// The step called `name`.
    #[must_use]
    pub fn step(&self, name: &str) -> Option<&StepSpec> {
        self.steps.iter().find(|step| step.name == name)
    }

    /// Everything wrong with the graph, as JSON pointers into the
    /// `workflow` block with a message each.
    #[must_use]
    pub fn violations(&self) -> Vec<(String, String)> {
        let mut found = Vec::new();
        let mut names = BTreeSet::new();
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS {
            found.push((
                "/steps".to_owned(),
                format!(
                    "a workflow has 1 to {MAX_STEPS} steps, not {}",
                    self.steps.len()
                ),
            ));
        }
        for (index, step) in self.steps.iter().enumerate() {
            let at = format!("/steps/{index}");
            if !valid_name(&step.name) {
                found.push((
                    format!("{at}/name"),
                    format!(
                        "{:?} is not a step name: lowercase letters, digits and \
                         underscores, starting with a letter, at most {STEP_NAME_MAX_LEN}",
                        step.name
                    ),
                ));
            }
            if !names.insert(step.name.as_str()) {
                found.push((
                    format!("{at}/name"),
                    format!("two steps are called {}", step.name),
                ));
            }
            if step.retries > MAX_RETRIES {
                found.push((
                    format!("{at}/retries"),
                    format!(
                        "{} makes a failed call again {} times, over the limit of {MAX_RETRIES}",
                        step.name, step.retries
                    ),
                ));
            }
        }
        if self.uses.len() > MAX_USES {
            found.push((
                "/uses".to_owned(),
                format!(
                    "a workflow names at most {MAX_USES} connectors it uses, not {}",
                    self.uses.len()
                ),
            ));
        }
        let mut used = BTreeSet::new();
        for (index, connector) in self.uses.iter().enumerate() {
            if !used.insert(connector) {
                found.push((
                    format!("/uses/{index}"),
                    format!("{connector} is named twice"),
                ));
            }
        }
        if !names.contains(self.start.as_str()) {
            found.push((
                "/start".to_owned(),
                format!("the start step {:?} is not declared", self.start),
            ));
        }
        for (index, step) in self.steps.iter().enumerate() {
            for (path, targets) in [("ok", &step.ok), ("err", &step.err)] {
                for (n, target) in targets.iter().enumerate() {
                    if !names.contains(target.as_str()) {
                        found.push((
                            format!("/steps/{index}/{path}/{n}"),
                            format!("{} leads to {target}, which is not declared", step.name),
                        ));
                    }
                }
            }
        }
        if names.contains(self.start.as_str()) {
            let reached = self.reachable();
            for (index, step) in self.steps.iter().enumerate() {
                if !reached.contains(step.name.as_str()) {
                    found.push((
                        format!("/steps/{index}"),
                        format!(
                            "{} can never run: no path leads to it from the start",
                            step.name
                        ),
                    ));
                }
            }
        }
        found
    }

    /// The names of the steps some path from the start leads to, the start
    /// included.
    fn reachable(&self) -> BTreeSet<&str> {
        let by_name: BTreeMap<&str, &StepSpec> = self
            .steps
            .iter()
            .map(|step| (step.name.as_str(), step))
            .collect();
        let mut seen = BTreeSet::from([self.start.as_str()]);
        let mut open = vec![self.start.as_str()];
        while let Some(name) = open.pop() {
            let Some(step) = by_name.get(name) else {
                continue;
            };
            for next in step.ok.iter().chain(&step.err) {
                if seen.insert(next.as_str()) {
                    open.push(next.as_str());
                }
            }
        }
        seen
    }

    /// The workflow as text: its start, then each step with where its ok
    /// path and its error path lead. `name` heads it.
    #[must_use]
    pub fn text(&self, name: &str) -> String {
        let mut text = format!("workflow {name}\nstart: {}\n", self.start);
        for step in &self.steps {
            let _ = write!(text, "\n{}", step.name);
            if let Some(title) = &step.title {
                let _ = write!(text, "  ({title})");
            }
            for (path, targets, end) in [("ok", &step.ok, "end"), ("err", &step.err, "fail")] {
                let to = if targets.is_empty() {
                    end.to_owned()
                } else {
                    targets.join(", ")
                };
                let _ = write!(text, "\n  {path:<3} -> {to}");
            }
            if step.retries > 0 {
                let _ = write!(text, "\n  retries {}", step.retries);
            }
            text.push('\n');
        }
        text
    }
}

#[cfg(test)]
#[path = "workflow_tests.rs"]
mod tests;
