// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! Plain Rust mirrors of the `mesher:connector/types` WIT interface, so
//! connector logic can be unit-tested on the host.

use std::fmt;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::skills::Skills;

/// A connector: implement this and pass the type to
/// [`export_connector!`](crate::export_connector).
pub trait Connector {
    /// Runs one tool. The host has already checked the request against the
    /// tool's schemas.
    ///
    /// # Errors
    ///
    /// A [`ConnectorError`] when the call cannot produce a tool result. A
    /// tool that ran and failed should return [`ToolResponse::error`]
    /// instead.
    fn call_tool(request: ToolRequest) -> Result<ToolResponse, ConnectorError>;

    /// Reads a resource and returns a JSON array of MCP `ResourceContents`
    /// (see [`content::text_resource`](crate::content::text_resource)).
    /// The default has no resources.
    ///
    /// # Errors
    ///
    /// [`ConnectorError::NotFound`] for an unknown URI.
    fn read_resource(uri: &str) -> Result<String, ConnectorError> {
        Err(ConnectorError::NotFound(format!("no resource {uri}")))
    }

    /// Renders a prompt and returns a JSON MCP `GetPromptResult` (see
    /// [`content::user_prompt`](crate::content::user_prompt)). `args` is a
    /// JSON object of string arguments. The default has no prompts.
    ///
    /// # Errors
    ///
    /// [`ConnectorError::NotFound`] for an unknown prompt.
    fn get_prompt(name: &str, args: &str) -> Result<String, ConnectorError> {
        let _ = args;
        Err(ConnectorError::NotFound(format!("no prompt {name}")))
    }

    /// The skills the connector serves (SEP-2640): the set
    /// [`skills!`](crate::skills!) builds. The manifest must also set
    /// `"skills": true`, or the host never asks. The default has none.
    /// Reads of their `skill://` files are answered before
    /// [`read_resource`](Self::read_resource) is called.
    #[must_use]
    fn skills() -> &'static Skills {
        &Skills::NONE
    }

    /// Lists the skills: a JSON array of SEP-2640 skill entries. The default
    /// lists [`skills`](Self::skills).
    ///
    /// # Errors
    ///
    /// A [`ConnectorError`] when they cannot be listed.
    fn list_skills() -> Result<String, ConnectorError> {
        Ok(Self::skills().list())
    }

    /// The JSON entry of the skill whose `SKILL.md` is at `uri`, listed or
    /// not. The default looks in [`skills`](Self::skills).
    ///
    /// # Errors
    ///
    /// [`ConnectorError::NotFound`] if there is no such skill.
    fn get_skill(uri: &str) -> Result<String, ConnectorError> {
        Self::skills().get(uri)
    }

    /// A JSON array of the MCP `Resource`s directly inside the directory at
    /// `uri`. The default looks in [`skills`](Self::skills).
    ///
    /// # Errors
    ///
    /// [`ConnectorError::NotFound`] if it is not a directory of a skill.
    fn read_skill_directory(uri: &str) -> Result<String, ConnectorError> {
        Self::skills().directory(uri)
    }
}

/// A tool call (WIT `tool-request`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolRequest {
    /// The tool name, as listed in the manifest.
    pub tool: String,
    /// The request body: a JSON object.
    pub body: String,
    /// Query arguments, in the order the caller gave them.
    pub query: Vec<(String, String)>,
    /// Headers. Names are lowercase.
    pub headers: Vec<(String, String)>,
}

impl ToolRequest {
    /// Parses the body into `T`.
    ///
    /// # Errors
    ///
    /// [`ConnectorError::InvalidInput`] if the body does not fit `T`.
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, ConnectorError> {
        serde_json::from_str(&self.body)
            .map_err(|err| ConnectorError::InvalidInput(format!("body: {err}")))
    }

    /// The last value of query argument `key`.
    #[must_use]
    pub fn query(&self, key: &str) -> Option<&str> {
        last(&self.query, key)
    }

