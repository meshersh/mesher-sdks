// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use std::cell::RefCell;

use serde_json::{Value, json};

use super::*;
use crate::HttpAllow;

/// A [`SchemaValidator`] that returns canned errors and records what it was
/// asked to check.
#[derive(Default)]
struct FakeSchemas {
    manifest: Vec<SchemaError>,
    mcp: Vec<(McpRevision, McpDef, SchemaError)>,
    compile: Vec<SchemaError>,
    mcp_calls: RefCell<Vec<(McpRevision, McpDef, Value)>>,
    compiled: RefCell<Vec<Value>>,
}

impl SchemaValidator for FakeSchemas {
    fn validate_manifest(&self, _: &Value) -> Vec<SchemaError> {
        self.manifest.clone()
    }

    fn validate_mcp(
        &self,
        revision: McpRevision,
        def: McpDef,
        instance: &Value,
    ) -> Vec<SchemaError> {
        self.mcp_calls
            .borrow_mut()
            .push((revision, def, instance.clone()));
        self.mcp
            .iter()
            .filter(|(r, d, _)| *r == revision && *d == def)
            .map(|(_, _, error)| error.clone())
            .collect()
    }

    fn compile(&self, schema: &Value) -> Vec<SchemaError> {
        self.compiled.borrow_mut().push(schema.clone());
        self.compile.clone()
    }

    fn validate_instance(&self, _: &Value, _: &Value) -> Vec<SchemaError> {
        // A manifest has no instances to check.
        Vec::new()
    }
}

fn error(path: &str, message: &str) -> SchemaError {
    SchemaError {
        path: path.into(),
        message: message.into(),
    }
}

fn good() -> Value {
    json!({
        "$schema": "https://mesher.sh/schemas/manifest/v1.json",
        "manifestVersion": 1,
        "mcpVersion": "2026-07-28",
        "name": "gmail",
        "group": "productivity",
        "category": "email",
        "title": "Gmail",
        "version": "0.1.0-beta.1+build.5",
        "description": "Read and send Gmail messages",
        "websiteUrl": "https://mail.google.com",
        "icons": [{ "src": "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciLz4=", "mimeType": "image/svg+xml", "sizes": ["any"] }],
        "tools": [{
            "name": "sendEmail",
            "title": "Send email",
            "inputSchema": {
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                "type": "object",
                "properties": {
                    "to": { "type": "string", "format": "email" },
                    "address": { "$ref": "#/$defs/address" },
                    "default": { "type": "string" }
                },
                "$defs": { "address": { "type": "string" } },
                "required": ["to"],
                "default": { "$ref": "https://data.example/not-a-ref" },
                "additionalProperties": false
            },
            "outputSchema": { "type": "object" },
            "annotations": { "destructiveHint": false, "openWorldHint": true },
            "icons": [{ "src": "https://example.com/send.png" }],
            "_meta": { "mesher.sh/io": {
                "querySchema": { "type": "object" },
                "headersSchema": { "type": "object" }
            } }
        }, {
            "name": "listLabels2",
            "inputSchema": { "type": "object" }
        }],
        "resources": [{ "uri": "gmail://inbox", "name": "inbox", "icons": [{ "src": "HTTPS://example.com/i.png" }] }],
        "resourceTemplates": [{ "uriTemplate": "gmail://messages/{id}", "name": "message" }],
        "prompts": [{ "name": "summarise", "arguments": [{ "name": "days", "required": true }] }],
        "auth": {
            "required": true,
            "schemes": [{ "type": "query", "param": "token" }]
        },
        "inputs": [
            { "name": "client_id", "type": "string", "required": true },
            { "name": "client_secret", "type": "string", "secret": true }
        ],
        "permissions": { "http": { "allow": [
            "https://gmail.googleapis.com",
            "https://oauth2.googleapis.com:8443/",
            { "origin": "http://127.0.0.1:8080", "allowInsecure": true },
            { "origin": "https://example.com" }
        ] } },
        "limits": { "timeoutMs": 30000, "memoryMb": 64 }
    })
}

/// Sets the value at JSON Pointer `path`, creating the last key if needed.
fn set(manifest: &mut Value, path: &str, value: Value) {
    let (parent, key) = path.rsplit_once('/').unwrap();
    let parent = manifest.pointer_mut(parent).unwrap();
    match parent {
        Value::Array(items) => items[key.parse::<usize>().unwrap()] = value,
        Value::Object(map) => {
            map.insert(key.replace("~1", "/"), value);
        }
        _ => panic!("cannot set {path}"),
    }
}

fn violations_of(manifest: &Value, schemas: &FakeSchemas) -> Vec<(Rule, String)> {
    validate(manifest, schemas)
        .into_iter()
        .map(|v| (v.rule, v.path))
        .collect()
}

#[test]
fn a_manifest_check_validates_no_instances() {
    let schemas = FakeSchemas::default();
    assert_eq!(schemas.validate_instance(&json!({}), &json!(1)), []);
}

#[test]
fn good_manifest_builds() {
    let schemas = FakeSchemas::default();
    let manifest = Manifest::from_json(&good(), &schemas).unwrap();
    let tool = |name: &str| manifest.tools.iter().find(|tool| tool.name == name);
    assert_eq!(manifest.name.as_str(), "gmail");
    assert_eq!(manifest.version.to_string(), "0.1.0-beta.1+build.5");
    assert!(tool("sendEmail").unwrap().query_schema().is_some());
    assert!(tool("missing").is_none());
    assert!(manifest.permissions.http.as_ref().unwrap().allow[2].allows_insecure());
    assert!(matches!(
        manifest.permissions.http.as_ref().unwrap().allow[0],
        HttpAllow::Origin(_)
    ));

    // The serialised manifest is the input, so manifests round-trip.
    assert_eq!(serde_json::to_value(&manifest).unwrap(), good());

    // inputSchema, outputSchema, querySchema and headersSchema of the first
    // tool, then the second tool's inputSchema.
    assert_eq!(schemas.compiled.borrow().len(), 5);
}

#[test]
fn every_mcp_sub_object_is_checked_in_both_revisions() {
    let schemas = FakeSchemas::default();
    let _ = validate(&good(), &schemas);
    let calls = schemas.mcp_calls.borrow();
    let mut expected = Vec::new();
    for (def, count) in [
        (McpDef::Implementation, 1),
        (McpDef::Tool, 2),
        (McpDef::Resource, 1),
        (McpDef::ResourceTemplate, 1),
        (McpDef::Prompt, 1),
    ] {
        for revision in McpRevision::ALL {
            expected.extend(std::iter::repeat_n((revision, def), count));
        }
    }
    let mut seen: Vec<_> = calls.iter().map(|(r, d, _)| (*r, *d)).collect();
    seen.sort_by_key(|(r, d)| (d.as_str(), r.as_str()));
    expected.sort_by_key(|(r, d)| (d.as_str(), r.as_str()));
    assert_eq!(seen, expected);

    // Implementation gets only the server metadata.
    let implementation = &calls
        .iter()
        .find(|(_, d, _)| *d == McpDef::Implementation)
        .unwrap()
        .2;
    let mut keys: Vec<_> = implementation
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "description",
            "icons",
            "name",
            "title",
            "version",
            "websiteUrl"
        ]
    );
}

