// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! The typed manifest (docs/PLAN.md §6.4). Build one with
//! [`Manifest::from_json`](crate::Manifest::from_json), which validates first;
//! these types alone accept shapes that the validation rules reject.

use std::collections::BTreeMap;

use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::taxonomy::Classification;
use crate::workflow::WorkflowSpec;
use crate::{ConnectorId, McpRevision, OAuthScope};

/// The only `manifestVersion` this host understands.
pub const MANIFEST_VERSION: u32 = 1;

/// The wasm custom section that carries a component's `manifest.json`
/// (docs/PLAN.md D10).
pub const MANIFEST_SECTION: &str = "mesher:manifest";

/// A connector's `manifest.json`: MCP metadata plus auth, inputs,
/// permissions and limits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    /// The manifest meta-schema URI, for editors.
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// Always [`MANIFEST_VERSION`].
    pub manifest_version: u32,
    /// The MCP revision the metadata was written against.
    pub mcp_version: McpRevision,
    /// The connector id.
    pub name: ConnectorId,
    /// A display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The connector's version.
    pub version: Version,
    /// What the connector does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The slug of the [`Group`](crate::taxonomy::Group) it is filed under.
    pub group: String,
    /// The slug of the [`Category`](crate::taxonomy::Category) of that
    /// group it is filed under.
    pub category: String,
    /// Guidance for the model using the connector: when to call it, how its
    /// tools fit together, and any conventions it follows. The public
    /// catalogue lists only connectors that carry instructions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    /// The upstream service's website.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website_url: Option<String>,
    /// Icons for the connector.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub icons: Vec<Icon>,
    /// The tools the connector exports.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolDescriptor>,
    /// Static resources.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resources: Vec<ResourceDescriptor>,
    /// Parameterised resources.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_templates: Vec<ResourceTemplateDescriptor>,
    /// Prompts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prompts: Vec<PromptDescriptor>,
    /// Whether the connector serves Agent Skills (SEP-2640): a component
    /// through its `skills` export, a remote server through `skills/list`.
    /// The host only asks connectors that say so (docs/PLAN.md §5.13).
    #[serde(default, skip_serializing_if = "is_default")]
    pub skills: bool,
    /// How the connector authenticates to its upstream service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<AuthRequirements>,
    /// Values the user supplies at install time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<Input>,
    /// What the connector may reach.
    #[serde(default, skip_serializing_if = "is_default")]
    pub permissions: Permissions,
    /// Resource limits the connector asks for.
    #[serde(default, skip_serializing_if = "is_default")]
    pub limits: Limits,
    /// The remote MCP server that serves this connector, for a connector
    /// that has no component (docs/PLAN.md §6.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<Remote>,
    /// The steps of a workflow (docs/PLAN.md §6.15). A component with this
    /// block is a workflow, not a connector: it declares no tools of its
    /// own (the host adds its run tools), and asks for no
    /// network, auth, inputs, files or machine tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<WorkflowSpec>,
}

impl Manifest {
    /// Where it is filed: its group and category, or `None` when they are
    /// not in [`GROUPS`](crate::taxonomy::GROUPS), which
    /// [`Manifest::from_json`] never lets through.
    #[must_use]
    pub fn classification(&self) -> Option<Classification> {
        Classification::parse(&self.group, &self.category).ok()
    }

    /// Whether this is a workflow rather than a connector.
    #[must_use]
    pub fn is_workflow(&self) -> bool {
        self.workflow.is_some()
    }
}

/// A remote MCP server that a connector proxies (docs/PLAN.md §6.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Remote {
    /// Its Streamable HTTP endpoint.
    pub url: String,
    /// A read-only tool the host calls when a key is saved, for a server
    /// that lists its tools for any key and refuses a wrong one only when a
    /// tool is called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_check: Option<KeyCheck>,
}

/// The call that tells whether a remote server takes a key: a read-only
/// tool, by its name on the server, with its arguments.
///
/// ```json
/// "keyCheck": { "tool": "list_workspaces" }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeyCheck {
    /// The tool's name on the server.
    pub tool: String,
    /// Its arguments: an object, empty when left out.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub arguments: serde_json::Map<String, Value>,
}

/// An MCP `Icon`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Icon {
    /// An `https:` URL or a `data:` URI.
    pub src: String,
    /// The MIME type, when `src` does not make it clear.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// Sizes such as `48x48` or `any`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sizes: Vec<String>,
    /// The theme the icon is drawn for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<IconTheme>,
}

/// The theme an [`Icon`] is drawn for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconTheme {
    /// For light backgrounds.
    Light,
    /// For dark backgrounds.
    Dark,
}

