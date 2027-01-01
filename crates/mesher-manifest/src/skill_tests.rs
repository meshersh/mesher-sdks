// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use serde_json::json;

use super::*;

const DIGEST: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn entry(uri: &str, name: &str, files: &[&str]) -> Value {
    json!({
        "uri": uri,
        "frontmatter": { "name": name, "description": "Does a thing", "license": "MIT" },
        "resources": files.iter().map(|f| json!({ "uri": f, "digest": DIGEST, "size": 10 })).collect::<Vec<_>>(),
    })
}

fn refused(value: Value) -> String {
    let error = SkillEntry::from_value(value).unwrap_err();
    error.to_string()
}

#[test]
fn reads_a_skill_with_its_files() {
    let skill = SkillEntry::from_value(entry(
        "skill://acme/refunds/SKILL.md",
        "refunds",
        &[
            "skill://acme/refunds/SKILL.md",
            "skill://acme/refunds/examples/email.md",
        ],
    ))
    .unwrap();
    assert_eq!(skill.path(), "acme/refunds");
    assert_eq!(skill.frontmatter["license"], "MIT");
    let back = serde_json::to_value(&skill).unwrap();
    assert_eq!(back["resources"][1]["size"], 10);
}

#[test]
fn reads_a_dynamic_skill() {
    let mut value = entry("skill://live/SKILL.md", "live", &[]);
    value["resources"] = json!("dynamic");
    let skill = SkillEntry::from_value(value).unwrap();
    assert_eq!(skill.resources, SkillResources::Dynamic(Dynamic::Dynamic));
    assert_eq!(
        serde_json::to_value(&skill).unwrap()["resources"],
        "dynamic"
    );
}

#[test]
fn refuses_bad_shapes_and_uris() {
    let mut value = entry("skill://a/SKILL.md", "a", &["skill://a/SKILL.md"]);
    value["resources"] = json!("static");
    assert!(refused(value).starts_with("invalid skill: "));
    let mut value = entry("skill://a/SKILL.md", "a", &["skill://a/SKILL.md"]);
    value.as_object_mut().unwrap().remove("resources");
    assert!(refused(value).contains("resources"));

    for uri in [
        "file://a/SKILL.md",
        "skill://a/README.md",
        "skill://SKILL.md",
        "skill://a//SKILL.md",
        "skill://../SKILL.md",
    ] {
        let message = refused(entry(uri, "a", &[uri]));
        assert!(
            message.contains("is not skill://<path>/SKILL.md"),
            "{message}"
        );
    }
}

#[test]
fn refuses_names_that_do_not_fit() {
    let mut value = entry("skill://a/SKILL.md", "a", &["skill://a/SKILL.md"]);
    value["frontmatter"]["name"] = json!(3);
    assert!(refused(value).contains("frontmatter has no name"));
    let message = refused(entry("skill://Big/SKILL.md", "Big", &[]));
    assert!(message.contains("lowercase"), "{message}");
    let message = refused(entry("skill://x/a/SKILL.md", "b", &[]));
    assert!(message.contains("must end in the name"), "{message}");
}

#[test]
fn needs_a_description_of_the_right_length() {
    for description in [json!(""), json!(" "), json!("x".repeat(1025)), json!(null)] {
        let mut value = entry("skill://a/SKILL.md", "a", &["skill://a/SKILL.md"]);
        value["frontmatter"]["description"] = description;
        assert!(refused(value).contains("description of 1 to 1024"));
    }
}

#[test]
fn checks_every_file() {
    let message = refused(entry(
        "skill://a/SKILL.md",
        "a",
        &["skill://a/SKILL.md", "skill://b/x.md"],
    ));
    assert!(
        message.contains("skill://b/x.md is not a file of"),
        "{message}"
    );
    let message = refused(entry(
        "skill://a/SKILL.md",
        "a",
        &["skill://a/SKILL.md", "skill://a/../x.md"],
    ));
    assert!(message.contains("is not a file of"), "{message}");
    let message = refused(entry(
        "skill://a/SKILL.md",
        "a",
        &["skill://a/SKILL.md", "skill://a/SKILL.md"],
    ));
    assert!(message.contains("listed twice"), "{message}");
    let message = refused(entry("skill://a/SKILL.md", "a", &["skill://a/x.md"]));
    assert!(message.contains("its files must list it"), "{message}");

    for digest in [
        "md5:00",
        "sha256:ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
        "sha256:00",
    ] {
        let mut value = entry("skill://a/SKILL.md", "a", &["skill://a/SKILL.md"]);
        value["resources"][0]["digest"] = json!(digest);
        assert!(refused(value).contains("digest must be"));
    }
}