#[test]
#[allow(clippy::too_many_lines)] // the table is data
fn rules_table() {
    #[allow(clippy::type_complexity)]
    let cases: Vec<(&str, Vec<(&str, Value)>, Vec<(Rule, &str)>)> = vec![
        // Connector id.
        (
            "id uppercase",
            vec![("/name", json!("Gmail"))],
            vec![(Rule::ConnectorId, "/name")],
        ),
        (
            "id too long",
            vec![("/name", json!("a".repeat(64)))],
            vec![(Rule::ConnectorId, "/name")],
        ),
        (
            "id not a string is left to the schema",
            vec![("/name", json!(7))],
            vec![],
        ),
        // Semver.
        (
            "semver two parts",
            vec![("/version", json!("1.0"))],
            vec![(Rule::Semver, "/version")],
        ),
        (
            "semver leading v",
            vec![("/version", json!("v1.0.0"))],
            vec![(Rule::Semver, "/version")],
        ),
        (
            "semver leading zero",
            vec![("/version", json!("01.0.0"))],
            vec![(Rule::Semver, "/version")],
        ),
        ("semver ok", vec![("/version", json!("10.20.30"))], vec![]),
        // Classification.
        (
            "unknown group",
            vec![("/group", json!("games"))],
            vec![(Rule::Classification, "/group")],
        ),
        (
            "category of another group",
            vec![("/category", json!("crm"))],
            vec![(Rule::Classification, "/category")],
        ),
        (
            "another group and one of its categories",
            vec![
                ("/group", json!("sales-marketing")),
                ("/category", json!("crm")),
            ],
            vec![],
        ),
        (
            "a list of categories is left to the schema",
            vec![("/category", json!(["email", "calendar"]))],
            vec![],
        ),
        // Reserved tool names, case-insensitively.
        (
            "reserved auth",
            vec![("/tools/0/name", json!("auth"))],
            vec![(Rule::ReservedToolName, "/tools/0/name")],
        ),
        (
            "reserved help",
            vec![("/tools/0/name", json!("help"))],
            vec![(Rule::ReservedToolName, "/tools/0/name")],
        ),
        (
            "reserved search",
            vec![("/tools/0/name", json!("search"))],
            vec![(Rule::ReservedToolName, "/tools/0/name")],
        ),
        (
            "reserved searchTools",
            vec![("/tools/0/name", json!("searchTools"))],
            vec![(Rule::ReservedToolName, "/tools/0/name")],
        ),
        (
            "reserved searchtools",
            vec![("/tools/0/name", json!("searchtools"))],
            vec![(Rule::ReservedToolName, "/tools/0/name")],
        ),
        (
            "reserved tools",
            vec![("/tools/0/name", json!("tools"))],
            vec![(Rule::ReservedToolName, "/tools/0/name")],
        ),
        (
            "reserved resources",
            vec![("/tools/0/name", json!("resources"))],
            vec![(Rule::ReservedToolName, "/tools/0/name")],
        ),
        (
            "reserved prompts",
            vec![("/tools/0/name", json!("prompts"))],
            vec![(Rule::ReservedToolName, "/tools/0/name")],
        ),
        (
            "reserved and not camelCase",
            vec![("/tools/0/name", json!("Help"))],
            vec![
                (Rule::ReservedToolName, "/tools/0/name"),
                (Rule::ToolNameFormat, "/tools/0/name"),
            ],
        ),
        (
            "not reserved",
            vec![("/tools/0/name", json!("helpDesk"))],
            vec![],
        ),
        // camelCase and length.
        (
            "snake_case",
            vec![("/tools/0/name", json!("send_email"))],
            vec![(Rule::ToolNameFormat, "/tools/0/name")],
        ),
        (
            "PascalCase",
            vec![("/tools/0/name", json!("SendEmail"))],
            vec![(Rule::ToolNameFormat, "/tools/0/name")],
        ),
        (
            "kebab",
            vec![("/tools/0/name", json!("send-email"))],
            vec![(Rule::ToolNameFormat, "/tools/0/name")],
        ),
        (
            "leading digit",
            vec![("/tools/0/name", json!("2send"))],
            vec![(Rule::ToolNameFormat, "/tools/0/name")],
        ),
        (
            "empty",
            vec![("/tools/0/name", json!(""))],
            vec![(Rule::ToolNameFormat, "/tools/0/name")],
        ),
        (
            "non-ascii",
            vec![("/tools/0/name", json!("sénd"))],
            vec![(Rule::ToolNameFormat, "/tools/0/name")],
        ),
        (
            "64 chars",
            vec![("/tools/0/name", json!(format!("a{}", "B".repeat(63))))],
            vec![],
        ),
        (
            "65 chars",
            vec![("/tools/0/name", json!(format!("a{}", "B".repeat(64))))],
            vec![(Rule::ToolNameFormat, "/tools/0/name")],
        ),
        // Unique names.
        (
            "duplicate tool",
            vec![("/tools/1/name", json!("sendEmail"))],
            vec![(Rule::DuplicateName, "/tools/1/name")],
        ),
        (
            "duplicate prompt",
            vec![(
                "/prompts",
                json!([{ "name": "a" }, { "name": "b" }, { "name": "a" }]),
            )],
            vec![(Rule::DuplicateName, "/prompts/2/name")],
        ),
        (
            "duplicate input",
            vec![("/inputs/1/name", json!("client_id"))],
            vec![(Rule::DuplicateName, "/inputs/1/name")],
        ),
        (
            "a key URL and a second key",
            vec![
                ("/auth/keyUrl", json!("https://example.com/keys#create")),
                (
                    "/auth/schemes",
                    json!([{ "type": "header", "name": "DD-API-KEY",
                             "second": { "name": "DD-APPLICATION-KEY" } }]),
                ),
            ],
            vec![],
        ),
        (
            "a key URL over http",
            vec![("/auth/keyUrl", json!("http://example.com/keys"))],
            vec![(Rule::KeyUrl, "/auth/keyUrl")],
        ),
        (
            "a key URL that is not a URL",
            vec![("/auth/keyUrl", json!("keys page"))],
            vec![(Rule::KeyUrl, "/auth/keyUrl")],
        ),
        (
            "a second key in the first key's header",
            vec![(
                "/auth/schemes",
                json!([{ "type": "bearer" }, { "type": "header", "name": "X-Key",
                         "second": { "name": "x-key", "prefix": "B " } }]),
            )],
            vec![(Rule::DuplicateName, "/auth/schemes/1/second/name")],
        ),
        (
            "a key URL of 2048 bytes",
            vec![(
                "/auth/keyUrl",
                json!(format!("https://example.com/{}", "k".repeat(2048 - 20))),
            )],
            vec![],
        ),
        (
            "a key URL over 2048 bytes",
            vec![(
                "/auth/keyUrl",
                json!(format!("https://example.com/{}", "k".repeat(2048 - 19))),
            )],
            vec![(Rule::KeyUrl, "/auth/keyUrl")],
        ),
        (
            "a key URL with a newline the parser would drop",
            vec![("/auth/keyUrl", json!("https://example.com/ke\nys"))],
            vec![(Rule::KeyUrl, "/auth/keyUrl")],
        ),
        (
            "a key URL with a space the parser would trim",
            vec![("/auth/keyUrl", json!(" https://example.com/keys"))],
            vec![(Rule::KeyUrl, "/auth/keyUrl")],
        ),
        (
            "a key URL with no scheme taking a key",
            vec![
                ("/auth/keyUrl", json!("https://example.com/keys")),
                (
                    "/auth/schemes",
                    json!([{ "type": "oauth2", "grants": ["client_credentials"],
                             "tokenUrl": "https://example.com/token" }]),
                ),
            ],
            vec![(Rule::KeyUrl, "/auth/keyUrl")],
        ),
        (
            "a key URL for a bearer or query scheme",
            vec![
                ("/auth/keyUrl", json!("https://example.com/keys")),
                (
                    "/auth/schemes",
                    json!([{ "type": "bearer" }, { "type": "query", "param": "k" }]),
                ),
            ],
            vec![],
        ),
        (
            "header keys the host can send",
            vec![(
                "/auth/schemes",
                json!([
                    { "type": "header", "name": "Authorization", "prefix": "Token token=" },
                    { "type": "header", "name": "X-Key", "prefix": "Key ",
                      "second": { "name": "authorization", "prefix": "Bearer " } },
                    { "type": "header", "name": "a".repeat(128), "prefix": "~".repeat(32) },
                    { "type": "header", "name": "!#$%&'*+-.^_`|~09az", "prefix": "" },
                    { "type": "bearer", "name": "Host" },
                ]),
            )],
            vec![],
        ),
        (
            "a header name with a space",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X Key" }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/name")],
        ),
        (
            "a header name with CR LF",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Key\r\nX-Evil" }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/name")],
        ),
        (
            "a header name with a colon",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Key:" }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/name")],
        ),
        (
            "an empty header name",
            vec![("/auth/schemes", json!([{ "type": "header", "name": "" }]))],
            vec![(Rule::AuthHeader, "/auth/schemes/0/name")],
        ),
        (
            "a header name over 128 bytes",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "a".repeat(129) }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/name")],
        ),
        (
            "a non-ASCII header name",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Kéy" }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/name")],
        ),
        (
            "a key in the Cookie header",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "Cookie" }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/name")],
        ),
        (
            "a key in the host's MCP header",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "mcp-session-id" }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/name")],
        ),
        (
            "a second key in the Host header",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Key", "second": { "name": "HOST" } }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/second/name")],
        ),
        (
            "a second key's header with LF",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Key", "second": { "name": "X-App\nKey" } }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/second/name")],
        ),
        (
            "a prefix with CR LF",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Key", "prefix": "a\r\nX-Evil: " }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/prefix")],
        ),
        (
            "a prefix with a tab",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Key", "prefix": "Key\t" }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/prefix")],
        ),
        (
            "a prefix with DEL",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Key", "prefix": "Key\u{7f}" }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/prefix")],
        ),
        (
            "a non-ASCII prefix",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Key", "prefix": "Clé " }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/prefix")],
        ),
        (
            "a prefix over 32 bytes",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Key", "prefix": "~".repeat(33) }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/prefix")],
        ),
        (
            "a prefix starting with a space",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Key", "prefix": " Key " }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/prefix")],
        ),
        (
            "a prefix ending with a letter",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "Authorization", "prefix": "Bearer" }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/prefix")],
        ),
        (
            "a prefix ending with a digit",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Key", "prefix": "v2" }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/prefix")],
        ),
        (
            "a second key's prefix ending with a letter",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Key", "second": { "name": "X-App", "prefix": "App" } }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/second/prefix")],
        ),
        (
            "a second key's prefix with CR",
            vec![(
                "/auth/schemes",
                json!([{ "type": "header", "name": "X-Key", "second": { "name": "X-App", "prefix": "\r " } }]),
            )],
            vec![(Rule::AuthHeader, "/auth/schemes/0/second/prefix")],
        ),
        (
            "basic schemes the host can send",
            vec![(
                "/auth/schemes",
                json!([
                    { "type": "basic" },
                    { "type": "basic", "password": "X" },
                    { "type": "basic", "password": "" },
                    { "type": "basic", "password": " :~".repeat(BASIC_PASSWORD_MAX_LEN / 3) },
                    { "type": "basic", "usernameSuffix": "/token" },
                    { "type": "basic", "usernameSuffix": "~".repeat(BASIC_USERNAME_SUFFIX_MAX_LEN) },
                ]),
            )],
            vec![],
        ),
        (
            "a basic password one too long",
            vec![(
                "/auth/schemes",
                json!([{ "type": "basic", "password": "x".repeat(BASIC_PASSWORD_MAX_LEN + 1) }]),
            )],
            vec![(Rule::AuthBasic, "/auth/schemes/0/password")],
        ),
        (
            "a basic password with a control character",
            vec![(
                "/auth/schemes",
                json!([{ "type": "bearer" }, { "type": "basic", "password": "x\n" }]),
            )],
            vec![(Rule::AuthBasic, "/auth/schemes/1/password")],
        ),
        (
            "a basic password that is not ASCII",
            vec![(
                "/auth/schemes",
                json!([{ "type": "basic", "password": "é" }]),
            )],
            vec![(Rule::AuthBasic, "/auth/schemes/0/password")],
        ),
        (
            "an empty basic username suffix",
            vec![(
                "/auth/schemes",
                json!([{ "type": "basic", "usernameSuffix": "" }]),
            )],
            vec![(Rule::AuthBasic, "/auth/schemes/0/usernameSuffix")],
        ),
        (
            "a basic username suffix one too long",
            vec![(
                "/auth/schemes",
                json!([{ "type": "basic", "usernameSuffix": "x".repeat(BASIC_USERNAME_SUFFIX_MAX_LEN + 1) }]),
            )],
            vec![(Rule::AuthBasic, "/auth/schemes/0/usernameSuffix")],
        ),
        (
            "a basic username suffix with a tab",
            vec![(
                "/auth/schemes",
                json!([{ "type": "basic", "usernameSuffix": "/to\tken" }]),
            )],
            vec![(Rule::AuthBasic, "/auth/schemes/0/usernameSuffix")],
        ),
        (
            "a basic username suffix with a colon",
            vec![(
                "/auth/schemes",
                json!([{ "type": "basic", "password": "\u{7f}", "usernameSuffix": "a:b" }]),
            )],
            vec![
                (Rule::AuthBasic, "/auth/schemes/0/password"),
                (Rule::AuthBasic, "/auth/schemes/0/usernameSuffix"),
            ],
        ),
        (
            "basic fields of the wrong type are left to the schema",
            vec![(
                "/auth/schemes",
                json!([{ "type": "basic", "password": 1, "usernameSuffix": null }]),
            )],
            vec![],
        ),
        (
            "duplicate scope, bare or described",
            vec![(
                "/auth/schemes",
                json!([{
                    "type": "oauth2", "grants": ["authorization_code"], "tokenUrl": "https://t",
                    "scopes": ["a", { "name": "b", "description": "B" }, { "name": "a" }, "b"]
                }, { "type": "bearer" }]),
            )],
            vec![
                (Rule::DuplicateName, "/auth/schemes/0/scopes/2"),
                (Rule::DuplicateName, "/auth/schemes/0/scopes/3"),
            ],
        ),
        (
            "the same scope in two schemes",
            vec![(
                "/auth/schemes",
                json!([
                    { "type": "oauth2", "grants": ["client_credentials"], "tokenUrl": "https://t", "scopes": ["a"] },
                    { "type": "oauth2", "grants": ["client_credentials"], "tokenUrl": "https://u", "scopes": [{ "name": "a" }] }
                ]),
            )],
            vec![],
        ),
        // Schema root.
        (
            "input root not object",
            vec![("/tools/0/inputSchema", json!({ "type": "string" }))],
            vec![(Rule::SchemaRoot, "/tools/0/inputSchema")],
        ),
        (
            "input root untyped",
            vec![("/tools/1/inputSchema", json!({ "properties": {} }))],
            vec![(Rule::SchemaRoot, "/tools/1/inputSchema")],
        ),
        (
            "output root",
            vec![("/tools/0/outputSchema", json!({ "type": "array" }))],
            vec![(Rule::SchemaRoot, "/tools/0/outputSchema")],
        ),
        (
            "query root",
            vec![("/tools/0/_meta/mesher.sh~1io/querySchema", json!({}))],
            vec![(Rule::SchemaRoot, "/tools/0/_meta/mesher.sh~1io/querySchema")],
        ),
        (
            "headers root",
            vec![(
                "/tools/0/_meta/mesher.sh~1io/headersSchema",
                json!({ "type": ["object"] }),
            )],
            vec![(
                Rule::SchemaRoot,
                "/tools/0/_meta/mesher.sh~1io/headersSchema",
            )],
        ),
        (
            "schema not an object is left to the schema",
            vec![("/tools/0/inputSchema", json!(true))],
            vec![],
        ),
        // Dialect.
        (
            "draft-07",
            vec![(
                "/tools/1/inputSchema/$schema",
                json!("http://json-schema.org/draft-07/schema#"),
            )],
            vec![(Rule::SchemaDialect, "/tools/1/inputSchema/$schema")],
        ),
        // Remote $ref.
        (
            "remote ref",
            vec![(
                "/tools/1/inputSchema/properties",
                json!({ "a": { "$ref": "https://evil.example/s.json" } }),
            )],
            vec![(Rule::RemoteRef, "/tools/1/inputSchema/properties/a/$ref")],
        ),
        (
            "relative ref",
            vec![(
                "/tools/1/inputSchema/allOf",
                json!([{ "$ref": "other.json#/x" }]),
            )],
            vec![(Rule::RemoteRef, "/tools/1/inputSchema/allOf/0/$ref")],
        ),
        (
            "dynamic ref",
            vec![(
                "/tools/1/inputSchema/$defs",
                json!({ "n": { "items": { "$dynamicRef": "https://x/y#meta" } } }),
            )],
            vec![(
                Rule::RemoteRef,
                "/tools/1/inputSchema/$defs/n/items/$dynamicRef",
            )],
        ),
        (
            "ref under a property named enum",
            vec![(
                "/tools/1/inputSchema/properties",
                json!({ "enum": { "$ref": "urn:x" } }),
            )],
            vec![(Rule::RemoteRef, "/tools/1/inputSchema/properties/enum/$ref")],
        ),
        (
            "ref in query schema",
            vec![(
                "/tools/0/_meta/mesher.sh~1io/querySchema/$ref",
                json!("file:///etc/passwd"),
            )],
            vec![(
                Rule::RemoteRef,
                "/tools/0/_meta/mesher.sh~1io/querySchema/$ref",
            )],
        ),
        (
            "ref in const is data",
            vec![(
                "/tools/1/inputSchema/properties",
                json!({ "a": { "const": { "$ref": "https://x" }, "enum": [{ "$ref": "https://x" }], "examples": [{ "$ref": "https://x" }] } }),
            )],
            vec![],
        ),
        (
            "ref not a string is left to compile",
            vec![("/tools/1/inputSchema/$ref", json!(1))],
            vec![],
        ),
        (
            "local refs",
            vec![
                ("/tools/1/inputSchema/$ref", json!("#")),
                (
                    "/tools/1/inputSchema/$defs",
                    json!({ "a": { "$ref": "#/$defs/a" } }),
                ),
            ],
            vec![],
        ),
        // Icons, everywhere they can appear.
        (
            "icon http",
            vec![("/icons/0/src", json!("http://example.com/i.png"))],
            vec![
                (Rule::IconMissing, "/icons"),
                (Rule::IconSrc, "/icons/0/src"),
            ],
        ),
        (
            "icon javascript",
            vec![("/tools/0/icons/0/src", json!("javascript:alert(1)"))],
            vec![(Rule::IconSrc, "/tools/0/icons/0/src")],
        ),
        (
            "icon no scheme",
            vec![("/resources/0/icons/0/src", json!("icon.png"))],
            vec![(Rule::IconSrc, "/resources/0/icons/0/src")],
        ),
        (
            "icon on template",
            vec![(
                "/resourceTemplates/0/icons",
                json!([{ "src": "ftp://x/i.png" }]),
            )],
            vec![(Rule::IconSrc, "/resourceTemplates/0/icons/0/src")],
        ),
        (
            "icon on prompt",
            vec![(
                "/prompts/0/icons",
                json!([{ "src": "file:///i.png" }, { "src": "DATA:image/png;base64,AA==" }]),
            )],
            vec![
                (Rule::IconSrc, "/prompts/0/icons/0/src"),
                (Rule::IconContent, "/prompts/0/icons/1/src"),
            ],
        ),
        (
            "icon missing",
            vec![("/icons", json!([]))],
            vec![(Rule::IconMissing, "/icons")],
        ),
        (
            "icon missing, with a null remote",
            vec![("/icons", json!([])), ("/remote", json!(null))],
            vec![(Rule::IconMissing, "/icons")],
        ),
        (
            "icon only https",
            vec![("/icons/0/src", json!("https://example.com/i.png"))],
            vec![(Rule::IconMissing, "/icons")],
        ),
        (
            "icon not an svg",
            vec![("/icons/0/src", json!("data:image/svg+xml,<html/>"))],
            vec![(Rule::IconContent, "/icons/0/src")],
        ),
        (
            "icon with another mime type",
            vec![("/tools/0/icons/0/src", json!("data:image/png;base64,AA=="))],
            vec![(Rule::IconContent, "/tools/0/icons/0/src")],
        ),
        // http allowlist.
        (
            "plain http",
            vec![(
                "/permissions/http/allow/0",
                json!("http://gmail.googleapis.com"),
            )],
            vec![(Rule::InsecureHttpAllow, "/permissions/http/allow/0")],
        ),
        (
            "plain http, allowInsecure false",
            vec![(
                "/permissions/http/allow/3",
                json!({ "origin": "http://x.example", "allowInsecure": false }),
            )],
            vec![(Rule::InsecureHttpAllow, "/permissions/http/allow/3/origin")],
        ),
        (
            "other scheme",
            vec![("/permissions/http/allow/0", json!("ftp://x.example"))],
            vec![(Rule::InvalidHttpAllow, "/permissions/http/allow/0")],
        ),
        (
            "other scheme marked",
            vec![("/permissions/http/allow/2/origin", json!("ws://x.example"))],
            vec![(Rule::InvalidHttpAllow, "/permissions/http/allow/2/origin")],
        ),
        (
            "not a url",
            vec![("/permissions/http/allow/0", json!("gmail.googleapis.com"))],
            vec![(Rule::InvalidHttpAllow, "/permissions/http/allow/0")],
        ),
        (
            "path",
            vec![("/permissions/http/allow/0", json!("https://x.example/api"))],
            vec![(Rule::InvalidHttpAllow, "/permissions/http/allow/0")],
        ),
        (
            "query",
            vec![("/permissions/http/allow/0", json!("https://x.example/?a=1"))],
            vec![(Rule::InvalidHttpAllow, "/permissions/http/allow/0")],
        ),
        (
            "fragment",
            vec![("/permissions/http/allow/0", json!("https://x.example/#a"))],
            vec![(Rule::InvalidHttpAllow, "/permissions/http/allow/0")],
        ),
        (
            "userinfo",
            vec![("/permissions/http/allow/0", json!("https://u:p@x.example"))],
            vec![(Rule::InvalidHttpAllow, "/permissions/http/allow/0")],
        ),
        (
            "username only",
            vec![("/permissions/http/allow/0", json!("https://u@x.example"))],
            vec![(Rule::InvalidHttpAllow, "/permissions/http/allow/0")],
        ),
        (
            "no host",
            vec![("/permissions/http/allow/0", json!("https:"))],
            vec![(Rule::InvalidHttpAllow, "/permissions/http/allow/0")],
        ),
        (
            "wrong entry types are left to the schema",
            vec![("/permissions/http/allow", json!([7, { "origin": 7 }, {}]))],
            vec![],
        ),
        (
            "allow not an array",
            vec![("/permissions/http/allow", json!("https://x.example"))],
            vec![],
        ),
        ("no permissions", vec![("/permissions", json!({}))], vec![]),
        // Remote MCP servers.
        (
            "remote on an allowed origin",
            vec![("/remote", json!({ "url": "https://example.com/mcp?x=1" }))],
            vec![],
        ),
        (
            "remote on an allowed http origin with a port",
            vec![("/remote", json!({ "url": "http://127.0.0.1:8080/mcp" }))],
            vec![],
        ),
        (
            "a key check with a key scheme",
            vec![(
                "/remote",
                json!({ "url": "https://example.com/mcp",
                        "keyCheck": { "tool": "list_workspaces.v2-x", "arguments": { "limit": 1 } } }),
            )],
            vec![],
        ),
        (
            "a key check with a tool name MCP would not use",
            vec![(
                "/remote",
                json!({ "url": "https://example.com/mcp", "keyCheck": { "tool": "list workspaces" } }),
            )],
            vec![(Rule::KeyCheck, "/remote/keyCheck/tool")],
        ),
        (
            "a key check with an empty tool name",
            vec![(
                "/remote",
                json!({ "url": "https://example.com/mcp", "keyCheck": { "tool": "" } }),
            )],
            vec![(Rule::KeyCheck, "/remote/keyCheck/tool")],
        ),
        (
            "a key check with the longest tool name",
            vec![(
                "/remote",
                json!({ "url": "https://example.com/mcp",
                        "keyCheck": { "tool": "a".repeat(KEY_CHECK_TOOL_MAX_LEN) } }),
            )],
            vec![],
        ),
        (
            "a key check with a tool name one too long",
            vec![(
                "/remote",
                json!({ "url": "https://example.com/mcp",
                        "keyCheck": { "tool": "a".repeat(KEY_CHECK_TOOL_MAX_LEN + 1) } }),
            )],
            vec![(Rule::KeyCheck, "/remote/keyCheck/tool")],
        ),
        (
            "a key check with arguments at the limit",
            vec![(
                "/remote",
                // `{"a":"…"}` is 8 bytes around the value.
                json!({ "url": "https://example.com/mcp",
                        "keyCheck": { "tool": "t", "arguments": { "a": "x".repeat(KEY_CHECK_ARGUMENTS_MAX_LEN - 8) } } }),
            )],
            vec![],
        ),
        (
            "a key check with arguments too long",
            vec![(
                "/remote",
                json!({ "url": "https://example.com/mcp",
                        "keyCheck": { "tool": "t", "arguments": { "a": "x".repeat(KEY_CHECK_ARGUMENTS_MAX_LEN - 7) } } }),
            )],
            vec![(Rule::KeyCheck, "/remote/keyCheck/arguments")],
        ),
        (
            "a key check and a key URL for a basic scheme",
            vec![
                ("/auth/keyUrl", json!("https://example.com/keys")),
                (
                    "/auth/schemes",
                    json!([{ "type": "basic", "password": "X" }]),
                ),
                (
                    "/remote",
                    json!({ "url": "https://example.com/mcp", "keyCheck": { "tool": "t" } }),
                ),
            ],
            vec![],
        ),
        (
            "a key check with no scheme taking a key",
            vec![
                (
                    "/auth/schemes",
                    json!([{ "type": "oauth2", "grants": ["client_credentials"],
                             "tokenUrl": "https://example.com/token" }]),
                ),
                (
                    "/remote",
                    json!({ "url": "https://example.com/mcp", "keyCheck": { "tool": "t" } }),
                ),
            ],
            vec![(Rule::KeyCheck, "/remote/keyCheck")],
        ),
        (
            "a key check of the wrong shape is left to the schema",
            vec![(
                "/remote",
                json!({ "url": "https://example.com/mcp", "keyCheck": { "tool": 7 } }),
            )],
            vec![],
        ),
        (
            "a key check that is not an object is left to the schema",
            vec![
                (
                    "/auth/schemes",
                    json!([{ "type": "oauth2", "grants": ["client_credentials"],
                             "tokenUrl": "https://example.com/token" }]),
                ),
                (
                    "/remote",
                    json!({ "url": "https://example.com/mcp", "keyCheck": "list_workspaces" }),
                ),
            ],
            vec![],
        ),
        (
            "long arguments that are not an object are left to the schema",
            vec![(
                "/remote",
                json!({ "url": "https://example.com/mcp",
                        "keyCheck": { "tool": "t", "arguments": "x".repeat(KEY_CHECK_ARGUMENTS_MAX_LEN) } }),
            )],
            vec![],
        ),
        (
            "a key check with no auth",
            vec![
                ("/auth", json!(null)),
                (
                    "/remote",
                    json!({ "url": "https://example.com/mcp", "keyCheck": { "tool": "t" } }),
                ),
            ],
            vec![(Rule::KeyCheck, "/remote/keyCheck")],
        ),
        (
            "remote on another origin",
            vec![("/remote", json!({ "url": "https://example.com:444/mcp" }))],
            vec![(Rule::RemoteUrl, "/remote/url")],
        ),
        (
            "remote without permissions",
            vec![
                ("/permissions", json!({})),
                ("/remote", json!({ "url": "https://example.com/mcp" })),
            ],
            vec![(Rule::RemoteUrl, "/remote/url")],
        ),
        (
            "remote with other allowlist shapes",
            vec![
                ("/permissions/http/allow/0", json!(7)),
                ("/permissions/http/allow/1", json!({ "origin": 7 })),
                (
                    "/remote",
                    json!({ "url": "https://gmail.googleapis.com/mcp" }),
                ),
            ],
            vec![(Rule::RemoteUrl, "/remote/url")],
        ),
        (
            "remote asking for files",
            vec![
                ("/permissions/fs", json!({ "access": "read" })),
                ("/remote", json!({ "url": "https://example.com/mcp" })),
            ],
            vec![(Rule::RemoteFs, "/permissions/fs")],
        ),
        (
            "component asking for files",
            vec![("/permissions/fs", json!({ "access": "readwrite" }))],
            vec![],
        ),
        (
            "component running machine tools",
            vec![
                ("/permissions/fs", json!({ "access": "readwrite" })),
                (
                    "/permissions/commands",
                    json!([{ "name": "obscura", "kind": "cli" }, { "name": "rustwright", "kind": "mcp" }]),
                ),
            ],
            vec![],
        ),
        (
            "machine tools without a directory to write",
            vec![
                ("/permissions/fs", json!({ "access": "read" })),
                (
                    "/permissions/commands",
                    json!([{ "name": "ffmpeg", "kind": "cli" }]),
                ),
            ],
            vec![(Rule::CommandsNeedFs, "/permissions/commands")],
        ),
        (
            "machine tools named twice, without files",
            vec![(
                "/permissions/commands",
                json!([{ "name": "ffmpeg", "kind": "cli" }, { "name": "ffmpeg", "kind": "mcp" }]),
            )],
            vec![
                (Rule::DuplicateName, "/permissions/commands/1/name"),
                (Rule::CommandsNeedFs, "/permissions/commands"),
            ],
        ),
        (
            "no machine tools",
            vec![("/permissions/commands", json!([]))],
            vec![],
        ),
        (
            "remote running machine tools",
            vec![
                (
                    "/permissions/commands",
                    json!([{ "name": "ffmpeg", "kind": "cli" }]),
                ),
                ("/remote", json!({ "url": "https://example.com/mcp" })),
            ],
            vec![(Rule::RemoteCommands, "/permissions/commands")],
        ),
        (
            "component using the key-value store",
            vec![("/permissions/kv", json!(true))],
            vec![],
        ),
        (
            "remote using the key-value store",
            vec![
                ("/permissions/kv", json!(true)),
                ("/remote", json!({ "url": "https://example.com/mcp" })),
            ],
            vec![(Rule::RemoteKv, "/permissions/kv")],
        ),
        (
            "remote not a URL",
            vec![("/remote", json!({ "url": "mcp.example.com" }))],
            vec![(Rule::RemoteUrl, "/remote/url")],
        ),
        (
            "remote with user info",
            vec![("/remote", json!({ "url": "https://me@example.com/mcp" }))],
            vec![(Rule::RemoteUrl, "/remote/url")],
        ),
        (
            "remote with a password",
            vec![("/remote", json!({ "url": "https://:pw@example.com/mcp" }))],
            vec![(Rule::RemoteUrl, "/remote/url")],
        ),
        (
            "remote with a fragment",
            vec![("/remote", json!({ "url": "https://example.com/mcp#x" }))],
            vec![(Rule::RemoteUrl, "/remote/url")],
        ),
        (
            "remote over another scheme",
            vec![("/remote", json!({ "url": "wss://example.com/mcp" }))],
            vec![(Rule::RemoteUrl, "/remote/url")],
        ),
        (
            "remote without a host",
            vec![("/remote", json!({ "url": "http:/mcp" }))],
            vec![(Rule::RemoteUrl, "/remote/url")],
        ),
        (
            "remote url not a string",
            vec![("/remote", json!({ "url": 7 }))],
            vec![],
        ),
        // Several problems at once are all reported, in order.
        (
            "many",
            vec![
                ("/name", json!("Bad Name")),
                ("/version", json!("1")),
                ("/tools/0/name", json!("help")),
                ("/tools/1/name", json!("help")),
                ("/permissions/http/allow/0", json!("http://x.example")),
            ],
            vec![
                (Rule::ConnectorId, "/name"),
                (Rule::Semver, "/version"),
                (Rule::ReservedToolName, "/tools/0/name"),
                (Rule::ReservedToolName, "/tools/1/name"),
                (Rule::DuplicateName, "/tools/1/name"),
                (Rule::InsecureHttpAllow, "/permissions/http/allow/0"),
            ],
        ),
    ];
    for (case, edits, expected) in cases {
        let mut manifest = good();
        for (path, value) in edits {
            set(&mut manifest, path, value);
        }
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(rule, path)| (rule, path.to_owned()))
            .collect();
        assert_eq!(
            violations_of(&manifest, &FakeSchemas::default()),
            expected,
            "case {case:?}"
        );
    }
}

