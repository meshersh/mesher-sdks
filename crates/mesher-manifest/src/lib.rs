// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! The rules of a mesher connector's `manifest.json`: its model, every
//! check the host runs on it, and its skills and workflow steps.
//!
//! The host and `mesher-sdk`'s build-time macros share this crate, so a
//! manifest that compiles is one the host accepts, but for its JSON Schema
//! checks: those need the schemas the host vendors, so a
//! [`SchemaValidator`] brings them in.
//!
//! With the `package` feature, [`package`] has the rules of an importable
//! workflow's `workflow.json` and of a repository's `mesher-workflows.json`.

mod connector_id;
pub mod icon;
mod manifest;
pub mod options;
#[cfg(feature = "package")]
pub mod package;
mod revision;
mod scope;
mod skill;
pub mod taxonomy;
mod validation;
mod violation;
pub mod workflow;

pub use connector_id::{CONNECTOR_ID_MAX_LEN, ConnectorId, InvalidConnectorId};
pub use icon::{IconFormat, InvalidIcon, check_data_icon, check_icon};
pub use manifest::*;
pub use revision::McpRevision;
pub use scope::OAuthScope;
pub use skill::{
    DIRECTORY_MIME_TYPE, Dynamic, InvalidSkill, SKILL_DESCRIPTION_MAX_LEN, SKILL_FILE,
    SKILL_MAX_BYTES, SKILL_MAX_FILES, SKILL_NAME_MAX_LEN, SKILL_URI_PREFIX, SKILLS_EXTENSION,
    SkillEntry, SkillFile, SkillResources, name_error as skill_name_error, skill_digest,
    skill_path, skill_uri, split_frontmatter, split_skill_uri, within_skill,
};
pub use validation::{
    AUTH_HEADER_MAX_LEN, AUTH_PREFIX_MAX_LEN, BASIC_PASSWORD_MAX_LEN,
    BASIC_USERNAME_SUFFIX_MAX_LEN, JSON_SCHEMA_2020_12, KEY_CHECK_ARGUMENTS_MAX_LEN,
    KEY_CHECK_TOOL_MAX_LEN, KEY_URL_MAX_LEN, McpDef, RESERVED_TOOL_NAMES, SchemaError,
    SchemaValidator, TOOL_NAME_MAX_LEN, is_camel_case, validate,
};
pub use violation::{ManifestViolation, ManifestViolations, Rule, is_json_pointer};
