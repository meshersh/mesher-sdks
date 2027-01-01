// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! Small blocking HTTP client over `wasi:http/outgoing-handler`.
//!
//! The host decides what reaches the network: only origins in the manifest's
//! `permissions.http.allow` are reachable, and it injects credentials itself,
//! dropping any `authorization`, `cookie` or `proxy-*` header set here.
//!
//! ```no_run
//! # fn main() -> Result<(), mesher_sdk::http::HttpError> {
//! use mesher_sdk::http::Request;
//!
//! let user: serde_json::Value = Request::get("https://api.example.com/me")
//!     .header("accept", "application/json")
//!     .send()?
//!     .error_for_status()?
//!     .json()?;
//! # Ok(()) }
//! ```

use std::fmt;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::ConnectorError;

/// An HTTP method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Method {
    Get,
    Head,
    Post,
    Put,
    Patch,
    Delete,
    Options,
}

/// An outgoing request. Build it, then [`send`](Request::send) it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The method.
    pub method: Method,
    /// An absolute `http` or `https` URL.
    pub url: String,
    /// Headers, in order.
    pub headers: Vec<(String, String)>,
    /// The body; empty for none.
    pub body: Vec<u8>,
}

impl Request {
    /// A request with no headers and no body.
    #[must_use]
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// A `GET` request.
    #[must_use]
    pub fn get(url: impl Into<String>) -> Self {
        Self::new(Method::Get, url)
    }

    /// A `POST` request.
    #[must_use]
    pub fn post(url: impl Into<String>) -> Self {
        Self::new(Method::Post, url)
    }

    /// Adds a header.
    #[must_use]
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Sets the body.
    #[must_use]
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }

    /// Sets a JSON body and `content-type: application/json`.
    ///
    /// # Errors
    ///
    /// [`HttpError::Encode`] if `value` does not serialise.
    pub fn json(self, value: &impl Serialize) -> Result<Self, HttpError> {
        let body = serde_json::to_vec(value).map_err(|err| HttpError::Encode(err.to_string()))?;
        Ok(self.header("content-type", "application/json").body(body))
    }

    /// Sends the request and reads the whole response.
    ///
    /// # Errors
    ///
    /// [`HttpError::InvalidUrl`] for a URL the client cannot send to, and
    /// [`HttpError::Transport`] when the host refuses or fails the request.
    /// A non-2xx status is not an error here; see
    /// [`Response::error_for_status`].
    pub fn send(self) -> Result<Response, HttpError> {
        let target = Target::parse(&self.url)?;
        imp::send(&self, &target)
    }
}

/// The parts of a URL that `wasi:http` sets one by one.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target<'a> {
    https: bool,
    authority: &'a str,
    path_with_query: String,
}

impl<'a> Target<'a> {
    fn parse(url: &'a str) -> Result<Self, HttpError> {
        let invalid = |why: &str| HttpError::InvalidUrl(format!("{url}: {why}"));
        let (scheme, rest) = url
            .split_once("://")
            .ok_or_else(|| invalid("not an absolute URL"))?;
        let https = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return Err(invalid("the scheme must be http or https")),
        };
        let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, path) = rest.split_at(end);
        if authority.is_empty() {
            return Err(invalid("no host"));
        }
        let path_with_query = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        Ok(Self {
            https,
            authority,
            path_with_query,
        })
    }
}

/// A response, read in full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// The status code.
    pub status: u16,
    /// Headers, in order. Names are lowercase.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

impl Response {
    /// The first value of header `name`, which must be lowercase.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// The body as UTF-8 text.
    ///
    /// # Errors
    ///
    /// [`HttpError::Decode`] if the body is not UTF-8.
    pub fn text(&self) -> Result<&str, HttpError> {
        std::str::from_utf8(&self.body).map_err(|err| HttpError::Decode(err.to_string()))
    }

    /// The body parsed as JSON.
    ///
    /// # Errors
    ///
    /// [`HttpError::Decode`] if the body does not fit `T`.
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, HttpError> {
        serde_json::from_slice(&self.body).map_err(|err| HttpError::Decode(err.to_string()))
    }

    /// Returns the response if its status is 2xx.
    ///
    /// # Errors
    ///
    /// [`HttpError::Status`] with the status and body text otherwise.
    pub fn error_for_status(self) -> Result<Self, HttpError> {
        if (200..300).contains(&self.status) {
            Ok(self)
        } else {
            Err(HttpError::Status {
                status: self.status,
                body: String::from_utf8_lossy(&self.body).into_owned(),
            })
        }
    }
}

