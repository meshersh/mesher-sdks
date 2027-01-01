// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::*;
use crate::{McpDef, McpRevision, SchemaError};

/// Checks nothing but instances: one with `"invalid": true` at its root
/// does not fit.
struct Schemas;

impl SchemaValidator for Schemas {
    fn validate_manifest(&self, _: &Value) -> Vec<SchemaError> {
        Vec::new()
    }

    fn validate_mcp(&self, _: McpRevision, _: McpDef, _: &Value) -> Vec<SchemaError> {
        Vec::new()
    }

    fn compile(&self, _: &Value) -> Vec<SchemaError> {
        Vec::new()
    }

    fn validate_instance(&self, _: &Value, instance: &Value) -> Vec<SchemaError> {
        if instance.get("invalid") == Some(&Value::Bool(true)) {
            vec![SchemaError {
                path: "/invalid".into(),
                message: "not allowed".into(),
            }]
        } else {
            Vec::new()
        }
    }
}

/// A catalog that lists what it was given; any other repository is
/// unknown to it.
#[derive(Default)]
struct Catalog {
    connectors: Vec<(&'static str, &'static str)>,
    hooks: Vec<(&'static str, &'static str, Vec<String>)>,
}

impl WorkflowCatalog for Catalog {
    fn connector(&self, repo: &str, name: &str) -> Listing<()> {
        if self.connectors.contains(&(repo, name)) {
            Listing::Listed(())
        } else if self.connectors.iter().any(|(r, _)| *r == repo) {
            Listing::NotListed
        } else {
            Listing::Unknown
        }
    }

    fn hook_events(&self, repo: &str, hook: &str) -> Listing<Vec<String>> {
        if let Some((_, _, events)) = self.hooks.iter().find(|(r, h, _)| (*r, *h) == (repo, hook)) {
            Listing::Listed(events.clone())
        } else if self.hooks.iter().any(|(r, _, _)| *r == repo) {
            Listing::NotListed
        } else {
            Listing::Unknown
        }
    }
}

fn full_catalog() -> Catalog {
    Catalog {
        connectors: vec![
            ("meshersh/mesher-connectors", "github"),
            ("meshersh/mesher-connectors", "anthropic"),
            ("meshersh/mesher-connectors", "openai"),
            ("agentrq/agentrq", "agentrq"),
        ],
        hooks: vec![(
            "meshersh/mesher-hooks",
            "github",
            vec!["ci.failed".into(), "pr.opened".into()],
        )],
    }
}

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#;

fn manifest() -> Value {
    json!({
        "manifestVersion": 1,
        "mcpVersion": "2026-07-28",
        "name": "pr-ci-loop",
        "group": "software",
        "category": "developer-tools",
        "version": "0.1.0",
        "workflow": {
            "start": "read",
            "input": {"type": "object"},
            "settings": {"type": "object", "properties": {
                "llm": {"type": "object", "properties": {"provider": {"type": "string"}}}
            }},
            "uses": ["github", "agentrq", "anthropic", "cron"],
            "steps": [{"name": "read"}]
        }
    })
}

fn package() -> Value {
    json!({
        "$schema": PACKAGE_SCHEMA_URL,
        "manifestVersion": 1,
        "name": "pr-ci-loop",
        "manifest": "manifest.json",
        "title": "CI failure → back to the agent",
        "summary": "When CI fails on a pull request, hand it back to the agent.",
        "readme": "README.md",
        "icon": "icon.svg",
        "group": "software",
        "category": "developer-tools",
        "connectors": [
            {"name": "github", "repo": "meshersh/mesher-connectors", "why": "Reads the PR"},
            {"name": "agentrq", "repo": "agentrq/agentrq", "why": "Follows up", "optional": true},
            {"choice": "llm", "setting": "/llm/provider", "why": "Explains the failure",
             "options": [
                {"name": "anthropic", "repo": "meshersh/mesher-connectors"},
                {"name": "openai", "repo": "meshersh/mesher-connectors"}
             ]}
        ],
        "triggers": [
            {"hook": "github", "repo": "meshersh/mesher-hooks", "events": ["ci.failed"]}
        ],
        "schedules": [
            {"title": "Every weekday", "schedule": "0 9 * * mon-fri",
             "timeZone": "Europe/Istanbul", "input": {"repo": "acme/api"}, "optional": true}
        ],
        "settingsExample": {"llm": {"provider": "anthropic"}},
        "examples": [{"title": "A failed run", "input": "examples/ci-failed.json"}]
    })
}

fn files() -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([
        ("manifest.json".into(), manifest().to_string().into_bytes()),
        ("README.md".into(), b"# PR CI loop\n".to_vec()),
        ("icon.svg".into(), SVG.as_bytes().to_vec()),
        (
            "examples/ci-failed.json".into(),
            br#"{"event": "ci.failed", "payload": {}}"#.to_vec(),
        ),
    ])
}

