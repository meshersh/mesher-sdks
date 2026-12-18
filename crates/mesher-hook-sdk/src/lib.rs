// Copyright 2026 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! Write webhook hooks in Rust.
//!
//! A hook is a WASI preview1 command (`wasm32-wasip1`) that a host (mesher.sh
//! or `AgentRQ`) runs when a request reaches one of its URLs. It is run two
//! ways, and answers with JSON on stdout:
//!
//! - `hook manifest`: what it is — its name, version, the inputs a
//!   registration gives it (its webhook secret, say) and the events it writes;
//! - `hook handle`: one request, read as JSON on stdin ([`HandleInput`]). It
//!   checks the request (a signature against the secret, usually), and
//!   answers whether it accepts it and the events it becomes ([`Output`]),
//!   each carrying the body as the service sent it.
//!
//! A hook cannot reach the network, the files or the environment; it has the
//! clock, randomness, 32 MiB of memory and 250 ms.
//!
//! A vendor's verification challenge, which wants its answer at once, is a
//! [`Handshake`] in the manifest: the host answers it itself, without
//! running the hook.
//!
//! ```no_run
//! use mesher_hook_sdk::{EventOut, HandleInput, Input, Manifest, Output, equal};
//!
//! fn manifest() -> Manifest {
//!     Manifest::new("example", "1.0.0")
//!         .input(Input::string("token", "Shared secret").secret().required())
//!         .event("received", "A request came")
//! }
//!
//! fn handle(input: &HandleInput) -> Output {
//!     let token = input.input_str("token").unwrap_or_default();
//!     let given = input.request.header("x-token").unwrap_or_default();
//!     if !equal(token.as_bytes(), given.as_bytes()) {
//!         return Output::reject("wrong token");
//!     }
//!     Output::accept(vec![EventOut::new("received", input.request.body_json())])
//! }
//!
//! fn main() {
//!     std::process::exit(mesher_hook_sdk::run(&manifest(), handle));
//! }
//! ```

use std::collections::BTreeMap;
use std::io::{Read, Write};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use sha2::Sha256;

const HEX: &[u8; 16] = b"0123456789abcdef";

/// The version of the contract between a host and a hook.
pub const ABI_VERSION: u32 = 1;

/// What a hook says about itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// Always [`ABI_VERSION`].
    pub abi_version: u32,
    /// `^[a-z][a-z0-9-]{0,63}$`.
    pub name: String,
    /// 1 to 32 characters.
    pub version: String,
    /// What the hook is for, at most 512 bytes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The image a host shows beside the hook: a base64 `data:` URI of an
    /// SVG or PNG, at most 16 KiB ([`svg_icon`], [`png_icon`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// What a registration gives it: at least one required secret, at most 32.
    #[serde(default)]
    pub inputs: Vec<Input>,
    /// What it writes: 1 to 64.
    #[serde(default)]
    pub events: Vec<Event>,
    /// A verification request the host answers itself, at once and with no
    /// wasm, such as a vendor's `webhook.verification` or Slack's
    /// `url_verification` challenge. Such a request is not kept as a
    /// delivery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handshake: Option<Handshake>,
}

impl Manifest {
    /// A manifest with no inputs or events yet.
    #[must_use]
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            abi_version: ABI_VERSION,
            name: name.into(),
            version: version.into(),
            description: String::new(),
            icon: String::new(),
            inputs: Vec::new(),
            events: Vec::new(),
            handshake: None,
        }
    }

    /// With `description`.
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// With the icon `icon`, a `data:` URI ([`svg_icon`], [`png_icon`]).
    #[must_use]
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = icon.into();
        self
    }

    /// With `input`.
    #[must_use]
    pub fn input(mut self, input: Input) -> Self {
        self.inputs.push(input);
        self
    }

    /// With the event `name` (`^[a-z][a-z0-9._-]{0,63}$`), which means
    /// `description`.
    #[must_use]
    pub fn event(mut self, name: impl Into<String>, description: impl Into<String>) -> Self {
        self.events.push(Event {
            name: name.into(),
            description: description.into(),
        });
        self
    }

    /// With the verification handshake `handshake`, which the host answers
    /// itself.
    #[must_use]
    pub fn handshake(mut self, handshake: Handshake) -> Self {
        self.handshake = Some(handshake);
        self
    }
}

/// The most fields of a handshake's JSON answer.
pub const MAX_HANDSHAKE_KEYS: usize = 8;