#[test]
fn messages_explain_the_rule() {
    let mut manifest = good();
    set(&mut manifest, "/tools/0/name", json!("tools"));
    set(
        &mut manifest,
        "/permissions/http/allow/0",
        json!("http://x.example"),
    );
    let mut other = manifest.clone();
    set(&mut manifest, "/remote", json!({ "url": "x" }));
    set(
        &mut other,
        "/remote",
        json!({ "url": "https://example.com:444" }),
    );
    let messages: Vec<_> = validate(&manifest, &FakeSchemas::default())
        .into_iter()
        .chain(
            validate(&other, &FakeSchemas::default())
                .into_iter()
                .skip(2),
        )
        .map(|v| v.to_string())
        .collect();
    assert_eq!(
        messages,
        [
            "/tools/0/name: \"tools\" is reserved; reserved tool names: auth, help, search, \
             searchTools, tools, resources, prompts [reserved-tool-name]",
            "/permissions/http/allow/0: \"http://x.example\" uses plain http; use https or set \
             \"allowInsecure\": true [insecure-http-allow]",
            "/remote/url: \"x\" is not an http(s) URL without user info or fragment [remote-url]",
            "/remote/url: https://example.com:444 must be in permissions.http.allow [remote-url]",
        ]
    );
}

#[test]
fn a_bad_key_check_tool_is_quoted_cut_to_the_longest_name() {
    let message = |tool: &str| {
        let mut manifest = good();
        set(
            &mut manifest,
            "/remote",
            json!({ "url": "https://example.com/mcp", "keyCheck": { "tool": tool } }),
        );
        validate(&manifest, &FakeSchemas::default())
            .into_iter()
            .map(|v| v.to_string())
            .find(|m| m.starts_with("/remote/keyCheck/tool"))
            .unwrap()
    };
    let longest = "é".repeat(KEY_CHECK_TOOL_MAX_LEN);
    assert_eq!(
        message(&format!("{longest}{}", "x".repeat(1 << 20))),
        format!(
            "/remote/keyCheck/tool: {longest:?}… is not a tool name of 1 to \
             {KEY_CHECK_TOOL_MAX_LEN} letters, digits, '_', '-' or '.' [key-check]"
        )
    );
    assert_eq!(
        message(&longest),
        format!(
            "/remote/keyCheck/tool: {longest:?} is not a tool name of 1 to \
             {KEY_CHECK_TOOL_MAX_LEN} letters, digits, '_', '-' or '.' [key-check]"
        )
    );
}

