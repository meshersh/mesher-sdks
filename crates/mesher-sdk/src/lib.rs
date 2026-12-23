// Copyright 2026 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! Guest-side SDK for writing connectors as `wasm32-wasip2` components.
//!
//! A connector implements [`Connector`], exports it with
//! [`export_connector!`] and embeds its manifest with [`manifest!`]:
//!
//! ```ignore
//! use mesher_sdk::{Connector, ConnectorError, ToolRequest, ToolResponse};
//!
//! mesher_sdk::manifest!("manifest.json");
//!
//! struct Hello;
//!
//! impl Connector for Hello {
//!     fn call_tool(request: ToolRequest) -> Result<ToolResponse, ConnectorError> {
//!         Ok(ToolResponse::text(format!("hello from {}", request.tool)))
//!     }
//! }
//!
//! mesher_sdk::export_connector!(Hello);
//! ```
//!
//! Everything except the raw `bindings` module (`wasm32` only) also builds
//! for the host, so connector logic can be unit-tested with `cargo test`.

pub mod content;
pub mod host;
pub mod http;
pub mod internal;
pub mod kv;
pub mod machine;
pub mod skills;
mod types;
pub mod workflow;

/// Checks `manifest.json` at build time and embeds it in the component's
/// `mesher:manifest` custom section. The path is relative to the
/// connector's `Cargo.toml`.
///
/// The build fails if the file is not valid JSON or breaks a manifest rule; the
/// host runs the JSON Schema checks when it loads the component. The macro
/// also defines `pub const MANIFEST: &str` with the file's text.
pub use mesher_sdk_macros::manifest;
/// Embeds Agent Skills (SEP-2640) at build time and defines
/// `pub static SKILLS: mesher_sdk::skills::Skills` to return from
/// [`Connector::skills`]. Each argument is a folder, relative to the
/// connector's `Cargo.toml`, whose subfolders are skills: a `SKILL.md`
/// with `name` and `description` frontmatter and any other files.
///
/// The build fails if a skill breaks the Agent Skills rules or SEP-2640's
/// limits. Files are embedded with `include_bytes!`, so editing one
/// rebuilds the connector; adding or removing one needs a rebuild of its
/// crate (`touch src/lib.rs`).
///
/// ```ignore
/// mesher_sdk::skills!("skills");
///
/// impl Connector for Hello {
///     // ...
///     fn skills() -> &'static mesher_sdk::skills::Skills {
///         &SKILLS
///     }
/// }
/// ```
pub use mesher_sdk_macros::skills;
pub use types::{
    CHANNEL_HEADER, Channel, Connector, ConnectorError, PROFILE_HEADER, ToolRequest, ToolResponse,
};

/// The `wit-bindgen` bindings for the `mesher:connector/connector-with-skills`
/// world (`wit/connector.wit`). `wasi:*` types come from the `wasip2` crate.
#[cfg(target_arch = "wasm32")]
#[allow(missing_docs, unreachable_pub, clippy::pedantic)]
pub mod bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "mesher:connector/connector-with-skills",
        with: {
            "wasi:http/outgoing-handler@0.2.12": wasip2::http::outgoing_handler,
            "wasi:http/types@0.2.12": wasip2::http::types,
            "wasi:io/error@0.2.12": wasip2::io::error,
            "wasi:io/poll@0.2.12": wasip2::io::poll,
            "wasi:io/streams@0.2.12": wasip2::io::streams,
            "wasi:clocks/monotonic-clock@0.2.12": wasip2::clocks::monotonic_clock,
        },
        pub_export_macro: true,
        default_bindings_module: "mesher_sdk::bindings",
    });
}

/// Glue between [`Connector`] and the generated `Guest` trait. Used by
/// [`export_connector!`]; not part of the API.
#[cfg(target_arch = "wasm32")]
#[doc(hidden)]
pub mod __export {
    pub use crate::bindings::exports::mesher::connector::guest::Guest;
    pub use crate::bindings::exports::mesher::connector::skills::Guest as SkillsGuest;
    use crate::bindings::mesher::connector::types as wit;
    use crate::{Connector, ConnectorError, ToolRequest, ToolResponse};

    fn pairs(kvs: Vec<wit::Kv>) -> Vec<(String, String)> {
        kvs.into_iter().map(|kv| (kv.key, kv.value)).collect()
    }