fn check_with(
    raw: &Value,
    files: &BTreeMap<String, Vec<u8>>,
    catalog: &dyn WorkflowCatalog,
) -> Vec<(PackageRule, String)> {
    let read = |path: &str| files.get(path).cloned();
    validate_package(raw, &read, &Schemas, catalog)
        .into_iter()
        .map(|v| (v.rule, v.path))
        .collect()
}

fn check(raw: &Value) -> Vec<(PackageRule, String)> {
    check_with(raw, &files(), &NoCatalog)
}

fn set(value: &mut Value, pointer: &str, new: Value) {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    let parent = value.pointer_mut(parent).unwrap();
    match parent {
        Value::Array(items) => {
            let index: usize = key.parse().unwrap();
            if index == items.len() {
                items.push(new);
            } else {
                items[index] = new;
            }
        }
        Value::Object(map) => {
            map.insert(key.to_owned(), new);
        }
        _ => panic!("{pointer} has no parent"),
    }
}

fn remove(value: &mut Value, pointer: &str) {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    value
        .pointer_mut(parent)
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove(key);
}

fn violation(rule: PackageRule, path: &str) -> (PackageRule, String) {
    (rule, path.to_owned())
}

#[test]
fn a_good_package_has_no_violations() {
    assert_eq!(check(&package()), []);
    assert_eq!(check_with(&package(), &files(), &full_catalog()), []);
    let parsed = WorkflowPackage::from_json(&package()).unwrap();
    assert_eq!(serde_json::to_value(&parsed).unwrap(), package());
    assert_eq!(
        parsed.connector_names().into_iter().collect::<Vec<_>>(),
        ["agentrq", "anthropic", "github", "openai"]
    );
    assert_eq!(release_tag(&parsed.name, "1.2.0"), "pr-ci-loop-v1.2.0");
}

#[test]
fn the_least_a_package_says_is_enough() {
    let mut raw = package();
    for key in [
        "/$schema",
        "/connectors",
        "/triggers",
        "/schedules",
        "/settingsExample",
        "/examples",
    ] {
        remove(&mut raw, key);
    }
    let mut files = files();
    let mut manifest = manifest();
    remove(&mut manifest, "/workflow/uses");
    remove(&mut manifest, "/workflow/input");
    remove(&mut manifest, "/workflow/settings");
    files.insert("manifest.json".into(), manifest.to_string().into_bytes());
    assert_eq!(check_with(&raw, &files, &NoCatalog), []);
    // With no input schema, inputs are not checked.
    let mut raw = package();
    set(&mut raw, "/schedules/0/input", json!({"invalid": true}));
    assert_eq!(
        check_with(&raw, &files, &NoCatalog),
        [violation(PackageRule::SettingsExample, "/settingsExample")]
    );
}

#[test]
fn a_package_of_the_wrong_shape_says_where() {
    let cases = [
        (json!(7), ""),
        (json!({"manifestVersion": 1}), ""),
        (
            {
                let mut raw = package();
                set(&mut raw, "/extra", json!(1));
                raw
            },
            "/extra",
        ),
        (
            {
                let mut raw = package();
                set(&mut raw, "/triggers/0/events", json!("ci.failed"));
                raw
            },
            "/triggers/0/events",
        ),
        (
            {
                let mut raw = package();
                set(&mut raw, "/connectors/0/why", json!(1));
                raw
            },
            "/connectors/0",
        ),
        (
            {
                let mut raw = package();
                set(&mut raw, "/connectors/2/options", json!("x"));
                raw
            },
            "/connectors/2",
        ),
    ];
    for (raw, path) in cases {
        let found = validate_package(&raw, &|_: &str| None, &Schemas, &NoCatalog);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(
            (found[0].rule, found[0].path.as_str()),
            (PackageRule::Shape, path),
            "{found:?}"
        );
    }
    let mut raw = package();
    set(&mut raw, "/manifestVersion", json!(2));
    assert_eq!(
        check(&raw),
        [violation(PackageRule::Shape, "/manifestVersion")]
    );
}

#[test]
fn paths_stay_inside_the_package_and_name_files_that_are_there() {
    let long = "a/".repeat(PATH_MAX_LEN);
    for bad in [
        "../manifest.json",
        "/manifest.json",
        "a\\b.json",
        "",
        "./a",
        "a//b",
        "a\n",
        long.as_str(),
    ] {
        let mut raw = package();
        set(&mut raw, "/manifest", json!(bad));
        assert_eq!(
            check(&raw),
            [violation(PackageRule::Path, "/manifest")],
            "{bad:?}"
        );
    }
    let mut raw = package();
    set(&mut raw, "/readme", json!("docs/README.md"));
    set(&mut raw, "/examples/0/input", json!("../x.json"));
    set(&mut raw, "/manifest", json!("nope.json"));
    assert_eq!(
        check(&raw),
        [
            violation(PackageRule::File, "/manifest"),
            violation(PackageRule::File, "/readme"),
            violation(PackageRule::Path, "/examples/0/input"),
        ]
    );
}

