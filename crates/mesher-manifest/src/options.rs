// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! Where a workflow's setting takes its choices from: the `x-options`
//! keyword of the `workflow.settings` schema.
//!
//! An `enum` is fixed when the workflow is written. Which workspaces,
//! projects or models a person has is known only where they are, so the
//! schema of such a setting names a tool that lists them, and a form offers
//! what it answers. The setting stays a plain string: a host that does not
//! know the keyword ignores it, as JSON Schema asks, and no value is
//! refused for not being in the list.
//!
//! On the schema of a property, `x-options` lists its values; on a
//! `propertyNames`, the keys of a map.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::violation::pointer;
use crate::{ConnectorId, is_camel_case, is_json_pointer};

/// The keyword.
pub const KEYWORD: &str = "x-options";

/// The most bytes [`OptionSource::input`] may take, as JSON.
pub const INPUT_MAX_BYTES: usize = 4096;

/// The most characters of [`OptionSource::missing`].
pub const MISSING_MAX_CHARS: usize = 300;

/// How many local `$ref`s are followed, one leading to the next.
const MAX_REFS: usize = 32;

/// The value of `x-options`: the tool that lists a setting's choices, and
/// where they are in what it answers. A field not known here is ignored, so
/// that a later one does not keep the workflow from this host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct OptionSource {
    /// The connector the tool is of, one of the workflow's `uses`.
    pub connector: OptionConnector,
    /// The tool, as the host lists it.
    pub tool: String,
    /// The tool's input.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub input: Map<String, Value>,
    /// JSON pointer to the list in the tool's answer; empty when the answer
    /// is the list.
    #[serde(default)]
    pub items: String,
    /// JSON pointer, in an item, to the value the setting takes; empty when
    /// the item is the value.
    #[serde(default)]
    pub value: String,
    /// JSON pointer, in an item, to the name people know it by; the value
    /// when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// JSON pointer, in an item, to a line that tells it from others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// JSON pointer, in the input, to where a search's words go, for a tool
    /// that does not list everything at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    /// What to tell the person while the setting is empty: what then does
    /// not work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
}

/// The connector of an [`OptionSource`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OptionConnector {
    /// This one.
    Named(ConnectorId),
    /// The one another setting names, such as the model provider picked.
    Setting {
        /// JSON pointer to that setting.
        setting: String,
    },
}

/// The tokens of a JSON pointer.
fn tokens(pointer: &str) -> impl Iterator<Item = String> {
    pointer
        .split('/')
        .skip(1)
        .map(|token| token.replace("~1", "/").replace("~0", "~"))
}

/// `node` and what its local `$ref`s lead to in `root`, one after another.
fn followed<'a>(root: &'a Value, node: &'a Value) -> impl Iterator<Item = &'a Value> {
    std::iter::successors(Some(node), |node| {
        let target = node.get("$ref")?.as_str()?.strip_prefix('#')?;
        root.pointer(target)
    })
    .take(MAX_REFS)
}

/// The value of `keyword` in `node`, or in what it refers to.
fn keyword<'a>(root: &'a Value, node: &'a Value, keyword: &str) -> Option<&'a Value> {
    followed(root, node).find_map(|node| node.get(keyword))
}

/// The schema of the setting at the JSON pointer `setting`, in the settings
/// schema `root`: through `properties`, a map's `additionalProperties`, a
/// list's `items` and local `$ref`s.
#[must_use]
pub fn schema_at<'a>(root: &'a Value, setting: &str) -> Option<&'a Value> {
    tokens(setting).try_fold(root, |node, token| {
        keyword(root, node, "properties")
            .and_then(|properties| properties.get(&token))
            .or_else(|| keyword(root, node, "additionalProperties").filter(|s| s.is_object()))
            .or_else(|| {
                keyword(root, node, "items")
                    .filter(|s| s.is_object() && token.bytes().all(|b| b.is_ascii_digit()))
            })
    })
}

/// Where the setting at the JSON pointer `setting` takes its choices from,
/// if its schema in `root` says.
#[must_use]
pub fn source_at(root: &Value, setting: &str) -> Option<OptionSource> {
    let source = keyword(root, schema_at(root, setting)?, KEYWORD)?;
    OptionSource::deserialize(source).ok()
}

/// Where the keys of the map at the JSON pointer `map` come from, if its
/// schema in `root` says.
#[must_use]
pub fn key_source_at(root: &Value, map: &str) -> Option<OptionSource> {
    let names = keyword(root, schema_at(root, map)?, "propertyNames")?;
    OptionSource::deserialize(keyword(root, names, KEYWORD)?).ok()
}

