// Copyright 2026 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use serde_json::json;

use super::*;

fn manifest() -> Manifest {
    Manifest::new("example", "1.0.0")
        .description("An example")
        .input(Input::string("token", "Token").secret().required())
        .input(Input::number("limit", "Limit"))
        .input(Input::boolean("loud", ""))
        .input(Input::array("labels", "Labels", InputType::String))
        .event("received", "A request came")
}

#[test]
fn a_manifest_is_written_as_the_host_reads_it() {
    assert_eq!(
        serde_json::to_value(manifest()).unwrap(),
        json!({
            "abiVersion": 1,
            "name": "example",
            "version": "1.0.0",
            "description": "An example",
            "inputs": [
                { "name": "token", "label": "Token", "type": "string", "secret": true, "required": true },
                { "name": "limit", "label": "Limit", "type": "number" },
                { "name": "loud", "type": "boolean" },
                { "name": "labels", "label": "Labels", "type": "array", "items": "string" }
            ],
            "events": [{ "name": "received", "description": "A request came" }]
        })
    );
    let read: Manifest = serde_json::from_value(json!({
        "abiVersion": 1, "name": "x", "version": "1",
        "events": [{ "name": "e" }]
    }))
    .unwrap();
    assert_eq!(read, Manifest::new("x", "1").event("e", ""));
}

#[test]
fn a_manifest_carries_an_icon_placeholders_and_provider_secrets() {
    let manifest = Manifest::new("x", "1")
        .icon(svg_icon("<svg/>"))
        .input(
            Input::string("secret", "Client Secret")
                .from_provider()
                .required(),
        )
        .input(
            Input::array("branches", "Branches", InputType::String).placeholder("main, release/*"),
        )
        .event("e", "");
    assert_eq!(
        serde_json::to_value(&manifest).unwrap(),
        json!({
            "abiVersion": 1, "name": "x", "version": "1",
            "icon": "data:image/svg+xml;base64,PHN2Zy8+",
            "inputs": [
                { "name": "secret", "label": "Client Secret", "type": "string",
                  "secret": true, "fromProvider": true, "required": true },
                { "name": "branches", "label": "Branches", "placeholder": "main, release/*",
                  "type": "array", "items": "string" }
            ],
            "events": [{ "name": "e" }]
        })
    );
    assert_eq!(png_icon(&[0x89, b'P']), "data:image/png;base64,iVA=");
}

#[test]
fn subjects_are_one_short_line() {
    assert_eq!(
        subject("  Jira issue\n ABC-1\t done "),
        "Jira issue ABC-1 done"
    );
    let long = "é".repeat(MAX_SUBJECT_LENGTH);
    assert_eq!(subject(&long), long);
    let cut = subject(&format!("{long}x"));
    assert_eq!(cut.chars().count(), MAX_SUBJECT_LENGTH);
    assert!(cut.ends_with("é…"), "{cut}");
    let event = EventOut::new("e", Value::Null).subject("GH  I#1\nTitle");
    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({ "name": "e", "subject": "GH I#1 Title" })
    );
}

fn input(request: &Value) -> HandleInput {
    serde_json::from_value(json!({
        "abiVersion": 1,
        "registrationId": "r1",
        "request": request,
        "inputs": { "token": "s3cret", "limit": 3, "labels": ["bug", 1, "p1"] },
        "now": "2026-01-01T00:00:00Z"
    }))
    .unwrap()
}

#[test]
fn a_request_reads_its_headers_query_and_body() {
    let input = input(&json!({
        "method": "POST",
        "path": "/hooks/in/x",
        "query": { "a": ["1", "2"], "none": [] },
        "headers": { "x-token": ["s3cret"] },
        "body": "eyJvayI6dHJ1ZX0="
    }));
    let request = &input.request;
    assert_eq!(request.header("X-Token"), Some("s3cret"));
    assert_eq!(request.header("missing"), None);
    assert_eq!(request.query("a"), Some("1"));
    assert_eq!(request.query("none"), None);
    assert_eq!(request.body_json(), json!({ "ok": true }));
    assert_eq!(input.input_str("token"), Some("s3cret"));
    assert_eq!(input.input_str("limit"), None);
    assert_eq!(input.input_str("missing"), None);
    assert_eq!(input.input_strs("labels"), ["bug", "p1"]);
    assert_eq!(input.input_strs("token"), [] as [&str; 0]);
    assert_eq!(input.input_strs("missing"), [] as [&str; 0]);

    let text = Request {
        body: b"plain".to_vec(),
        ..Request::default()
    };
    assert_eq!(text.body_json(), json!("plain"));
    assert_eq!(Request::default().body_json(), Value::Null);
    let round: Request = serde_json::from_value(serde_json::to_value(&text).unwrap()).unwrap();
    assert_eq!(round, text);
    let empty: Request =
        serde_json::from_value(json!({ "method": "GET", "path": "/", "body": null })).unwrap();
    assert_eq!(empty.body, b"");
    assert!(
        serde_json::from_value::<Request>(json!({ "method": "GET", "path": "/", "body": "!" }))
            .is_err()
    );
}