#[test]
fn schema_errors_are_prefixed_and_mcp_duplicates_dropped() {
    let schemas = FakeSchemas {
        manifest: vec![error("/limits", "too big")],
        mcp: vec![
            (
                McpRevision::V2026_07_28,
                McpDef::Tool,
                error("/name", "not a string"),
            ),
            (
                McpRevision::V2025_11_25,
                McpDef::Tool,
                error("/name", "not a string"),
            ),
            (
                McpRevision::V2025_11_25,
                McpDef::Tool,
                error("/inputSchema/properties/a", "not an object"),
            ),
            (
                McpRevision::V2026_07_28,
                McpDef::Implementation,
                error("/icons/0/src", "not a uri"),
            ),
            (
                McpRevision::V2026_07_28,
                McpDef::Prompt,
                error("", "bad prompt"),
            ),
        ],
        compile: vec![error("/properties/to/format", "bad format")],
        ..FakeSchemas::default()
    };
    let mut manifest = good();
    manifest["tools"].as_array_mut().unwrap().truncate(1);
    let tool = &mut manifest["tools"][0];
    tool.as_object_mut().unwrap().remove("outputSchema");
    tool.as_object_mut().unwrap().remove("_meta");
    let found = Manifest::from_json(&manifest, &schemas)
        .unwrap_err()
        .into_vec();
    let found: Vec<_> = found
        .iter()
        .map(|v| (v.rule, v.path.as_str(), v.message.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (Rule::ManifestSchema, "/limits", "too big"),
            (
                Rule::McpSchema(McpRevision::V2026_07_28),
                "/icons/0/src",
                "not a uri"
            ),
            (
                Rule::McpSchema(McpRevision::V2026_07_28),
                "/tools/0/name",
                "not a string"
            ),
            (
                Rule::McpSchema(McpRevision::V2025_11_25),
                "/tools/0/inputSchema/properties/a",
                "not an object"
            ),
            (
                Rule::InvalidJsonSchema,
                "/tools/0/inputSchema/properties/to/format",
                "bad format"
            ),
            (
                Rule::McpSchema(McpRevision::V2026_07_28),
                "/prompts/0",
                "bad prompt"
            ),
        ]
    );
}

