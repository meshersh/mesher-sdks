// Copyright 2026 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! Build-time macros for `mesher-sdk`. Use them through the SDK's
//! re-exports, not directly.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use mesher_manifest::{
    MANIFEST_SECTION, Manifest, McpDef, McpRevision, SchemaError, SchemaValidator,
};
use proc_macro::TokenStream;
use serde_json::Value;

mod skills;

/// Checks a connector's `manifest.json` at build time and embeds it in the
/// component's `mesher:manifest` custom section.
///
/// The path is relative to the crate's `Cargo.toml`. The build fails if the
/// file is not valid JSON or breaks a manifest rule. JSON Schema checks need
/// the host's vendored schemas, so they run when the host loads the
/// component.
///
/// The macro also defines `pub const MANIFEST: &str` with the file's text.
///
/// The section needs `#[unsafe(link_section)]`, which the macro allows on
/// its own static; a crate with `#![forbid(unsafe_code)]` cannot use it,
/// since `forbid` cannot be overridden. Use `deny` instead.
///
/// # Panics
///
/// Never in practice: the generated code always parses.
#[proc_macro]
pub fn manifest(input: TokenStream) -> TokenStream {
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    expand_or_error(&input.to_string(), dir.as_deref().map(Path::new))
        .parse()
        .expect("generated code is valid Rust")
}

/// Embeds folders of Agent Skills (SEP-2640) in a connector and defines
/// `pub static SKILLS: mesher_sdk::skills::Skills`.
///
/// Each argument is a folder, relative to the crate's `Cargo.toml`, whose
/// subfolders are skills. The build fails if a skill has no `SKILL.md`,
/// its frontmatter is not YAML, or it breaks a rule SEP-2640 puts on an
/// entry (a `name` equal to the folder's, a `description`, the limits).
///
/// # Panics
///
/// Never in practice: the generated code always parses.
#[proc_macro]
pub fn skills(input: TokenStream) -> TokenStream {
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    skills_or_error(&input.to_string(), dir.as_deref().map(Path::new))
        .parse()
        .expect("generated code is valid Rust")
}

/// Expands `skills!` for the crate in `dir`, or returns a
/// `compile_error!` that explains why not.
fn skills_or_error(input: &str, dir: Option<&Path>) -> String {
    dir.ok_or_else(|| "CARGO_MANIFEST_DIR is not set: build with cargo".to_owned())
        .and_then(|dir| skills::expand(input, dir))
        .unwrap_or_else(|message| compile_error(&message))
}

/// Expands the macro for the crate in `dir`, or returns a `compile_error!`
/// that explains why not.
fn expand_or_error(input: &str, dir: Option<&Path>) -> String {
    dir.ok_or_else(|| "CARGO_MANIFEST_DIR is not set: build with cargo".to_owned())
        .and_then(|dir| expand(input, dir))
        .unwrap_or_else(|message| compile_error(&message))
}

fn compile_error(message: &str) -> String {
    format!("::core::compile_error!({message:?});")
}

fn expand(input: &str, dir: &Path) -> Result<String, String> {
    let path = dir.join(string_literal(input)?);
    let shown = path.display().to_string();
    let bytes = fs::read(&path).map_err(|err| format!("cannot read {shown}: {err}"))?;
    check(&bytes).map_err(|err| format!("{shown}: {err}"))?;

    let mut code = String::new();
    write!(
        code,
        "/// The connector manifest, as embedded in the `{MANIFEST_SECTION}` section.\n\
         pub const MANIFEST: &str = ::core::include_str!({shown:?});\n\
         #[cfg(target_arch = \"wasm32\")]\n\
         #[allow(unsafe_code)]\n\
         #[unsafe(link_section = {MANIFEST_SECTION:?})]\n\
         #[used]\n\
         static __MESHER_MANIFEST: [u8; {len}] = *::core::include_bytes!({shown:?});\n",
        len = bytes.len(),
    )
    .expect("writing to a String cannot fail");
    Ok(code)
}

/// The value of a plain string literal token, like `"manifest.json"`.
fn string_literal(input: &str) -> Result<&str, String> {
    input
        .trim()
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .filter(|inner| !inner.contains(['"', '\\']))
        .ok_or_else(|| {
            format!("expected a plain string literal path, like \"manifest.json\", got `{input}`")
        })
}

/// Runs the manifest rules and builds the typed manifest.
fn check(bytes: &[u8]) -> Result<(), String> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|err| format!("not valid JSON: {err}"))?;
    Manifest::from_json(&value, &NoSchemas)
        .map(drop)
        .map_err(|violations| violations.to_string())
}

/// Accepts every schema: the vendored schemas live in the host.
struct NoSchemas;

impl SchemaValidator for NoSchemas {
    fn validate_manifest(&self, _: &Value) -> Vec<SchemaError> {
        Vec::new()
    }

    fn validate_mcp(&self, _: McpRevision, _: McpDef, _: &Value) -> Vec<SchemaError> {
        Vec::new()
    }

    fn compile(&self, _: &Value) -> Vec<SchemaError> {
        Vec::new()
    }