/// An MCP `Tool` plus the connectors `_meta` extension.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolDescriptor {
    /// camelCase, unique within the connector.
    pub name: String,
    /// A display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What the tool does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// JSON Schema 2020-12 of the request body.
    pub input_schema: Value,
    /// JSON Schema 2020-12 of the structured result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    /// Behaviour hints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<ToolAnnotations>,
    /// Icons for the tool.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub icons: Vec<Icon>,
    /// The connectors extension in MCP `_meta`.
    #[serde(rename = "_meta", default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<ToolMeta>,
}

impl ToolDescriptor {
    /// The query string schema, if the tool declares one.
    #[must_use]
    pub fn query_schema(&self) -> Option<&Value> {
        self.io().and_then(|io| io.query_schema.as_ref())
    }

    /// The request headers schema, if the tool declares one.
    #[must_use]
    pub fn headers_schema(&self) -> Option<&Value> {
        self.io().and_then(|io| io.headers_schema.as_ref())
    }

    /// The request body properties that carry a file: strings with
    /// `"contentEncoding": "base64"`, as dot paths such as
    /// `attachment.data`. Arrays are not searched.
    #[must_use]
    pub fn file_inputs(&self) -> Vec<String> {
        base64_paths(&self.input_schema)
    }

    /// The structured result properties that carry a file, as for
    /// [`file_inputs`](Self::file_inputs).
    #[must_use]
    pub fn file_outputs(&self) -> Vec<String> {
        self.output_schema.as_ref().map_or_default(base64_paths)
    }

    /// The name the remote MCP server knows the tool by: the one it was
    /// renamed from, or else its own.
    #[must_use]
    pub fn remote_name(&self) -> &str {
        self.meta
            .as_ref()
            .and_then(|meta| meta.remote.as_ref())
            .map_or(&self.name, |remote| &remote.name)
    }

    fn io(&self) -> Option<&ToolIo> {
        self.meta.as_ref().and_then(|meta| meta.io.as_ref())
    }
}

/// The dot paths of the base64 strings in an object schema, sorted.
fn base64_paths(schema: &Value) -> Vec<String> {
    fn walk(schema: &Value, prefix: &str, paths: &mut Vec<String>) {
        let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
            return;
        };
        for (name, property) in properties {
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}.{name}")
            };
            if property.get("contentEncoding").and_then(Value::as_str) == Some("base64") {
                paths.push(path);
            } else {
                walk(property, &path, paths);
            }
        }
    }
    let mut paths = Vec::new();
    walk(schema, "", &mut paths);
    paths.sort();
    paths
}

/// The `_meta` key that carries [`ToolIo`].
pub const TOOL_IO_META_KEY: &str = "mesher.sh/io";

/// The `_meta` key that carries [`RemoteTool`].
pub const TOOL_REMOTE_META_KEY: &str = "mesher.sh/remote";

/// A tool's `_meta`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolMeta {
    /// Schemas for the parts of a request that `inputSchema` does not cover.
    #[serde(
        rename = "mesher.sh/io",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub io: Option<ToolIo>,
    /// The remote tool this one stands for.
    #[serde(
        rename = "mesher.sh/remote",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub remote: Option<RemoteTool>,
}

/// The tool of a remote MCP server that a renamed tool stands for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteTool {
    /// Its name on the server.
    pub name: String,
}

/// Schemas for a tool's query string (`-q`) and headers (`-h`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolIo {
    /// JSON Schema 2020-12 of the query parameters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_schema: Option<Value>,
    /// JSON Schema 2020-12 of the headers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers_schema: Option<Value>,
}

/// MCP `ToolAnnotations`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolAnnotations {
    /// A display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The tool does not change its environment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_hint: Option<bool>,
    /// The tool may destroy data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive_hint: Option<bool>,
    /// Repeating a call has no further effect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotent_hint: Option<bool>,
    /// The tool reaches outside the connector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_world_hint: Option<bool>,
}

/// MCP `Annotations` on resources.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Annotations {
    /// Who the content is for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audience: Vec<Role>,
    /// Importance from 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<f64>,
    /// An ISO 8601 timestamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
}

/// An MCP `Role`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// The human.
    User,
    /// The model.
    Assistant,
}

/// An MCP `Resource`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResourceDescriptor {
    /// The resource URI.
    pub uri: String,
    /// A programmatic name.
    pub name: String,
    /// A display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What the resource holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The MIME type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// The size in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Audience and priority hints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<Annotations>,
    /// Icons for the resource.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub icons: Vec<Icon>,
}

