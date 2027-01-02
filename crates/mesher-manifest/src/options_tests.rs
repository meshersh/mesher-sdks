// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use serde_json::json;

use super::*;

fn uses() -> Vec<ConnectorId> {
    ["tracker", "anthropic"]
        .map(|name| ConnectorId::parse(name).unwrap())
        .to_vec()
}

fn spaces() -> Value {
    json!({
        "connector": "tracker",
        "tool": "workspace",
        "input": {"action": "list"},
        "items": "/workspaces",
        "value": "/id",
        "label": "/name",
        "missing": "An alert has nowhere to go."
    })
}

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "space": {"type": "string", "x-options": spaces()},
            "llm": {"type": "object", "properties": {
                "provider": {"enum": ["anthropic"]},
                "model": {"type": "string", "x-options": {
                    "connector": {"setting": "/llm/provider"},
                    "tool": "listModels", "items": "/models", "value": "/id"
                }}
            }},
            "repos": {"type": "object", "additionalProperties": {"$ref": "#/$defs/repo"}},
            "guarded": {"type": "object", "propertyNames": {"x-options": spaces()}},
            "list": {"type": "array", "items": {"type": "object", "properties": {
                "space": {"$ref": "#/$defs/space"}
            }}},
            "x-options": {"type": "string"}
        },
        "$defs": {
            "space": {"type": "string", "x-options": spaces()},
            "repo": {"type": "object", "properties": {"space": {"$ref": "#/$defs/space"}}},
            "loop": {"$ref": "#/$defs/loop"}
        },
        "default": {"x-options": "data, not a keyword"}
    })
}

#[test]
fn a_setting_says_where_its_choices_come_from() {
    let schema = schema();
    assert_eq!(options_violations(&schema, &uses()), []);

    let space = source_at(&schema, "/space").unwrap();
    assert_eq!(
        space.connector,
        OptionConnector::Named(ConnectorId::parse("tracker").unwrap())
    );
    assert_eq!(space.input["action"], "list");
    assert_eq!(space.label.as_deref(), Some("/name"));
    assert_eq!(serde_json::to_value(&space).unwrap(), spaces());
    // In a map, a list, and through `$ref`.
    for at in ["/repos/acme~1api/space", "/list/0/space"] {
        assert_eq!(source_at(&schema, at).as_ref(), Some(&space), "{at}");
    }
    assert_eq!(
        source_at(&schema, "/llm/model").unwrap().connector,
        OptionConnector::Setting {
            setting: "/llm/provider".into()
        }
    );
    for at in [
        "",
        "/llm/provider",
        "/nothing",
        "/list/x/space",
        "/x-options",
    ] {
        assert_eq!(source_at(&schema, at), None, "{at}");
    }
    assert_eq!(key_source_at(&schema, "/guarded"), Some(space));
    for at in ["/repos", "/nothing"] {
        assert_eq!(key_source_at(&schema, at), None, "{at}");
    }
    // `/space`, `/llm/model`, the keys of `/guarded`, and `$defs`.
    assert_eq!(sources(&schema).len(), 4);
    assert_eq!(sources(&json!({"x-options": {"tool": 7}})), []);
}

#[test]
fn a_ref_that_leads_nowhere_ends() {
    let schema = json!({
        "properties": {
            "round": {"$ref": "#/$defs/round"},
            "gone": {"$ref": "#/$defs/gone"},
            "remote": {"$ref": "https://example.com/schema"}
        },
        "$defs": {"round": {"$ref": "#/$defs/round"}}
    });
    for at in ["/round", "/gone", "/remote", "/round/deeper"] {
        assert_eq!(source_at(&schema, at), None, "{at}");
    }
}

/// What is wrong with [`spaces`] once `field` is `value`.
fn with(field: &str, value: Value) -> Vec<(String, String)> {
    let mut source = spaces();
    source[field] = value;
    let schema = json!({"properties": {"space": {"type": "string", "x-options": source}}});
    options_violations(&schema, &uses())
}

#[test]
fn a_source_that_cannot_work_is_refused() {
    for (field, value, says) in [
        ("connector", json!("other"), "not in workflow.uses"),
        ("connector", json!({"setting": ""}), "not a JSON pointer"),
        (
            "connector",
            json!({"setting": "space"}),
            "not a JSON pointer",
        ),
        (
            "connector",
            json!({"setting": "/no"}),
            "not a JSON pointer to a setting",
        ),
        ("tool", json!("list_spaces"), "camelCase"),
        (
            "input",
            json!({"q": "x".repeat(INPUT_MAX_BYTES)}),
            "limit of 4096",
        ),
        ("items", json!("workspaces"), "not a JSON pointer"),
        ("value", json!("/a~2"), "not a JSON pointer"),
        ("label", json!("name"), "not a JSON pointer"),
        ("detail", json!("name"), "not a JSON pointer"),
        ("search", json!(""), "not a JSON pointer"),
        ("missing", json!(" "), "1 to 300 characters"),
        ("missing", json!("x".repeat(301)), "this is 301"),
    ] {
        let found = with(field, value);
        assert_eq!(found.len(), 1, "{field}: {found:?}");
        assert_eq!(found[0].0, format!("/properties/space/x-options/{field}"));
        assert!(found[0].1.contains(says), "{field}: {found:?}");
    }
    // A field of a later version is no reason to refuse the workflow.
    assert_eq!(with("later", json!(true)), []);
    assert_eq!(with("search", json!("/payload/q")), []);

    let found = with("tool", json!(7));
    assert_eq!(found[0].0, "/properties/space/x-options");
    assert!(found[0].1.contains(r#"expected {"connector""#), "{found:?}");
}

#[test]
fn only_strings_take_choices_wherever_they_are() {
    let on = |kind: Value| json!({"type": kind, "x-options": spaces()});
    let schema = json!({
        "anyOf": [{"properties": {"n": on(json!("integer"))}}],
        "not": {"x-options": spaces()},
        "propertyNames": on(json!("number")),
        "items": true
    });
    let at: Vec<String> = options_violations(&schema, &uses())
        .into_iter()
        .map(|(at, _)| at)
        .collect();
    assert_eq!(
        at,
        [
            "/anyOf/0/properties/n/x-options",
            "/not/x-options",
            "/propertyNames/x-options",
        ]
    );
}