/// A verification request the host answers itself, declared in the
/// manifest: when the request's JSON body has [`HandshakeWhen::equals`] at
/// [`HandshakeWhen::pointer`], the host answers
/// [`HandshakeRespond::status`] with parts of the body, picked by JSON
/// pointers, and does not run the hook. For example:
///
/// ```json
/// {"when": {"pointer": "/type", "equals": "webhook.verification"},
///  "respond": {"status": 200, "json": {"challenge": "/data/challenge"}}}
/// ```
///
/// Only pointers into the request, never values of its own: the host
/// echoes what the vendor sent. Check it with [`Handshake::violations`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Handshake {
    /// Which requests are handshakes.
    pub when: HandshakeWhen,
    /// What the host answers them with.
    pub respond: HandshakeRespond,
}

/// Which requests are handshakes: those whose JSON body has `equals` at
/// `pointer`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandshakeWhen {
    /// A JSON pointer (RFC 6901) into the body, such as `/type`.
    pub pointer: String,
    /// The text it holds in a handshake, such as `webhook.verification`.
    pub equals: String,
}

/// The answer to a handshake: `{"status", "json"}` or `{"status", "text"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RespondJson", into = "RespondJson")]
pub struct HandshakeRespond {
    /// The HTTP status: 200 to 299.
    pub status: u16,
    /// The body.
    pub body: HandshakeBody,
}

/// [`HandshakeRespond`] as JSON has it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RespondJson {
    status: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    json: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

impl TryFrom<RespondJson> for HandshakeRespond {
    type Error = &'static str;

    fn try_from(raw: RespondJson) -> Result<Self, Self::Error> {
        let body = match (raw.json, raw.text) {
            (Some(fields), None) => HandshakeBody::Json(fields),
            (None, Some(pointer)) => HandshakeBody::Text(pointer),
            _ => return Err("a handshake responds with either json or text"),
        };
        Ok(Self {
            status: raw.status,
            body,
        })
    }
}

impl From<HandshakeRespond> for RespondJson {
    fn from(respond: HandshakeRespond) -> Self {
        let (json, text) = match respond.body {
            HandshakeBody::Json(fields) => (Some(fields), None),
            HandshakeBody::Text(pointer) => (None, Some(pointer)),
        };
        Self {
            status: respond.status,
            json,
            text,
        }
    }
}

/// The body of the answer to a handshake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandshakeBody {
    /// A JSON object: each field, at most [`MAX_HANDSHAKE_KEYS`], holds the
    /// part of the request's body at its JSON pointer, as
    /// `{"challenge": "/data/challenge"}`.
    Json(BTreeMap<String, String>),
    /// Text: the part of the request's body at this JSON pointer, as
    /// `/challenge`.
    Text(String),
}

impl Handshake {
    /// A handshake for requests with `equals` at `pointer`, answered with
    /// `status` and a JSON object of `fields`: each a name and a JSON
    /// pointer into the request's body.
    #[must_use]
    pub fn json<K: Into<String>, P: Into<String>>(
        pointer: impl Into<String>,
        equals: impl Into<String>,
        status: u16,
        fields: impl IntoIterator<Item = (K, P)>,
    ) -> Self {
        let fields = fields
            .into_iter()
            .map(|(key, pointer)| (key.into(), pointer.into()))
            .collect();
        Self::new(pointer, equals, status, HandshakeBody::Json(fields))
    }

    /// A handshake for requests with `equals` at `pointer`, answered with
    /// `status` and, as text, the part of the request's body at `text`.
    #[must_use]
    pub fn text(
        pointer: impl Into<String>,
        equals: impl Into<String>,
        status: u16,
        text: impl Into<String>,
    ) -> Self {
        Self::new(pointer, equals, status, HandshakeBody::Text(text.into()))
    }

    fn new(
        pointer: impl Into<String>,
        equals: impl Into<String>,
        status: u16,
        body: HandshakeBody,
    ) -> Self {
        Self {
            when: HandshakeWhen {
                pointer: pointer.into(),
                equals: equals.into(),
            },
            respond: HandshakeRespond { status, body },
        }
    }