/// An MCP `ResourceTemplate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResourceTemplateDescriptor {
    /// An RFC 6570 URI template.
    pub uri_template: String,
    /// A programmatic name.
    pub name: String,
    /// A display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What the resources hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The MIME type of every matching resource.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// Audience and priority hints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<Annotations>,
    /// Icons for the template.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub icons: Vec<Icon>,
}

/// An MCP `Prompt`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PromptDescriptor {
    /// Unique within the connector.
    pub name: String,
    /// A display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What the prompt does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The arguments it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<PromptArgument>,
    /// Icons for the prompt.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub icons: Vec<Icon>,
}

/// An MCP `PromptArgument`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PromptArgument {
    /// The argument name.
    pub name: String,
    /// A display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What the argument is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Whether the argument must be given.
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
}

/// How a connector authenticates to its upstream service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthRequirements {
    /// Calls fail until a credential is configured.
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    /// Where the user creates the key or token that a `header`, `bearer`,
    /// `query` or `basic` scheme takes: an `https:` URL, such as the
    /// vendor's page on API keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_url: Option<String>,
    /// Accepted schemes, preferred first.
    pub schemes: Vec<AuthScheme>,
}

impl AuthRequirements {
    /// The same requirements, with every OAuth 2.0 scheme asking for
    /// `scopes` too.
    #[must_use]
    pub fn asking(mut self, scopes: &[&str]) -> Self {
        for scheme in &mut self.schemes {
            if let AuthScheme::OAuth2 { scopes: asked, .. } = scheme {
                for scope in scopes {
                    if !asked.iter().any(|asked| asked.name == *scope) {
                        asked.push(OAuthScope::named(*scope));
                    }
                }
            }
        }
        self
    }

    /// Whether every OAuth 2.0 scheme asks for all of `scopes`.
    #[must_use]
    pub fn asks(&self, scopes: &[&str]) -> bool {
        self.schemes.iter().all(|scheme| match scheme {
            AuthScheme::OAuth2 { scopes: asked, .. } => scopes
                .iter()
                .all(|scope| asked.iter().any(|asked| asked.name == *scope)),
            _ => true,
        })
    }
}

/// One way to authenticate upstream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
#[allow(clippy::large_enum_variant)]
pub enum AuthScheme {
    /// OAuth 2.0.
    #[serde(rename = "oauth2", rename_all = "camelCase")]
    OAuth2 {
        /// Supported grants.
        grants: Vec<OAuthGrant>,
        /// Required for `authorization_code`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        authorization_url: Option<String>,
        /// The token endpoint.
        token_url: String,
        /// Scopes to request, each with what it is for when described.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        scopes: Vec<OAuthScope>,
        /// Use PKCE with `authorization_code`.
        #[serde(default, skip_serializing_if = "is_false")]
        pkce: bool,
        /// The client must have a secret.
        #[serde(default, skip_serializing_if = "is_false")]
        client_secret_required: bool,
        /// Extra authorization request parameters.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        extra_auth_params: BTreeMap<String, String>,
        /// Where to put the access token; defaults to a bearer header.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inject: Option<Injection>,
        /// The RFC 8707 resource indicator sent with the authorization,
        /// token and refresh requests.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resource: Option<String>,
        /// The RFC 7591 registration endpoint. With one, a login that has
        /// no OAuth client registers one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        registration_url: Option<String>,
        /// The authorization server's issuer identifier (RFC 8414). A
        /// sign-in checks the `iss` of the redirect against it (RFC 9207);
        /// without one, `iss` must share the authorization endpoint's origin.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        issuer: Option<String>,
    },
    /// A token in a named header, e.g. `X-Api-Key`.
    Header {
        /// The header name.
        name: String,
        /// Text before the token, e.g. `Token `.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        prefix: String,
        /// A second key the service wants with the first, in a header of
        /// its own, such as Datadog's application key next to its API key.
        /// The two are one credential: given, replaced and removed
        /// together.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        second: Option<HeaderKey>,
    },
    /// `Authorization: Bearer <token>`.
    Bearer,
    /// A token in a query parameter, e.g. `?token=`.
    Query {
        /// The parameter name.
        param: String,
    },
    /// HTTP Basic (RFC 7617): the host sends
    /// `Authorization: Basic base64(username ":" password)`, built from
    /// the user's credential. The user gives a username and a password, or
    /// only the username when the scheme fixes the password, as for a
    /// service that takes an API key as the username. New in 0.8.0: a host
    /// built on an older mesher-manifest refuses the manifest.
    #[serde(rename_all = "camelCase")]
    Basic {
        /// A fixed password, not a secret, such as `X`; may be empty.
        /// With one, the user gives only the username.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
        /// Text the host appends to the username the user gives, such as
        /// `/token`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        username_suffix: Option<String>,
    },
}

