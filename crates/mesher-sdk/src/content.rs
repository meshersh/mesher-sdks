// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! Builders for the JSON that `read-resource` and `get-prompt` return.

use serde_json::json;

/// A `read-resource` result holding one text resource: a JSON array with one
/// MCP `TextResourceContents`.
#[must_use]
pub fn text_resource(uri: &str, mime_type: &str, text: &str) -> String {
    json!([{ "uri": uri, "mimeType": mime_type, "text": text }]).to_string()
}

/// A `get-prompt` result with one user message: a JSON MCP
/// `GetPromptResult`.
#[must_use]
pub fn user_prompt(description: &str, text: &str) -> String {
    json!({
        "description": description,
        "messages": [{ "role": "user", "content": { "type": "text", "text": text } }],
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn parsed(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn builds_a_text_resource() {
        assert_eq!(
            parsed(&text_resource("echo://readme", "text/plain", "hi")),
            json!([{"uri": "echo://readme", "mimeType": "text/plain", "text": "hi"}])
        );
    }

    #[test]
    fn builds_a_user_prompt() {
        assert_eq!(
            parsed(&user_prompt("Say it", "say hi")),
            json!({
                "description": "Say it",
                "messages": [{"role": "user", "content": {"type": "text", "text": "say hi"}}]
            })
        );
    }
}
