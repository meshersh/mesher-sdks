// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! Agent Skills that connectors serve over MCP: the
//! `io.modelcontextprotocol/skills` extension, SEP-2640 (docs/PLAN.md
//! §5.13).
//!
//! A connector serves its skills in its own namespace,
//! `skill://<skill-path>/<file>`. The host serves them under the
//! connector's name, `skill://<connector>/<skill-path>/<file>`, so two
//! connectors may each have a `refunds` skill. The connector name is the
//! organisational prefix SEP-2640 allows: the last path segment stays the
//! skill's `name`.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::ConnectorId;

/// The extension's identifier in `capabilities.extensions`.
pub const SKILLS_EXTENSION: &str = "io.modelcontextprotocol/skills";

/// The scheme and separator every skill URI starts with.
pub const SKILL_URI_PREFIX: &str = "skill://";

/// The file at the root of every skill.
pub const SKILL_FILE: &str = "SKILL.md";

/// The longest skill `name` (Agent Skills specification).
pub const SKILL_NAME_MAX_LEN: usize = 64;

/// The longest skill `description` (Agent Skills specification).
pub const SKILL_DESCRIPTION_MAX_LEN: usize = 1024;

/// The most files one skill may have, `SKILL.md` included (SEP-2640).
pub const SKILL_MAX_FILES: usize = 512;

/// The most bytes one skill's files may add up to (SEP-2640).
pub const SKILL_MAX_BYTES: u64 = 16 * 1024 * 1024;

/// The `mimeType` of a directory resource.
pub const DIRECTORY_MIME_TYPE: &str = "inode/directory";

/// One skill, as `skills/list` and `skills/get` describe it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillEntry {
    /// The URI of its `SKILL.md`.
    pub uri: String,
    /// The `SKILL.md` YAML frontmatter as JSON, every field the author
    /// wrote.
    pub frontmatter: Map<String, Value>,
    /// Its files with their digests, or [`SkillResources::Dynamic`].
    pub resources: SkillResources,
}

/// What a skill's files are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SkillResources {
    /// Every file, `SKILL.md` included, each once.
    Files(Vec<SkillFile>),
    /// Generated on demand, so no digests can be given: `"dynamic"`.
    Dynamic(Dynamic),
}

/// The `"dynamic"` marker of [`SkillResources::Dynamic`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dynamic {
    /// `"dynamic"`.
    Dynamic,
}

/// One file of a skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillFile {
    /// Its resource URI.
    pub uri: String,
    /// `sha256:` and the lowercase hex SHA-256 of its bytes.
    pub digest: String,
    /// Its length in bytes.
    pub size: u64,
}

/// Why a skill entry breaks SEP-2640.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidSkill(String);

impl fmt::Display for InvalidSkill {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid skill: {}", self.0)
    }
}

impl std::error::Error for InvalidSkill {}

fn invalid(message: impl Into<String>) -> InvalidSkill {
    InvalidSkill(message.into())
}

impl SkillEntry {
    /// Reads and checks one entry.
    ///
    /// # Errors
    ///
    /// It is not an entry's shape, or breaks a rule of [`Self::check`].
    pub fn from_value(value: Value) -> Result<Self, InvalidSkill> {
        let entry: Self = serde_json::from_value(value).map_err(|err| invalid(err.to_string()))?;
        entry.check()?;
        Ok(entry)
    }

    /// Checks the rules SEP-2640 puts on an entry: a `skill://` URI that
    /// ends in `/SKILL.md` after a path whose last segment is the
    /// frontmatter `name`; a valid `name` and `description`; and, unless it
    /// is dynamic, every file once, inside the skill, `SKILL.md` among
    /// them, with a well-formed digest, and within the limits.
    ///
    /// # Errors
    ///
    /// The first rule it breaks.
    pub fn check(&self) -> Result<(), InvalidSkill> {
        let path = skill_path(&self.uri)
            .ok_or_else(|| invalid(format!("{} is not skill://<path>/{SKILL_FILE}", self.uri)))?;
        let Some(Value::String(name)) = self.frontmatter.get("name") else {
            return Err(invalid(format!("{}: frontmatter has no name", self.uri)));
        };
        if let Some(error) = name_error(name) {
            return Err(invalid(format!("{}: name {name:?} {error}", self.uri)));
        }
        if path.rsplit('/').next() != Some(name.as_str()) {
            return Err(invalid(format!(
                "{}: the path must end in the name {name:?}",
                self.uri
            )));
        }
        match self.frontmatter.get("description") {
            Some(Value::String(text))
                if !text.trim().is_empty() && text.chars().count() <= SKILL_DESCRIPTION_MAX_LEN => {
            }
            _ => {
                return Err(invalid(format!(
                    "{}: frontmatter needs a description of 1 to {SKILL_DESCRIPTION_MAX_LEN} \
                     characters",
                    self.uri
                )));
            }
        }
        match &self.resources {
            SkillResources::Dynamic(_) => Ok(()),
            SkillResources::Files(files) => self.check_files(path, files),
        }
    }