#[test]
fn schemas_with_rule_violations_are_not_compiled() {
    let schemas = FakeSchemas::default();
    let mut manifest = good();
    set(
        &mut manifest,
        "/tools/0/inputSchema/$ref",
        json!("https://x"),
    );
    set(
        &mut manifest,
        "/tools/1/inputSchema",
        json!({ "type": "string" }),
    );
    let _ = validate(&manifest, &schemas);
    // outputSchema, querySchema and headersSchema of the first tool only.
    assert_eq!(schemas.compiled.borrow().len(), 3);
}

#[test]
fn non_object_manifest_reports_only_schema_errors() {
    let schemas = FakeSchemas {
        manifest: vec![error("", "not an object")],
        ..FakeSchemas::default()
    };
    let found = violations_of(&json!([1]), &schemas);
    assert_eq!(found, [(Rule::ManifestSchema, String::new())]);
    assert!(schemas.mcp_calls.borrow().is_empty());
}

#[test]
fn wrongly_shaped_entries_are_skipped_by_rules() {
    let manifest = json!({
        "name": "x", "version": "1.0.0",
        "icons": [7, { "src": 7 }, { "src": "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'/>" }],
        "tools": [7, { "name": 7, "inputSchema": { "type": "object" }, "_meta": 1 }],
        "prompts": "nope", "inputs": [{ "name": 1 }], "resources": [3],
        "auth": { "keyUrl": 7, "schemes": [7, { "type": "oauth2", "scopes": [7, { "name": 1 }, {}] },
            { "type": "header", "name": 1, "second": { "name": "a" } },
            { "type": "header", "name": "a", "second": 7 }] }
    });
    assert_eq!(violations_of(&manifest, &FakeSchemas::default()), []);
    let manifest = json!({ "name": "x", "version": "1.0.0", "auth": 1, "icons": 1 });
    assert_eq!(
        violations_of(&manifest, &FakeSchemas::default()),
        [(Rule::IconMissing, "/icons".to_owned())]
    );
}