#[test]
fn keeps_to_the_limits() {
    let files: Vec<String> = (0..=SKILL_MAX_FILES)
        .map(|i| format!("skill://a/f{i}.md"))
        .collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    assert!(refused(entry("skill://a/SKILL.md", "a", &files)).contains("more than 512 files"));

    let mut value = entry(
        "skill://a/SKILL.md",
        "a",
        &["skill://a/SKILL.md", "skill://a/big.bin"],
    );
    value["resources"][1]["size"] = json!(SKILL_MAX_BYTES);
    assert!(refused(value).contains("add up to more than"));
}

#[test]
fn namespaces_under_the_connector() {
    let connector = ConnectorId::parse("gmail").unwrap();
    let skill = SkillEntry::from_value(entry(
        "skill://triage/SKILL.md",
        "triage",
        &["skill://triage/SKILL.md"],
    ))
    .unwrap()
    .namespaced(&connector);
    assert_eq!(skill.uri, "skill://gmail/triage/SKILL.md");
    assert!(matches!(&skill.resources, SkillResources::Files(files) if files[0].uri == skill.uri));
    assert_eq!(skill.path(), "gmail/triage");

    let mut value = entry("skill://live/SKILL.md", "live", &[]);
    value["resources"] = json!("dynamic");
    let skill = SkillEntry::from_value(value)
        .unwrap()
        .namespaced(&connector);
    assert_eq!(skill.uri, "skill://gmail/live/SKILL.md");
}

#[test]
fn maps_uris_both_ways() {
    let connector = ConnectorId::parse("gmail").unwrap();
    assert_eq!(
        skill_uri(&connector, "skill://a/b.md"),
        "skill://gmail/a/b.md"
    );
    assert_eq!(skill_uri(&connector, "other://a"), "other://a");
    assert_eq!(
        split_skill_uri("skill://gmail/a/b.md"),
        Some((connector, "skill://a/b.md".to_owned()))
    );
    assert_eq!(split_skill_uri("skill://gmail"), None);
    assert_eq!(split_skill_uri("skill://gmail/"), None);
    assert_eq!(split_skill_uri("skill://Not Valid/a"), None);
    assert_eq!(split_skill_uri("connectors://gmail/a"), None);
}

#[test]
fn tells_what_lies_in_a_skill() {
    assert!(within_skill("skill://a/b", "a/b"));
    assert!(within_skill("skill://a/b/SKILL.md", "a/b"));
    assert!(!within_skill("skill://a/bc/SKILL.md", "a/b"));
    assert!(!within_skill("other://a/b", "a/b"));
}

#[test]
fn checks_names() {
    assert_eq!(name_error("pdf-processing"), None);
    assert_eq!(name_error("a1"), None);
    assert!(name_error("").is_some());
    assert!(name_error(&"a".repeat(65)).is_some());
    assert!(name_error("a_b").is_some());
    assert!(name_error("-a").is_some());
    assert!(name_error("a-").is_some());
    assert!(name_error("a--b").is_some());
}

#[test]
fn digests_bytes() {
    assert_eq!(
        skill_digest(b"abc"),
        "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn splits_frontmatter() {
    assert_eq!(
        split_frontmatter("---\nname: a\n---\n# A\n"),
        Some(("name: a\n", "# A\n"))
    );
    assert_eq!(
        split_frontmatter("\u{feff}---\r\nname: a\r\n---\r\nbody"),
        Some(("name: a\r\n", "body"))
    );
    assert_eq!(split_frontmatter("# no frontmatter"), None);
    assert_eq!(split_frontmatter("---\nname: a\n"), None);
}

#[test]
fn errors_display() {
    assert_eq!(invalid("x").to_string(), "invalid skill: x");
}
