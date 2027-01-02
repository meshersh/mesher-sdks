// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! Manifest validation (docs/PLAN.md G3, G6, G8). It runs every check and
//! returns every violation; JSON Schema work goes through [`SchemaValidator`].

use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::icon::check_data_icon;
use crate::taxonomy::{Classification, InvalidClassification};
use crate::violation::pointer;
use crate::workflow::WorkflowSpec;
use crate::{
    ConnectorId, Manifest, ManifestViolation, ManifestViolations, McpRevision, Rule,
    TOOL_IO_META_KEY, options,
};

/// Tool names the command grammar uses as keywords (G3). Compared
/// case-insensitively.
pub const RESERVED_TOOL_NAMES: [&str; 7] = [
    "auth",
    "help",
    "search",
    "searchTools",
    "tools",
    "resources",
    "prompts",
];

/// The most characters a tool name may have.
pub const TOOL_NAME_MAX_LEN: usize = 64;

/// The only `$schema` dialect allowed in tool schemas.
pub const JSON_SCHEMA_2020_12: &str = "https://json-schema.org/draft/2020-12/schema";

/// An MCP `$defs` entry that manifest objects are checked against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum McpDef {
    /// `Implementation`: the manifest's name, title, version, description,
    /// websiteUrl and icons.
    Implementation,
    /// `Tool`.
    Tool,
    /// `Resource`.
    Resource,
    /// `ResourceTemplate`.
    ResourceTemplate,
    /// `Prompt`.
    Prompt,
}

impl McpDef {
    /// Every definition the host checks.
    pub const ALL: [Self; 5] = [
        Self::Implementation,
        Self::Tool,
        Self::Resource,
        Self::ResourceTemplate,
        Self::Prompt,
    ];

    /// The `$defs` key.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Implementation => "Implementation",
            Self::Tool => "Tool",
            Self::Resource => "Resource",
            Self::ResourceTemplate => "ResourceTemplate",
            Self::Prompt => "Prompt",
        }
    }
}

/// A JSON Schema validation error, relative to the value that was checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaError {
    /// JSON Pointer into the checked value; empty for its root.
    pub path: String,
    /// What is wrong.
    pub message: String,
}

/// Port for the JSON-Schema-based checks. It must work offline, never
/// fetch remote references and validate `format`.
pub trait SchemaValidator {
    /// Checks a whole manifest against `schemas/manifest.schema.json`.
    fn validate_manifest(&self, manifest: &Value) -> Vec<SchemaError>;

    /// Checks `instance` against `$defs/<def>` of the vendored MCP schema
    /// for `revision`.
    fn validate_mcp(
        &self,
        revision: McpRevision,
        def: McpDef,
        instance: &Value,
    ) -> Vec<SchemaError>;

    /// Compiles `schema` as JSON Schema 2020-12. Errors point into `schema`.
    fn compile(&self, schema: &Value) -> Vec<SchemaError>;

    /// Checks `instance` against `schema`, a JSON Schema 2020-12 document
    /// that [`compile`](Self::compile) took, applying no defaults. Errors
    /// point into `instance`. A workflow package's settings example,
    /// schedule inputs and example inputs are checked with it.
    fn validate_instance(&self, schema: &Value, instance: &Value) -> Vec<SchemaError>;
}

impl Manifest {
    /// Validates `raw` and builds the manifest from it.
    ///
    /// # Errors
    ///
    /// Returns every violation found, never just the first.
    pub fn from_json(
        raw: &Value,
        schemas: &dyn SchemaValidator,
    ) -> Result<Self, ManifestViolations> {
        let violations = validate(raw, schemas);
        if !violations.is_empty() {
            return Err(ManifestViolations::new(violations));
        }
        serde_json::from_value(raw.clone()).map_err(|err| {
            ManifestViolations::new(vec![ManifestViolation {
                path: String::new(),
                rule: Rule::Model,
                message: err.to_string(),
            }])
        })
    }
}

/// Runs every check on `raw` and returns all violations found.
#[must_use]
pub fn validate(raw: &Value, schemas: &dyn SchemaValidator) -> Vec<ManifestViolation> {
    let mut check = Checker {
        schemas,
        found: Vec::new(),
    };
    check.schema_errors("", Rule::ManifestSchema, schemas.validate_manifest(raw));
    let Some(root) = raw.as_object() else {
        return check.found;
    };
    check.connector_id(root);
    check.semver(root);
    check.classification(root);
    check.implementation(root);
    check.icon_required(root);
    check.icons("", root);
    check.tools(root);
    for (key, def) in [
        ("resources", McpDef::Resource),
        ("resourceTemplates", McpDef::ResourceTemplate),
        ("prompts", McpDef::Prompt),
    ] {
        for (path, entry) in entries("", root, key) {
            check.mcp(&path, def, entry);
            if let Some(entry) = entry.as_object() {
                check.icons(&path, entry);
            }
        }
    }
    check.unique_names("prompts", root, "");
    check.unique_names("inputs", root, "");
    check.choices(root);
    check.scopes(root);
    check.keys(root);
    check.http_allow(root);
    check.commands(root);
    check.remote(root);
    check.workflow(root);
    check.found
}