    /// The last value of header `name`, which must be lowercase.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        last(&self.headers, name)
    }

    /// The profile the call is made as, from [`PROFILE_HEADER`]: only a
    /// built-in connector that acts as the calling profile gets it.
    #[must_use]
    pub fn profile(&self) -> Option<&str> {
        self.header(PROFILE_HEADER)
    }

    /// Where the call came from, from the header the host always sets
    /// ([`CHANNEL_HEADER`]). Without it (a unit test, say) the stricter
    /// [`Channel::Mcp`].
    #[must_use]
    pub fn channel(&self) -> Channel {
        match self.header(CHANNEL_HEADER) {
            Some("cli") => Channel::Cli,
            _ => Channel::Mcp,
        }
    }
}

/// The request header the host sets on a tool call of a built-in connector
/// that acts as the calling profile, with the profile's name. A caller
/// can't set it: the host drops any copy it sends.
pub const PROFILE_HEADER: &str = "x-mesher-profile";

/// The request header the host sets on every tool call to say where it
/// came from: `cli` or `mcp`. A caller can't set it: the host drops any
/// copy it sends.
pub const CHANNEL_HEADER: &str = "x-mesher-channel";

/// Where a tool call came from. The CLI runs on the user's own machine,
/// under larger limits, so a connector may allow it more work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Channel {
    /// The server: MCP clients and the web UI.
    #[default]
    Mcp,
    /// The `connectors` command.
    Cli,
}

fn last<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// The result of a tool call (WIT `tool-response`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolResponse {
    /// A JSON array of MCP `ContentBlock`s.
    pub content: String,
    /// A JSON object matching the tool's `outputSchema`, if it has one.
    pub structured: Option<String>,
    /// The tool ran but failed.
    pub is_error: bool,
}

impl ToolResponse {
    /// A successful result with one text block.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            content: text_blocks(&text.into()),
            structured: None,
            is_error: false,
        }
    }

    /// A tool error (`isError: true`) with one text block.
    #[must_use]
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            is_error: true,
            ..Self::text(text)
        }
    }

    /// A successful result carrying `value` as structured content, plus its
    /// JSON text as a text block for clients that ignore structured content.
    ///
    /// # Errors
    ///
    /// [`ConnectorError::Internal`] if `value` does not serialise to a JSON
    /// object.
    pub fn structured(value: &impl Serialize) -> Result<Self, ConnectorError> {
        match serde_json::to_value(value) {
            Ok(value @ Value::Object(_)) => {
                let text = value.to_string();
                Ok(Self {
                    content: text_blocks(&text),
                    structured: Some(text),
                    is_error: false,
                })
            }
            Ok(other) => Err(ConnectorError::Internal(format!(
                "structured content must be a JSON object, got {other}"
            ))),
            Err(err) => Err(ConnectorError::Internal(format!(
                "structured content: {err}"
            ))),
        }
    }
}

fn text_blocks(text: &str) -> String {
    json!([{ "type": "text", "text": text }]).to_string()
}

/// A failure reported as an error rather than a tool result (WIT
/// `connector-error`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectorError {
    /// The tool, resource or prompt does not exist.
    NotFound(String),
    /// The connector rejected the input.
    InvalidInput(String),
    /// An upstream service failed.
    Upstream(String),
    /// A bug or unexpected state in the connector.
    Internal(String),
}

impl fmt::Display for ConnectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, message) = match self {
            Self::NotFound(m) => ("not found", m),
            Self::InvalidInput(m) => ("invalid input", m),
            Self::Upstream(m) => ("upstream error", m),
            Self::Internal(m) => ("internal error", m),
        };
        write!(f, "{kind}: {message}")
    }
}