#[test]
fn the_manifest_is_a_valid_workflow_of_the_same_name() {
    let mut files = files();
    files.insert("manifest.json".into(), b"{".to_vec());
    let found = check_with(&package(), &files, &NoCatalog);
    assert_eq!(found, [violation(PackageRule::Manifest, "/manifest")]);

    let mut broken = manifest();
    set(&mut broken, "/workflow/start", json!("missing"));
    files.insert("manifest.json".into(), broken.to_string().into_bytes());
    let read = |path: &str| files.get(path).cloned();
    let found = validate_package(&package(), &read, &Schemas, &NoCatalog);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].rule, PackageRule::Manifest);
    assert!(
        found[0]
            .message
            .starts_with("manifest.json: /workflow/start: "),
        "{}",
        found[0].message
    );
    assert!(
        found[0].message.ends_with("[workflow-graph]"),
        "{}",
        found[0].message
    );

    let mut connector = manifest();
    remove(&mut connector, "/workflow");
    set(
        &mut connector,
        "/icons",
        json!([{"src": "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciLz4="}]),
    );
    files.insert("manifest.json".into(), connector.to_string().into_bytes());
    let found = check_with(&package(), &files, &NoCatalog);
    // Without the manifest's workflow, nothing is checked against it.
    assert_eq!(found, [violation(PackageRule::Manifest, "/manifest")]);

    let mut raw = package();
    set(&mut raw, "/name", json!("pr-loop"));
    assert_eq!(check(&raw), [violation(PackageRule::Name, "/name")]);
    set(&mut raw, "/name", json!("PR loop"));
    assert_eq!(
        check(&raw),
        [
            violation(PackageRule::Name, "/name"),
            violation(PackageRule::Name, "/name")
        ]
    );
}

#[test]
fn texts_are_short_and_not_blank() {
    let mut raw = package();
    set(&mut raw, "/title", json!("  "));
    set(
        &mut raw,
        "/summary",
        json!("x".repeat(SUMMARY_MAX_CHARS + 1)),
    );
    set(&mut raw, "/connectors/0/why", json!(""));
    set(
        &mut raw,
        "/connectors/2/why",
        json!("x".repeat(WHY_MAX_CHARS + 1)),
    );
    set(&mut raw, "/schedules/0/title", json!(""));
    set(
        &mut raw,
        "/examples/0/title",
        json!("x".repeat(TITLE_MAX_CHARS + 1)),
    );
    let found = validate_package(
        &raw,
        &|p: &str| files().get(p).cloned(),
        &Schemas,
        &NoCatalog,
    );
    let paths: Vec<_> = found.iter().map(|v| (v.rule, v.path.as_str())).collect();
    assert_eq!(
        paths,
        [
            (PackageRule::Text, "/title"),
            (PackageRule::Text, "/summary"),
            (PackageRule::Text, "/connectors/0/why"),
            (PackageRule::Text, "/connectors/2/why"),
            (PackageRule::Text, "/schedules/0/title"),
            (PackageRule::Text, "/examples/0/title"),
        ]
    );
    assert_eq!(
        found[1].message,
        "1 to 512 characters, not blank; this is 513"
    );
}

#[test]
fn a_package_is_filed_under_a_group_and_one_of_its_categories() {
    let mut raw = package();
    set(&mut raw, "/category", json!("email"));
    assert_eq!(
        check(&raw),
        [violation(PackageRule::Classification, "/category")]
    );
    set(&mut raw, "/group", json!("games"));
    assert_eq!(
        check(&raw),
        [violation(PackageRule::Classification, "/group")]
    );
}

#[test]
fn the_readme_is_utf8_markdown_of_at_most_64_kib() {
    let mut files = files();
    files.insert("README.md".into(), vec![b'#'; README_MAX_BYTES + 1]);
    assert_eq!(
        check_with(&package(), &files, &NoCatalog),
        [violation(PackageRule::Readme, "/readme")]
    );
    files.insert("README.md".into(), vec![0xff, 0xfe]);
    assert_eq!(
        check_with(&package(), &files, &NoCatalog),
        [violation(PackageRule::Readme, "/readme")]
    );
}