/// The most choices an input's `enum` has.
const MAX_CHOICES: usize = 64;

/// The most characters one of them has.
const MAX_CHOICE_LEN: usize = 128;

/// The values of an `enum`, if they can be offered as choices: text on one
/// line, not blank at either end, each once.
fn choice_names(choices: &Value) -> Option<HashSet<&str>> {
    let choices = choices.as_array()?;
    let fits = |name: &&str| {
        let len = name.chars().count();
        (1..=MAX_CHOICE_LEN).contains(&len)
            && name.trim() == *name
            && !name.chars().any(char::is_control)
    };
    let names: HashSet<&str> = (choices.iter())
        .filter_map(Value::as_str)
        .filter(fits)
        .collect();
    let all = (1..=MAX_CHOICES).contains(&choices.len()) && names.len() == choices.len();
    all.then_some(names)
}

struct Checker<'a> {
    schemas: &'a dyn SchemaValidator,
    found: Vec<ManifestViolation>,
}

impl Checker<'_> {
    fn push(&mut self, path: String, rule: Rule, message: impl Into<String>) {
        self.found.push(ManifestViolation {
            path,
            rule,
            message: message.into(),
        });
    }

    fn schema_errors(&mut self, base: &str, rule: Rule, errors: Vec<SchemaError>) {
        for error in errors {
            self.push(format!("{base}{}", error.path), rule, error.message);
        }
    }

    fn connector_id(&mut self, root: &Map<String, Value>) {
        if let Some(Value::String(name)) = root.get("name")
            && let Err(err) = ConnectorId::parse(name.as_str())
        {
            self.push("/name".into(), Rule::ConnectorId, err.to_string());
        }
    }

    fn semver(&mut self, root: &Map<String, Value>) {
        if let Some(Value::String(version)) = root.get("version")
            && let Err(err) = semver::Version::parse(version)
        {
            self.push(
                "/version".into(),
                Rule::Semver,
                format!("{version:?} is not a semantic version: {err}"),
            );
        }
    }

    /// Checks that `group` and `category` name a group and one of its
    /// categories. Whether they are there, and strings, is the schema's to
    /// say.
    fn classification(&mut self, root: &Map<String, Value>) {
        let (Some(Value::String(group)), Some(Value::String(category))) =
            (root.get("group"), root.get("category"))
        else {
            return;
        };
        if let Err(err) = Classification::parse(group, category) {
            let path = if matches!(err, InvalidClassification::Group(_)) {
                "/group"
            } else {
                "/category"
            };
            self.push(path.into(), Rule::Classification, err.to_string());
        }
    }

    /// Checks the server metadata against MCP `Implementation`.
    fn implementation(&mut self, root: &Map<String, Value>) {
        let implementation: Map<String, Value> = [
            "name",
            "title",
            "version",
            "description",
            "websiteUrl",
            "icons",
        ]
        .into_iter()
        .filter_map(|key| root.get(key).map(|value| (key.to_owned(), value.clone())))
        .collect();
        self.mcp("", McpDef::Implementation, &Value::Object(implementation));
    }

    /// Checks `instance` against `def` in every revision. An error the
    /// newer revision already reported is not repeated.
    fn mcp(&mut self, base: &str, def: McpDef, instance: &Value) {
        let mut seen = HashSet::new();
        for revision in McpRevision::ALL {
            for error in self.schemas.validate_mcp(revision, def, instance) {
                if seen.insert((error.path.clone(), error.message.clone())) {
                    self.push(
                        format!("{base}{}", error.path),
                        Rule::McpSchema(revision),
                        error.message,
                    );
                }
            }
        }
    }

    /// A connector carries its icon: at least one `data:` icon in `icons`,
    /// since a host loads a component without going to the network and
    /// does not fetch its `https:` icons. A workflow and a remote server's
    /// manifest are the host's to build: it fills theirs when it can.
    fn icon_required(&mut self, root: &Map<String, Value>) {
        let embedded = entries("", root, "icons").into_iter().any(|(_, icon)| {
            icon.get("src")
                .and_then(Value::as_str)
                .is_some_and(is_data_uri)
        });
        // `"remote": null` is a component connector, as `Manifest` reads it.
        let set = |key| root.get(key).is_some_and(|value| !value.is_null());
        if !embedded && !set("workflow") && !set("remote") {
            self.push(
                "/icons".into(),
                Rule::IconMissing,
                "a connector needs a data: icon (PNG or SVG); a host does not fetch a \
                 component's https: icons",
            );
        }
    }

    /// Checks every icon's `src`, and what a `data:` one holds. An `https:`
    /// icon is the host's to check when it fetches it.
    fn icons(&mut self, base: &str, owner: &Map<String, Value>) {
        for (path, icon) in entries(base, owner, "icons") {
            let Some(Value::String(src)) = icon.get("src") else {
                continue;
            };
            if !is_allowed_icon_src(src) {
                self.push(
                    pointer(&path, "src"),
                    Rule::IconSrc,
                    "icon src must be an https: URL or a data: URI",
                );
            } else if is_data_uri(src) {
                let declared = icon.get("mimeType").and_then(Value::as_str);
                if let Err(err) = check_data_icon(src, declared) {
                    self.push(pointer(&path, "src"), Rule::IconContent, err.to_string());
                }
            }
        }
    }

    fn tools(&mut self, root: &Map<String, Value>) {
        let mut names = HashSet::new();
        for (path, tool) in entries("", root, "tools") {
            self.mcp(&path, McpDef::Tool, tool);
            let Some(tool) = tool.as_object() else {
                continue;
            };
            if let Some(Value::String(name)) = tool.get("name") {
                self.tool_name(&pointer(&path, "name"), name, &mut names);
            }
            self.icons(&path, tool);
            for key in ["inputSchema", "outputSchema"] {
                if let Some(schema) = tool.get(key) {
                    self.json_schema(&pointer(&path, key), schema);
                }
            }
            let io = tool
                .get("_meta")
                .and_then(|meta| meta.get(TOOL_IO_META_KEY))
                .and_then(Value::as_object);
            for key in ["querySchema", "headersSchema"] {
                if let Some(schema) = io.and_then(|io| io.get(key)) {
                    let io_path = pointer(&pointer(&path, "_meta"), TOOL_IO_META_KEY);
                    self.json_schema(&pointer(&io_path, key), schema);
                }
            }
        }
    }

    fn tool_name(&mut self, path: &str, name: &str, names: &mut HashSet<String>) {
        if RESERVED_TOOL_NAMES
            .iter()
            .any(|reserved| reserved.eq_ignore_ascii_case(name))
        {
            self.push(
                path.into(),
                Rule::ReservedToolName,
                format!(
                    "{name:?} is reserved; reserved tool names: {}",
                    RESERVED_TOOL_NAMES.join(", ")
                ),
            );
        }
        if !is_camel_case(name) {
            self.push(
                path.into(),
                Rule::ToolNameFormat,
                format!(
                    "{name:?} must be camelCase (a lowercase letter, then letters or digits) \
                     and at most {TOOL_NAME_MAX_LEN} characters"
                ),
            );
        }
        if !names.insert(name.to_owned()) {
            self.push(
                path.into(),
                Rule::DuplicateName,
                format!("tool {name:?} is declared twice"),
            );
        }
    }

    /// Checks a tool schema: object root, 2020-12 dialect, no remote `$ref`,
    /// and that it compiles. It is only compiled when the cheaper checks
    /// pass, so one mistake is not reported twice.
    fn json_schema(&mut self, path: &str, schema: &Value) {
        let Some(object) = schema.as_object() else {
            return;
        };
        let before = self.found.len();
        if object.get("type") != Some(&Value::String("object".into())) {
            self.push(
                path.into(),
                Rule::SchemaRoot,
                r#"the schema root must be "type": "object""#,
            );
        }
        if let Some(dialect) = object.get("$schema")
            && dialect != JSON_SCHEMA_2020_12
        {
            self.push(
                pointer(path, "$schema"),
                Rule::SchemaDialect,
                format!("only JSON Schema 2020-12 ({JSON_SCHEMA_2020_12}) is supported"),
            );
        }
        let mut refs = Vec::new();
        remote_refs(schema, path, &mut refs);
        for (ref_path, target) in refs {
            self.push(
                ref_path,
                Rule::RemoteRef,
                format!(
                    "{target:?} is not a local reference; only \"#...\" references are allowed"
                ),
            );
        }
        if self.found.len() == before {
            self.schema_errors(path, Rule::InvalidJsonSchema, self.schemas.compile(schema));
        }
    }

    fn unique_names(&mut self, key: &str, owner: &Map<String, Value>, base: &str) {
        let mut names = HashSet::new();
        for (path, entry) in entries(base, owner, key) {
            if let Some(Value::String(name)) = entry.get("name")
                && !names.insert(name.as_str())
            {
                self.push(
                    pointer(&path, "name"),
                    Rule::DuplicateName,
                    format!("{name:?} is declared twice in {key}"),
                );
            }
        }
    }

    /// The choices of each input that has an `enum` are some a form can
    /// offer, and its default is one of them.
    fn choices(&mut self, root: &Map<String, Value>) {
        for (path, input) in entries("", root, "inputs") {
            let Some(choices) = input.get("enum") else {
                continue;
            };
            let at = pointer(&path, "enum");
            let plain = input.get("type").and_then(Value::as_str) == Some("string")
                && input.get("secret").and_then(Value::as_bool) != Some(true);
            if !plain {
                let message = "only a string that is no secret can have an enum";
                self.push(at, Rule::InputEnum, message);
                continue;
            }
            let Some(names) = choice_names(choices) else {
                let message = format!(
                    "an enum is 1 to {MAX_CHOICES} different strings of 1 to {MAX_CHOICE_LEN} \
                     characters on one line"
                );
                self.push(at, Rule::InputEnum, message);
                continue;
            };
            if let Some(default) = input.get("default")
                && !default.as_str().is_some_and(|name| names.contains(name))
            {
                let message = format!("{default} is not in the enum");
                self.push(pointer(&path, "default"), Rule::InputEnum, message);
            }
        }
    }

    /// No `oauth2` scheme asks for a scope twice, bare or described:
    /// the schema's `uniqueItems` misses `"a"` next to `{"name": "a"}`.
    fn scopes(&mut self, root: &Map<String, Value>) {
        let Some(auth) = root.get("auth").and_then(Value::as_object) else {
            return;
        };
        for (path, scheme) in entries("/auth", auth, "schemes") {
            let Some(scheme) = scheme.as_object() else {
                continue;
            };
            let mut names = HashSet::new();
            for (path, scope) in entries(&path, scheme, "scopes") {
                let name = match scope {
                    Value::String(name) => name,
                    Value::Object(scope) => match scope.get("name") {
                        Some(Value::String(name)) => name,
                        _ => continue,
                    },
                    _ => continue,
                };
                if !names.insert(name.as_str()) {
                    self.push(
                        path,
                        Rule::DuplicateName,
                        format!("{name:?} is asked for twice in scopes"),
                    );
                }
            }
        }
    }

    /// `auth.keyUrl` is an `https:` URL of at most [`KEY_URL_MAX_LEN`]
    /// printable ASCII characters, for a scheme that takes a key. A `header`
    /// scheme names a header the host does not own, with a prefix that cannot
    /// break the header, and its second key goes in a header of its own (names
    /// compared ignoring case). A `basic` scheme's fixed password and username
    /// suffix are printable ASCII, and the suffix holds no `:`.
    fn keys(&mut self, root: &Map<String, Value>) {
        let Some(auth) = root.get("auth").and_then(Value::as_object) else {
            return;
        };
        if let Some(Value::String(url)) = auth.get("keyUrl") {
            // The URL parser drops tabs and newlines and trims spaces, so
            // the string kept (and shown) could differ from the one checked.
            let https = url.len() <= KEY_URL_MAX_LEN
                && url.bytes().all(|c| c.is_ascii_graphic())
                && url::Url::parse(url).is_ok_and(|parsed| parsed.scheme() == "https");
            if !https {
                let message = format!(
                    "{url:?} is not an https: URL of at most {KEY_URL_MAX_LEN} printable ASCII characters"
                );
                self.push("/auth/keyUrl".to_owned(), Rule::KeyUrl, message);
            }
            let takes_key = entries("/auth", auth, "schemes")
                .into_iter()
                .any(|(_, scheme)| takes_key(scheme));
            if !takes_key {
                let message = "no header, bearer, query or basic scheme takes a key";
                self.push("/auth/keyUrl".to_owned(), Rule::KeyUrl, message);
            }
        }
        for (path, scheme) in entries("/auth", auth, "schemes") {
            match scheme.get("type").and_then(Value::as_str) {
                Some("header") => {}
                Some("basic") => {
                    self.basic(&path, scheme);
                    continue;
                }
                _ => continue,
            }
            self.header_key(&path, scheme);
            let Some(second) = scheme.get("second") else {
                continue;
            };
            let second_path = pointer(&path, "second");
            self.header_key(&second_path, second);
            if let (Some(first), Some(second)) = (key_name(scheme), key_name(second))
                && first.eq_ignore_ascii_case(second)
            {
                self.push(
                    pointer(&second_path, "name"),
                    Rule::DuplicateName,
                    format!("the second key needs a header of its own, not {second:?}"),
                );
            }
        }
    }

    /// The fixed `password` and the `usernameSuffix` of a `basic` scheme,
    /// at `path`.
    fn basic(&mut self, path: &str, scheme: &Value) {
        if let Some(Value::String(password)) = scheme.get("password")
            && let Err(why) = check_basic_password(password)
        {
            let message = format!("{password:?} {why}");
            self.push(pointer(path, "password"), Rule::AuthBasic, message);
        }
        if let Some(Value::String(suffix)) = scheme.get("usernameSuffix")
            && let Err(why) = check_basic_username_suffix(suffix)
        {
            let message = format!("{suffix:?} {why}");
            self.push(pointer(path, "usernameSuffix"), Rule::AuthBasic, message);
        }
    }

    /// The `name` and `prefix` of one key of a `header` scheme, at `path`.
    fn header_key(&mut self, path: &str, key: &Value) {
        if let Some(Value::String(name)) = key.get("name")
            && let Err(why) = check_auth_header(name)
        {
            let message = format!("{name:?} {why}");
            self.push(pointer(path, "name"), Rule::AuthHeader, message);
        }
        if let Some(Value::String(prefix)) = key.get("prefix")
            && let Err(why) = check_auth_prefix(prefix)
        {
            let message = format!("{prefix:?} {why}");
            self.push(pointer(path, "prefix"), Rule::AuthHeader, message);
        }
    }

    fn http_allow(&mut self, root: &Map<String, Value>) {
        let Some(Value::Array(allow)) = root
            .get("permissions")
            .and_then(|p| p.get("http"))
            .and_then(|h| h.get("allow"))
        else {
            return;
        };
        for (index, entry) in allow.iter().enumerate() {
            let path = pointer("/permissions/http/allow", index);
            let (origin, insecure, path) = match entry {
                Value::String(origin) => (origin, false, path),
                Value::Object(entry) => match entry.get("origin") {
                    Some(Value::String(origin)) => (
                        origin,
                        entry.get("allowInsecure") == Some(&Value::Bool(true)),
                        pointer(&path, "origin"),
                    ),
                    _ => continue,
                },
                _ => continue,
            };
            match check_origin(origin) {
                Ok("https") => {}
                Ok(_) if insecure => {}
                Ok(_) => self.push(
                    path,
                    Rule::InsecureHttpAllow,
                    format!("{origin:?} uses plain http; use https or set \"allowInsecure\": true"),
                ),
                Err(reason) => {
                    self.push(path, Rule::InvalidHttpAllow, format!("{origin:?} {reason}"));
                }
            }
        }
    }
}