    /// Everything wrong with it, each as `<pointer in the manifest>:
    /// <what>`: a status outside 200 to 299, a JSON answer with no fields,
    /// more than [`MAX_HANDSHAKE_KEYS`] or one with an empty name, and any
    /// pointer that is not a JSON pointer. [`dispatch`] refuses to give a
    /// manifest with any.
    #[must_use]
    pub fn violations(&self) -> Vec<String> {
        let mut found = Vec::new();
        if !is_json_pointer(&self.when.pointer) {
            found.push(format!(
                "/handshake/when/pointer: {:?} is not a JSON pointer",
                self.when.pointer
            ));
        }
        let status = self.respond.status;
        if !(200..=299).contains(&status) {
            found.push(format!(
                "/handshake/respond/status: {status} is not a success status, 200 to 299"
            ));
        }
        match &self.respond.body {
            HandshakeBody::Json(fields) => {
                if fields.is_empty() || fields.len() > MAX_HANDSHAKE_KEYS {
                    found.push(format!(
                        "/handshake/respond/json: 1 to {MAX_HANDSHAKE_KEYS} fields, not {}",
                        fields.len()
                    ));
                }
                for (key, pointer) in fields {
                    if key.is_empty() {
                        found.push("/handshake/respond/json: a field has no name".to_owned());
                    }
                    if !is_json_pointer(pointer) {
                        let key = key.replace('~', "~0").replace('/', "~1");
                        found.push(format!(
                            "/handshake/respond/json/{key}: {pointer:?} is not a JSON pointer"
                        ));
                    }
                }
            }
            HandshakeBody::Text(pointer) => {
                if !is_json_pointer(pointer) {
                    found.push(format!(
                        "/handshake/respond/text: {pointer:?} is not a JSON pointer"
                    ));
                }
            }
        }
        found
    }
}

/// Whether `text` is a JSON pointer (RFC 6901): empty, or `/` tokens in
/// which `~` is only `~0` or `~1`.
fn is_json_pointer(text: &str) -> bool {
    (text.is_empty() || text.starts_with('/'))
        && text
            .split('~')
            .skip(1)
            .all(|rest| rest.starts_with('0') || rest.starts_with('1'))
}

/// A value a registration gives the hook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    /// `^[a-zA-Z][a-zA-Z0-9_]{0,63}$`.
    pub name: String,
    /// What a person is asked.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// An example a registration form shows in the empty field, such as
    /// `main, release/*` for a list of branches.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub placeholder: String,
    /// The value's type.
    #[serde(rename = "type")]
    pub kind: InputType,
    /// An array's element type: string or number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<InputType>,
    /// Never shown again once stored. Only a string can be.
    #[serde(default, skip_serializing_if = "is_false")]
    pub secret: bool,
    /// A secret the provider issues (a Sentry integration's client secret,
    /// say): a form asks for it to be pasted rather than offering to make one.
    #[serde(default, skip_serializing_if = "is_false")]
    pub from_provider: bool,
    /// A registration must give it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
}

impl Input {
    fn of(name: impl Into<String>, label: impl Into<String>, kind: InputType) -> Self {
        Self {
            name: name.into(),
            label: label.into(),
            placeholder: String::new(),
            kind,
            items: None,
            secret: false,
            from_provider: false,
            required: false,
        }
    }

    /// A text input.
    #[must_use]
    pub fn string(name: impl Into<String>, label: impl Into<String>) -> Self {
        Self::of(name, label, InputType::String)
    }

    /// A number input.
    #[must_use]
    pub fn number(name: impl Into<String>, label: impl Into<String>) -> Self {
        Self::of(name, label, InputType::Number)
    }

    /// A true-or-false input.
    #[must_use]
    pub fn boolean(name: impl Into<String>, label: impl Into<String>) -> Self {
        Self::of(name, label, InputType::Boolean)
    }

    /// A list of `items`.
    #[must_use]
    pub fn array(name: impl Into<String>, label: impl Into<String>, items: InputType) -> Self {
        Self {
            items: Some(items),
            ..Self::of(name, label, InputType::Array)
        }
    }

    /// Secret: never shown once stored.
    #[must_use]
    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }

    /// A secret the provider issues, to be pasted, not made up.
    #[must_use]
    pub fn from_provider(mut self) -> Self {
        self.secret = true;
        self.from_provider = true;
        self
    }

    /// With the example `placeholder` shown in the empty field.
    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Required: a registration must give it.
    #[must_use]
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }
}

/// The type of an [`Input`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InputType {
    /// Text.
    String,
    /// A number.
    Number,
    /// True or false.
    Boolean,
    /// A list.
    Array,
}