impl AuthScheme {
    /// Whether the scheme takes a key the user gives: `header`, `bearer`,
    /// `query` or `basic`.
    #[must_use]
    pub fn takes_key(&self) -> bool {
        !matches!(self, Self::OAuth2 { .. })
    }

    /// Whether the user's credential holds two keys: a `header` scheme with
    /// a `second` key, or a `basic` scheme without a fixed password (the
    /// username, then the password).
    #[must_use]
    pub fn takes_two_keys(&self) -> bool {
        matches!(
            self,
            Self::Header {
                second: Some(_),
                ..
            } | Self::Basic { password: None, .. }
        )
    }
}

/// The header of the second key of a [`AuthScheme::Header`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HeaderKey {
    /// The header name; not the first key's.
    pub name: String,
    /// Text before the key.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
}

/// An OAuth 2.0 grant type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OAuthGrant {
    /// Authorization code, with a browser.
    AuthorizationCode,
    /// Client credentials, machine to machine.
    ClientCredentials,
}

/// Where the host puts a credential on outbound requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Injection {
    /// Header or query parameter.
    #[serde(rename = "in")]
    pub location: InjectionLocation,
    /// The header or parameter name.
    pub name: String,
    /// Text before the token.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
}

/// Where an [`Injection`] goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InjectionLocation {
    /// A request header.
    Header,
    /// A query parameter.
    Query,
}

/// A value the user supplies at install time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    /// `^[a-z][a-z0-9_]{0,63}$`, unique within the manifest.
    pub name: String,
    /// A display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Help text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The value's type.
    #[serde(rename = "type")]
    pub kind: InputKind,
    /// Never shown, logged or collected through form elicitation.
    #[serde(default, skip_serializing_if = "is_false")]
    pub secret: bool,
    /// The connector cannot run without it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    /// The value used when none is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    /// The only values a string may have, in the order a form offers them;
    /// empty when it may be any.
    #[serde(default, rename = "enum", skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

/// The primitive type of an [`Input`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InputKind {
    /// Text.
    String,
    /// Any number.
    Number,
    /// A whole number.
    Integer,
    /// True or false.
    Boolean,
}

/// What a connector may reach.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Permissions {
    /// Outbound HTTP; none when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http: Option<HttpPermissions>,
    /// A private directory on the host; none when absent. The host offers
    /// it only when its operator turned filesystem access on, and installs
    /// such a connector only once the user acknowledged it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fs: Option<FsPermissions>,
    /// Tools of the host's machine the connector runs (docs/PLAN.md
    /// §6.11). It reaches only those the host's operator offers, in its
    /// own directory, and is installed only once the user acknowledged
    /// them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<CommandPermission>,
    /// Whether it may use the key-value store of the calling profile, which
    /// every connector of the profile that asks for it shares. It needs no
    /// [`Grant`].
    #[serde(default, skip_serializing_if = "is_default")]
    pub kv: bool,
}

impl Permissions {
    /// The grants a user must acknowledge before the connector is
    /// installed, in [`Grant`] order; outbound HTTP to a manifest's own
    /// allowlist needs none.
    #[must_use]
    pub fn grants(&self) -> Vec<Grant> {
        let fs = self.fs.iter().map(|_| Grant::Fs);
        let commands = (!self.commands.is_empty()).then_some(Grant::Commands);
        fs.chain(commands).collect()
    }

    /// The machine tool `name`, if the manifest lists it.
    #[must_use]
    pub fn command(&self, name: &str) -> Option<&CommandPermission> {
        self.commands.iter().find(|command| command.name == name)
    }

    /// The grants of [`grants`](Self::grants) missing from `given`.
    #[must_use]
    pub fn missing(&self, given: &[Grant]) -> Vec<Grant> {
        self.grants()
            .into_iter()
            .filter(|grant| !given.contains(grant))
            .collect()
    }
}

/// Access to the connector's own directory on the host, which it sees as
/// [`FS_GUEST_DIR`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FsPermissions {
    /// Whether it may only read, or also write.
    pub access: FsAccess,
}

/// How much of its directory a connector may change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FsAccess {
    /// It reads files and lists directories.
    Read,
    /// It also creates, writes, renames and deletes them.
    ReadWrite,
}