impl Checker<'_> {
    /// Checks that machine tools are named once each, and that the
    /// connector has a directory to run them in.
    fn commands(&mut self, root: &Map<String, Value>) {
        let Some(permissions) = root.get("permissions").and_then(Value::as_object) else {
            return;
        };
        if !matches!(permissions.get("commands"), Some(Value::Array(c)) if !c.is_empty()) {
            return;
        }
        self.unique_names("commands", permissions, "/permissions");
        let access = permissions.get("fs").and_then(|fs| fs.get("access"));
        if access != Some(&Value::String("readwrite".into())) && root.get("remote").is_none() {
            let message = "machine tools run in the connector's own directory: \
                           ask for permissions.fs with access readwrite";
            self.push(
                "/permissions/commands".to_owned(),
                Rule::CommandsNeedFs,
                message,
            );
        }
    }
}

impl Checker<'_> {
    /// Checks a workflow: it has a graph, and nothing only a connector has.
    fn workflow(&mut self, root: &Map<String, Value>) {
        let Some(block) = root.get("workflow") else {
            return;
        };
        for (key, what) in [
            (
                "tools",
                "tools of its own (the host adds startRun, getRun, listRuns, cancelRun and sendEvent)",
            ),
            ("auth", "auth"),
            ("inputs", "inputs"),
            ("remote", "a remote server"),
        ] {
            let used = match root.get(key) {
                Some(Value::Array(items)) => !items.is_empty(),
                Some(_) => true,
                None => false,
            };
            if used {
                self.push(
                    format!("/{key}"),
                    Rule::WorkflowShape,
                    format!("a workflow has no {what}"),
                );
            }
        }
        for key in ["http", "fs", "commands", "kv"] {
            let used = match root.get("permissions").and_then(|p| p.get(key)) {
                Some(Value::Array(items)) => !items.is_empty(),
                None | Some(Value::Bool(false)) => false,
                Some(_) => true,
            };
            if used {
                self.push(
                    format!("/permissions/{key}"),
                    Rule::WorkflowShape,
                    "a workflow only handles results: it has no network, files, machine tools or \
                     key-value store of its own",
                );
            }
        }
        if let Some(settings) = block.get("settings") {
            self.json_schema("/workflow/settings", settings);
            for (path, message) in crate::workflow::settings_violations(settings) {
                self.push(
                    format!("/workflow/settings{path}"),
                    Rule::WorkflowSettings,
                    message,
                );
            }
        }
        // A block the schema rejected is reported there.
        if let Ok(spec) = serde_json::from_value::<WorkflowSpec>(block.clone()) {
            let settings = spec.settings.as_ref();
            for (path, message) in
                settings.map_or_default(|s| options::options_violations(s, &spec.uses))
            {
                self.push(
                    format!("/workflow/settings{path}"),
                    Rule::WorkflowSettings,
                    message,
                );
            }
            for (path, message) in spec.violations() {
                self.push(format!("/workflow{path}"), Rule::WorkflowGraph, message);
            }
        }
    }
}