    fn check_files(&self, path: &str, files: &[SkillFile]) -> Result<(), InvalidSkill> {
        if files.len() > SKILL_MAX_FILES {
            return Err(invalid(format!(
                "{}: more than {SKILL_MAX_FILES} files",
                self.uri
            )));
        }
        let root = format!("{SKILL_URI_PREFIX}{path}/");
        let mut seen = BTreeSet::new();
        let mut total = 0_u64;
        for file in files {
            let relative = file
                .uri
                .strip_prefix(&root)
                .filter(|rest| is_relative_path(rest));
            if relative.is_none() {
                return Err(invalid(format!(
                    "{} is not a file of {}",
                    file.uri, self.uri
                )));
            }
            if !is_digest(&file.digest) {
                return Err(invalid(format!(
                    "{}: digest must be sha256:<64 lowercase hex>",
                    file.uri
                )));
            }
            if !seen.insert(file.uri.as_str()) {
                return Err(invalid(format!("{} is listed twice", file.uri)));
            }
            total = total.saturating_add(file.size);
        }
        if total > SKILL_MAX_BYTES {
            return Err(invalid(format!(
                "{}: its files add up to more than {SKILL_MAX_BYTES} bytes",
                self.uri
            )));
        }
        if !seen.contains(self.uri.as_str()) {
            return Err(invalid(format!("{}: its files must list it", self.uri)));
        }
        Ok(())
    }

    /// The skill's path: its URI without `skill://` and `/SKILL.md`.
    #[must_use]
    pub fn path(&self) -> &str {
        skill_path(&self.uri).unwrap_or_default()
    }

    /// The entry as the host serves it for `connector`: every URI moved
    /// under the connector's name.
    #[must_use]
    pub fn namespaced(mut self, connector: &ConnectorId) -> Self {
        self.uri = skill_uri(connector, &self.uri);
        if let SkillResources::Files(files) = &mut self.resources {
            for file in files {
                file.uri = skill_uri(connector, &file.uri);
            }
        }
        self
    }
}

/// The path of the skill whose `SKILL.md` is at `uri`: what lies between
/// `skill://` and `/SKILL.md`, if each segment of it is a plain name.
#[must_use]
pub fn skill_path(uri: &str) -> Option<&str> {
    uri.strip_prefix(SKILL_URI_PREFIX)?
        .strip_suffix(SKILL_FILE)?
        .strip_suffix('/')
        .filter(|path| is_relative_path(path))
}

/// Why `name` is not a skill name, or `None` if it is one: 1 to 64
/// lowercase letters, digits and single hyphens, not starting or ending
/// with a hyphen (Agent Skills specification).
#[must_use]
pub fn name_error(name: &str) -> Option<&'static str> {
    if name.is_empty() || name.len() > SKILL_NAME_MAX_LEN {
        return Some("must be 1 to 64 characters");
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Some("may only hold lowercase letters, digits and hyphens");
    }
    if name.starts_with('-') || name.ends_with('-') || name.contains("--") {
        return Some("may not start or end with a hyphen or hold two in a row");
    }
    None
}

/// Whether `path` is a `/`-separated relative path with no empty, `.` or
/// `..` segment.
fn is_relative_path(path: &str) -> bool {
    path.split('/')
        .all(|segment| !matches!(segment, "" | "." | ".."))
}

fn is_digest(digest: &str) -> bool {
    digest.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// The SEP-2640 digest of `bytes`: `sha256:` and its lowercase hex SHA-256.
#[must_use]
pub fn skill_digest(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    let mut digest = String::from("sha256:");
    for byte in hash {
        digest.push(char::from(HEX[usize::from(byte >> 4)]));
        digest.push(char::from(HEX[usize::from(byte & 0xf)]));
    }
    digest
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// The host's URI for the connector URI `uri` of `connector`:
/// `skill://<rest>` becomes `skill://<connector>/<rest>`. Any other URI is
/// returned as it is.
#[must_use]
pub fn skill_uri(connector: &ConnectorId, uri: &str) -> String {
    match uri.strip_prefix(SKILL_URI_PREFIX) {
        Some(rest) => format!("{SKILL_URI_PREFIX}{connector}/{rest}"),
        None => uri.to_owned(),
    }
}

/// The connector a host skill URI belongs to, and the URI in that
/// connector's own namespace: the inverse of [`skill_uri`].
#[must_use]
pub fn split_skill_uri(uri: &str) -> Option<(ConnectorId, String)> {
    let rest = uri.strip_prefix(SKILL_URI_PREFIX)?;
    let (connector, rest) = rest.split_once('/').unwrap_or((rest, ""));
    let connector = ConnectorId::parse(connector).ok()?;
    (!rest.is_empty()).then(|| (connector, format!("{SKILL_URI_PREFIX}{rest}")))
}

/// Whether the connector URI `uri` lies in the skill at `path`: it is the
/// skill's directory or a file or directory inside it.
#[must_use]
pub fn within_skill(uri: &str, path: &str) -> bool {
    uri.strip_prefix(SKILL_URI_PREFIX)
        .and_then(|rest| rest.strip_prefix(path))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The YAML frontmatter of a `SKILL.md` and the Markdown after it: the
/// text between a first line `---` and the next line `---`.
#[must_use]
pub fn split_frontmatter(text: &str) -> Option<(&str, &str)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let rest = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))?;
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end_matches(['\r', '\n']) == "---" {
            let body = &rest[offset + line.len()..];
            return Some((&rest[..offset], body));
        }
        offset += line.len();
    }
    None
}

#[cfg(test)]
#[path = "skill_tests.rs"]
mod tests;
