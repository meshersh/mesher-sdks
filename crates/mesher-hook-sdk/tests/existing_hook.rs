// Copyright 2026 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! A hook written against mesher-hook-sdk 0.9.0, before it became a
//! re-export of mesher-intake-sdk. It names every public item 0.9.0 had, so
//! one that goes missing or changes its shape fails to compile here. Do not
//! update it to a newer API: a hook in the field is not updated either.

use mesher_hook_sdk::{
    ABI_VERSION, Event, EventOut, HandleInput, Handshake, HandshakeBody, HandshakeRespond,
    HandshakeWhen, Input, InputType, MAX_HANDSHAKE_KEYS, Manifest, Output, Request, dispatch,
    equal, hmac_sha256_hex, png_icon, run, svg_icon, valid_hmac_sha256,
};
use serde_json::{Value, json};

fn manifest() -> Manifest {
    Manifest::new("example", "1.0.0")
        .description("An example")
        .icon(svg_icon("<svg/>"))
        .input(Input::string("secret", "Secret").from_provider().required())
        .input(Input::string("token", "Token").secret())
        .input(Input::number("limit", "Limit"))
        .input(Input::boolean("loud", "Loud"))
        .input(Input::array("labels", "Labels", InputType::String).placeholder("bug, p1"))
        .event("received", "A request came")
        .handshake(Handshake::json(
            "/type",
            "webhook.verification",
            200,
            [("challenge", "/data/challenge")],
        ))
}

fn handle(input: &HandleInput) -> Output {
    let request: &Request = &input.request;
    let secret = input.input_str("secret").unwrap_or_default();
    let signature = request.header("X-Signature").unwrap_or_default();
    if !valid_hmac_sha256(secret.as_bytes(), &request.body, signature) {
        return Output::reject("wrong signature");
    }
    if request.query("ping").is_some() {
        return Output::ignore("a ping");
    }
    let mut event = EventOut::new("received", request.body_json());
    if let Some(label) = input.input_strs("labels").first() {
        event = event.dedup_key(*label);
    }
    Output::accept(vec![event])
}

/// Runs the hook as the host does: the exit code and its answer.
fn call(command: &str, stdin: &Value) -> (i32, Value) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = dispatch(
        &["hook".to_owned(), command.to_owned()],
        &mut stdin.to_string().as_bytes(),
        &mut out,
        &mut err,
        &manifest(),
        handle,
    );
    (code, serde_json::from_slice(&out).unwrap_or_default())
}

#[test]
fn prints_the_manifest_the_host_reads() {
    assert_eq!(
        call("manifest", &Value::Null),
        (
            0,
            json!({
                "abiVersion": 1,
                "name": "example",
                "version": "1.0.0",
                "description": "An example",
                "icon": "data:image/svg+xml;base64,PHN2Zy8+",
                "inputs": [
                    { "name": "secret", "label": "Secret", "type": "string",
                      "secret": true, "fromProvider": true, "required": true },
                    { "name": "token", "label": "Token", "type": "string", "secret": true },
                    { "name": "limit", "label": "Limit", "type": "number" },
                    { "name": "loud", "label": "Loud", "type": "boolean" },
                    { "name": "labels", "label": "Labels", "placeholder": "bug, p1",
                      "type": "array", "items": "string" }
                ],
                "events": [{ "name": "received", "description": "A request came" }],
                "handshake": {
                    "when": { "pointer": "/type", "equals": "webhook.verification" },
                    "respond": { "status": 200, "json": { "challenge": "/data/challenge" } }
                }
            })
        )
    );
}

#[test]
fn answers_a_request_as_the_host_sends_it() {
    let request = |signature: &str, query: Value| {
        json!({
            "abiVersion": 1,
            "registrationId": "r1",
            "request": {
                "method": "POST", "path": "/hooks/in/x", "query": query,
                "headers": { "x-signature": [signature] }, "body": "eyJuIjoxfQ=="
            },
            "inputs": { "secret": "s3cret", "labels": ["bug"] },
            "now": "2026-01-01T00:00:00Z"
        })
    };
    let signature = hmac_sha256_hex(b"s3cret", br#"{"n":1}"#);
    assert_eq!(
        call("handle", &request(&signature, json!({}))),
        (
            0,
            json!({ "accept": true, "events": [
                { "name": "received", "dedupKey": "bug", "payload": { "n": 1 } }
            ] })
        )
    );
    assert_eq!(
        call("handle", &request(&signature, json!({ "ping": ["1"] }))),
        (
            0,
            json!({ "accept": true, "reason": "a ping", "events": [] })
        )
    );
    assert_eq!(
        call("handle", &request("nope", json!({}))),
        (
            0,
            json!({ "accept": false, "reason": "wrong signature", "events": [] })
        )
    );
}

/// The parts a hook's own tests use: struct literals, fields and `run`.
#[test]
fn every_public_field_is_still_there() {
    let built = Manifest {
        abi_version: ABI_VERSION,
        name: "x".into(),
        version: "1".into(),
        description: String::new(),
        icon: png_icon(b"\x89P"),
        inputs: vec![Input {
            name: "n".into(),
            label: String::new(),
            placeholder: String::new(),
            kind: InputType::Number,
            items: None,
            secret: false,
            from_provider: false,
            required: false,
        }],
        events: vec![Event {
            name: "e".into(),
            description: String::new(),
        }],
        handshake: Some(Handshake {
            when: HandshakeWhen {
                pointer: "/t".into(),
                equals: "v".into(),
            },
            respond: HandshakeRespond {
                status: 200,
                body: HandshakeBody::Text("/c".into()),
            },
        }),
    };
    assert_eq!(
        built,
        Manifest::new("x", "1")
            .icon("data:image/png;base64,iVA=")
            .input(Input::number("n", ""))
            .event("e", "")
            .handshake(Handshake::text("/t", "v", 200, "/c"))
    );
    assert_eq!((ABI_VERSION, MAX_HANDSHAKE_KEYS), (1, 8));
    let wrong = Handshake::text("t", "v", 200, "/c").violations();
    assert_eq!(wrong.len(), 1);

    let input = HandleInput {
        abi_version: 1,
        registration_id: "r1".into(),
        request: Request {
            method: "POST".into(),
            path: "/".into(),
            ..Request::default()
        },
        inputs: serde_json::Map::new(),
        now: String::new(),
    };
    let Output {
        accept,
        reason,
        events,
    } = handle(&input);
    assert_eq!(
        (accept, reason.as_str(), events.len()),
        (false, "wrong signature", 0)
    );
    let EventOut {
        name,
        dedup_key,
        payload,
    } = EventOut::new("e", json!(1));
    assert_eq!((name.as_str(), dedup_key.as_str()), ("e", ""));
    assert_eq!(payload, json!(1));
    assert!(equal(b"a", b"a"));
    // The test binary's arguments are neither `manifest` nor `handle`.
    assert_eq!(run(&manifest(), handle), 2);
}
