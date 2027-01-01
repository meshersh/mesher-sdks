// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! Agent Skills a connector serves over MCP (SEP-2640).
//!
//! The [`skills!`](crate::skills!) macro embeds a folder of skills at build
//! time and builds a [`Skills`] set: every file, its digest, and the
//! JSON the host asks for, all worked out by the macro. Return the set from
//! [`Connector::skills`](crate::Connector::skills) and set `"skills": true`
//! in the manifest; the SDK then answers `list-skills`, `get-skill`,
//! `read-directory` and the reads of `skill://` files.
//!
//! A connector whose skills are made on demand (fetched from its service,
//! say) implements [`Connector::list_skills`](crate::Connector::list_skills),
//! [`get_skill`](crate::Connector::get_skill),
//! [`read_skill_directory`](crate::Connector::read_skill_directory) and the
//! reads in [`read_resource`](crate::Connector::read_resource) itself.

use serde_json::json;

use crate::ConnectorError;

/// A set of skills, as [`skills!`](crate::skills!) builds it.
#[derive(Debug)]
pub struct Skills {
    /// The skills.
    pub skills: &'static [Skill],
    /// Every directory of every skill, the skill roots included.
    pub directories: &'static [Directory],
}

/// One skill.
#[derive(Debug)]
pub struct Skill {
    /// The URI of its `SKILL.md`, `skill://<name>/SKILL.md`.
    pub uri: &'static str,
    /// Its SEP-2640 entry, as JSON.
    pub entry: &'static str,
    /// Its files.
    pub files: &'static [SkillFile],
}

/// One file of a skill.
#[derive(Debug)]
pub struct SkillFile {
    /// Its URI.
    pub uri: &'static str,
    /// Its MIME type.
    pub mime_type: &'static str,
    /// Its bytes.
    pub bytes: &'static [u8],
}

/// One directory of a skill.
#[derive(Debug)]
pub struct Directory {
    /// Its URI, without a trailing `/`.
    pub uri: &'static str,
    /// A JSON array of the MCP `Resource`s directly inside it.
    pub children: &'static str,
}

impl Skills {
    /// No skills: what a connector serves unless it says otherwise.
    pub const NONE: Self = Self {
        skills: &[],
        directories: &[],
    };

    /// The `list-skills` answer: a JSON array of every entry.
    #[must_use]
    pub fn list(&self) -> String {
        let entries: Vec<&str> = self.skills.iter().map(|skill| skill.entry).collect();
        format!("[{}]", entries.join(","))
    }

    /// The `get-skill` answer: the entry of the skill whose `SKILL.md` is
    /// at `uri`.
    ///
    /// # Errors
    ///
    /// [`ConnectorError::NotFound`] if there is no such skill.
    pub fn get(&self, uri: &str) -> Result<String, ConnectorError> {
        self.skills
            .iter()
            .find(|skill| skill.uri == uri)
            .map(|skill| skill.entry.to_owned())
            .ok_or_else(|| ConnectorError::NotFound(format!("no skill {uri}")))
    }

    /// The `read-resource` answer for the skill file at `uri`: a JSON array
    /// with its MCP `ResourceContents`, as text when it is UTF-8 and as a
    /// base64 blob otherwise. `None` if no skill has that file.
    #[must_use]
    pub fn read(&self, uri: &str) -> Option<String> {
        let file = self
            .skills
            .iter()
            .flat_map(|skill| skill.files)
            .find(|file| file.uri == uri)?;
        let contents = match std::str::from_utf8(file.bytes) {
            Ok(text) => json!({ "uri": uri, "mimeType": file.mime_type, "text": text }),
            Err(_) => {
                json!({ "uri": uri, "mimeType": file.mime_type, "blob": base64(file.bytes) })
            }
        };
        Some(json!([contents]).to_string())
    }

    /// The `read-directory` answer for the directory at `uri`.
    ///
    /// # Errors
    ///
    /// [`ConnectorError::NotFound`] if no skill has that directory.
    pub fn directory(&self, uri: &str) -> Result<String, ConnectorError> {
        self.directories
            .iter()
            .find(|directory| directory.uri == uri)
            .map(|directory| directory.children.to_owned())
            .ok_or_else(|| ConnectorError::NotFound(format!("no directory {uri}")))
    }
}

/// The Markdown of a `SKILL.md` without its YAML frontmatter, for serving
/// the same text as a plain resource too. Text with no frontmatter is
/// returned as it is.
#[must_use]
pub fn body(skill_md: &str) -> &str {
    skill_md
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map_or(skill_md, |(_, body)| body.trim_start_matches('\n'))
}

/// Standard base64, with padding.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                let index = (n >> (18 - 6 * i)) & 63;
                out.push(char::from(ALPHABET[index as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    static SET: Skills = Skills {
        skills: &[Skill {
            uri: "skill://guide/SKILL.md",
            entry: r#"{"uri":"skill://guide/SKILL.md"}"#,
            files: &[
                SkillFile {
                    uri: "skill://guide/SKILL.md",
                    mime_type: "text/markdown",
                    bytes: b"# Guide",
                },
                SkillFile {
                    uri: "skill://guide/logo.bin",
                    mime_type: "application/octet-stream",
                    bytes: &[0xff, 0x00],
                },
            ],
        }],
        directories: &[Directory {
            uri: "skill://guide",
            children: r#"[{"uri":"skill://guide/SKILL.md","name":"guide"}]"#,
        }],
    };

    fn parsed(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn lists_and_gets_entries() {
        assert_eq!(
            parsed(&SET.list()),
            json!([{ "uri": "skill://guide/SKILL.md" }])
        );
        assert_eq!(Skills::NONE.list(), "[]");
        assert_eq!(
            parsed(&SET.get("skill://guide/SKILL.md").unwrap()),
            json!({ "uri": "skill://guide/SKILL.md" })
        );
        assert_eq!(
            SET.get("skill://other/SKILL.md"),
            Err(ConnectorError::NotFound(
                "no skill skill://other/SKILL.md".into()
            ))
        );
    }

    #[test]
    fn reads_text_and_binary_files() {
        assert_eq!(
            parsed(&SET.read("skill://guide/SKILL.md").unwrap()),
            json!([{ "uri": "skill://guide/SKILL.md", "mimeType": "text/markdown", "text": "# Guide" }])
        );
        assert_eq!(
            parsed(&SET.read("skill://guide/logo.bin").unwrap())[0]["blob"],
            "/wA="
        );
        assert_eq!(SET.read("skill://guide/none.md"), None);
    }

    #[test]
    fn reads_directories() {
        assert_eq!(
            parsed(&SET.directory("skill://guide").unwrap())[0]["name"],
            "guide"
        );
        assert_eq!(
            SET.directory("skill://guide/x"),
            Err(ConnectorError::NotFound(
                "no directory skill://guide/x".into()
            ))
        );
    }

    #[test]
    fn strips_frontmatter() {
        assert_eq!(body("---\nname: a\n---\n\n# A\n"), "# A\n");
        assert_eq!(body("# A"), "# A");
        assert_eq!(body("---\nname: a\n"), "---\nname: a\n");
    }

    #[test]
    fn encodes_base64() {
        for (bytes, text) in [
            (&b""[..], ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"fooba", "Zm9vYmE="),
            (b"foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes), text);
        }
    }
}