impl FsAccess {
    /// `read` or `readwrite`, as in the manifest.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::ReadWrite => "readwrite",
        }
    }
}

/// A tool of the host's machine a connector runs, by the name the host's
/// setup offers it under.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandPermission {
    /// The tool's name, such as `obscura`.
    pub name: String,
    /// How the connector talks to it.
    pub kind: CommandKind,
}

/// How a connector talks to a machine tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandKind {
    /// It runs the tool as a command line: arguments and stdin in, exit
    /// status, stdout and stderr out.
    Cli,
    /// It sends JSON-RPC requests to the tool, an MCP server on stdio.
    Mcp,
}

impl CommandKind {
    /// `cli` or `mcp`, as in the manifest.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cli => "cli",
            Self::Mcp => "mcp",
        }
    }
}

/// Where a connector with [`FsPermissions`] finds its directory.
pub const FS_GUEST_DIR: &str = "/data";

/// Something a user must acknowledge before a connector that asks for it
/// is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Grant {
    /// [`Permissions::fs`]: files on the host.
    Fs,
    /// [`Permissions::commands`]: tools of the host's machine.
    Commands,
}

impl Grant {
    /// `fs` or `commands`, as the API and the CLI name it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fs => "fs",
            Self::Commands => "commands",
        }
    }

    /// The grant `as_str` names.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Fs, Self::Commands]
            .into_iter()
            .find(|grant| grant.as_str() == name)
    }
}

impl std::fmt::Display for Grant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The outbound HTTP allowlist.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HttpPermissions {
    /// Origins the connector may call.
    pub allow: Vec<HttpAllow>,
}

/// One allowlisted origin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HttpAllow {
    /// An https origin such as `https://api.example.com`.
    Origin(String),
    /// An origin with options; plain http needs `allowInsecure: true`.
    Detailed {
        /// The origin.
        origin: String,
        /// Allow plain http for this origin.
        #[serde(rename = "allowInsecure", default, skip_serializing_if = "is_false")]
        allow_insecure: bool,
    },
}

impl HttpAllow {
    /// The origin string.
    #[must_use]
    pub fn origin(&self) -> &str {
        match self {
            Self::Origin(origin) | Self::Detailed { origin, .. } => origin,
        }
    }

    /// Whether plain http is allowed for this origin.
    #[must_use]
    pub fn allows_insecure(&self) -> bool {
        matches!(
            self,
            Self::Detailed {
                allow_insecure: true,
                ..
            }
        )
    }
}

/// Resource limits a connector asks for; the host caps them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    /// Wall-clock time per call, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// Linear memory, in MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u32>,
    /// Limits for calls from the CLI, which may be higher: the CLI runs on
    /// the user's own machine, under a ceiling of its own. Without them,
    /// the CLI uses the limits above.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli: Option<CliLimits>,
}

/// The limits a connector asks for on the CLI; the host's CLI ceiling caps
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CliLimits {
    /// Wall-clock time per call, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// Linear memory, in MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u32>,
}

impl Limits {
    /// The limits a CLI call asks for: [`cli`](Self::cli) when given, else
    /// these.
    #[must_use]
    pub fn for_cli(self) -> Self {
        self.cli.map_or(self, |cli| Self {
            timeout_ms: cli.timeout_ms,
            memory_mb: cli.memory_mb,
            cli: None,
        })
    }
}