/// One kind of event a hook writes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// `^[a-z][a-z0-9._-]{0,63}$`.
    pub name: String,
    /// What it means.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// The request a hook checks.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Request {
    /// The HTTP method.
    pub method: String,
    /// The path, without the query.
    pub path: String,
    /// The query parameters, each with every value it was given.
    #[serde(default)]
    pub query: BTreeMap<String, Vec<String>>,
    /// The headers by lowercase name, each with every value it was given.
    #[serde(default)]
    pub headers: BTreeMap<String, Vec<String>>,
    /// The body; base64 in JSON.
    #[serde(default, with = "base64_bytes")]
    pub body: Vec<u8>,
}

impl Request {
    /// The first value of the header `name`, in any case.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        first(self.headers.get(&name.to_ascii_lowercase()))
    }

    /// The first value of the query parameter `name`.
    #[must_use]
    pub fn query(&self, name: &str) -> Option<&str> {
        first(self.query.get(name))
    }

    /// The body as JSON; as a JSON string when it is not JSON; nothing
    /// when it is empty.
    #[must_use]
    pub fn body_json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&self.body).into_owned()))
    }
}

fn first(values: Option<&Vec<String>>) -> Option<&str> {
    values?.first().map(String::as_str)
}

/// What a hook reads on stdin for `handle`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandleInput {
    /// The ABI version the host speaks.
    pub abi_version: u32,
    /// The registration the request came for.
    pub registration_id: String,
    /// The request.
    pub request: Request,
    /// The registration's inputs, secrets included.
    #[serde(default)]
    pub inputs: Map<String, Value>,
    /// The time, in RFC 3339.
    #[serde(default)]
    pub now: String,
}

impl HandleInput {
    /// The input `name`, when it is text.
    #[must_use]
    pub fn input_str(&self, name: &str) -> Option<&str> {
        self.inputs.get(name)?.as_str()
    }

    /// The text items of the array input `name`; none when it is missing or
    /// not an array.
    #[must_use]
    pub fn input_strs(&self, name: &str) -> Vec<&str> {
        self.inputs
            .get(name)
            .and_then(Value::as_array)
            .map_or_default(|items| items.iter().filter_map(Value::as_str).collect())
    }
}

/// One event a hook writes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventOut {
    /// An event the manifest declares.
    pub name: String,
    /// A request with the same key as one already received fires nothing;
    /// at most 255 bytes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dedup_key: String,
    /// A one-line name for the event, such as `Jira issue ABC-1234`, that a
    /// task's title may take: at most [`MAX_SUBJECT_LENGTH`] characters.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subject: String,
    /// What it carries: the request's body as the service sent it,
    /// usually [`Request::body_json`], for the tools and workflows the
    /// host's routes call to read and decide on.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub payload: Value,
}

impl EventOut {
    /// The event `name` carrying `payload`.
    #[must_use]
    pub fn new(name: impl Into<String>, payload: Value) -> Self {
        Self {
            name: name.into(),
            dedup_key: String::new(),
            subject: String::new(),
            payload,
        }
    }

    /// With the key against duplicates `key`.
    #[must_use]
    pub fn dedup_key(mut self, key: impl Into<String>) -> Self {
        self.dedup_key = key.into();
        self
    }

    /// With the subject `text`, made one line of at most
    /// [`MAX_SUBJECT_LENGTH`] characters by [`subject`].
    #[must_use]
    pub fn subject(mut self, text: &str) -> Self {
        self.subject = subject(text);
        self
    }
}

/// A hook's answer to one request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Output {
    /// False when the request failed the check.
    pub accept: bool,
    /// Why it was refused, or why there is nothing to do; at most 512 bytes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    /// The events it becomes: at most 32.
    #[serde(default)]
    pub events: Vec<EventOut>,
}

impl Output {
    /// Accepted, becoming `events`.
    #[must_use]
    pub fn accept(events: Vec<EventOut>) -> Self {
        Self {
            accept: true,
            reason: String::new(),
            events,
        }
    }

    /// Genuine, but nothing to do (an event no one routes, say): the host
    /// keeps nothing of it.
    #[must_use]
    pub fn ignore(reason: impl Into<String>) -> Self {
        Self {
            accept: true,
            reason: reason.into(),
            events: Vec::new(),
        }
    }

    /// Refused, because `reason` (a wrong signature, usually).
    #[must_use]
    pub fn reject(reason: impl Into<String>) -> Self {
        Self {
            accept: false,
            reason: reason.into(),
            events: Vec::new(),
        }
    }
}

/// Runs the hook as the host asked through the process's arguments and
/// stdio; the exit code to end with.
pub fn run(manifest: &Manifest, handle: impl FnOnce(&HandleInput) -> Output) -> i32 {
    let args: Vec<String> = std::env::args().collect();
    dispatch(
        &args,
        &mut std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
        manifest,
        handle,
    )
}