#[test]
fn the_icon_is_a_safe_svg_or_png() {
    let mut files = files();
    files.insert("icon.svg".into(), b"<svg><script/></svg>".to_vec());
    assert_eq!(
        check_with(&package(), &files, &NoCatalog),
        [violation(PackageRule::Icon, "/icon")]
    );
    let mut raw = package();
    for (icon, rule) in [
        ("icon.gif", PackageRule::Icon),
        ("icon", PackageRule::Icon),
        ("icon.PNG", PackageRule::File),
        ("../icon.svg", PackageRule::Path),
    ] {
        set(&mut raw, "/icon", json!(icon));
        assert_eq!(check(&raw), [violation(rule, "/icon")], "{icon}");
    }
}

#[test]
fn connectors_are_bounded_named_once_and_from_a_repository() {
    let mut raw = package();
    let many: Vec<Value> = (0..=MAX_CONNECTORS)
        .map(|n| json!({"name": format!("c{n}"), "repo": "a/b", "why": "x"}))
        .collect();
    set(&mut raw, "/connectors", json!(many));
    set(&mut raw, "/settingsExample", json!({}));
    let mut manifest = manifest();
    remove(&mut manifest, "/workflow/uses");
    let mut files = files();
    files.insert("manifest.json".into(), manifest.to_string().into_bytes());
    assert_eq!(
        check_with(&raw, &files, &NoCatalog),
        [violation(PackageRule::Connectors, "/connectors")]
    );

    let mut raw = package();
    set(&mut raw, "/connectors/0/name", json!("Git Hub"));
    set(&mut raw, "/connectors/1/name", json!("anthropic"));
    set(&mut raw, "/connectors/1/repo", json!("agentrq"));
    set(&mut raw, "/connectors/2/options/1/repo", json!("-x/y"));
    assert_eq!(
        check(&raw),
        [
            violation(PackageRule::Connector, "/connectors/0/name"),
            violation(PackageRule::Repo, "/connectors/1/repo"),
            violation(PackageRule::Connector, "/connectors/2/options/0/name"),
            violation(PackageRule::Repo, "/connectors/2/options/1/repo"),
            // github and agentrq are no longer listed.
            violation(PackageRule::Uses, "/connectors"),
            violation(PackageRule::Uses, "/connectors"),
        ]
    );
}

#[test]
fn a_choice_is_named_sets_one_pointer_and_has_two_to_eight_options() {
    let mut raw = package();
    let choice = |name: &str, setting: &str, options: usize| {
        let options: Vec<Value> = (0..options)
            .map(|n| json!({"name": format!("{name}{n}"), "repo": "a/b"}))
            .collect();
        json!({"choice": name, "setting": setting, "why": "x", "options": options})
    };
    set(&mut raw, "/connectors/3", choice("llm", "/llm/provider", 2));
    set(&mut raw, "/connectors/4", choice("Bad", "llm", 1));
    set(
        &mut raw,
        "/connectors/5",
        choice("many", "", MAX_CHOICE_OPTIONS + 1),
    );
    set(&mut raw, "/connectors/6", choice("tilde", "/a~2", 2));
    assert_eq!(
        check(&raw),
        [
            violation(PackageRule::Choice, "/connectors/3/choice"),
            violation(PackageRule::ChoiceSetting, "/connectors/3/setting"),
            violation(PackageRule::Choice, "/connectors/4/choice"),
            violation(PackageRule::ChoiceSetting, "/connectors/4/setting"),
            violation(PackageRule::ChoiceOptions, "/connectors/4/options"),
            violation(PackageRule::Connector, "/connectors/4/options/0/name"),
            violation(PackageRule::ChoiceSetting, "/connectors/5/setting"),
            violation(PackageRule::ChoiceOptions, "/connectors/5/options"),
            violation(PackageRule::ChoiceSetting, "/connectors/6/setting"),
        ]
    );
}

#[test]
fn every_connector_the_workflow_uses_is_listed_or_built_in() {
    let mut files = files();
    let mut manifest = manifest();
    set(
        &mut manifest,
        "/workflow/uses",
        json!(["github", "openai", "cron", "manage", "slack"]),
    );
    files.insert("manifest.json".into(), manifest.to_string().into_bytes());
    let read = |path: &str| files.get(path).cloned();
    let found = validate_package(&package(), &read, &Schemas, &NoCatalog);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        found[0].to_string(),
        "/connectors: the manifest's workflow.uses/4 is slack, which is neither listed here \
         (directly or as an option) nor built in (cron, workflows, time, math, hash, strings, \
         slices, manage) [package-uses]"
    );
}