#[test]
fn model_errors_surface_when_schemas_pass() {
    // A validator that accepts everything lets a manifest without
    // manifestVersion reach the model.
    let mut manifest = good();
    manifest.as_object_mut().unwrap().remove("manifestVersion");
    let err = Manifest::from_json(&manifest, &FakeSchemas::default()).unwrap_err();
    let [violation] = err.as_slice() else {
        panic!("{err}")
    };
    assert_eq!(violation.rule, Rule::Model);
    assert!(violation.message.contains("manifestVersion"), "{violation}");
}

#[test]
fn mcp_def_names() {
    let names: Vec<_> = McpDef::ALL.iter().map(|def| def.as_str()).collect();
    assert_eq!(
        names,
        [
            "Implementation",
            "Tool",
            "Resource",
            "ResourceTemplate",
            "Prompt"
        ]
    );
}

fn workflow_manifest() -> Value {
    json!({
        "manifestVersion": 1,
        "mcpVersion": "2026-07-28",
        "name": "digest",
        "group": "productivity",
        "category": "automation",
        "version": "0.1.0",
        "workflow": {
            "start": "fetch",
            "steps": [
                {"name": "fetch", "ok": ["done"], "err": ["done"]},
                {"name": "done"}
            ]
        }
    })
}

#[test]
fn a_manifest_is_filed_under_one_group_and_category() {
    let schemas = FakeSchemas::default();
    let manifest = Manifest::from_json(&good(), &schemas).unwrap();
    let filed = manifest.classification().unwrap();
    assert_eq!(
        (filed.group.slug, filed.category.slug),
        ("productivity", "email")
    );
    let mut unfiled = manifest.clone();
    unfiled.category = "crm".into();
    assert_eq!(unfiled.classification(), None);

    let mut wrong = good();
    set(&mut wrong, "/group", json!("games"));
    let messages: Vec<String> = validate(&wrong, &schemas)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        messages,
        [
            "/group: \"games\" is not a group: use one of productivity, sales-marketing, finance, \
          commerce, ai, software, data, travel, utilities, social-media [classification]"
        ]
    );
    // Without them the model refuses it, and so does the schema the host
    // checks first.
    let mut missing = good();
    missing.as_object_mut().unwrap().remove("group");
    let error = Manifest::from_json(&missing, &schemas).unwrap_err();
    assert!(
        error.to_string().contains("missing field `group`"),
        "{error}"
    );
    // Several categories are not one: the model takes a single slug.
    let mut several = good();
    set(&mut several, "/category", json!(["email", "calendar"]));
    let error = Manifest::from_json(&several, &schemas).unwrap_err();
    assert!(error.to_string().contains("expected a string"), "{error}");
}

