// Copyright 2026 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use serde_json::json;

use super::*;

fn answered(status: u16, body: impl Into<Vec<u8>>) -> Response {
    Response {
        status,
        headers: Vec::new(),
        body: body.into(),
    }
}

/// The body of the request that keeps `value` for `ttl`.
fn body(value: &[u8], ttl: Option<Duration>) -> Value {
    let request = keeping("a/b", value, ttl).unwrap();
    assert_eq!(
        (request.method, request.url.as_str()),
        (Method::Put, "http://connectors.internal/kv")
    );
    serde_json::from_slice(&request.body).unwrap()
}

#[test]
fn a_key_is_named_in_the_query_whatever_it_holds() {
    let request = on_key(Method::Delete, "../a b&key=c");
    assert_eq!(request.method, Method::Delete);
    assert_eq!(
        request.url,
        "http://connectors.internal/kv?key=..%2Fa%20b%26key%3Dc"
    );
}

#[test]
fn a_value_is_sent_as_text_or_as_base64_with_its_time() {
    assert_eq!(body(b"4127", None), json!({"key": "a/b", "value": "4127"}));
    assert_eq!(
        body(b"\xff\0", Some(Duration::from_secs(60))),
        json!({"key": "a/b", "value": "/wA=", "encoding": "base64", "ttlSeconds": 60})
    );
    // A part of a second counts as one; no time at all is the host's to
    // refuse.
    for (ttl, secs) in [(1, 1), (1000, 1), (1001, 2), (0, 0)] {
        let sent = body(b"", Some(Duration::from_millis(ttl)));
        assert_eq!(sent["ttlSeconds"], secs, "{ttl} ms");
    }
    assert_eq!(body(b"", Some(Duration::MAX))["ttlSeconds"], u64::MAX);
}

#[test]
fn a_value_is_read_back_as_it_was_kept() {
    let read = |body: Value| value(&answered(200, body.to_string()));
    let text = json!({"key": "k", "value": "4 C", "encoding": "text"});
    assert_eq!(read(text), Ok(Some(b"4 C".to_vec())));
    let bytes = json!({"key": "k", "value": "/wA=", "encoding": "base64"});
    assert_eq!(read(bytes), Ok(Some(vec![0xff, 0])));
    assert_eq!(read(json!({"key": "k", "value": null})), Ok(None));
    let broken = json!({"key": "k", "value": "?", "encoding": "base64"});
    assert!(matches!(read(broken), Err(ConnectorError::Upstream(_))));
    assert!(matches!(
        value(&answered(200, "no JSON")),
        Err(ConnectorError::Upstream(_))
    ));
}

#[test]
fn a_value_that_is_not_text_is_said() {
    assert_eq!(super::text("k", b"4 C".to_vec()), Ok("4 C".into()));
    assert_eq!(
        super::text("k", vec![0xff]).unwrap_err().to_string(),
        "upstream error: the value of \"k\" is not text"
    );
}

#[test]
fn a_refusal_says_whose_fault_it_is() {
    assert_eq!(checked(&answered(200, "")), Ok(()));
    let full = json!({"error": "the profile keeps 1000 keys"}).to_string();
    assert_eq!(
        checked(&answered(422, full.clone())),
        Err(ConnectorError::InvalidInput(
            "the profile keeps 1000 keys".into()
        ))
    );
    assert_eq!(
        checked(&answered(500, full)),
        Err(ConnectorError::Upstream(
            "the profile keeps 1000 keys".into()
        ))
    );
    assert_eq!(
        value(&answered(502, "")),
        Err(ConnectorError::Upstream(
            "the key-value store answered 502".into()
        ))
    );
}

#[test]
fn the_store_needs_the_host() {
    assert!(get("k").is_err());
    assert!(get_text("k").is_err());
    assert!(put("k", "v", None).is_err());
    assert!(del("k").is_err());
}
