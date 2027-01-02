// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use std::fmt;

use crate::McpRevision;

/// The rule a manifest broke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rule {
    /// The manifest does not match `schemas/manifest.schema.json`.
    ManifestSchema,
    /// An MCP sub-object does not match the vendored MCP `$defs` of a revision.
    McpSchema(McpRevision),
    /// `name` is not a valid [`ConnectorId`](crate::ConnectorId).
    ConnectorId,
    /// `version` is not a semantic version.
    Semver,
    /// `group` and `category` are not a group and one of its categories in
    /// [`GROUPS`](crate::taxonomy::GROUPS).
    Classification,
    /// A tool name is reserved by the command grammar.
    ReservedToolName,
    /// A tool name is not camelCase or is longer than 64 characters.
    ToolNameFormat,
    /// Two entries share a name.
    DuplicateName,
    /// An input's `enum` is on a secret or on what is no string, is not 1 to
    /// 64 different values of 1 to 128 characters on one line, or lacks the
    /// input's default.
    InputEnum,
    /// A JSON Schema does not have an object root (`"type": "object"`).
    SchemaRoot,
    /// A JSON Schema declares a dialect other than 2020-12.
    SchemaDialect,
    /// A JSON Schema references a document other than itself.
    RemoteRef,
    /// A JSON Schema does not compile as JSON Schema 2020-12.
    InvalidJsonSchema,
    /// An icon `src` is neither `https:` nor `data:`.
    IconSrc,
    /// A `data:` icon is not a safe PNG or SVG (see [`icon`](crate::icon)).
    IconContent,
    /// A connector has no `data:` icon.
    IconMissing,
    /// An http allowlist entry uses plain http without `allowInsecure`.
    InsecureHttpAllow,
    /// An http allowlist entry is not an http(s) origin.
    InvalidHttpAllow,
    /// `remote.url` is not an http(s) URL on an allowlisted origin.
    RemoteUrl,
    /// `auth.keyUrl` is not an `https:` URL of printable ASCII, or no
    /// scheme takes a key.
    KeyUrl,
    /// `remote.keyCheck` names a tool MCP would not, has arguments that are
    /// too long, or no scheme takes a key for it to check.
    KeyCheck,
    /// A `header` scheme's header name is not a token or is one the host
    /// sets, or its prefix is not printable ASCII, starts with a space or
    /// ends with a letter or digit.
    AuthHeader,
    /// A `basic` scheme's fixed password is not at most 64 printable ASCII
    /// characters, or its `usernameSuffix` is not 1 to 64 of them or holds
    /// `:`.
    AuthBasic,
    /// A remote connector asks for `permissions.fs`, which only a component
    /// can use.
    RemoteFs,
    /// A remote connector asks for `permissions.commands`, which only a
    /// component can use.
    RemoteCommands,
    /// A remote connector asks for `permissions.kv`, which only a component
    /// can use.
    RemoteKv,
    /// `permissions.commands` without `permissions.fs` `readwrite`: a
    /// machine tool works in the connector's own directory.
    CommandsNeedFs,
    /// A workflow asks for something only a connector has: tools, auth,
    /// inputs, a remote server, network, files, machine tools or the
    /// key-value store.
    WorkflowShape,
    /// A workflow's steps do not make a graph: an undeclared start or
    /// target, a repeated or badly named step, or one nothing leads to.
    WorkflowGraph,
    /// The `workflow.settings` schema is over 32 KiB, or could hold a
    /// secret: `writeOnly: true`, `format: "password"`, or a property
    /// named like a token, secret, password or API key.
    WorkflowSettings,
    /// The manifest passed every check but does not fit the domain model.
    Model,
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = match self {
            Self::ManifestSchema => "manifest-schema",
            Self::McpSchema(revision) => return write!(f, "mcp-schema-{revision}"),
            Self::ConnectorId => "connector-id",
            Self::Semver => "semver",
            Self::Classification => "classification",
            Self::ReservedToolName => "reserved-tool-name",
            Self::ToolNameFormat => "tool-name-format",
            Self::DuplicateName => "duplicate-name",
            Self::InputEnum => "input-enum",
            Self::SchemaRoot => "schema-root",
            Self::SchemaDialect => "schema-dialect",
            Self::RemoteRef => "remote-ref",
            Self::InvalidJsonSchema => "invalid-json-schema",
            Self::IconSrc => "icon-src",
            Self::IconContent => "icon-content",
            Self::IconMissing => "icon-missing",
            Self::InsecureHttpAllow => "insecure-http-allow",
            Self::InvalidHttpAllow => "invalid-http-allow",
            Self::RemoteUrl => "remote-url",
            Self::KeyUrl => "key-url",
            Self::KeyCheck => "key-check",
            Self::AuthHeader => "auth-header",
            Self::AuthBasic => "auth-basic",
            Self::RemoteFs => "remote-fs",
            Self::RemoteCommands => "remote-commands",
            Self::RemoteKv => "remote-kv",
            Self::CommandsNeedFs => "commands-need-fs",
            Self::WorkflowShape => "workflow-shape",
            Self::WorkflowGraph => "workflow-graph",
            Self::WorkflowSettings => "workflow-settings",
            Self::Model => "model",
        };
        f.write_str(code)
    }
}

