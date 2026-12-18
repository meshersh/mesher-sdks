// Copyright 2026 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::json;

use super::*;

fn body(step: &str, result: &Value) -> String {
    json!({
        "run": {"id": "r1", "input": {"city": "Berlin"}},
        "step": step,
        "result": result,
        "error": null,
        "state": null
    })
    .to_string()
}

fn request(tool: &str, result: &Value) -> ToolRequest {
    ToolRequest {
        tool: tool.into(),
        body: body(tool, result),
        ..ToolRequest::default()
    }
}

#[allow(clippy::needless_pass_by_value)]
fn fetch(step: Step) -> StepResult {
    let city: String = step.result_at("/city")?;
    Ok(Next::new()
        .call("weather", "forecast", json!({"city": city}), "digest")
        .catch("report")
        .state(json!({"asked": 1})))
}

#[allow(clippy::needless_pass_by_value)]
fn digest(step: Step) -> StepResult {
    let wanted: Vec<u8> = step.result_as()?;
    if wanted.is_empty() {
        return Err(Failure::new("nothing to digest")
            .call("log", "write", json!({}), "report")
            .state(json!(7)));
    }
    Ok(Next::done(
        json!({"n": wanted.len(), "state": step.state_as::<Value>()?}),
    ))
}

const STEPS: &[(&str, StepFn)] = &[("fetch", fetch), ("digest", digest)];

fn structured(request: &ToolRequest) -> Value {
    let response = route(request, STEPS).unwrap();
    assert!(!response.is_error);
    serde_json::from_str(&response.structured.unwrap()).unwrap()
}

#[test]
fn an_ok_step_names_its_calls_and_state() {
    let out = structured(&request("fetch", &json!({"city": "Berlin"})));
    assert_eq!(
        out,
        json!({
            "status": "ok",
            "state": {"asked": 1},
            "calls": [{
                "connector": "weather", "tool": "forecast", "input": {"city": "Berlin"},
                "then": "digest", "catch": "report"
            }]
        })
    );
}

#[test]
fn a_step_may_end_the_branch_with_a_value() {
    let out = structured(&request("digest", &json!([1, 2])));
    assert_eq!(out["status"], "ok");
    assert_eq!(out["done"], json!({"n": 2, "state": null}));
    assert_eq!(out["calls"], json!([]));
}

#[test]
fn an_error_takes_the_error_path_with_its_own_calls() {
    let out = structured(&request("digest", &json!([])));
    assert_eq!(out["status"], "err");
    assert_eq!(out["message"], "nothing to digest");
    assert_eq!(out["state"], 7);
    assert_eq!(out["calls"][0]["then"], "report");
    assert!(out["calls"][0].get("catch").is_none());
}

#[test]
fn question_mark_turns_a_bad_result_into_the_error_path() {
    let out = structured(&request("fetch", &json!({"town": "Berlin"})));
    assert_eq!(out["status"], "err");
    assert!(
        out["message"]
            .as_str()
            .unwrap()
            .contains("nothing at \"/city\""),
        "{out}"
    );
    let out = structured(&request("fetch", &json!({"city": 5})));
    assert!(
        out["message"]
            .as_str()
            .unwrap()
            .contains("/city of the result in fetch"),
        "{out}"
    );
    let out = structured(&request("digest", &json!("x")));
    assert!(
        out["message"]
            .as_str()
            .unwrap()
            .contains("the result of the call before digest"),
        "{out}"
    );
}

#[test]
fn an_unknown_step_or_a_bad_body_is_an_error_not_an_answer() {
    assert_eq!(
        route(&request("nope", &json!(null)), STEPS),
        Err(ConnectorError::NotFound("no step nope".into()))
    );
    let bad = ToolRequest {
        tool: "fetch".into(),
        body: "{}".into(),
        ..ToolRequest::default()
    };
    assert!(matches!(
        route(&bad, STEPS),
        Err(ConnectorError::InvalidInput(_))
    ));
}

#[test]
fn failures_come_from_text_and_json_errors() {
    assert_eq!(Failure::from("a").message(), "a");
    assert_eq!(Failure::from(String::from("b")).message(), "b");
    let json_error = serde_json::from_str::<Value>("{").unwrap_err();
    assert!(Failure::from(json_error).message().contains("EOF"));
    // catch with no call before it changes nothing.
    assert_eq!(Failure::new("x").catch("r"), Failure::new("x"));
    assert_eq!(Next::new().catch("r"), Next::new());
}

