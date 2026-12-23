// Copyright 2026 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! The key-value store of the calling profile: small values the host keeps
//! between calls, for good or for a time, such as a cursor or the last item
//! seen.
//!
//! The manifest asks for it with `"permissions": { "kv": true }`; the host
//! answers no other connector. Every connector of the profile shares the
//! same keys, so start a key with what it is for: `github/last-issue`. The
//! host always takes the profile of the call: a connector cannot name
//! another.
//!
//! A key is 1 to 128 printable ASCII characters, a value at most 64 KiB, and
//! a profile has a limit on its keys. Values are not encrypted, and every
//! connector of the profile with the permission can read them: keep no
//! passwords or tokens here.
//!
//! ```no_run
//! # fn main() -> Result<(), mesher_sdk::ConnectorError> {
//! use std::time::Duration;
//!
//! use mesher_sdk::kv;
//!
//! let last = kv::get_text("github/last-issue")?;
//! kv::put("github/last-issue", "4127", None)?;
//! kv::put("weather/berlin", "4 C", Some(Duration::from_secs(3600)))?;
//! kv::del("github/last-issue")?;
//! # Ok(()) }
//! ```
//!
//! Off wasm (in unit tests) there is no host: every call fails.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::ConnectorError;
use crate::http::{Method, Request, Response};
use crate::internal::encode;

/// The store of the calling profile, as the host answers it in-process.
const URL: &str = "http://connectors.internal/kv";

/// The value of `key`; `None` when it has none, or its time is over.
///
/// # Errors
///
/// [`ConnectorError::InvalidInput`] when `key` is not a key, and
/// [`ConnectorError::Upstream`] when the store failed or the manifest does
/// not ask for it.
pub fn get(key: &str) -> Result<Option<Vec<u8>>, ConnectorError> {
    value(&on_key(Method::Get, key).send()?)
}

/// [`get`], for a value that is text.
///
/// # Errors
///
/// As [`get`], and [`ConnectorError::Upstream`] when the value is not UTF-8.
pub fn get_text(key: &str) -> Result<Option<String>, ConnectorError> {
    get(key)?.map(|bytes| text(key, bytes)).transpose()
}

/// Keeps `value` as `key`, over what the key had, for `ttl`, or for good
/// when it is `None`. A `ttl` is counted in whole seconds, a part of one as
/// a whole one, and is at most ten years.
///
/// # Errors
///
/// [`ConnectorError::InvalidInput`] when the key, the value or the time is
/// refused, or the profile has all the keys it may, and
/// [`ConnectorError::Upstream`] when the store failed or the manifest does
/// not ask for it.
pub fn put(
    key: &str,
    value: impl AsRef<[u8]>,
    ttl: Option<Duration>,
) -> Result<(), ConnectorError> {
    checked(&keeping(key, value.as_ref(), ttl)?.send()?)
}

/// Deletes `key`, which may be missing.
///
/// # Errors
///
/// As [`get`].
pub fn del(key: &str) -> Result<(), ConnectorError> {
    checked(&on_key(Method::Delete, key).send()?)
}

/// A request about `key`.
fn on_key(method: Method, key: &str) -> Request {
    Request::new(method, format!("{URL}?key={}", encode(key)))
}

/// The request that keeps `value` as `key` for `ttl`.
fn keeping(key: &str, value: &[u8], ttl: Option<Duration>) -> Result<Request, ConnectorError> {
    let mut body = Map::from_iter([("key".to_owned(), key.into())]);
    if let Ok(text) = str::from_utf8(value) {
        body.insert("value".into(), text.into());
    } else {
        body.insert("value".into(), STANDARD.encode(value).into());
        body.insert("encoding".into(), "base64".into());
    }
    if let Some(ttl) = ttl {
        let part = u64::from(ttl.subsec_nanos() > 0);
        body.insert(
            "ttlSeconds".into(),
            ttl.as_secs().saturating_add(part).into(),
        );
    }
    Ok(Request::new(Method::Put, URL).json(&Value::Object(body))?)
}

/// What the host says of a key.
#[derive(Deserialize)]
struct Kept {
    value: Option<String>,
    encoding: Option<String>,
}

/// The value in the host's `response`.
fn value(response: &Response) -> Result<Option<Vec<u8>>, ConnectorError> {
    checked(response)?;
    let kept: Kept = response.json()?;
    match (kept.value, kept.encoding.as_deref()) {
        (Some(value), Some("base64")) => STANDARD.decode(value).map(Some).map_err(|e| {
            ConnectorError::Upstream(format!("the key-value store's answer is not base64: {e}"))
        }),
        (value, _) => Ok(value.map(String::into_bytes)),
    }
}

/// The text in `bytes`, the value of `key`.
fn text(key: &str, bytes: Vec<u8>) -> Result<String, ConnectorError> {
    String::from_utf8(bytes)
        .map_err(|_| ConnectorError::Upstream(format!("the value of {key:?} is not text")))
}

/// The host's refusal in `response`, if it is one.
fn checked(response: &Response) -> Result<(), ConnectorError> {
    if (200..300).contains(&response.status) {
        return Ok(());
    }
    let body: Option<Value> = response.json().ok();
    let said = body.as_ref().and_then(|body| body["error"].as_str());
    let message = said.map_or_else(
        || format!("the key-value store answered {}", response.status),
        str::to_owned,
    );
    Err(match response.status {
        400 | 409 | 422 => ConnectorError::InvalidInput(message),
        _ => ConnectorError::Upstream(message),
    })
}

#[cfg(test)]
#[path = "kv_tests.rs"]
mod tests;