/// One way a manifest is invalid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestViolation {
    /// JSON Pointer (RFC 6901) to the offending value; empty for the root.
    pub path: String,
    /// The rule that was broken.
    pub rule: Rule,
    /// What is wrong, for a human.
    pub message: String,
}

impl fmt::Display for ManifestViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = if self.path.is_empty() {
            "/"
        } else {
            &self.path
        };
        write!(f, "{path}: {} [{}]", self.message, self.rule)
    }
}

/// Every violation found in a manifest. Never empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestViolations(Vec<ManifestViolation>);

impl ManifestViolations {
    pub(crate) fn new(violations: Vec<ManifestViolation>) -> Self {
        debug_assert_ne!(violations, []);
        Self(violations)
    }

    /// The violations, in the order they were found.
    #[must_use]
    pub fn as_slice(&self) -> &[ManifestViolation] {
        &self.0
    }

    /// Takes the violations out.
    #[must_use]
    pub fn into_vec(self) -> Vec<ManifestViolation> {
        self.0
    }
}

impl fmt::Display for ManifestViolations {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid manifest ({} violations)", self.0.len())?;
        for violation in &self.0 {
            write!(f, "\n  {violation}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ManifestViolations {}

/// Appends `token` to the JSON Pointer `base`, escaping `~` and `/`.
pub(crate) fn pointer(base: &str, token: impl fmt::Display) -> String {
    let token = token.to_string().replace('~', "~0").replace('/', "~1");
    format!("{base}/{token}")
}

/// Whether `text` is a JSON pointer (RFC 6901): empty, or `/` tokens in
/// which `~` is only `~0` or `~1`.
#[must_use]
pub fn is_json_pointer(text: &str) -> bool {
    (text.is_empty() || text.starts_with('/'))
        && text
            .split('~')
            .skip(1)
            .all(|rest| rest.starts_with('0') || rest.starts_with('1'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_codes() {
        let cases = [
            (Rule::ManifestSchema, "manifest-schema"),
            (
                Rule::McpSchema(McpRevision::V2026_07_28),
                "mcp-schema-2026-07-28",
            ),
            (
                Rule::McpSchema(McpRevision::V2025_11_25),
                "mcp-schema-2025-11-25",
            ),
            (Rule::ConnectorId, "connector-id"),
            (Rule::Semver, "semver"),
            (Rule::Classification, "classification"),
            (Rule::ReservedToolName, "reserved-tool-name"),
            (Rule::ToolNameFormat, "tool-name-format"),
            (Rule::DuplicateName, "duplicate-name"),
            (Rule::InputEnum, "input-enum"),
            (Rule::SchemaRoot, "schema-root"),
            (Rule::SchemaDialect, "schema-dialect"),
            (Rule::RemoteRef, "remote-ref"),
            (Rule::InvalidJsonSchema, "invalid-json-schema"),
            (Rule::IconSrc, "icon-src"),
            (Rule::IconContent, "icon-content"),
            (Rule::IconMissing, "icon-missing"),
            (Rule::InsecureHttpAllow, "insecure-http-allow"),
            (Rule::InvalidHttpAllow, "invalid-http-allow"),
            (Rule::RemoteUrl, "remote-url"),
            (Rule::KeyUrl, "key-url"),
            (Rule::KeyCheck, "key-check"),
            (Rule::AuthHeader, "auth-header"),
            (Rule::AuthBasic, "auth-basic"),
            (Rule::RemoteFs, "remote-fs"),
            (Rule::RemoteCommands, "remote-commands"),
            (Rule::RemoteKv, "remote-kv"),
            (Rule::CommandsNeedFs, "commands-need-fs"),
            (Rule::WorkflowShape, "workflow-shape"),
            (Rule::WorkflowGraph, "workflow-graph"),
            (Rule::WorkflowSettings, "workflow-settings"),
            (Rule::Model, "model"),
        ];
        for (rule, code) in cases {
            assert_eq!(rule.to_string(), code);
        }
    }

    #[test]
    fn displays_every_violation() {
        let violations = ManifestViolations::new(vec![
            ManifestViolation {
                path: String::new(),
                rule: Rule::ManifestSchema,
                message: "bad root".into(),
            },
            ManifestViolation {
                path: "/tools/0/name".into(),
                rule: Rule::ReservedToolName,
                message: "reserved".into(),
            },
        ]);
        assert_eq!(
            violations.to_string(),
            "invalid manifest (2 violations)\n  /: bad root [manifest-schema]\n  \
             /tools/0/name: reserved [reserved-tool-name]"
        );
        assert_eq!(violations.as_slice().len(), 2);
        assert_eq!(violations.into_vec()[1].rule, Rule::ReservedToolName);
    }

    #[test]
    fn pointer_escapes_tokens() {
        assert_eq!(pointer("", "tools"), "/tools");
        assert_eq!(pointer("/tools", 3), "/tools/3");
        assert_eq!(pointer("/_meta", "a/b~c"), "/_meta/a~1b~0c");
    }
}