#[test]
fn triggers_name_an_intake_once_with_one_to_eight_events() {
    let mut raw = package();
    let trigger = |hook: &str, events: Vec<String>| json!({"hook": hook, "repo": "meshersh/mesher-hooks", "events": events});
    set(
        &mut raw,
        "/triggers/1",
        trigger("github", vec!["pr.opened".into()]),
    );
    set(&mut raw, "/triggers/2", trigger("Sentry", Vec::new()));
    set(
        &mut raw,
        "/triggers/3",
        trigger(
            "sentry",
            (0..=MAX_TRIGGER_EVENTS).map(|n| format!("e{n}")).collect(),
        ),
    );
    set(
        &mut raw,
        "/triggers/4",
        trigger("datadog", vec!["a.b".into(), "a.b".into(), "Bad".into()]),
    );
    assert_eq!(
        check(&raw),
        [
            violation(PackageRule::Trigger, "/triggers/1/hook"),
            violation(PackageRule::Trigger, "/triggers/2/hook"),
            violation(PackageRule::TriggerEvents, "/triggers/2/events"),
            violation(PackageRule::TriggerEvents, "/triggers/3/events"),
            violation(PackageRule::TriggerEvents, "/triggers/4/events/1"),
            violation(PackageRule::TriggerEvents, "/triggers/4/events/2"),
        ]
    );
    let mut raw = package();
    let many: Vec<Value> = (0..=MAX_TRIGGERS)
        .map(|n| trigger(&format!("h{n}"), vec!["e".into()]))
        .collect();
    set(&mut raw, "/triggers", json!(many));
    set(&mut raw, "/triggers/0/repo", json!("nope"));
    assert_eq!(
        check(&raw),
        [
            violation(PackageRule::Triggers, "/triggers"),
            violation(PackageRule::Repo, "/triggers/0/repo"),
        ]
    );
}

#[test]
fn schedules_are_cron_in_a_time_zone_with_an_input_that_fits() {
    let mut raw = package();
    set(
        &mut raw,
        "/schedules/1",
        json!({"title": "x", "schedule": "61 * * * *", "timeZone": "Mars/Olympus", "input": {"invalid": true}}),
    );
    set(
        &mut raw,
        "/schedules/2",
        json!({"title": "y", "schedule": "@daily"}),
    );
    let found = validate_package(
        &raw,
        &|p: &str| files().get(p).cloned(),
        &Schemas,
        &NoCatalog,
    );
    let paths: Vec<_> = found.iter().map(|v| (v.rule, v.path.as_str())).collect();
    assert_eq!(
        paths,
        [
            (PackageRule::Cron, "/schedules/1/schedule"),
            (PackageRule::TimeZone, "/schedules/1/timeZone"),
            (PackageRule::ScheduleInput, "/schedules/1/input/invalid"),
        ]
    );
    assert_eq!(
        found[0].message,
        "minute: \"61\" is not a number from 0 to 59"
    );
    let mut raw = package();
    let many: Vec<Value> = (0..=MAX_SCHEDULES)
        .map(|n| json!({"title": format!("s{n}"), "schedule": "@hourly"}))
        .collect();
    set(&mut raw, "/schedules", json!(many));
    assert_eq!(
        check(&raw),
        [violation(PackageRule::Schedules, "/schedules")]
    );
}

#[test]
fn the_settings_example_fits_the_settings_and_picks_options() {
    let mut raw = package();
    set(
        &mut raw,
        "/settingsExample",
        json!({"invalid": true, "llm": {"provider": "gemini"}}),
    );
    assert_eq!(
        check(&raw),
        [
            violation(PackageRule::SettingsExample, "/settingsExample/invalid"),
            violation(PackageRule::ChoiceSetting, "/connectors/2/setting"),
        ]
    );
    set(
        &mut raw,
        "/settingsExample",
        json!({"llm": {"provider": 3}}),
    );
    assert_eq!(
        check(&raw),
        [violation(
            PackageRule::ChoiceSetting,
            "/connectors/2/setting"
        )]
    );
    // A choice the example leaves out is picked at import.
    set(&mut raw, "/settingsExample", json!({}));
    assert_eq!(check(&raw), []);
    let mut files = files();
    let mut manifest = manifest();
    remove(&mut manifest, "/workflow/settings");
    files.insert("manifest.json".into(), manifest.to_string().into_bytes());
    assert_eq!(
        check_with(&raw, &files, &NoCatalog),
        [violation(PackageRule::SettingsExample, "/settingsExample")]
    );
}