/// Every `x-options` in the settings schema `root` that can be read,
/// wherever it is: what the settings may ever take their choices from.
#[must_use]
pub fn sources(root: &Value) -> Vec<OptionSource> {
    let mut found = Vec::new();
    each_source(root, "", false, &mut |_, source, _, _| {
        found.extend(OptionSource::deserialize(source).ok());
    });
    found
}

/// What is wrong with each `x-options` of the settings schema `root`, as
/// JSON pointers into it with a message each. `uses` are the connectors the
/// workflow says it uses: no other is called for choices.
#[must_use]
pub fn options_violations(root: &Value, uses: &[ConnectorId]) -> Vec<(String, String)> {
    let mut check = Check {
        root,
        uses,
        found: Vec::new(),
    };
    each_source(root, "", false, &mut |node, source, at, names| {
        let kind = keyword(root, node, "type");
        if !(kind.is_some_and(|kind| kind == "string") || (names && kind.is_none())) {
            let message = "only a setting of type string takes its choices from a tool";
            check.found.push((at.to_owned(), message.to_owned()));
        }
        check.source(source, at);
    });
    check.found
}

/// Calls `visit` for each `x-options` in `node`, a schema at `at`, and in
/// every schema in it, with the schema that has it, its value, where it is
/// and whether the schema is of a map's keys (`names`), which are strings
/// without saying so.
fn each_source(
    node: &Value,
    at: &str,
    names: bool,
    visit: &mut impl FnMut(&Value, &Value, &str, bool),
) {
    let Value::Object(members) = node else {
        return;
    };
    for (key, value) in members {
        let child = pointer(at, key);
        match key.as_str() {
            KEYWORD => visit(node, value, &child, names),
            "properties" | "patternProperties" | "$defs" | "definitions" | "dependentSchemas" => {
                for (name, schema) in value.as_object().into_iter().flatten() {
                    each_source(schema, &pointer(&child, name), false, visit);
                }
            }
            "allOf" | "anyOf" | "oneOf" | "prefixItems" => {
                for (index, schema) in value.as_array().into_iter().flatten().enumerate() {
                    each_source(schema, &pointer(&child, index), false, visit);
                }
            }
            "additionalProperties" | "items" | "contains" | "if" | "then" | "else" | "not" => {
                each_source(value, &child, false, visit);
            }
            "propertyNames" => each_source(value, &child, true, visit),
            _ => {}
        }
    }
}

struct Check<'a> {
    root: &'a Value,
    uses: &'a [ConnectorId],
    found: Vec<(String, String)>,
}

impl Check<'_> {
    /// Checks the value of an `x-options`, which is at `at`.
    fn source(&mut self, value: &Value, at: &str) {
        let source = match OptionSource::deserialize(value) {
            Ok(source) => source,
            Err(why) => {
                let expected = r#"expected {"connector", "tool", "input"?, "items", "value", "label"?, "detail"?, "search"?, "missing"?}"#;
                self.found
                    .push((at.to_owned(), format!("{why}; {expected}")));
                return;
            }
        };
        let mut wrong = |field: &str, message: String| {
            self.found.push((pointer(at, field), message));
        };
        match &source.connector {
            OptionConnector::Named(name) if !self.uses.contains(name) => {
                wrong("connector", format!("{name} is not in workflow.uses"));
            }
            OptionConnector::Setting { setting }
                if setting.is_empty()
                    || !is_json_pointer(setting)
                    || schema_at(self.root, setting).is_none() =>
            {
                wrong(
                    "connector",
                    format!(
                        "{setting:?} is not a JSON pointer to a setting, such as /llm/provider"
                    ),
                );
            }
            OptionConnector::Named(_) | OptionConnector::Setting { .. } => {}
        }
        if !is_camel_case(&source.tool) {
            wrong(
                "tool",
                format!("{:?} is not a tool's name, in camelCase", source.tool),
            );
        }
        let size = Value::Object(source.input).to_string().len();
        if size > INPUT_MAX_BYTES {
            wrong(
                "input",
                format!("it takes {size} bytes as JSON, over the limit of {INPUT_MAX_BYTES}"),
            );
        }
        for (field, text) in [
            ("items", Some(&source.items)),
            ("value", Some(&source.value)),
            ("label", source.label.as_ref()),
            ("detail", source.detail.as_ref()),
            ("search", source.search.as_ref()),
        ] {
            // The words of a search replace no whole input.
            if text.is_some_and(|t| !is_json_pointer(t) || (field == "search" && t.is_empty())) {
                wrong(
                    field,
                    format!("{text:?} is not a JSON pointer, such as /id"),
                );
            }
        }
        if let Some(missing) = &source.missing {
            let chars = missing.chars().count();
            if missing.trim().is_empty() || chars > MISSING_MAX_CHARS {
                wrong(
                    "missing",
                    format!("1 to {MISSING_MAX_CHARS} characters, not blank; this is {chars}"),
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "options_tests.rs"]
mod tests;
