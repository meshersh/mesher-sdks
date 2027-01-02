// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use serde_json::json;

use super::*;

fn step(name: &str, ok: &[&str], err: &[&str]) -> StepSpec {
    StepSpec {
        name: name.into(),
        title: None,
        description: None,
        ok: ok.iter().map(|s| (*s).to_owned()).collect(),
        err: err.iter().map(|s| (*s).to_owned()).collect(),
        retries: 0,
    }
}

fn spec() -> WorkflowSpec {
    WorkflowSpec {
        start: "fetch".into(),
        input: None,
        steps: vec![
            step("fetch", &["digest"], &["report"]),
            step("digest", &[], &["report"]),
            step("report", &[], &[]),
        ],
        uses: Vec::new(),
        settings: None,
    }
}

#[test]
fn a_graph_that_hangs_together_has_no_violations() {
    assert_eq!(spec().violations().len(), 0);
    assert_eq!(spec().step("digest").unwrap().err, ["report"]);
    assert!(spec().step("nope").is_none());
}

#[test]
fn every_way_a_graph_can_be_wrong_is_reported() {
    let mut bad = spec();
    bad.start = "begin".into();
    bad.steps.push(step("Fetch", &["fetch", "gone"], &["lost"]));
    bad.steps.push(step("fetch", &[], &[]));
    let found = bad.violations();
    let at = |path: &str| found.iter().any(|(p, _)| p == path);
    assert!(at("/start"), "{found:?}");
    assert!(at("/steps/3/name"), "a bad name: {found:?}");
    assert!(at("/steps/4/name"), "a repeated name: {found:?}");
    assert!(at("/steps/3/ok/1"), "{found:?}");
    assert!(at("/steps/3/err/0"), "{found:?}");
    // With no start there is nothing to reach from: no reachability noise.
    assert!(!at("/steps/0"), "{found:?}");
}

#[test]
fn a_step_nothing_leads_to_is_reported() {
    let mut bad = spec();
    bad.steps.push(step("orphan", &["report"], &[]));
    let found = bad.violations();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "/steps/3");
    assert!(found[0].1.contains("can never run"));
}

#[test]
fn cycles_are_fine_and_do_not_loop_the_check() {
    let mut cyclic = spec();
    cyclic.steps[1].ok = vec!["fetch".into()];
    assert_eq!(cyclic.violations().len(), 0);
}

#[test]
fn the_step_count_is_bounded() {
    let empty = WorkflowSpec {
        start: "a".into(),
        input: None,
        steps: Vec::new(),
        uses: Vec::new(),
        settings: None,
    };
    assert!(empty.violations().iter().any(|(p, _)| p == "/steps"));
    let mut many = spec();
    for n in 0..MAX_STEPS {
        many.steps.push(step(&format!("s{n}"), &[], &[]));
    }
    assert!(many.violations().iter().any(|(p, _)| p == "/steps"));
}

#[test]
fn names_are_rust_function_names() {
    for good in ["a", "fetch_all", "step2", &"a".repeat(STEP_NAME_MAX_LEN)] {
        assert!(valid_name(good), "{good}");
    }
    for bad in [
        "",
        "Fetch",
        "2step",
        "fetch-all",
        "fetch all",
        &"a".repeat(STEP_NAME_MAX_LEN + 1),
    ] {
        assert!(!valid_name(bad), "{bad}");
    }
}

#[test]
fn the_text_lists_each_step_and_where_it_leads() {
    let mut spec = spec();
    spec.steps[0].title = Some("Fetch".into());
    assert_eq!(
        spec.text("digest"),
        "workflow digest\nstart: fetch\n\n\
         fetch  (Fetch)\n  ok  -> digest\n  err -> report\n\n\
         digest\n  ok  -> end\n  err -> report\n\n\
         report\n  ok  -> end\n  err -> fail\n"
    );
}

#[test]
fn the_spec_round_trips_through_json() {
    let raw = json!({
        "start": "a",
        "input": {"type": "object"},
        "steps": [{"name": "a", "title": "A", "description": "d", "ok": ["a"], "err": []}]
    });
    let spec: WorkflowSpec = serde_json::from_value(raw).unwrap();
    assert_eq!(spec.input, Some(json!({"type": "object"})));
    let back = serde_json::to_value(&spec).unwrap();
    assert_eq!(
        back["steps"][0],
        json!({"name": "a", "title": "A", "description": "d", "ok": ["a"]})
    );
}

#[test]
fn a_step_retries_at_most_three_times() {
    let mut ok = spec();
    ok.steps[0].retries = MAX_RETRIES;
    assert_eq!(ok.violations().len(), 0);
    let mut bad = spec();
    bad.steps[1].retries = MAX_RETRIES + 1;
    let found = bad.violations();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "/steps/1/retries");
    assert!(found[0].1.contains("over the limit of 3"), "{found:?}");
}

#[test]
fn retries_wait_one_two_four_seconds() {
    let delays: Vec<u64> = (1..=3).map(retry_delay_secs).collect();
    assert_eq!(delays, [1, 2, 4]);
    assert_eq!(retry_delay_secs(0), 1);
}

#[test]
fn retries_show_in_the_text_and_the_json_only_when_set() {
    let mut retrying = spec();
    retrying.steps[0].retries = 2;
    assert!(
        retrying
            .text("digest")
            .contains("fetch\n  ok  -> digest\n  err -> report\n  retries 2")
    );
    assert!(!spec().text("digest").contains("retries"));
    let json = serde_json::to_value(&retrying).unwrap();
    assert_eq!(json["steps"][0]["retries"], 2);
    assert!(json["steps"][1].get("retries").is_none());
}