#[test]
fn outputs_say_what_became_of_a_request() {
    let event = EventOut::new("received", json!({ "n": 1 })).dedup_key("k");
    assert_eq!(
        serde_json::to_value(Output::accept(vec![event])).unwrap(),
        json!({
            "accept": true,
            "events": [{
                "name": "received", "dedupKey": "k", "payload": { "n": 1 }
            }]
        })
    );
    assert_eq!(
        serde_json::to_value(Output::ignore("a ping")).unwrap(),
        json!({ "accept": true, "reason": "a ping", "events": [] })
    );
    assert_eq!(
        serde_json::to_value(Output::reject("wrong token")).unwrap(),
        json!({ "accept": false, "reason": "wrong token", "events": [] })
    );
}

fn args(command: &str) -> Vec<String> {
    vec!["hook".into(), command.into()]
}

fn handle(input: &HandleInput) -> Output {
    let token = input.input_str("token").unwrap_or_default();
    let given = input.request.header("x-token").unwrap_or_default();
    if !equal(token.as_bytes(), given.as_bytes()) {
        return Output::reject("wrong token");
    }
    Output::accept(vec![EventOut::new("received", input.request.body_json())])
}

/// Runs `dispatch` on `args` and `stdin`: the exit code, stdout and stderr.
fn call(args: &[String], stdin: &[u8]) -> (i32, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = dispatch(
        args,
        &mut &stdin[..],
        &mut out,
        &mut err,
        &manifest(),
        handle,
    );
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn dispatch_answers_manifest_and_handle() {
    let (code, out, _) = call(&args("manifest"), b"");
    assert_eq!(code, 0);
    assert_eq!(serde_json::from_str::<Manifest>(&out).unwrap(), manifest());

    let stdin = serde_json::to_vec(&input(&json!({
        "method": "POST", "path": "/", "headers": { "x-token": ["s3cret"] }, "body": "MQ=="
    })))
    .unwrap();
    let (code, out, _) = call(&args("handle"), &stdin);
    assert_eq!(code, 0);
    let output: Output = serde_json::from_str(&out).unwrap();
    assert_eq!(
        output,
        Output::accept(vec![EventOut::new("received", json!(1))])
    );

    let stdin = serde_json::to_vec(&input(&json!({ "method": "POST", "path": "/" }))).unwrap();
    let (_, out, _) = call(&args("handle"), &stdin);
    assert_eq!(
        serde_json::from_str::<Output>(&out).unwrap(),
        Output::reject("wrong token")
    );
}

#[test]
fn dispatch_fails_on_what_it_does_not_understand() {
    let (code, out, err) = call(&args("handle"), b"{");
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains("not understood"), "{err}");
    let (code, _, err) = call(&args("other"), b"");
    assert_eq!(code, 2);
    assert!(err.contains("usage"), "{err}");
    assert_eq!(call(&[], b"").0, 2);
}

/// A stream that fails every read and write.
struct Broken;

impl Read for Broken {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("broken pipe"))
    }
}