impl Checker<'_> {
    /// Checks that `remote.url` is an http(s) URL on an allowlisted origin:
    /// the credential goes there.
    fn remote(&mut self, root: &Map<String, Value>) {
        let Some(Value::String(url)) = root.get("remote").and_then(|remote| remote.get("url"))
        else {
            return;
        };
        if root.get("permissions").and_then(|p| p.get("fs")).is_some() {
            let message = "a remote MCP server cannot use the host's filesystem".to_owned();
            self.push("/permissions/fs".to_owned(), Rule::RemoteFs, message);
        }
        if root
            .get("permissions")
            .and_then(|p| p.get("commands"))
            .is_some()
        {
            let message = "a remote MCP server cannot run the host's tools".to_owned();
            self.push(
                "/permissions/commands".to_owned(),
                Rule::RemoteCommands,
                message,
            );
        }
        let kv = root.get("permissions").and_then(|p| p.get("kv"));
        if kv == Some(&Value::Bool(true)) {
            let message = "a remote MCP server cannot use the host's key-value store".to_owned();
            self.push("/permissions/kv".to_owned(), Rule::RemoteKv, message);
        }
        if let Some(check) = root.get("remote").and_then(|remote| remote.get("keyCheck")) {
            self.key_check(root, check);
        }
        let path = "/remote/url".to_owned();
        let parsed = url::Url::parse(url).ok().filter(|parsed| {
            matches!(parsed.scheme(), "https" | "http")
                && parsed.host().is_some()
                && parsed.username().is_empty()
                && parsed.password().is_none()
                && parsed.fragment().is_none()
        });
        let Some(parsed) = parsed else {
            let message = format!("{url:?} is not an http(s) URL without user info or fragment");
            return self.push(path, Rule::RemoteUrl, message);
        };
        let allowed = root
            .get("permissions")
            .and_then(|p| p.get("http"))
            .and_then(|h| h.get("allow"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| match entry {
                Value::String(origin) => Some(origin.as_str()),
                entry => entry.get("origin").and_then(Value::as_str),
            })
            .any(|origin| url::Url::parse(origin).is_ok_and(|o| o.origin() == parsed.origin()));
        if !allowed {
            let origin = parsed.origin().ascii_serialization();
            let message = format!("{origin} must be in permissions.http.allow");
            self.push(path, Rule::RemoteUrl, message);
        }
    }
}