#[test]
fn a_summary_is_one_trimmed_line_of_at_most_255_characters() {
    assert_eq!(
        summary_line("  7 rows imported  ").as_deref(),
        Some("7 rows imported")
    );
    assert_eq!(
        summary_line("\n \r\nfirst\tline\nsecond").as_deref(),
        Some("first line")
    );
    assert_eq!(summary_line(" \n\t "), None);
    assert_eq!(summary_line(""), None);
    let fits = "é".repeat(SUMMARY_MAX_CHARS);
    assert_eq!(summary_line(&fits).as_deref(), Some(fits.as_str()));
    let long = format!("{} {}", "a".repeat(SUMMARY_MAX_CHARS - 2), "bcd");
    let cut = summary_line(&long).unwrap();
    assert_eq!(cut.chars().count(), SUMMARY_MAX_CHARS - 1);
    assert_eq!(cut, format!("{}…", "a".repeat(SUMMARY_MAX_CHARS - 2)));
}

#[test]
fn the_connectors_it_uses_are_named_once_and_bounded() {
    let id = |name: &str| ConnectorId::parse(name).unwrap();
    let mut uses = spec();
    uses.uses = vec![id("laptop-files"), id("gmail")];
    assert_eq!(uses.violations().len(), 0);
    uses.uses.push(id("gmail"));
    let twice = uses.violations();
    assert_eq!(
        twice,
        [("/uses/2".to_owned(), "gmail is named twice".to_owned())]
    );
    let mut many = spec();
    many.uses = (0..=MAX_USES).map(|n| id(&format!("c{n}"))).collect();
    assert!(many.violations().iter().any(|(p, _)| p == "/uses"));
}

#[test]
fn uses_is_optional_and_holds_connector_ids() {
    let manifest = json!({"start": "fetch", "steps": [{"name": "fetch"}]});
    let parsed: WorkflowSpec = serde_json::from_value(manifest.clone()).unwrap();
    assert_eq!(parsed.uses.len(), 0);
    assert_eq!(serde_json::to_value(&parsed).unwrap(), manifest);
    let named = json!({"start": "fetch", "steps": [{"name": "fetch"}], "uses": ["laptop-files"]});
    let parsed: WorkflowSpec = serde_json::from_value(named.clone()).unwrap();
    assert_eq!(parsed.uses[0].as_str(), "laptop-files");
    assert_eq!(serde_json::to_value(&parsed).unwrap(), named);
    let bad = json!({"start": "fetch", "steps": [{"name": "fetch"}], "uses": ["Not An Id"]});
    assert!(serde_json::from_value::<WorkflowSpec>(bad).is_err());
}

#[test]
fn a_settings_schema_without_secrets_passes() {
    let schema = json!({
        "type": "object",
        "required": ["llm"],
        "properties": {
            "llm": {"type": "object", "properties": {
                "provider": {"enum": ["anthropic", "openai"], "default": "anthropic"},
                "model": {"type": "string"}
            }},
            "repos": {"type": "object", "additionalProperties": {"$ref": "#/$defs/repo"}},
            "space": {"type": "string", "x-options": {"input": {"properties": {"token": 1}}}}
        },
        "$defs": {"repo": {"type": "object", "properties": {"workspaceId": {"type": "string"}}}},
        "default": {"apiKey": "data, not a property"},
        "examples": [{"token": 1}]
    });
    assert_eq!(settings_violations(&schema), []);
}

#[test]
fn a_settings_schema_that_could_hold_a_secret_is_refused() {
    let schema = json!({
        "type": "object",
        "properties": {
            "githubToken": {"type": "string"},
            "Client_Secret": {"type": "string"},
            "nested": {"type": "object", "properties": {
                "API-Key": {"type": "string"},
                "key": {"type": "string", "writeOnly": true},
                "pass": {"type": "string", "format": "password"}
            }}
        },
        "patternProperties": {"^password_": {"type": "string"}},
        "anyOf": [{"properties": {"apikey": {}, "api_key": {}}}],
        "writeOnly": false,
        "format": "email"
    });
    let found: Vec<String> = settings_violations(&schema)
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    assert_eq!(
        found,
        [
            "/anyOf/0/properties/api_key",
            "/anyOf/0/properties/apikey",
            "/patternProperties/^password_",
            "/properties/Client_Secret",
            "/properties/githubToken",
            "/properties/nested/properties/API-Key",
            "/properties/nested/properties/key/writeOnly",
            "/properties/nested/properties/pass/format",
        ]
    );
    for name in ["maxTokens", "SECRET", "x-api-key", "apiKeyRef"] {
        assert!(is_secret_name(name), "{name}");
    }
    for name in ["key", "provider", "workspaceId", "apiUrl"] {
        assert!(!is_secret_name(name), "{name}");
    }
}

#[test]
fn a_settings_schema_is_at_most_32_kib() {
    let big = "x".repeat(SETTINGS_SCHEMA_MAX_BYTES);
    let schema = json!({"type": "object", "description": big});
    let found = settings_violations(&schema);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "");
    assert!(found[0].1.contains("over the limit of 32768"), "{found:?}");
    const { assert!(SETTINGS_MAX_BYTES > SETTINGS_SCHEMA_MAX_BYTES) };
}