impl Write for Broken {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("broken pipe"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn dispatch_fails_when_stdio_does() {
    let mut err = Vec::new();
    let code = dispatch(
        &args("handle"),
        &mut Broken,
        &mut Vec::new(),
        &mut err,
        &manifest(),
        handle,
    );
    assert_eq!(code, 1);
    assert!(String::from_utf8(err).unwrap().contains("broken pipe"));
    let mut err = Vec::new();
    let code = dispatch(
        &args("manifest"),
        &mut Broken,
        &mut Broken,
        &mut err,
        &manifest(),
        handle,
    );
    assert_eq!(code, 1);
    assert!(
        String::from_utf8(err)
            .unwrap()
            .contains("could not be written")
    );
}

#[test]
fn run_reads_the_process_arguments() {
    // The test binary is not run as `hook manifest`: it is told how to be.
    assert_eq!(run(&manifest(), handle), 2);
}

#[test]
fn secrets_compare_in_constant_time_and_sign_with_hmac() {
    assert!(equal(b"abc", b"abc"));
    assert!(!equal(b"abc", b"abd"));
    assert!(!equal(b"abc", b"ab"));
    assert!(equal(b"", b""));
    // RFC 4231, test case 2.
    assert_eq!(
        hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?"),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
    let signature = "5BDCC146BF60754E6A042426089575C75A003F089D2739839DEC58B964EC3843";
    assert!(valid_hmac_sha256(
        b"Jefe",
        b"what do ya want for nothing?",
        signature
    ));
    assert!(!valid_hmac_sha256(b"Jefe", b"what do ya want?", signature));
    assert!(!valid_hmac_sha256(b"", b"", &hmac_sha256_hex(b"", b"")));
}

#[test]
fn a_handshake_is_declared_as_the_host_reads_it() {
    let json = Handshake::json(
        "/type",
        "webhook.verification",
        200,
        [("challenge", "/data/challenge")],
    );
    let manifest = Manifest::new("agentrq", "1.0.0")
        .event("task.completed", "")
        .handshake(json.clone());
    let written = serde_json::to_value(&manifest).unwrap();
    assert_eq!(
        written["handshake"],
        json!({
            "when": {"pointer": "/type", "equals": "webhook.verification"},
            "respond": {"status": 200, "json": {"challenge": "/data/challenge"}}
        })
    );
    assert_eq!(
        serde_json::from_value::<Manifest>(written).unwrap(),
        manifest
    );
    assert_eq!(json.violations(), Vec::<String>::new());

    let text = Handshake::text("/type", "url_verification", 200, "/challenge");
    assert_eq!(
        serde_json::to_value(&text).unwrap(),
        json!({
            "when": {"pointer": "/type", "equals": "url_verification"},
            "respond": {"status": 200, "text": "/challenge"}
        })
    );
    assert_eq!(text.violations(), Vec::<String>::new());
    // A manifest without one says nothing of it.
    let plain = serde_json::to_value(Manifest::new("x", "1")).unwrap();
    assert!(plain.get("handshake").is_none());
}

#[test]
fn a_handshake_has_one_body_and_known_fields() {
    for wrong in [
        json!({"when": {"pointer": "/t", "equals": "v"}, "respond": {"status": 200}}),
        json!({"when": {"pointer": "/t", "equals": "v"},
               "respond": {"status": 200, "json": {}, "text": "/c"}}),
        json!({"when": {"pointer": "/t", "equals": "v", "also": 1},
               "respond": {"status": 200, "text": "/c"}}),
        json!({"when": {"pointer": "/t", "equals": "v"},
               "respond": {"status": 200, "text": "/c"}, "extra": true}),
        json!({"when": {"pointer": "/t", "equals": "v"},
               "respond": {"status": 200, "text": "/c", "html": "<p>"}}),
    ] {
        assert!(
            serde_json::from_value::<Handshake>(wrong.clone()).is_err(),
            "{wrong}"
        );
    }
}

#[test]
fn a_handshake_answers_with_success_and_pointers_only() {
    let fields: Vec<(String, String)> = (0..=MAX_HANDSHAKE_KEYS)
        .map(|n| (format!("k{n}"), format!("/k{n}")))
        .collect();
    assert_eq!(
        Handshake::json("type", "v", 302, fields).violations(),
        [
            "/handshake/when/pointer: \"type\" is not a JSON pointer",
            "/handshake/respond/status: 302 is not a success status, 200 to 299",
            "/handshake/respond/json: 1 to 8 fields, not 9",
        ]
    );
    assert_eq!(
        Handshake::json("", "v", 199, Vec::<(String, String)>::new()).violations(),
        [
            "/handshake/respond/status: 199 is not a success status, 200 to 299",
            "/handshake/respond/json: 1 to 8 fields, not 0",
        ]
    );
    assert_eq!(
        Handshake::json("/a~0b", "v", 299, [("", "/x"), ("a/b~", "challenge")]).violations(),
        [
            "/handshake/respond/json: a field has no name",
            "/handshake/respond/json/a~1b~0: \"challenge\" is not a JSON pointer",
        ]
    );
    assert_eq!(
        Handshake::text("/t", "v", 200, "/c~2").violations(),
        ["/handshake/respond/text: \"/c~2\" is not a JSON pointer"]
    );
}

#[test]
fn dispatch_refuses_a_manifest_with_a_wrong_handshake() {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let wrong = manifest().handshake(Handshake::text("/t", "v", 500, "/c"));
    let code = dispatch(
        &args("manifest"),
        &mut &b""[..],
        &mut out,
        &mut err,
        &wrong,
        handle,
    );
    assert_eq!((code, out.as_slice()), (1, &b""[..]));
    assert_eq!(
        String::from_utf8(err).unwrap(),
        "the manifest is invalid:\n/handshake/respond/status: 500 is not a success status, 200 to 299\n"
    );
    let right = manifest().handshake(Handshake::text("/t", "v", 200, "/c"));
    let mut out = Vec::new();
    let code = dispatch(
        &args("manifest"),
        &mut &b""[..],
        &mut out,
        &mut Vec::new(),
        &right,
        handle,
    );
    assert_eq!(code, 0);
    assert_eq!(serde_json::from_slice::<Manifest>(&out).unwrap(), right);
}