/// Why a request failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    /// The URL cannot be sent to.
    InvalidUrl(String),
    /// The request body did not serialise.
    Encode(String),
    /// The host refused the request, or it failed on the way.
    Transport(String),
    /// The server answered with a non-2xx status.
    Status {
        /// The status code.
        status: u16,
        /// The body, lossily decoded as UTF-8.
        body: String,
    },
    /// The response body did not decode.
    Decode(String),
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl(m) => write!(f, "invalid URL {m}"),
            Self::Encode(m) => write!(f, "cannot encode the request body: {m}"),
            Self::Transport(m) => write!(f, "request failed: {m}"),
            Self::Status { status, body } => write!(f, "HTTP {status}: {body}"),
            Self::Decode(m) => write!(f, "cannot decode the response body: {m}"),
        }
    }
}

impl std::error::Error for HttpError {}

impl From<HttpError> for ConnectorError {
    fn from(err: HttpError) -> Self {
        Self::Upstream(err.to_string())
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use wasip2::http::outgoing_handler;
    use wasip2::http::types::{
        Fields, IncomingBody, Method as WasiMethod, OutgoingBody, OutgoingRequest, Scheme,
    };
    use wasip2::io::streams::StreamError;

    use super::{HttpError, Method, Request, Response, Target};

    /// The most `blocking-write-and-flush` accepts in one call.
    const WRITE_CHUNK: usize = 4096;
    const READ_CHUNK: u64 = 64 * 1024;

    fn transport(what: &str, err: impl std::fmt::Debug) -> HttpError {
        HttpError::Transport(format!("{what}: {err:?}"))
    }

    pub(super) fn send(request: &Request, target: &Target<'_>) -> Result<Response, HttpError> {
        let entries: Vec<(String, Vec<u8>)> = request
            .headers
            .iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v.as_bytes().to_vec()))
            .collect();
        let headers = Fields::from_list(&entries).map_err(|err| transport("headers", err))?;
        let outgoing = OutgoingRequest::new(headers);
        let method = match request.method {
            Method::Get => WasiMethod::Get,
            Method::Head => WasiMethod::Head,
            Method::Post => WasiMethod::Post,
            Method::Put => WasiMethod::Put,
            Method::Patch => WasiMethod::Patch,
            Method::Delete => WasiMethod::Delete,
            Method::Options => WasiMethod::Options,
        };
        let scheme = if target.https {
            Scheme::Https
        } else {
            Scheme::Http
        };
        outgoing
            .set_method(&method)
            .and_then(|()| outgoing.set_scheme(Some(&scheme)))
            .and_then(|()| outgoing.set_authority(Some(target.authority)))
            .and_then(|()| outgoing.set_path_with_query(Some(&target.path_with_query)))
            .map_err(|()| HttpError::InvalidUrl(request.url.clone()))?;
        let body = outgoing
            .body()
            .map_err(|()| transport("request body", "already taken"))?;

        let future =
            outgoing_handler::handle(outgoing, None).map_err(|err| transport("send", err))?;
        {
            let stream = body
                .write()
                .map_err(|()| transport("request body", "already taken"))?;
            for chunk in request.body.chunks(WRITE_CHUNK) {
                stream
                    .blocking_write_and_flush(chunk)
                    .map_err(|err| transport("request body", err))?;
            }
        }
        OutgoingBody::finish(body, None).map_err(|err| transport("request body", err))?;

        future.subscribe().block();
        let incoming = future
            .get()
            .ok_or_else(|| transport("response", "not ready"))?
            .map_err(|()| transport("response", "already taken"))?
            .map_err(|err| transport("response", err))?;

