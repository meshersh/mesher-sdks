// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use serde_json::json;

use super::*;
use crate::PROFILE_HEADER;

fn request(body: &str) -> ToolRequest {
    ToolRequest {
        tool: "t".into(),
        body: body.into(),
        ..ToolRequest::default()
    }
}

fn response(status: u16, body: &str) -> Response {
    Response {
        status,
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
    }
}

#[test]
fn arguments_are_the_body_object() {
    assert!(arguments(&request("")).unwrap().is_empty());
    assert!(arguments(&request(" \n")).unwrap().is_empty());
    assert_eq!(arguments(&request(r#"{"a":1}"#)).unwrap()["a"], 1);
    assert!(matches!(
        arguments(&request("[1]")),
        Err(ConnectorError::InvalidInput(_))
    ));
}

#[test]
fn the_profile_is_what_the_host_says() {
    let mut call = request("{}");
    assert!(matches!(profile(&call), Err(ConnectorError::Internal(_))));
    call.headers.push((PROFILE_HEADER.into(), "work".into()));
    assert_eq!(profile(&call), Ok("work"));
}

#[test]
fn drops_keys_and_builds_queries_from_text_and_numbers() {
    let body = json!({ "a": "x y", "b": 2, "c": true, "d": ["x"] });
    let body = body.as_object().unwrap();
    assert_eq!(without(body, &["a", "c", "d"]), json!({ "b": 2 }));
    assert_eq!(
        with_query("/p".into(), body, &["a", "b", "c", "d", "e"]),
        "/p?a=x%20y&b=2"
    );
    assert_eq!(with_query("/p".into(), body, &["c", "e"]), "/p");
}

#[test]
fn a_name_cannot_step_out_of_its_segment() {
    assert_eq!(encode("a/b?c#d e@~-._"), "a%2Fb%3Fc%23d%20e%40~-._");
}

#[test]
fn answers_with_the_api_json() {
    let answered = answer(&response(200, r#"{"jobs":[]}"#)).unwrap();
    assert_eq!(answered.structured.as_deref(), Some(r#"{"jobs":[]}"#));
    assert!(!answered.is_error);
    assert_eq!(
        answer(&response(204, "")).unwrap(),
        ToolResponse::text("Done.")
    );
}

#[test]
fn api_failures_are_tool_errors_with_each_problem() {
    let refused = answer(&response(422, r#"{"error":"schedule: it never fires"}"#)).unwrap();
    assert_eq!(refused, ToolResponse::error("schedule: it never fires"));
    let problems = answer(&response(
        400,
        r#"{"error":"invalid inputs","problems":[{"name":"url","message":"required"}]}"#,
    ))
    .unwrap();
    assert_eq!(
        problems,
        ToolResponse::error("invalid inputs\n- url: required")
    );
    let odd = answer(&response(409, r#"{"error":"x","problems":[{}]}"#)).unwrap();
    assert_eq!(odd, ToolResponse::error("x\n- : "));
    assert_eq!(
        answer(&response(500, "{}")).unwrap(),
        ToolResponse::error("The server answered 500")
    );
    assert_eq!(
        answer(&response(404, "")).unwrap(),
        ToolResponse::error("The server answered 404")
    );
    assert!(matches!(
        answer(&response(200, "<html>")),
        Err(ConnectorError::Upstream(_))
    ));
}