impl std::error::Error for ConnectorError {}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[test]
    fn the_channel_comes_from_its_header() {
        let mut request = ToolRequest::default();
        assert_eq!(request.channel(), Channel::Mcp);
        request.headers.push((CHANNEL_HEADER.into(), "cli".into()));
        assert_eq!(request.channel(), Channel::Cli);
        request
            .headers
            .push((CHANNEL_HEADER.into(), "other".into()));
        assert_eq!(request.channel(), Channel::Mcp);
    }

    #[test]
    fn the_profile_comes_from_its_header() {
        let mut request = ToolRequest::default();
        assert_eq!(request.profile(), None);
        request.headers.push((PROFILE_HEADER.into(), "work".into()));
        assert_eq!(request.profile(), Some("work"));
    }

    struct Bare;

    impl Connector for Bare {
        fn call_tool(request: ToolRequest) -> Result<ToolResponse, ConnectorError> {
            Ok(ToolResponse::text(request.tool))
        }
    }

    #[test]
    fn default_connector_has_no_resources_or_prompts() {
        assert_eq!(
            Bare::call_tool(ToolRequest {
                tool: "t".into(),
                ..ToolRequest::default()
            }),
            Ok(ToolResponse::text("t"))
        );
        assert_eq!(
            Bare::read_resource("x://y"),
            Err(ConnectorError::NotFound("no resource x://y".into()))
        );
        assert_eq!(
            Bare::get_prompt("p", "{}"),
            Err(ConnectorError::NotFound("no prompt p".into()))
        );
    }

    #[test]
    fn default_connector_has_no_skills() {
        assert_eq!(Bare::list_skills(), Ok("[]".into()));
        assert_eq!(
            Bare::get_skill("skill://a/SKILL.md"),
            Err(ConnectorError::NotFound(
                "no skill skill://a/SKILL.md".into()
            ))
        );
        assert_eq!(
            Bare::read_skill_directory("skill://a"),
            Err(ConnectorError::NotFound("no directory skill://a".into()))
        );
    }

    #[test]
    fn request_parses_body_and_finds_last_values() {
        #[derive(Debug, Deserialize, PartialEq)]
        struct Body {
            n: u8,
        }
        let request = ToolRequest {
            tool: "t".into(),
            body: r#"{"n":7}"#.into(),
            query: vec![("a".into(), "1".into()), ("a".into(), "2".into())],
            headers: vec![("x-k".into(), "v".into())],
        };
        assert_eq!(request.json::<Body>(), Ok(Body { n: 7 }));
        assert_eq!(request.query("a"), Some("2"));
        assert_eq!(request.query("b"), None);
        assert_eq!(request.header("x-k"), Some("v"));

        let bad = ToolRequest {
            body: "[]".into(),
            ..request
        };
        let result = bad.json::<Body>();
        assert!(
            matches!(&result, Err(ConnectorError::InvalidInput(m)) if m.starts_with("body: ")),
            "{result:?}"
        );
    }

    fn parsed(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn responses_build_content_blocks() {
        let text = ToolResponse::text("hi \"x\"");
        assert_eq!(
            parsed(&text.content),
            json!([{"type": "text", "text": "hi \"x\""}])
        );
        assert_eq!((text.structured, text.is_error), (None, false));

        let error = ToolResponse::error("boom");
        assert_eq!(
            parsed(&error.content),
            json!([{"type": "text", "text": "boom"}])
        );
        assert_eq!((error.structured, error.is_error), (None, true));

        let structured = ToolResponse::structured(&json!({"a": 1})).unwrap();
        assert_eq!(
            parsed(&structured.content),
            json!([{"type": "text", "text": "{\"a\":1}"}])
        );
        assert_eq!(structured.structured.as_deref(), Some(r#"{"a":1}"#));
        assert!(!structured.is_error);
    }

    #[test]
    fn structured_content_must_be_an_object() {
        assert_eq!(
            ToolResponse::structured(&[1]),
            Err(ConnectorError::Internal(
                "structured content must be a JSON object, got [1]".into()
            ))
        );
        let map: std::collections::HashMap<(u8, u8), u8> = [((1, 2), 3)].into();
        let result = ToolResponse::structured(&map);
        assert!(
            matches!(&result, Err(ConnectorError::Internal(m)) if m.starts_with("structured content: ")),
            "{result:?}"
        );
    }

    #[test]
    fn errors_display_their_kind() {
        let shown: Vec<String> = [
            ConnectorError::NotFound("a".into()),
            ConnectorError::InvalidInput("b".into()),
            ConnectorError::Upstream("c".into()),
            ConnectorError::Internal("d".into()),
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        assert_eq!(
            shown,
            [
                "not found: a",
                "invalid input: b",
                "upstream error: c",
                "internal error: d"
            ]
        );
    }
}