impl Checker<'_> {
    /// Checks `remote.keyCheck`: a tool name as MCP recommends one, arguments
    /// of at most [`KEY_CHECK_ARGUMENTS_MAX_LEN`] bytes, and a scheme that
    /// takes a key, which is what it checks.
    fn key_check(&mut self, root: &Map<String, Value>, check: &Value) {
        // A check of another shape is the schema's to report, alone.
        let Value::Object(check) = check else {
            return;
        };
        if let Some(Value::String(tool)) = check.get("tool")
            && !is_remote_tool_name(tool)
        {
            // Quoted cut to the longest name: a huge one is not repeated.
            let shown: String = tool.chars().take(KEY_CHECK_TOOL_MAX_LEN).collect();
            let more = if shown.len() < tool.len() { "…" } else { "" };
            let message = format!(
                "{shown:?}{more} is not a tool name of 1 to {KEY_CHECK_TOOL_MAX_LEN} letters, digits, '_', '-' or '.'"
            );
            self.push("/remote/keyCheck/tool".to_owned(), Rule::KeyCheck, message);
        }
        if let Some(arguments @ Value::Object(_)) = check.get("arguments")
            && arguments.to_string().len() > KEY_CHECK_ARGUMENTS_MAX_LEN
        {
            let message = format!("longer than {KEY_CHECK_ARGUMENTS_MAX_LEN} bytes as JSON");
            self.push(
                "/remote/keyCheck/arguments".to_owned(),
                Rule::KeyCheck,
                message,
            );
        }
        let takes_key = root
            .get("auth")
            .and_then(Value::as_object)
            .is_some_and(|auth| {
                entries("/auth", auth, "schemes")
                    .into_iter()
                    .any(|(_, scheme)| takes_key(scheme))
            });
        if !takes_key {
            let message = "no header, bearer, query or basic scheme takes a key";
            self.push("/remote/keyCheck".to_owned(), Rule::KeyCheck, message);
        }
    }
}