    fn error(err: ConnectorError) -> wit::ConnectorError {
        match err {
            ConnectorError::NotFound(m) => wit::ConnectorError::NotFound(m),
            ConnectorError::InvalidInput(m) => wit::ConnectorError::InvalidInput(m),
            ConnectorError::Upstream(m) => wit::ConnectorError::Upstream(m),
            ConnectorError::Internal(m) => wit::ConnectorError::Internal(m),
        }
    }

    fn response(response: ToolResponse) -> wit::ToolResponse {
        wit::ToolResponse {
            content: response.content,
            structured: response.structured,
            is_error: response.is_error,
        }
    }

    pub fn call_tool<C: Connector>(
        request: wit::ToolRequest,
    ) -> Result<wit::ToolResponse, wit::ConnectorError> {
        C::call_tool(ToolRequest {
            tool: request.tool,
            body: request.body,
            query: pairs(request.query),
            headers: pairs(request.headers),
        })
        .map(response)
        .map_err(error)
    }

    pub fn read_resource<C: Connector>(uri: &str) -> Result<String, wit::ConnectorError> {
        match C::skills().read(uri) {
            Some(contents) => Ok(contents),
            None => C::read_resource(uri).map_err(error),
        }
    }

    pub fn list_skills<C: Connector>() -> Result<String, wit::ConnectorError> {
        C::list_skills().map_err(error)
    }

    pub fn get_skill<C: Connector>(uri: &str) -> Result<String, wit::ConnectorError> {
        C::get_skill(uri).map_err(error)
    }

    pub fn read_directory<C: Connector>(uri: &str) -> Result<String, wit::ConnectorError> {
        C::read_skill_directory(uri).map_err(error)
    }

    pub fn get_prompt<C: Connector>(name: &str, args: &str) -> Result<String, wit::ConnectorError> {
        C::get_prompt(name, args).map_err(error)
    }
}

/// Exports a [`Connector`] as the component's `guest` interface.
///
/// Call it once, at the crate root, with the connector type. Off wasm it
/// expands to nothing, so the crate still builds and tests on the host.
#[macro_export]
macro_rules! export_connector {
    ($connector:ty) => {
        #[cfg(target_arch = "wasm32")]
        const _: () = {
            struct __ConnectorExport;

            impl $crate::__export::Guest for __ConnectorExport {
                fn call_tool(
                    request: $crate::bindings::mesher::connector::types::ToolRequest,
                ) -> ::core::result::Result<
                    $crate::bindings::mesher::connector::types::ToolResponse,
                    $crate::bindings::mesher::connector::types::ConnectorError,
                > {
                    $crate::__export::call_tool::<$connector>(request)
                }

                fn read_resource(
                    uri: ::std::string::String,
                ) -> ::core::result::Result<
                    ::std::string::String,
                    $crate::bindings::mesher::connector::types::ConnectorError,
                > {
                    $crate::__export::read_resource::<$connector>(&uri)
                }

                fn get_prompt(
                    name: ::std::string::String,
                    args: ::std::string::String,
                ) -> ::core::result::Result<
                    ::std::string::String,
                    $crate::bindings::mesher::connector::types::ConnectorError,
                > {
                    $crate::__export::get_prompt::<$connector>(&name, &args)
                }
            }

            impl $crate::__export::SkillsGuest for __ConnectorExport {
                fn list_skills() -> ::core::result::Result<
                    ::std::string::String,
                    $crate::bindings::mesher::connector::types::ConnectorError,
                > {
                    $crate::__export::list_skills::<$connector>()
                }

                fn get_skill(
                    uri: ::std::string::String,
                ) -> ::core::result::Result<
                    ::std::string::String,
                    $crate::bindings::mesher::connector::types::ConnectorError,
                > {
                    $crate::__export::get_skill::<$connector>(&uri)
                }

                fn read_directory(
                    uri: ::std::string::String,
                ) -> ::core::result::Result<
                    ::std::string::String,
                    $crate::bindings::mesher::connector::types::ConnectorError,
                > {
                    $crate::__export::read_directory::<$connector>(&uri)
                }
            }

    $crate::bindings::export!(__ConnectorExport with_types_in $crate::bindings);
        };
    };
}
