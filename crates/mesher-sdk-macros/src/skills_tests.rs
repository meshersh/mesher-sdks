// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use super::*;

const GUIDE: &str =
    "---\nname: guide\ndescription: How to use it\nmetadata:\n  version: \"2\"\n---\n# Guide\n";

/// A fresh crate directory with `files` (path, contents) written in it.
fn crate_with(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mesher-sdk-skills-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (path, contents) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    dir
}

fn refused(dir: &Path, input: &str) -> String {
    let code = crate::skills_or_error(input, Some(dir));
    assert!(code.starts_with("::core::compile_error!("), "{code}");
    code
}

#[test]
fn embeds_every_skill_with_its_files_and_directories() {
    let dir = crate_with(
        "valid",
        &[
            ("skills/guide/SKILL.md", GUIDE.as_bytes()),
            ("skills/guide/references/api.md", b"# API"),
            ("skills/guide/references/deep/x.bin", &[0xff]),
            ("skills/guide/.hidden", b"no"),
            ("skills/.git/config", b"no"),
            (
                "more/other/SKILL.md",
                b"---\nname: other\ndescription: Another\n---\n",
            ),
        ],
    );
    let code = crate::skills_or_error(r#""skills", "more""#, Some(&dir));
    assert!(
        code.starts_with("/// The skills `mesher_sdk::skills!` embedded"),
        "{code}"
    );
    assert!(code.contains("pub static SKILLS: ::mesher_sdk::skills::Skills"));
    let guide = dir.join("skills/guide/SKILL.md").display().to_string();
    assert!(code.contains(&format!(
        "::mesher_sdk::skills::SkillFile {{ uri: \"skill://guide/SKILL.md\", mime_type: \
         \"text/markdown\", bytes: ::core::include_bytes!({guide:?}) }},"
    )));
    assert!(code.contains(
        "uri: \"skill://guide/references/deep/x.bin\", mime_type: \"application/octet-stream\""
    ));
    assert!(!code.contains(".hidden"));
    assert!(!code.contains(".git"));
    // Skills come in name order.
    let (guide, other) = (
        code.find("skill://guide/SKILL.md").unwrap(),
        code.find("skill://other/SKILL.md").unwrap(),
    );
    assert!(guide < other);
    for directory in [
        "uri: \"skill://guide\", children:",
        "uri: \"skill://guide/references\", children:",
        "uri: \"skill://guide/references/deep\", children:",
        "uri: \"skill://other\", children:",
    ] {
        assert!(code.contains(directory), "{directory}\n{code}");
    }
}

#[test]
fn the_entry_carries_the_frontmatter_and_digests() {
    let dir = crate_with(
        "entry",
        &[
            ("skills/guide/SKILL.md", GUIDE.as_bytes()),
            ("skills/guide/a/b.md", b"b"),
        ],
    );
    let skills = read_root(&dir.join("skills")).unwrap();
    let entry = &skills[0].entry;
    assert_eq!(
        entry["frontmatter"],
        json!({ "name": "guide", "description": "How to use it", "metadata": { "version": "2" } })
    );
    assert_eq!(
        entry["resources"],
        json!([
            { "uri": "skill://guide/SKILL.md", "digest": skill_digest(GUIDE.as_bytes()), "size": GUIDE.len() },
            { "uri": "skill://guide/a/b.md", "digest": skill_digest(b"b"), "size": 1 },
        ])
    );
    let directories = directories(&skills[0]);
    assert_eq!(
        directories[""],
        [
            json!({ "uri": "skill://guide/SKILL.md", "name": "guide", "description": "How to use it",
                    "mimeType": "text/markdown", "size": GUIDE.len() }),
            json!({ "uri": "skill://guide/a", "name": "a", "mimeType": "inode/directory" }),
        ]
    );
    assert_eq!(
        directories["a"],
        [
            json!({ "uri": "skill://guide/a/b.md", "name": "b.md", "mimeType": "text/markdown", "size": 1 })
        ]
    );
}

/// Files to write: a path and its contents.
type Files<'a> = &'a [(&'a str, &'a [u8])];

#[test]
fn refuses_skills_that_break_the_rules() {
    let cases: [(&str, Files, &str); 6] = [
        (
            "noskill",
            &[("skills/guide/README.md", b"x")],
            "has no SKILL.md",
        ),
        (
            "nofront",
            &[("skills/guide/SKILL.md", b"# Guide")],
            "must begin with YAML frontmatter",
        ),
        (
            "notyaml",
            &[("skills/guide/SKILL.md", b"---\nname: [guide\n---\n")],
            "the frontmatter is not YAML",
        ),
        (
            "list",
            &[("skills/guide/SKILL.md", b"---\n- a\n---\n")],
            "the frontmatter is not a YAML mapping",
        ),
        (
            "name",
            &[(
                "skills/guide/SKILL.md",
                b"---\nname: other\ndescription: d\n---\n",
            )],
            "the path must end in the name",
        ),
        (
            "utf8",
            &[("skills/guide/SKILL.md", &[0xff, 0xfe])],
            "SKILL.md: is not UTF-8",
        ),
    ];
    for (name, files, message) in cases {
        let dir = crate_with(name, files);
        let code = refused(&dir, r#""skills""#);
        assert!(code.contains(message), "{name}: {code}");
    }
}

#[test]
fn refuses_bad_inputs() {
    let dir = crate_with("inputs", &[("skills/guide/SKILL.md", GUIDE.as_bytes())]);
    assert!(refused(&dir, "").contains("expected one or more folders of skills"));
    assert!(refused(&dir, "skills").contains("expected a plain string literal path"));
    assert!(refused(&dir, r#""missing""#).contains("cannot read "));
    assert!(refused(&dir, r#""skills", "skills""#).contains("two skills are named guide"));
    let empty = crate_with("empty", &[("skills/.keep", b"")]);
    assert!(refused(&empty, r#""skills""#).contains("expected one or more folders"));
    assert!(crate::skills_or_error(r#""skills""#, None).contains("CARGO_MANIFEST_DIR is not set"));
}

#[test]
fn knows_common_mime_types() {
    for (path, mime) in [
        ("a.md", "text/markdown"),
        ("a.TXT", "text/plain"),
        ("a.json", "application/json"),
        ("a.yaml", "application/yaml"),
        ("a.yml", "application/yaml"),
        ("a.toml", "application/toml"),
        ("a.html", "text/html"),
        ("a.csv", "text/csv"),
        ("a.sh", "text/x-shellscript"),
        ("a.py", "text/x-python"),
        ("a.rs", "text/x-rust"),
        ("a.js", "text/javascript"),
        ("a.ts", "text/x-typescript"),
        ("a.svg", "image/svg+xml"),
        ("a.png", "image/png"),
        ("a.jpeg", "image/jpeg"),
        ("a.jpg", "image/jpeg"),
        ("a.pdf", "application/pdf"),
        ("Makefile", "application/octet-stream"),
    ] {
        assert_eq!(mime_type(path), mime, "{path}");
    }
}