#[test]
fn examples_are_json_inputs_that_fit() {
    let mut raw = package();
    for n in 1..=3 {
        set(
            &mut raw,
            &format!("/examples/{n}"),
            json!({"title": "x", "input": format!("examples/{n}.json")}),
        );
    }
    let mut files = files();
    files.insert("examples/1.json".into(), b"not json".to_vec());
    files.insert("examples/2.json".into(), br#"{"invalid": true}"#.to_vec());
    files.insert("examples/3.json".into(), vec![b' '; EXAMPLE_MAX_BYTES + 1]);
    assert_eq!(
        check_with(&raw, &files, &NoCatalog),
        [
            violation(PackageRule::ExampleInput, "/examples/1/input"),
            violation(PackageRule::ExampleInput, "/examples/2/input/invalid"),
            violation(PackageRule::ExampleInput, "/examples/3/input"),
        ]
    );
    let many: Vec<Value> = (0..=MAX_EXAMPLES)
        .map(|_| json!({"title": "x", "input": "examples/ci-failed.json"}))
        .collect();
    set(&mut raw, "/examples", json!(many));
    assert_eq!(check(&raw), [violation(PackageRule::Examples, "/examples")]);
}

#[test]
fn the_catalog_lists_the_connectors_intakes_and_events() {
    let mut raw = package();
    set(&mut raw, "/connectors/0/name", json!("gitlab"));
    set(&mut raw, "/connectors/2/options/1/name", json!("gemini"));
    set(&mut raw, "/triggers/0/events/1", json!("push"));
    set(
        &mut raw,
        "/triggers/1",
        json!({"hook": "sentry", "repo": "meshersh/mesher-hooks", "events": ["issue.created"]}),
    );
    set(
        &mut raw,
        "/triggers/2",
        json!({"hook": "own", "repo": "someone/hooks", "events": ["x"]}),
    );
    let mut manifest = manifest();
    set(&mut manifest, "/workflow/uses", json!([]));
    let mut files = files();
    files.insert("manifest.json".into(), manifest.to_string().into_bytes());
    assert_eq!(
        check_with(&raw, &files, &full_catalog()),
        [
            violation(PackageRule::UnknownConnector, "/connectors/0"),
            violation(PackageRule::UnknownConnector, "/connectors/2/options/1"),
            violation(PackageRule::HookEvent, "/triggers/0/events/1"),
            violation(PackageRule::UnknownHook, "/triggers/1"),
        ]
    );
    // The same package, checked without a catalog, is fine.
    assert_eq!(check_with(&raw, &files, &NoCatalog), []);
}

#[test]
fn an_index_lists_one_to_256_packages_once_each() {
    let good = json!({
        "$schema": INDEX_SCHEMA_URL,
        "manifestVersion": 1,
        "workflows": [{"package": "workflows/pr-ci-loop/workflow.json"}, {"package": "workflow.json"}]
    });
    assert_eq!(validate_index(&good), []);
    let index = WorkflowsIndex::from_json(&good).unwrap();
    assert_eq!(serde_json::to_value(&index).unwrap(), good);

    let rules = |raw: &Value| -> Vec<(PackageRule, String)> {
        validate_index(raw)
            .into_iter()
            .map(|v| (v.rule, v.path))
            .collect()
    };
    assert_eq!(rules(&json!([])), [violation(PackageRule::IndexShape, "")]);
    assert_eq!(
        rules(&json!({"manifestVersion": 1, "workflows": [{"package": 1}]})),
        [violation(PackageRule::IndexShape, "/workflows/0/package")]
    );
    assert_eq!(
        rules(&json!({"manifestVersion": 2, "workflows": []})),
        [
            violation(PackageRule::IndexShape, "/manifestVersion"),
            violation(PackageRule::IndexWorkflows, "/workflows"),
        ]
    );
    let many: Vec<Value> = (0..=MAX_INDEX_WORKFLOWS)
        .map(|n| json!({"package": format!("w{n}/workflow.json")}))
        .collect();
    assert_eq!(
        rules(&json!({"manifestVersion": 1, "workflows": many})),
        [violation(PackageRule::IndexWorkflows, "/workflows")]
    );
    assert_eq!(
        rules(&json!({"manifestVersion": 1, "workflows": [
            {"package": "../w/workflow.json"},
            {"package": "w/manifest.json"},
            {"package": "w/my-workflow.json"},
            {"package": "a/workflow.json"},
            {"package": "a/workflow.json"}
        ]})),
        [
            violation(PackageRule::IndexPath, "/workflows/0/package"),
            violation(PackageRule::IndexPath, "/workflows/1/package"),
            violation(PackageRule::IndexPath, "/workflows/2/package"),
            violation(PackageRule::IndexDuplicate, "/workflows/4/package"),
        ]
    );
}

#[test]
fn cron_expressions_are_five_fields_or_a_macro() {
    for good in [
        "* * * * *",
        "*/5 0-23/2 1,15 jan-DEC mon-fri",
        "0 9 * * 7",
        "5/10 * * * sun",
        " @weekly ",
        "@hourly",
        "@midnight",
        "@monthly",
        "@yearly",
        "@annually",
    ] {
        assert_eq!(check_cron(good), Ok(()), "{good}");
    }
    for (bad, why) in [
        ("@often", "@often: not a known macro"),
        (
            "* * * *",
            "expected five fields: minute hour day-of-month month day-of-week",
        ),
        ("* 24 * * *", "hour: \"24\" is not a number from 0 to 23"),
        (
            "* * 0 * *",
            "day of month: \"0\" is not a number from 1 to 31",
        ),
        ("* * * foo *", "month: \"foo\" is not a number from 1 to 12"),
        (
            "* * * * 8",
            "day of week: \"8\" is not a number from 0 to 7",
        ),
        ("*/0 * * * *", "minute: \"0\" is not a step"),
        ("*/x * * * *", "minute: \"x\" is not a step"),
        ("30-10 * * * *", "minute: \"30-10\" runs backwards"),
        ("1-x * * * *", "minute: \"x\" is not a number from 0 to 59"),
    ] {
        assert_eq!(check_cron(bad), Err(why.to_owned()), "{bad}");
    }
}

#[test]
fn time_zones_are_iana_names() {
    for zone in ["UTC", "Europe/Istanbul", "America/New_York"] {
        assert_eq!(check_time_zone(zone), Ok(()), "{zone}");
    }
    assert_eq!(
        check_time_zone("Nowhere/Town"),
        Err("\"Nowhere/Town\" is not an IANA time zone, such as UTC or Europe/Istanbul".into())
    );
}

#[test]
fn repositories_and_pointers_have_their_shapes() {
    for good in ["meshersh/mesher-connectors", "a/b.c_d", "A-1/x"] {
        assert_eq!(check_repo(good), Ok(()), "{good}");
    }
    let long_owner = format!("{}/x", "a".repeat(40));
    let long_name = format!("a/{}", "x".repeat(101));
    for bad in [
        "a",
        "/b",
        "a/",
        "-a/b",
        "a/b/c",
        "a/..",
        "a/.",
        "a b/c",
        long_owner.as_str(),
        long_name.as_str(),
    ] {
        assert!(check_repo(bad).is_err(), "{bad}");
    }
    for good in ["", "/", "/a/b", "/a~0~1b"] {
        assert!(is_json_pointer(good), "{good}");
    }
    for bad in ["a", "/a~", "/a~2"] {
        assert!(!is_json_pointer(bad), "{bad}");
    }
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, serde::Deserialize)]
enum Key {
    A,
}