/// Whether an auth scheme takes a key: `header`, `bearer`, `query` or
/// `basic`.
fn takes_key(scheme: &Value) -> bool {
    matches!(
        scheme.get("type").and_then(Value::as_str),
        Some("header" | "bearer" | "query" | "basic")
    )
}

/// A tool name as MCP recommends one (SEP-986): 1 to
/// [`KEY_CHECK_TOOL_MAX_LEN`] ASCII letters, digits, `_`, `-` or `.`.
fn is_remote_tool_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= KEY_CHECK_TOOL_MAX_LEN
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
}

/// The entries of the array `owner[key]`, with their JSON Pointers below
/// `base`, the pointer to `owner`.
fn entries<'a>(base: &str, owner: &'a Map<String, Value>, key: &str) -> Vec<(String, &'a Value)> {
    let base = pointer(base, key);
    match owner.get(key) {
        Some(Value::Array(items)) => items
            .iter()
            .enumerate()
            .map(|(i, item)| (pointer(&base, i), item))
            .collect(),
        _ => Vec::new(),
    }
}

/// The longest `auth.keyUrl`, in bytes.
pub const KEY_URL_MAX_LEN: usize = 2048;

/// The longest `remote.keyCheck.tool`, in bytes: MCP's recommended limit.
pub const KEY_CHECK_TOOL_MAX_LEN: usize = 128;

