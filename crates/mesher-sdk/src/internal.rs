// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! What the built-in connectors share when they call the host's own
//! management API (docs/PLAN.md §6.6): the origin that never leaves the
//! process, paths and queries built from a tool's arguments, and the API's
//! answer as a tool result.
//!
//! The built-ins (`manage`, `cron`, `workflows`) act as the calling profile:
//! one takes the profile from [`profile`], which the host sets on its tool
//! calls, and never from the arguments: the model can't name another one,
//! and the API refuses a path that does.

use std::fmt::Write as _;

use serde_json::{Map, Value};

use crate::http::Response;
use crate::{ConnectorError, ToolRequest, ToolResponse};

/// The management API, as the host answers it in-process.
pub const API_BASE: &str = "http://connectors.internal/api/v1";

/// The arguments of `request`: its body as a JSON object, empty if it has
/// none.
///
/// # Errors
///
/// [`ConnectorError::InvalidInput`] if the body is not a JSON object.
pub fn arguments(request: &ToolRequest) -> Result<Map<String, Value>, ConnectorError> {
    if request.body.trim().is_empty() {
        Ok(Map::new())
    } else {
        request.json()
    }
}

/// The profile the host says `request` is made as.
///
/// # Errors
///
/// [`ConnectorError::Internal`] if the host did not say: this connector
/// must be loaded to act as the calling profile.
pub fn profile(request: &ToolRequest) -> Result<&str, ConnectorError> {
    request.profile().ok_or_else(|| {
        ConnectorError::Internal("the host did not say which profile this call is for".into())
    })
}

/// `body` without the keys in `keys`.
#[must_use]
pub fn without(body: &Map<String, Value>, keys: &[&str]) -> Value {
    Value::Object(
        body.iter()
            .filter(|(key, _)| !keys.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

/// `path` with the query parameters of `body` named in `names`, those given
/// as text or numbers.
#[must_use]
pub fn with_query(path: String, body: &Map<String, Value>, names: &[&str]) -> String {
    let pairs: Vec<String> = names
        .iter()
        .filter_map(|name| {
            let value = match body.get(*name)? {
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                _ => return None,
            };
            Some(format!("{name}={}", encode(&value)))
        })
        .collect();
    if pairs.is_empty() {
        path
    } else {
        format!("{path}?{}", pairs.join("&"))
    }
}

/// The tool result of the API's `response`: its JSON on success, and its
/// `error` (with each input's problem) as a tool error otherwise, so the
/// model sees what to fix.
///
/// # Errors
///
/// [`ConnectorError::Upstream`] if the body is not JSON.
pub fn answer(response: &Response) -> Result<ToolResponse, ConnectorError> {
    let ok = (200..300).contains(&response.status);
    if response.body.is_empty() {
        return Ok(if ok {
            ToolResponse::text("Done.")
        } else {
            ToolResponse::error(format!("The server answered {}", response.status))
        });
    }
    let body: Value = response.json()?;
    if ok {
        return ToolResponse::structured(&body);
    }
    let mut message = body["error"].as_str().map_or_else(
        || format!("The server answered {}", response.status),
        str::to_owned,
    );
    for problem in body["problems"].as_array().into_iter().flatten() {
        let name = problem["name"].as_str().unwrap_or_default();
        let why = problem["message"].as_str().unwrap_or_default();
        let _ = write!(message, "\n- {name}: {why}");
    }
    Ok(ToolResponse::error(message))
}

/// Percent-encodes everything but RFC 3986 unreserved characters, so a name
/// can't step out of its path segment.
#[must_use]
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
#[path = "internal_tests.rs"]
mod tests;