    fn validate_instance(&self, _: &Value, _: &Value) -> Vec<SchemaError> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const ECHO: &str = r#"{"manifestVersion":1,"mcpVersion":"2025-11-25","name":"echo","group":"utilities","category":"utilities","version":"0.1.0","icons":[{"src":"data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciLz4="}]}"#;

    /// A fresh directory holding `manifest.json` with `contents`.
    fn dir_with(name: &str, contents: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mesher-sdk-macros-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("manifest.json"), contents).unwrap();
        dir
    }

    #[test]
    fn embeds_a_valid_manifest() {
        let dir = dir_with("valid", ECHO);
        let path = format!("{:?}", dir.join("manifest.json").display().to_string());
        let code = expand_or_error(r#""manifest.json""#, Some(&dir));
        assert_eq!(
            code,
            format!(
                "/// The connector manifest, as embedded in the `mesher:manifest` section.\n\
                 pub const MANIFEST: &str = ::core::include_str!({path});\n\
                 #[cfg(target_arch = \"wasm32\")]\n\
                 #[allow(unsafe_code)]\n\
                 #[unsafe(link_section = \"mesher:manifest\")]\n\
                 #[used]\n\
                 static __MESHER_MANIFEST: [u8; {}] = *::core::include_bytes!({path});\n",
                ECHO.len()
            )
        );
    }

    #[test]
    fn rejects_inputs_that_are_not_plain_string_literals() {
        let dir = dir_with("literal", ECHO);
        for input in [
            "manifest.json",
            r#""a\"b""#,
            r#""a\\b""#,
            r#"r"x""#,
            "\"",
            "",
        ] {
            let code = expand_or_error(input, Some(&dir));
            assert!(
                code.starts_with("::core::compile_error!(\"expected a plain string literal path"),
                "{input}: {code}"
            );
        }
    }

    #[test]
    fn needs_the_crate_directory() {
        let code = expand_or_error(r#""manifest.json""#, None);
        assert!(code.contains("CARGO_MANIFEST_DIR is not set"), "{code}");
    }

    #[test]
    fn reports_a_missing_file() {
        let dir = dir_with("missing", ECHO);
        let code = expand_or_error(r#""nope.json""#, Some(&dir));
        assert!(
            code.starts_with("::core::compile_error!(\"cannot read "),
            "{code}"
        );
        assert!(code.contains("nope.json"), "{code}");
    }

    #[test]
    fn reports_invalid_json() {
        let dir = dir_with("json", "{\"name\": ");
        let code = expand_or_error(r#""manifest.json""#, Some(&dir));
        assert!(code.contains("manifest.json: not valid JSON: "), "{code}");
    }

    #[test]
    fn reports_every_domain_violation() {
        let dir = dir_with(
            "rules",
            r#"{"manifestVersion":1,"mcpVersion":"2025-11-25","name":"Bad Name","group":"utilities","category":"nope","version":"one","icons":[{"src":"data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciLz4="}]}"#,
        );
        let code = expand_or_error(r#""manifest.json""#, Some(&dir));
        assert!(code.contains("invalid manifest (3 violations)"), "{code}");
        assert!(code.contains("/name: "), "{code}");
        assert!(code.contains("/category: "), "{code}");
        assert!(code.contains("/version: "), "{code}");
    }

    #[test]
    fn refuses_a_connector_without_a_safe_icon() {
        let dir = dir_with(
            "no-icon",
            r#"{"manifestVersion":1,"mcpVersion":"2025-11-25","name":"echo","group":"utilities","category":"utilities","version":"0.1.0"}"#,
        );
        let code = expand_or_error(r#""manifest.json""#, Some(&dir));
        assert!(
            code.contains("/icons: a connector needs a data: icon"),
            "{code}"
        );
        let dir = dir_with(
            "bad-icon",
            &ECHO.replace(
                "PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciLz4=",
                "PHN2Zy8+",
            ),
        );
        let code = expand_or_error(r#""manifest.json""#, Some(&dir));
        assert!(
            code.contains("/icons/0/src: an SVG icon's root must be"),
            "{code}"
        );
    }

    #[test]
    fn reports_a_shape_the_model_rejects() {
        let dir = dir_with(
            "model",
            r#"{"manifestVersion":1,"mcpVersion":"2025-11-25","name":"echo","group":"utilities","category":"utilities","version":"0.1.0","extra":true,"icons":[{"src":"data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciLz4="}]}"#,
        );
        let code = expand_or_error(r#""manifest.json""#, Some(&dir));
        assert!(code.contains("unknown field `extra`"), "{code}");
    }

    #[test]
    fn no_schemas_accepts_everything() {
        let value = Value::Bool(false);
        let errors = NoSchemas.validate_manifest(&value);
        assert!(errors.is_empty(), "{errors:?}");
        let errors = NoSchemas.validate_mcp(McpRevision::V2025_11_25, McpDef::Tool, &value);
        assert!(errors.is_empty(), "{errors:?}");
        let errors = NoSchemas.compile(&value);
        assert!(errors.is_empty(), "{errors:?}");
        let errors = NoSchemas.validate_instance(&value, &value);
        assert!(errors.is_empty(), "{errors:?}");
    }
}