#[test]
fn a_manifest_with_steps_is_a_workflow() {
    let schemas = FakeSchemas::default();
    let workflow = Manifest::from_json(&workflow_manifest(), &schemas).unwrap();
    assert!(workflow.is_workflow());
    let connector = Manifest::from_json(&good(), &schemas).unwrap();
    assert!(!connector.is_workflow());
}

#[test]
fn a_workflow_has_nothing_only_a_connector_has() {
    let mut manifest = workflow_manifest();
    set(
        &mut manifest,
        "/tools",
        json!([{"name": "x", "inputSchema": {"type": "object"}}]),
    );
    set(&mut manifest, "/auth", json!({}));
    set(&mut manifest, "/inputs", json!([{"name": "k"}]));
    set(
        &mut manifest,
        "/remote",
        json!({"url": "https://example.com/mcp"}),
    );
    set(
        &mut manifest,
        "/permissions",
        json!({"http": {"allow": ["https://example.com"]}, "fs": {"access": "read"}, "commands": [{"name": "git", "kind": "cli"}], "kv": true}),
    );
    let found: Vec<_> = violations_of(&manifest, &FakeSchemas::default())
        .into_iter()
        .filter(|(rule, _)| *rule == Rule::WorkflowShape)
        .collect();
    assert_eq!(found.len(), 8, "{found:?}");
    // Empty lists are the same as none.
    let mut empty = workflow_manifest();
    set(&mut empty, "/tools", json!([]));
    set(
        &mut empty,
        "/permissions",
        json!({"commands": [], "kv": false}),
    );
    assert_eq!(violations_of(&empty, &FakeSchemas::default()).len(), 0);
}