#[test]
fn state_reads_back_what_the_last_step_passed() {
    #[derive(Deserialize)]
    struct S {
        n: u8,
    }

    let step = Step {
        run: RunInfo {
            id: "r".into(),
            ..RunInfo::default()
        },
        step: "s".into(),
        result: json!(null),
        error: Some("boom".into()),
        state: json!({"n": 1}),
    };
    assert_eq!(step.state_as::<S>().unwrap().n, 1);
    assert!(
        step.state_as::<String>()
            .unwrap_err()
            .message()
            .contains("the state in step s")
    );
}

#[allow(clippy::needless_pass_by_value)]
fn pay(step: Step) -> StepResult {
    match step.step.as_str() {
        "pay" => Ok(Next::new()
            .wait("paid", "ship")
            .timeout(300)
            .catch("refund")),
        "nap" => Ok(Next::new().sleep(5, "ship")),
        _ => Err(Failure::new("late").wait("retry", "refund").timeout(60)),
    }
}

#[test]
fn a_step_may_wait_for_an_event_with_a_timeout_and_a_catch() {
    let steps: &[(&str, StepFn)] = &[("pay", pay), ("nap", pay), ("late", pay)];
    let out = |tool: &str| {
        let response = route(&request(tool, &json!(null)), steps).unwrap();
        serde_json::from_str::<Value>(&response.structured.unwrap()).unwrap()
    };
    assert_eq!(
        out("pay")["wait"],
        json!({"event": "paid", "timeoutSecs": 300, "then": "ship", "catch": "refund"})
    );
    assert_eq!(out("pay")["calls"], json!([]));
    assert_eq!(
        out("nap")["wait"],
        json!({"timeoutSecs": 5, "then": "ship"})
    );
    let late = out("late");
    assert_eq!(late["status"], "err");
    assert_eq!(
        late["wait"],
        json!({"event": "retry", "timeoutSecs": 60, "then": "refund"})
    );
}

#[test]
fn a_timeout_or_catch_with_nothing_to_apply_to_changes_nothing() {
    let next = Next::new().timeout(5);
    assert_eq!(answer(Ok(next))["wait"], Value::Null);
    let failure = Failure::new("x").timeout(5);
    assert!(answer(Err(failure)).get("wait").is_none());
    let sleeping = answer(Err(Failure::new("x").sleep(3, "refund")));
    assert_eq!(
        sleeping["wait"],
        json!({"timeoutSecs": 3, "then": "refund"})
    );
}

#[test]
fn either_path_may_say_what_the_step_did_for_people() {
    let ok = answer(Ok(Next::done(json!(7)).summary("7 rows imported")));
    assert_eq!(ok["summary"], "7 rows imported");
    let failed = answer(Err(Failure::new("401 from airtable")
        .summary(String::from("Airtable refused the API key"))
        .call("log", "write", json!({}), "report")));
    assert_eq!(failed["summary"], "Airtable refused the API key");
    assert_eq!(failed["message"], "401 from airtable");
    // Without one, the answer has no summary at all: older hosts read it.
    assert!(answer(Ok(Next::new())).get("summary").is_none());
    assert!(
        answer(Ok(Next::new().summary(" \n ")))
            .get("summary")
            .is_none()
    );
    let long = answer(Ok(Next::new().summary("x".repeat(SUMMARY_MAX_CHARS + 1))));
    assert_eq!(
        long["summary"].as_str().unwrap().chars().count(),
        SUMMARY_MAX_CHARS
    );
    assert!(answer(Err(Failure::new("x"))).get("summary").is_none());
}

#[allow(clippy::needless_pass_by_value)]
fn step_with(run: Value) -> Step {
    serde_json::from_value(json!({
        "run": run, "step": "plan", "result": null, "state": null
    }))
    .unwrap()
}