/// The longest `remote.keyCheck.arguments`, in bytes of JSON.
pub const KEY_CHECK_ARGUMENTS_MAX_LEN: usize = 4096;

/// The longest header name of a `header` scheme, in bytes.
pub const AUTH_HEADER_MAX_LEN: usize = 128;

/// The longest prefix of a `header` scheme's key, in bytes.
pub const AUTH_PREFIX_MAX_LEN: usize = 32;

/// Headers the host sets or that carry the host's own state: a key may not
/// go in one (compared ignoring case).
const HOST_HEADERS: [&str; 13] = [
    "host",
    "content-length",
    "content-type",
    "transfer-encoding",
    "connection",
    "upgrade",
    "te",
    "trailer",
    "cookie",
    "accept",
    "mcp-session-id",
    "mcp-protocol-version",
    "last-event-id",
];

/// The `name` of one key of a `header` scheme.
fn key_name(key: &Value) -> Option<&str> {
    key.get("name").and_then(Value::as_str)
}

/// Checks a `header` scheme's header name: an RFC 9110 token of 1 to
/// [`AUTH_HEADER_MAX_LEN`] bytes that is not one of the host's headers.
fn check_auth_header(name: &str) -> Result<(), &'static str> {
    let token = |c: u8| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c);
    if name.is_empty() || name.len() > AUTH_HEADER_MAX_LEN || !name.bytes().all(token) {
        return Err("is not a header name (an RFC 9110 token of 1 to 128 characters)");
    }
    if HOST_HEADERS
        .iter()
        .any(|host| host.eq_ignore_ascii_case(name))
    {
        return Err("is a header the host sets");
    }
    Ok(())
}