#[test]
fn a_workflow_graph_is_checked_with_paths_under_the_block() {
    let mut manifest = workflow_manifest();
    set(&mut manifest, "/workflow/steps/0/ok", json!(["missing"]));
    let found = violations_of(&manifest, &FakeSchemas::default());
    assert!(
        found.iter().any(|(rule, _)| *rule == Rule::WorkflowGraph),
        "{found:?}"
    );
    let err = Manifest::from_json(&manifest, &FakeSchemas::default()).unwrap_err();
    assert!(
        err.as_slice()
            .iter()
            .any(|v| v.path == "/workflow/steps/0/ok/0"),
        "{err}"
    );
    // A block that is not even a block is the schema's to report.
    set(&mut manifest, "/workflow", json!(7));
    assert!(
        violations_of(&manifest, &FakeSchemas::default())
            .iter()
            .all(|(rule, _)| *rule != Rule::WorkflowGraph)
    );
}

#[test]
fn a_workflow_may_declare_settings_without_secrets() {
    let schemas = FakeSchemas::default();
    let mut manifest = workflow_manifest();
    let settings = json!({
        "type": "object",
        "properties": {"llm": {"type": "object", "properties": {
            "provider": {"type": "string", "default": "anthropic"}
        }}}
    });
    set(&mut manifest, "/workflow/settings", settings.clone());
    let workflow = Manifest::from_json(&manifest, &schemas).unwrap();
    assert_eq!(workflow.workflow.unwrap().settings, Some(settings.clone()));
    assert_eq!(*schemas.compiled.borrow(), [settings]);

    set(
        &mut manifest,
        "/workflow/settings/properties/llm/properties/apiKey",
        json!({"type": "string"}),
    );
    set(
        &mut manifest,
        "/workflow/settings/properties/pin",
        json!({"type": "string", "writeOnly": true}),
    );
    let messages: Vec<String> = validate(&manifest, &schemas)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        messages[0].starts_with("/workflow/settings/properties/llm/properties/apiKey: \"apiKey\" looks like a credential"),
        "{messages:?}"
    );
    assert!(
        messages[1]
            .starts_with("/workflow/settings/properties/pin/writeOnly: settings are not secret"),
        "{messages:?}"
    );
    assert!(messages.iter().all(|m| m.ends_with("[workflow-settings]")));
}

#[test]
fn a_setting_takes_its_choices_from_a_connector_the_workflow_uses() {
    let mut manifest = workflow_manifest();
    set(&mut manifest, "/workflow/uses", json!(["tracker"]));
    let source = json!({"connector": "tracker", "tool": "list", "items": "", "value": "/id"});
    set(
        &mut manifest,
        "/workflow/settings",
        json!({"type": "object", "properties": {"space": {"type": "string", "x-options": source}}}),
    );
    assert_eq!(violations_of(&manifest, &FakeSchemas::default()), []);
    set(&mut manifest, "/workflow/uses", json!([]));
    assert_eq!(
        violations_of(&manifest, &FakeSchemas::default()),
        [(
            Rule::WorkflowSettings,
            "/workflow/settings/properties/space/x-options/connector".into()
        )]
    );
}

#[test]
fn workflow_settings_are_a_schema_with_an_object_root() {
    let mut manifest = workflow_manifest();
    set(
        &mut manifest,
        "/workflow/settings",
        json!({"type": "array", "$ref": "https://example.com/s.json"}),
    );
    let found = violations_of(&manifest, &FakeSchemas::default());
    assert!(
        found.contains(&(Rule::SchemaRoot, "/workflow/settings".into())),
        "{found:?}"
    );
    assert!(
        found.contains(&(Rule::RemoteRef, "/workflow/settings/$ref".into())),
        "{found:?}"
    );
    let big = "x".repeat(crate::workflow::SETTINGS_SCHEMA_MAX_BYTES);
    set(
        &mut manifest,
        "/workflow/settings",
        json!({"type": "object", "description": big}),
    );
    assert_eq!(
        violations_of(&manifest, &FakeSchemas::default()),
        [(Rule::WorkflowSettings, "/workflow/settings".into())]
    );
}

#[test]
fn only_a_connector_must_have_an_icon() {
    let mut connector = good();
    connector.as_object_mut().unwrap().remove("icons");
    let missing = validate(&connector, &FakeSchemas::default());
    assert_eq!(missing.len(), 1, "{missing:?}");
    assert_eq!(
        missing[0].to_string(),
        "/icons: a connector needs a data: icon (PNG or SVG); a host does not fetch a \
         component's https: icons [icon-missing]"
    );
    let mut remote = connector.clone();
    set(
        &mut remote,
        "/remote",
        json!({ "url": "https://example.com/mcp" }),
    );
    set(
        &mut remote,
        "/permissions/http/allow/0",
        json!("https://example.com"),
    );
    assert_eq!(validate(&remote, &FakeSchemas::default()), []);
    assert_eq!(validate(&workflow_manifest(), &FakeSchemas::default()), []);
}

#[test]
fn an_input_may_offer_choices() {
    let schemas = FakeSchemas::default();
    let mut manifest = good();
    let input = |more: Value| {
        let mut input =
            json!({ "name": "security", "type": "string", "enum": ["TLS", "STARTTLS"] });
        for (key, value) in more.as_object().unwrap() {
            input[key] = value.clone();
        }
        input
    };
    set(
        &mut manifest,
        "/inputs",
        json!([input(json!({ "default": "TLS" }))]),
    );
    let read = Manifest::from_json(&manifest, &schemas).unwrap();
    assert_eq!(read.inputs[0].choices, ["TLS", "STARTTLS"]);
    assert_eq!(
        serde_json::to_value(&read.inputs[0]).unwrap(),
        manifest["inputs"][0]
    );

    let many: Vec<String> = (0..65).map(|n| n.to_string()).collect();
    for (more, at) in [
        (json!({ "type": "integer" }), "enum"),
        (json!({ "secret": true }), "enum"),
        (json!({ "enum": "TLS" }), "enum"),
        (json!({ "enum": [] }), "enum"),
        (json!({ "enum": many }), "enum"),
        (json!({ "enum": ["a", 1] }), "enum"),
        (json!({ "enum": ["a", "a"] }), "enum"),
        (json!({ "enum": ["a", ""] }), "enum"),
        (json!({ "enum": ["a", " b"] }), "enum"),
        (json!({ "enum": ["a", "b\nc"] }), "enum"),
        (json!({ "enum": ["x".repeat(129)] }), "enum"),
        (json!({ "default": "none" }), "default"),
        (json!({ "default": 1 }), "default"),
    ] {
        set(&mut manifest, "/inputs", json!([input(more.clone())]));
        assert_eq!(
            violations_of(&manifest, &schemas),
            [(Rule::InputEnum, format!("/inputs/0/{at}"))],
            "{more}"
        );
    }
}