#[test]
fn settings_are_an_empty_object_from_an_older_host_or_as_null() {
    let blank = RunInfo::default();
    assert_eq!((blank.id.as_str(), &blank.input), ("", &Value::Null));
    assert_eq!(blank.settings, json!({}));
    for run in [
        json!({"id": "r1", "input": {}}),
        json!({"id": "r1", "input": {}, "settings": null}),
    ] {
        assert_eq!(step_with(run).run.settings, json!({}));
    }
    let given = json!({"llm": {"provider": "anthropic"}});
    let step = step_with(json!({"id": "r1", "input": {}, "settings": given}));
    assert_eq!(step.run.settings, given);
}

#[derive(Debug, PartialEq, Deserialize)]
struct Llm {
    provider: String,
    #[serde(default)]
    model: Option<String>,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Settings {
    llm: Llm,
    #[serde(default)]
    repos: Vec<String>,
}

#[test]
fn settings_read_whole_or_at_a_pointer() {
    let step = step_with(json!({"id": "r1", "input": {}, "settings": {
        "llm": {"provider": "openai", "model": "gpt-5"},
        "repos": ["acme/api"],
        "a/b": {"c~d": 3}
    }}));
    assert_eq!(
        step.settings_as::<Settings>().unwrap(),
        Settings {
            llm: Llm {
                provider: "openai".into(),
                model: Some("gpt-5".into())
            },
            repos: vec!["acme/api".into()],
        }
    );
    assert_eq!(
        step.setting_at::<String>("/llm/provider").unwrap(),
        "openai"
    );
    assert_eq!(step.setting_at::<u8>("/a~1b/c~0d").unwrap(), 3);
    assert_eq!(step.setting_at::<Value>("").unwrap(), step.run.settings);
}

#[test]
fn a_setting_missing_or_of_the_wrong_type_names_its_pointer() {
    let step = step_with(json!({"id": "r1", "input": {}, "settings": {
        "llm": {"model": 4},
        "repos": ["acme/api", 7],
        "a/b": {"c~d": "x"}
    }}));
    let missing = step.setting_at::<String>("/llm/provider").unwrap_err();
    assert_eq!(
        missing.message(),
        r#"the settings have nothing at "/llm/provider", which step plan needs"#
    );
    let wrong = step.setting_at::<String>("/llm/model").unwrap_err();
    assert!(
        wrong
            .message()
            .starts_with(r#"the setting at "/llm/model" does not fit step plan: invalid type"#),
        "{}",
        wrong.message()
    );
    let below = step.setting_at::<Vec<String>>("/repos").unwrap_err();
    assert!(
        below
            .message()
            .starts_with(r#"the setting at "/repos/1" does not fit"#),
        "{}",
        below.message()
    );
    let escaped = step.settings_as::<BTreeMap<String, BTreeMap<String, u8>>>();
    assert!(
        escaped
            .unwrap_err()
            .message()
            .starts_with(r#"the settings at "/a~1b/c~0d" do not fit step plan"#)
    );
    let wrong_field = step.settings_as::<Settings>().unwrap_err();
    assert!(
        wrong_field
            .message()
            .starts_with(r#"the settings at "/llm/model" do not fit step plan: invalid type"#),
        "{}",
        wrong_field.message()
    );
    let step = step_with(json!({"id": "r1", "input": {}, "settings": {"llm": {}}}));
    let lacking = step.settings_as::<Settings>().unwrap_err();
    assert!(
        lacking.message().starts_with(
            r#"the settings at "/llm" do not fit step plan: missing field `provider`"#
        ),
        "{}",
        lacking.message()
    );
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
enum Provider {
    Named(u8),
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
enum Key {
    A,
}

#[test]
fn an_enum_variant_and_an_unknown_segment_name_where_they_are() {
    let step = step_with(json!({"id": "r1", "input": {}, "settings": {"p": {"Named": "x"}}}));
    let err = step.setting_at::<Provider>("/p").unwrap_err();
    assert!(
        err.message()
            .starts_with(r#"the setting at "/p/Named" does not fit"#),
        "{}",
        err.message()
    );
    // A key that is not text is left out of the pointer.
    let step = step_with(json!({"id": "r1", "input": {}, "settings": {"m": {"A": "x"}}}));
    let err = step.setting_at::<BTreeMap<Key, u8>>("/m").unwrap_err();
    assert!(
        err.message()
            .starts_with(r#"the setting at "/m" does not fit"#),
        "{}",
        err.message()
    );
}