/// Checks a `header` scheme's prefix: at most [`AUTH_PREFIX_MAX_LEN`]
/// printable ASCII characters (none is no prefix), not starting with a
/// space and not ending with a letter or digit (`"Bearer"` written without
/// its space).
fn check_auth_prefix(prefix: &str) -> Result<(), &'static str> {
    if prefix.len() > AUTH_PREFIX_MAX_LEN || !prefix.bytes().all(|c| matches!(c, b' '..=b'~')) {
        return Err("is not at most 32 printable ASCII characters");
    }
    if prefix.starts_with(' ') {
        return Err("starts with a space");
    }
    if prefix.ends_with(|c: char| c.is_ascii_alphanumeric()) {
        return Err("ends with a letter or digit: is a space or `=` missing?");
    }
    Ok(())
}

/// The longest fixed password of a `basic` scheme, in bytes.
pub const BASIC_PASSWORD_MAX_LEN: usize = 64;

/// The longest `usernameSuffix` of a `basic` scheme, in bytes.
pub const BASIC_USERNAME_SUFFIX_MAX_LEN: usize = 64;

/// Whether every byte of `text` is printable ASCII, space included.
fn is_printable_ascii(text: &str) -> bool {
    text.bytes().all(|c| matches!(c, b' '..=b'~'))
}

/// Checks a `basic` scheme's fixed password: at most
/// [`BASIC_PASSWORD_MAX_LEN`] printable ASCII characters, none being an
/// empty password.
fn check_basic_password(password: &str) -> Result<(), &'static str> {
    if password.len() > BASIC_PASSWORD_MAX_LEN || !is_printable_ascii(password) {
        return Err("is not at most 64 printable ASCII characters");
    }
    Ok(())
}

/// Checks a `basic` scheme's `usernameSuffix`: 1 to
/// [`BASIC_USERNAME_SUFFIX_MAX_LEN`] printable ASCII characters, without
/// `:`, which ends a Basic username (RFC 7617).
fn check_basic_username_suffix(suffix: &str) -> Result<(), &'static str> {
    if suffix.is_empty()
        || suffix.len() > BASIC_USERNAME_SUFFIX_MAX_LEN
        || !is_printable_ascii(suffix)
    {
        return Err("is not 1 to 64 printable ASCII characters");
    }
    if suffix.contains(':') {
        return Err("holds ':', which ends a Basic username (RFC 7617)");
    }
    Ok(())
}

/// Whether `name` is a tool name: `^[a-z][a-zA-Z0-9]*$`, at most
/// [`TOOL_NAME_MAX_LEN`] characters.
#[must_use]
pub fn is_camel_case(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_alphanumeric())
        && name.len() <= TOOL_NAME_MAX_LEN
}

fn is_data_uri(src: &str) -> bool {
    src.get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"))
}

fn is_allowed_icon_src(src: &str) -> bool {
    let scheme = src
        .split_once(':')
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    matches!(scheme.as_deref(), Some("https" | "data"))
}

/// Parses an allowlist origin and returns its scheme.
fn check_origin(origin: &str) -> Result<&'static str, &'static str> {
    let url = url::Url::parse(origin).map_err(|_| "is not a URL")?;
    let scheme = match url.scheme() {
        "https" => "https",
        "http" => "http",
        _ => return Err("must use https (or http with allowInsecure)"),
    };
    let is_origin = url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none();
    if is_origin {
        Ok(scheme)
    } else {
        Err("must be an origin: scheme, host and optional port only")
    }
}

/// Keywords whose values are data, not schemas.
const DATA_KEYWORDS: [&str; 4] = ["const", "enum", "examples", "default"];

/// Keywords whose values map names to schemas.
const SCHEMA_MAP_KEYWORDS: [&str; 6] = [
    "properties",
    "patternProperties",
    "$defs",
    "definitions",
    "dependentSchemas",
    "dependencies",
];

/// Collects `$ref`/`$dynamicRef` values in `schema` that are not
/// same-document (`#...`) references.
fn remote_refs(schema: &Value, path: &str, found: &mut Vec<(String, String)>) {
    match schema {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                remote_refs(item, &pointer(path, index), found);
            }
        }
        Value::Object(object) => {
            for (key, value) in object {
                let child = pointer(path, key);
                if DATA_KEYWORDS.contains(&key.as_str()) {
                    continue;
                }
                if matches!(key.as_str(), "$ref" | "$dynamicRef") {
                    if let Value::String(target) = value
                        && !target.starts_with('#')
                    {
                        found.push((child, target.clone()));
                    }
                } else if SCHEMA_MAP_KEYWORDS.contains(&key.as_str())
                    && let Value::Object(map) = value
                {
                    for (name, subschema) in map {
                        remote_refs(subschema, &pointer(&child, name), found);
                    }
                } else {
                    remote_refs(value, &child, found);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "validation_tests.rs"]
mod tests;