// serde's `skip_serializing_if` passes a reference.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !*value
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn filesystem_access_must_be_acknowledged() {
        let none = Permissions::default();
        assert_eq!(none.grants(), []);
        let fs: Permissions = serde_json::from_value(json!({
            "http": { "allow": ["https://api.example.com"] },
            "fs": { "access": "readwrite" },
        }))
        .unwrap();
        assert_eq!(fs.fs.map(|fs| fs.access.as_str()), Some("readwrite"));
        assert_eq!(fs.grants(), [Grant::Fs]);
        assert_eq!(fs.missing(&[]), [Grant::Fs]);
        assert_eq!(fs.missing(&[Grant::Fs]), []);
        let read: FsPermissions = serde_json::from_value(json!({ "access": "read" })).unwrap();
        assert_eq!(read.access.as_str(), "read");
        assert_eq!(
            serde_json::to_value(read).unwrap(),
            json!({ "access": "read" })
        );
        let wrong = serde_json::from_value::<FsPermissions>(json!({ "access": "write" }));
        assert!(wrong.is_err());
        assert_eq!(Grant::parse("fs"), Some(Grant::Fs));
        assert_eq!(Grant::parse("http"), None);
        assert_eq!(Grant::Fs.to_string(), "fs");
    }

    #[test]
    fn the_key_value_store_is_asked_for_and_needs_no_acknowledgement() {
        let asked: Permissions = serde_json::from_value(json!({ "kv": true })).unwrap();
        assert!(asked.kv && !Permissions::default().kv);
        assert_eq!(asked.grants(), []);
        assert_eq!(serde_json::to_value(&asked).unwrap(), json!({ "kv": true }));
        let none = serde_json::to_value(Permissions::default()).unwrap();
        assert_eq!(none, json!({}));
    }

    #[test]
    fn machine_tools_must_be_acknowledged() {
        let tools: Permissions = serde_json::from_value(json!({
            "fs": { "access": "readwrite" },
            "commands": [
                { "name": "obscura", "kind": "cli" },
                { "name": "rustwright", "kind": "mcp" },
            ],
        }))
        .unwrap();
        assert_eq!(tools.grants(), [Grant::Fs, Grant::Commands]);
        assert_eq!(tools.missing(&[Grant::Fs]), [Grant::Commands]);
        assert_eq!(
            tools.command("rustwright").map(|c| c.kind),
            Some(CommandKind::Mcp)
        );
        assert_eq!(tools.command("ffmpeg"), None);
        assert_eq!(CommandKind::Cli.as_str(), "cli");
        assert_eq!(CommandKind::Mcp.as_str(), "mcp");
        assert_eq!(Grant::parse("commands"), Some(Grant::Commands));
        assert_eq!(Grant::Commands.to_string(), "commands");
        let round = serde_json::to_value(&tools).unwrap();
        assert_eq!(
            round["commands"][1],
            json!({ "name": "rustwright", "kind": "mcp" })
        );
        assert!(
            serde_json::to_value(Permissions::default())
                .unwrap()
                .get("commands")
                .is_none()
        );
        let wrong =
            serde_json::from_value::<CommandPermission>(json!({ "name": "x", "kind": "shell" }));
        assert!(wrong.is_err());
    }

    #[test]
    fn tool_io_accessors() {
        let mut tool: ToolDescriptor = serde_json::from_value(json!({
            "name": "list",
            "inputSchema": { "type": "object" },
            "_meta": { TOOL_IO_META_KEY: {
                "querySchema": { "type": "object", "title": "q" },
                "headersSchema": { "type": "object", "title": "h" }
            } }
        }))
        .unwrap();
        assert_eq!(tool.query_schema().unwrap()["title"], "q");
        assert_eq!(tool.headers_schema().unwrap()["title"], "h");
        tool.meta = Some(ToolMeta {
            io: None,
            remote: None,
        });
        assert!(tool.query_schema().is_none());
        tool.meta = None;
        assert!(tool.headers_schema().is_none());
    }

    #[test]
    fn finds_the_file_properties() {
        let base64 = json!({ "type": "string", "contentEncoding": "base64" });
        let mut tool: ToolDescriptor = serde_json::from_value(json!({
            "name": "send",
            "inputSchema": { "type": "object", "properties": {
                "to": { "type": "string" },
                "data": base64,
                "attachment": { "type": "object", "properties": {
                    "name": { "type": "string" },
                    "content": base64,
                } },
                "parts": { "type": "array", "items": base64 },
                "other": { "type": "string", "contentEncoding": "base32" },
            } },
        }))
        .unwrap();
        assert_eq!(tool.file_inputs(), ["attachment.content", "data"]);
        let outputs = tool.file_outputs();
        assert!(outputs.is_empty(), "{outputs:?}");
        tool.output_schema = Some(json!({ "type": "object", "properties": { "blob": base64 } }));
        assert_eq!(tool.file_outputs(), ["blob"]);
        tool.input_schema = json!({ "type": "object" });
        let inputs = tool.file_inputs();
        assert!(inputs.is_empty(), "{inputs:?}");
    }

    #[test]
    fn the_cli_may_ask_for_other_limits() {
        let limits: Limits = serde_json::from_value(json!({
            "timeoutMs": 5000, "memoryMb": 32,
            "cli": { "timeoutMs": 120_000, "memoryMb": 1024 },
        }))
        .unwrap();
        assert_eq!(
            limits.for_cli(),
            Limits {
                timeout_ms: Some(120_000),
                memory_mb: Some(1024),
                cli: None,
            }
        );
        let plain = Limits {
            cli: None,
            ..limits
        };
        assert_eq!(plain.for_cli(), plain);
        assert_eq!(
            serde_json::to_value(limits).unwrap()["cli"],
            json!({ "timeoutMs": 120_000, "memoryMb": 1024 })
        );
        assert!(serde_json::from_value::<Limits>(json!({ "cli": { "cli": {} } })).is_err());
    }

    #[test]
    fn remote_names() {
        let mut tool: ToolDescriptor = serde_json::from_value(json!({
            "name": "getIssue",
            "inputSchema": { "type": "object" },
            "_meta": { TOOL_REMOTE_META_KEY: { "name": "get_issue" } }
        }))
        .unwrap();
        assert_eq!(tool.remote_name(), "get_issue");
        assert!(tool.query_schema().is_none());
        tool.meta = None;
        assert_eq!(tool.remote_name(), "getIssue");
    }

    #[test]
    fn http_allow_forms() {
        let allow: Vec<HttpAllow> = serde_json::from_value(json!([
            "https://a.example",
            { "origin": "http://b.example", "allowInsecure": true },
            { "origin": "https://c.example" }
        ]))
        .unwrap();
        let summary: Vec<_> = allow
            .iter()
            .map(|a| (a.origin(), a.allows_insecure()))
            .collect();
        assert_eq!(
            summary,
            [
                ("https://a.example", false),
                ("http://b.example", true),
                ("https://c.example", false)
            ]
        );
    }

    #[test]
    fn auth_refuses_unknown_keys() {
        let refused = |raw: Value, unknown: &str| {
            let error = serde_json::from_value::<AuthRequirements>(raw).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains(&format!("unknown field `{unknown}`")),
                "{error}"
            );
        };
        refused(
            json!({ "keyURL": "https://a.example", "schemes": [] }),
            "keyURL",
        );
        refused(
            json!({ "schemes": [{ "type": "header", "name": "A",
                                  "second": { "name": "B", "label": "B" } }] }),
            "label",
        );
    }

    #[test]
    fn auth_schemes_round_trip() {
        let raw = json!({
            "required": true,
            "keyUrl": "https://example.com/api-keys",
            "schemes": [
                {
                    "type": "oauth2",
                    "grants": ["authorization_code", "client_credentials"],
                    "authorizationUrl": "https://auth.example/authorize",
                    "tokenUrl": "https://auth.example/token",
                    "scopes": ["read", { "name": "write", "description": "Change your files" }],
                    "pkce": true,
                    "clientSecretRequired": true,
                    "extraAuthParams": { "prompt": "consent" },
                    "inject": { "in": "query", "name": "access_token", "prefix": "x" },
                    "resource": "https://mcp.example/mcp",
                    "registrationUrl": "https://auth.example/register"
                },
                { "type": "header", "name": "X-Api-Key", "prefix": "Token " },
                {
                    "type": "header", "name": "DD-API-KEY",
                    "second": { "name": "DD-APPLICATION-KEY", "prefix": "Key " }
                },
                { "type": "bearer" },
                { "type": "query", "param": "token" }
            ]
        });
        let auth: AuthRequirements = serde_json::from_value(raw.clone()).unwrap();
        assert!(matches!(
            &auth.schemes[0],
            AuthScheme::OAuth2 { grants, inject: Some(Injection { location: InjectionLocation::Query, .. }), .. }
                if grants == &[OAuthGrant::AuthorizationCode, OAuthGrant::ClientCredentials]
        ));
        assert_eq!(serde_json::to_value(&auth).unwrap(), raw);
        assert_eq!(
            auth.schemes[2],
            AuthScheme::Header {
                name: "DD-API-KEY".into(),
                prefix: String::new(),
                second: Some(HeaderKey {
                    name: "DD-APPLICATION-KEY".into(),
                    prefix: "Key ".into(),
                }),
            }
        );
        let header = json!({ "in": "header", "name": "Authorization" });
        let injection: Injection = serde_json::from_value(header).unwrap();
        assert_eq!(injection.location, InjectionLocation::Header);
    }

    #[test]
    fn basic_schemes_round_trip() {
        let basic = |password: Option<&str>, suffix: Option<&str>| AuthScheme::Basic {
            password: password.map(str::to_owned),
            username_suffix: suffix.map(str::to_owned),
        };
        for (raw, scheme) in [
            (json!({ "type": "basic" }), basic(None, None)),
            (
                json!({ "type": "basic", "password": "X" }),
                basic(Some("X"), None),
            ),
            (
                json!({ "type": "basic", "password": "" }),
                basic(Some(""), None),
            ),
            (
                json!({ "type": "basic", "usernameSuffix": "/token" }),
                basic(None, Some("/token")),
            ),
        ] {
            let parsed: AuthScheme = serde_json::from_value(raw.clone()).unwrap();
            assert_eq!(parsed, scheme, "{raw}");
            assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
        }
        for wrong in [
            json!({ "type": "basic", "username": "u" }),
            json!({ "type": "basic", "password": 1 }),
            json!({ "type": "basic", "username_suffix": "/token" }),
        ] {
            assert!(
                serde_json::from_value::<AuthScheme>(wrong.clone()).is_err(),
                "{wrong}"
            );
        }
    }

    #[test]
    fn schemes_say_how_many_keys_they_take() {
        let oauth = AuthScheme::OAuth2 {
            grants: vec![OAuthGrant::ClientCredentials],
            authorization_url: None,
            token_url: "https://x/token".into(),
            scopes: Vec::new(),
            pkce: false,
            client_secret_required: false,
            extra_auth_params: BTreeMap::new(),
            inject: None,
            resource: None,
            registration_url: None,
            issuer: None,
        };
        let header = |second: Option<HeaderKey>| AuthScheme::Header {
            name: "X-Key".into(),
            prefix: String::new(),
            second,
        };
        let second = HeaderKey {
            name: "X-App".into(),
            prefix: String::new(),
        };
        let basic = |password: Option<&str>| AuthScheme::Basic {
            password: password.map(str::to_owned),
            username_suffix: None,
        };
        let query = AuthScheme::Query {
            param: "token".into(),
        };
        for (scheme, key, two) in [
            (oauth, false, false),
            (header(None), true, false),
            (header(Some(second)), true, true),
            (AuthScheme::Bearer, true, false),
            (query, true, false),
            (basic(None), true, true),
            (basic(Some("X")), true, false),
            (basic(Some("")), true, false),
        ] {
            assert_eq!(scheme.takes_key(), key, "{scheme:?}");
            assert_eq!(scheme.takes_two_keys(), two, "{scheme:?}");
        }
    }

    #[test]
    fn a_remote_key_check_round_trips() {
        let raw = json!({ "url": "https://mcp.example/mcp",
                          "keyCheck": { "tool": "list_workspaces", "arguments": { "limit": 1 } } });
        let remote: Remote = serde_json::from_value(raw.clone()).unwrap();
        let check = remote.key_check.as_ref().unwrap();
        assert_eq!(check.tool, "list_workspaces");
        assert_eq!(check.arguments["limit"], 1);
        assert_eq!(serde_json::to_value(&remote).unwrap(), raw);
        // No arguments: an empty object, left out again; no check at all.
        let bare = json!({ "url": "https://mcp.example/mcp", "keyCheck": { "tool": "t" } });
        let remote: Remote = serde_json::from_value(bare.clone()).unwrap();
        assert!(remote.key_check.as_ref().unwrap().arguments.is_empty());
        assert_eq!(serde_json::to_value(&remote).unwrap(), bare);
        let none: Remote = serde_json::from_value(json!({ "url": "https://m/mcp" })).unwrap();
        assert_eq!(none.key_check, None);
        assert_eq!(
            serde_json::to_value(&none).unwrap(),
            json!({ "url": "https://m/mcp" })
        );
        for wrong in [
            json!({ "url": "https://m/mcp", "keyCheck": { "tool": "t", "args": {} } }),
            json!({ "url": "https://m/mcp", "keyCheck": { "tool": "t", "arguments": [] } }),
            json!({ "url": "https://m/mcp", "keyCheck": {} }),
        ] {
            assert!(
                serde_json::from_value::<Remote>(wrong.clone()).is_err(),
                "{wrong}"
            );
        }
    }

    #[test]
    fn oauth_schemes_can_be_made_to_ask_for_more_scopes() {
        let oauth = |scopes: &[&str]| AuthScheme::OAuth2 {
            grants: vec![OAuthGrant::AuthorizationCode],
            authorization_url: None,
            token_url: "https://x/token".into(),
            scopes: scopes.iter().map(|s| OAuthScope::named(*s)).collect(),
            pkce: true,
            client_secret_required: false,
            extra_auth_params: BTreeMap::new(),
            inject: None,
            resource: None,
            registration_url: None,
            issuer: None,
        };
        let auth = AuthRequirements {
            required: true,
            key_url: None,
            schemes: vec![oauth(&["mcp"]), AuthScheme::Bearer],
        };
        assert!(auth.asks(&["mcp"]));
        assert!(!auth.asks(&["mcp", "api"]));
        let more = auth.asking(&["mcp", "api"]);
        assert_eq!(more.schemes, [oauth(&["mcp", "api"]), AuthScheme::Bearer]);
        assert!(more.asks(&["api", "mcp"]));
    }
}