/// Runs the hook as `args` (`hook manifest` or `hook handle`) ask, reading
/// `stdin` and answering on `stdout`; the exit code: 0, or 1 when the input
/// is not understood, the manifest's handshake is invalid
/// ([`Handshake::violations`]) or the answer cannot be written, 2 for
/// other arguments.
pub fn dispatch(
    args: &[String],
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    manifest: &Manifest,
    handle: impl FnOnce(&HandleInput) -> Output,
) -> i32 {
    let answer = match args.get(1).map(String::as_str) {
        Some("manifest") => {
            let wrong = manifest
                .handshake
                .as_ref()
                .map_or_else(Vec::new, Handshake::violations);
            if !wrong.is_empty() {
                let _ = writeln!(stderr, "the manifest is invalid:\n{}", wrong.join("\n"));
                return 1;
            }
            serde_json::to_vec(manifest)
        }
        Some("handle") => {
            let mut bytes = Vec::new();
            let input = stdin
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())
                .and_then(|_| {
                    serde_json::from_slice::<HandleInput>(&bytes).map_err(|e| e.to_string())
                });
            match input {
                Ok(input) => serde_json::to_vec(&handle(&input)),
                Err(error) => {
                    let _ = writeln!(stderr, "the input is not understood: {error}");
                    return 1;
                }
            }
        }
        _ => {
            let _ = writeln!(stderr, "usage: hook manifest | hook handle");
            return 2;
        }
    };
    let written = answer
        .map_err(std::io::Error::from)
        .and_then(|json| stdout.write_all(&json).and_then(|()| stdout.flush()));
    match written {
        Ok(()) => 0,
        Err(error) => {
            let _ = writeln!(stderr, "the answer could not be written: {error}");
            1
        }
    }
}

/// Whether `a` and `b` are equal, in a time that does not tell where they
/// differ: compare secrets and signatures with it.
#[must_use]
pub fn equal(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// Whether `signature` is the hex HMAC-SHA256 of `message` under `secret`,
/// in any case, compared in constant time. An empty secret never matches.
#[must_use]
pub fn valid_hmac_sha256(secret: &[u8], message: &[u8], signature: &str) -> bool {
    !secret.is_empty()
        && equal(
            hmac_sha256_hex(secret, message).as_bytes(),
            signature.to_ascii_lowercase().as_bytes(),
        )
}

/// The longest subject a host takes, in characters.
pub const MAX_SUBJECT_LENGTH: usize = 76;

/// `text` as an event's subject: its runs of whitespace, line breaks
/// included, made single spaces, and cut to [`MAX_SUBJECT_LENGTH`]
/// characters, ending in `…` when it was cut.
#[must_use]
pub fn subject(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() <= MAX_SUBJECT_LENGTH {
        return words;
    }
    let mut cut: String = words.chars().take(MAX_SUBJECT_LENGTH - 1).collect();
    cut.push('…');
    cut
}

/// An SVG image as a manifest's icon.
#[must_use]
pub fn svg_icon(svg: &str) -> String {
    format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg))
}

/// A PNG image as a manifest's icon.
#[must_use]
pub fn png_icon(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", STANDARD.encode(png))
}

/// The HMAC-SHA256 of `message` under `key`, in lowercase hex, as GitHub's
/// `X-Hub-Signature-256` carries it after `sha256=`.
///
/// # Panics
///
/// Never: HMAC takes a key of any length.
#[must_use]
pub fn hmac_sha256_hex(key: &[u8], message: &[u8]) -> String {
    let mut mac =
        <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC takes a key of any length");
    mac.update(message);
    let digest = mac.finalize().into_bytes();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push(char::from(HEX[usize::from(byte >> 4)]));
        hex.push(char::from(HEX[usize::from(byte & 0xf)]));
    }
    hex
}

// serde's `skip_serializing_if` passes a reference.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// `Vec<u8>` as base64 text; `null` reads as empty.
mod base64_bytes {
    use super::{Deserialize, Deserializer, STANDARD, Serializer};
    use base64::Engine as _;

    pub(super) fn serialize<S: Serializer>(bytes: &[u8], out: S) -> Result<S::Ok, S::Error> {
        out.serialize_str(&STANDARD.encode(bytes))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Vec<u8>, D::Error> {
        let text = Option::<String>::deserialize(input)?.unwrap_or_default();
        STANDARD.decode(text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests;