#[derive(Debug, serde::Deserialize)]
#[allow(dead_code)]
enum Tagged {
    B(u8),
}

#[test]
fn a_shape_error_points_through_variants_and_skips_keys_that_are_not_text() {
    let err = parse::<BTreeMap<Key, Tagged>>(&json!({"A": {"B": "x"}}), PackageRule::Shape);
    assert_eq!(err.unwrap_err().path, "/B");
}

#[test]
fn rule_codes() {
    let cases = [
        (PackageRule::Shape, "package-shape"),
        (PackageRule::Path, "package-path"),
        (PackageRule::File, "package-file"),
        (PackageRule::Manifest, "package-manifest"),
        (PackageRule::Name, "package-name"),
        (PackageRule::Text, "package-text"),
        (PackageRule::Classification, "package-classification"),
        (PackageRule::Readme, "package-readme"),
        (PackageRule::Icon, "package-icon"),
        (PackageRule::Connectors, "package-connectors"),
        (PackageRule::Connector, "package-connector"),
        (PackageRule::Repo, "package-repo"),
        (PackageRule::Choice, "package-choice"),
        (PackageRule::ChoiceOptions, "package-choice-options"),
        (PackageRule::ChoiceSetting, "package-choice-setting"),
        (PackageRule::Uses, "package-uses"),
        (PackageRule::Triggers, "package-triggers"),
        (PackageRule::Trigger, "package-trigger"),
        (PackageRule::TriggerEvents, "package-trigger-events"),
        (PackageRule::Schedules, "package-schedules"),
        (PackageRule::Cron, "package-cron"),
        (PackageRule::TimeZone, "package-time-zone"),
        (PackageRule::ScheduleInput, "package-schedule-input"),
        (PackageRule::SettingsExample, "package-settings-example"),
        (PackageRule::Examples, "package-examples"),
        (PackageRule::ExampleInput, "package-example-input"),
        (PackageRule::UnknownConnector, "package-unknown-connector"),
        (PackageRule::UnknownHook, "package-unknown-hook"),
        (PackageRule::HookEvent, "package-hook-event"),
        (PackageRule::IndexShape, "index-shape"),
        (PackageRule::IndexPath, "index-path"),
        (PackageRule::IndexDuplicate, "index-duplicate"),
        (PackageRule::IndexWorkflows, "index-workflows"),
    ];
    for (rule, code) in cases {
        assert_eq!(rule.to_string(), code);
    }
    let root = PackageViolation {
        path: String::new(),
        rule: PackageRule::Shape,
        message: "not an object".into(),
    };
    assert_eq!(root.to_string(), "/: not an object [package-shape]");
}