        let status = incoming.status();
        let headers = incoming
            .headers()
            .entries()
            .into_iter()
            .map(|(k, v)| (k, String::from_utf8_lossy(&v).into_owned()))
            .collect();
        let body = incoming
            .consume()
            .map_err(|()| transport("response body", "already taken"))?;
        let mut bytes = Vec::new();
        {
            let stream = body
                .stream()
                .map_err(|()| transport("response body", "already taken"))?;
            loop {
                match stream.blocking_read(READ_CHUNK) {
                    Ok(chunk) => bytes.extend_from_slice(&chunk),
                    Err(StreamError::Closed) => break,
                    Err(err) => return Err(transport("response body", err)),
                }
            }
        }
        drop(IncomingBody::finish(body));
        Ok(Response {
            status,
            headers,
            body: bytes,
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::{HttpError, Request, Response, Target};

    pub(super) fn send(_: &Request, _: &Target<'_>) -> Result<Response, HttpError> {
        Err(HttpError::Transport(
            "outgoing HTTP needs a wasm32-wasip2 host".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn builds_requests() {
        let request = Request::post("https://a.test/x")
            .header("x-k", "v")
            .json(&json!({"a": 1}))
            .unwrap();
        assert_eq!(request.method, Method::Post);
        assert_eq!(request.url, "https://a.test/x");
        assert_eq!(
            request.headers,
            [
                ("x-k".to_owned(), "v".to_owned()),
                ("content-type".to_owned(), "application/json".to_owned())
            ]
        );
        assert_eq!(request.body, br#"{"a":1}"#);

        let request = Request::get("http://a.test").body("raw");
        assert_eq!(
            (request.method, request.body),
            (Method::Get, b"raw".to_vec())
        );
    }

    #[test]
    fn json_body_must_serialise() {
        let map: std::collections::HashMap<(u8, u8), u8> = [((1, 2), 3)].into();
        assert!(matches!(
            Request::get("http://a.test").json(&map),
            Err(HttpError::Encode(_))
        ));
    }

    #[test]
    fn splits_urls() {
        for (url, https, authority, path) in [
            ("https://a.test", true, "a.test", "/"),
            (
                "HTTP://a.test:8080/p/q?x=1#frag",
                false,
                "a.test:8080",
                "/p/q?x=1",
            ),
            ("https://a.test?x=1", true, "a.test", "/?x=1"),
            ("https://u@a.test/", true, "u@a.test", "/"),
        ] {
            assert_eq!(
                Target::parse(url),
                Ok(Target {
                    https,
                    authority,
                    path_with_query: path.to_owned()
                }),
                "{url}"
            );
        }
    }

    #[test]
    fn rejects_unsendable_urls() {
        for (url, why) in [
            ("a.test/x", "not an absolute URL"),
            ("ftp://a.test", "the scheme must be http or https"),
            ("https:///x", "no host"),
        ] {
            assert_eq!(
                Request::get(url).send(),
                Err(HttpError::InvalidUrl(format!("{url}: {why}")))
            );
        }
    }

    #[test]
    fn send_needs_a_wasm_host() {
        assert_eq!(
            Request::get("https://a.test").send(),
            Err(HttpError::Transport(
                "outgoing HTTP needs a wasm32-wasip2 host".into()
            ))
        );
    }

    #[test]
    fn reads_responses() {
        let response = Response {
            status: 200,
            headers: vec![("content-type".into(), "application/json".into())],
            body: br#"{"ok":true}"#.to_vec(),
        };
        assert_eq!(response.header("content-type"), Some("application/json"));
        assert_eq!(response.header("x"), None);
        assert_eq!(response.text(), Ok(r#"{"ok":true}"#));
        assert_eq!(response.json::<Value>(), Ok(json!({"ok": true})));
        assert_eq!(response.clone().error_for_status(), Ok(response));
    }

    #[test]
    fn reports_bad_responses() {
        let response = Response {
            status: 404,
            headers: Vec::new(),
            body: vec![0xff],
        };
        assert!(matches!(response.text(), Err(HttpError::Decode(_))));
        assert!(matches!(
            response.json::<Value>(),
            Err(HttpError::Decode(_))
        ));
        assert_eq!(
            response.error_for_status(),
            Err(HttpError::Status {
                status: 404,
                body: "\u{fffd}".into()
            })
        );
        let ok = Response {
            status: 299,
            headers: Vec::new(),
            body: Vec::new(),
        };
        assert!(ok.error_for_status().is_ok());
        let redirect = Response {
            status: 300,
            headers: Vec::new(),
            body: Vec::new(),
        };
        assert!(redirect.error_for_status().is_err());
    }

    #[test]
    fn errors_display_and_convert() {
        let shown: Vec<String> = [
            HttpError::InvalidUrl("u: why".into()),
            HttpError::Encode("e".into()),
            HttpError::Transport("t".into()),
            HttpError::Status {
                status: 500,
                body: "b".into(),
            },
            HttpError::Decode("d".into()),
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        assert_eq!(
            shown,
            [
                "invalid URL u: why",
                "cannot encode the request body: e",
                "request failed: t",
                "HTTP 500: b",
                "cannot decode the response body: d"
            ]
        );
        assert_eq!(
            ConnectorError::from(HttpError::Transport("t".into())),
            ConnectorError::Upstream("request failed: t".into())
        );
    }
}