/// The messages of `raw`'s violations, as they print.
fn messages(raw: &Value, catalog: &dyn WorkflowCatalog) -> Vec<String> {
    let files = files();
    let read = |path: &str| files.get(path).cloned();
    validate_package(raw, &read, &Schemas, catalog)
        .iter()
        .map(ToString::to_string)
        .collect()
}

fn with_trigger(trigger: Value) -> Value {
    let mut raw = package();
    set(&mut raw, "/triggers/0", trigger);
    raw
}

#[test]
fn a_trigger_names_its_intake_by_either_key_and_is_written_with_the_old_one() {
    let old = json!({"hook": "github", "repo": "meshersh/mesher-hooks", "events": ["ci.failed"]});
    let new = json!({"intake": "github", "repo": "meshersh/mesher-hooks", "events": ["ci.failed"]});
    for raw in [&old, &new] {
        let whole = with_trigger(raw.clone());
        assert_eq!(check_with(&whole, &files(), &full_catalog()), []);
        let read = WorkflowPackage::from_json(&whole).unwrap();
        assert_eq!(read.triggers[0].hook, "github");
        assert!(!read.triggers[0].optional);
        // Released servers refuse `intake`.
        assert_eq!(serde_json::to_value(&read.triggers[0]).unwrap(), old);
    }
    let optional = json!({"intake": "a", "repo": "b/c", "events": ["e"], "optional": true});
    let read: PackageTrigger = serde_json::from_value(optional).unwrap();
    assert!(read.optional);
    assert_eq!(
        serde_json::to_value(&read).unwrap(),
        json!({"hook": "a", "repo": "b/c", "events": ["e"], "optional": true})
    );
}

#[test]
fn a_trigger_has_one_of_the_two_keys() {
    let trigger = |keys: Value| {
        let mut trigger = json!({"repo": "meshersh/mesher-hooks", "events": ["ci.failed"]});
        for (key, value) in keys.as_object().unwrap() {
            trigger[key] = value.clone();
        }
        messages(&with_trigger(trigger), &NoCatalog)
    };
    let both = "/triggers/0: a trigger names its intake in `intake` or in `hook`, not in both \
                [package-shape]";
    assert_eq!(
        trigger(json!({"intake": "github", "hook": "sentry"})),
        [both]
    );
    assert_eq!(
        trigger(json!({"intake": "github", "hook": "github"})),
        [both]
    );
    assert_eq!(
        trigger(json!({})),
        ["/triggers/0: missing field `intake` [package-shape]"]
    );
    // `null` is a wrong value, not a key left out.
    for (keys, at) in [
        (json!({"intake": "github", "hook": null}), "hook"),
        (json!({"intake": null, "hook": "github"}), "intake"),
    ] {
        assert_eq!(
            trigger(keys),
            [format!(
                "/triggers/0/{at}: invalid type: null, expected a string [package-shape]"
            )]
        );
    }
    let unknown = trigger(json!({"intake": "github", "name": "x"}));
    assert_eq!(unknown.len(), 1);
    assert!(unknown[0].contains("unknown field `name`"), "{unknown:?}");
}

#[test]
fn a_trigger_violation_says_intake_at_the_key_the_package_uses() {
    for key in ["intake", "hook"] {
        let raw = with_trigger(
            json!({key: "Sentry", "repo": "meshersh/mesher-hooks", "events": ["ci.failed"]}),
        );
        assert_eq!(
            messages(&raw, &full_catalog()),
            [
                format!("/triggers/0/{key}: \"Sentry\" is not an intake name [package-trigger]"),
                "/triggers/0: meshersh/mesher-hooks publishes no intake Sentry \
                 [package-unknown-hook]"
                    .to_owned(),
            ]
        );
    }
    let raw = with_trigger(
        json!({"intake": "github", "repo": "meshersh/mesher-hooks", "events": ["push"]}),
    );
    assert_eq!(
        messages(&raw, &full_catalog()),
        ["/triggers/0/events/0: the intake github declares no event push [package-hook-event]"]
    );
}

#[test]
fn mesher_s_intakes_are_one_repository_by_either_name() {
    let mut raw = package();
    let trigger =
        |key: &str, repo: &str| json!({key: "github", "repo": repo, "events": ["ci.failed"]});
    set(
        &mut raw,
        "/triggers",
        json!([
            trigger("hook", "meshersh/mesher-hooks"),
            trigger("intake", "meshersh/mesher-intakes"),
            trigger("intake", "someone/intakes"),
        ]),
    );
    assert_eq!(
        check(&raw),
        [violation(PackageRule::Trigger, "/triggers/1/intake")]
    );
}
