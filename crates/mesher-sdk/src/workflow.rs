// Copyright 2026 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! Step functions for workflows (docs/PLAN.md §6.15).
//!
//! A workflow is a component whose manifest has a `workflow` block. Its
//! [`Connector::call_tool`](crate::Connector::call_tool) is [`route`]: the
//! host calls it with the name of a step and a [`Step`], the step answers
//! with a [`StepResult`], and the host makes the calls it asked for and
//! hands each result to the step named in the call.
//!
//! A step is a plain function that returns a `Result`, like a monad: `Ok`
//! takes the ok path of the manifest, `Err` the error path. Both can ask for
//! calls (run in parallel), wait for an event or a time, or end the branch.
//! A step whose calls fail may be tried again: that is `retries` in its
//! manifest entry, up to 3, after one second, two and four.
//!
//! Either path may also say, in a line for people, what the step did:
//! [`Next::summary`] (`7 rows imported from Airtable to Google Sheets`) or
//! [`Failure::summary`] (`Airtable refused the API key; nothing was
//! imported`). The host shows it with the step in the run's trace, and the
//! latest one with the run itself, beside its status. A failure without one
//! shows its reason.
//!
//! A step reads the workflow's settings, the object its manifest's
//! `workflow.settings` describes (which LLM, which workspace, which
//! channel), from the run: [`Step::settings_as`] or [`Step::setting_at`].
//! They are the same for every trigger, and a run keeps the settings it
//! started with.
//!
//! ```ignore
//! use mesher_sdk::workflow::{Failure, Next, Step, StepResult};
//! use serde_json::json;
//!
//! fn fetch(step: Step) -> StepResult {
//!     let city: String = step.result_at("/city")?;
//!     Ok(Next::new().call("weather", "forecast", json!({"city": city}), "digest"))
//! }
//!
//! fn digest(step: Step) -> StepResult {
//!     let days = step.result_at::<Vec<Value>>("/days")?.len();
//!     Ok(Next::done(json!({"forecast": step.result}))
//!         .summary(format!("{days} days of forecast")))
//! }
//!
//! impl Connector for Digest {
//!     fn call_tool(request: ToolRequest) -> Result<ToolResponse, ConnectorError> {
//!         workflow::route(&request, &[("fetch", fetch), ("digest", digest)])
//!     }
//! }
//! ```

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use serde_path_to_error::Segment;

use crate::{ConnectorError, ToolRequest, ToolResponse};

/// The most characters of a [`Next::summary`] or [`Failure::summary`]: a
/// longer one is cut, and only its first line that is not blank is kept.
pub use mesher_manifest::workflow::SUMMARY_MAX_CHARS;
use mesher_manifest::workflow::summary_line;

/// The run a step belongs to.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RunInfo {
    /// The run's id.
    pub id: String,
    /// What the run was started with.
    pub input: Value,
    /// The workflow's settings as the run started with them: an object,
    /// checked against the manifest's `workflow.settings` schema with its
    /// defaults applied; `{}` when there are none, and from a host older
    /// than settings. A later change of the settings leaves a running run
    /// alone. Read them with [`Step::settings_as`] and
    /// [`Step::setting_at`].
    #[serde(default = "empty_object", deserialize_with = "object_or_empty")]
    pub settings: Value,
}

/// A run with no id or input and no settings (`{}`), to build steps in
/// tests with `..RunInfo::default()`.
impl Default for RunInfo {
    fn default() -> Self {
        Self {
            id: String::new(),
            input: Value::Null,
            settings: empty_object(),
        }
    }
}

fn empty_object() -> Value {
    Value::Object(Map::new())
}

/// The settings as sent; null reads as `{}`.
fn object_or_empty<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Value, D::Error> {
    Ok(match Value::deserialize(input)? {
        Value::Null => empty_object(),
        value => value,
    })
}

/// What a step is given.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Step {
    /// The run.
    pub run: RunInfo,
    /// The step being run.
    pub step: String,
    /// On the ok path, what the call before returned (the run's input for
    /// the start step); null on the error path.
    pub result: Value,
    /// On the error path, why the call before failed.
    #[serde(default)]
    pub error: Option<String>,
    /// What the step before passed on with [`Next::state`] or
    /// [`Failure::state`]; null at the start.
    pub state: Value,
}

impl Step {
    /// The result as a `T`.
    ///
    /// # Errors
    ///
    /// A [`Failure`] saying how the result does not fit, to return with `?`.
    pub fn result_as<T: DeserializeOwned>(&self) -> Result<T, Failure> {
        serde_json::from_value(self.result.clone()).map_err(|err| {
            Failure::new(format!(
                "the result of the call before {}: {err}",
                self.step
            ))
        })
    }

    /// The part of the result at the JSON pointer `pointer`, as a `T`.
    ///
    /// # Errors
    ///
    /// A [`Failure`] when there is nothing there or it does not fit.
    pub fn result_at<T: DeserializeOwned>(&self, pointer: &str) -> Result<T, Failure> {
        let part = self.result.pointer(pointer).ok_or_else(|| {
            Failure::new(format!(
                "the result has nothing at {pointer:?} in step {}",
                self.step
            ))
        })?;
        serde_json::from_value(part.clone())
            .map_err(|err| Failure::new(format!("{pointer} of the result in {}: {err}", self.step)))
    }

    /// The run's settings as a `T`.
    ///
    /// # Errors
    ///
    /// A [`Failure`] naming the JSON pointer of the value that is missing or
    /// does not fit, such as `/llm` for a `provider` it lacks.
    pub fn settings_as<T: DeserializeOwned>(&self) -> Result<T, Failure> {
        fit(&self.run.settings, "").map_err(|(at, err)| {
            Failure::new(format!(
                "the settings at {at:?} do not fit step {}: {err}",
                self.step
            ))
        })
    }

    /// The run's setting at the JSON pointer `pointer`, such as
    /// `/llm/provider`, as a `T`.
    ///
    /// # Errors
    ///
    /// A [`Failure`] naming `pointer` when the settings have nothing there,
    /// or the pointer of the value below it that does not fit.
    pub fn setting_at<T: DeserializeOwned>(&self, pointer: &str) -> Result<T, Failure> {
        let part = self.run.settings.pointer(pointer).ok_or_else(|| {
            Failure::new(format!(
                "the settings have nothing at {pointer:?}, which step {} needs",
                self.step
            ))
        })?;
        fit(part, pointer).map_err(|(at, err)| {
            Failure::new(format!(
                "the setting at {at:?} does not fit step {}: {err}",
                self.step
            ))
        })
    }

    /// The state as a `T`.
    ///
    /// # Errors
    ///
    /// A [`Failure`] saying how the state does not fit.
    pub fn state_as<T: DeserializeOwned>(&self) -> Result<T, Failure> {
        serde_json::from_value(self.state.clone())
            .map_err(|err| Failure::new(format!("the state in step {}: {err}", self.step)))
    }
}

/// `value` as a `T`; or the JSON pointer, below `base`, of the part that
/// does not fit, and why.
fn fit<T: DeserializeOwned>(value: &Value, base: &str) -> Result<T, (String, String)> {
    serde_path_to_error::deserialize(value).map_err(|err| {
        let mut at = base.to_owned();
        for segment in err.path() {
            let token = match segment {
                Segment::Seq { index } => index.to_string(),
                Segment::Map { key } => key.replace('~', "~0").replace('/', "~1"),
                Segment::Enum { variant } => variant.clone(),
                Segment::Unknown => continue,
            };
            at.push('/');
            at.push_str(&token);
        }
        (at, err.into_inner().to_string())
    })
}

/// One call to make.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct Call {
    connector: String,
    tool: String,
    input: Value,
    then: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    catch: Option<String>,
}

/// A wait for an event, a time, or both.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Wait {
    #[serde(skip_serializing_if = "Option::is_none")]
    event: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout_secs: Option<u64>,
    then: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    catch: Option<String>,
}

/// What a step does next, on either path.
#[derive(Debug, Clone, PartialEq, Default)]
struct Plan {
    calls: Vec<Call>,
    wait: Option<Box<Wait>>,
    state: Value,
    done: Option<Value>,
    summary: Option<String>,
}

impl Plan {
    fn wait(&mut self, event: Option<&str>, timeout_secs: Option<u64>, then: &str) {
        self.wait = Some(Box::new(Wait {
            event: event.map(str::to_owned),
            timeout_secs,
            then: then.to_owned(),
            catch: None,
        }));
    }

    fn timeout(&mut self, secs: u64) {
        if let Some(wait) = &mut self.wait {
            wait.timeout_secs = Some(secs);
        }
    }

    fn call(&mut self, connector: &str, tool: &str, input: Value, then: &str) {
        self.calls.push(Call {
            connector: connector.to_owned(),
            tool: tool.to_owned(),
            input,
            then: then.to_owned(),
            catch: None,
        });
    }

    fn catch(&mut self, step: &str) {
        if let Some(wait) = &mut self.wait {
            wait.catch = Some(step.to_owned());
        } else if let Some(call) = self.calls.last_mut() {
            call.catch = Some(step.to_owned());
        }
    }
}

/// The ok path: what to do next.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Next(Plan);

impl Next {
    /// Nothing yet: add calls, or leave it to end the branch with null.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Ends the branch with `value`.
    #[must_use]
    pub fn done(value: Value) -> Self {
        Self(Plan {
            done: Some(value),
            ..Plan::default()
        })
    }

    /// Calls `tool` of `connector` with `input`; the result goes to the
    /// step `then`, which the manifest must list in this step's `ok`.
    /// Several calls run in parallel.
    #[must_use]
    pub fn call(mut self, connector: &str, tool: &str, input: Value, then: &str) -> Self {
        self.0.call(connector, tool, input, then);
        self
    }

    /// Waits for the event `event` (sent to the run with the `sendEvent`
    /// tool or `POST /workflow-runs/{id}/events`); its payload goes to the
    /// step `then`, which the manifest must list in this step's `ok`. Bound
    /// the wait with [`timeout`](Self::timeout), and send the timeout to a
    /// step with [`catch`](Self::catch). Not with calls.
    #[must_use]
    pub fn wait(mut self, event: &str, then: &str) -> Self {
        self.0.wait(Some(event), None, then);
        self
    }

    /// Waits `secs` seconds (up to an hour, the longest a run lasts), then
    /// goes on to the step `then`, which gets null.
    #[must_use]
    pub fn sleep(mut self, secs: u64, then: &str) -> Self {
        self.0.wait(None, Some(secs), then);
        self
    }

    /// Gives up the [`wait`](Self::wait) after `secs` seconds: that is an
    /// error, for the step in [`catch`](Self::catch), or the run fails.
    #[must_use]
    pub fn timeout(mut self, secs: u64) -> Self {
        self.0.timeout(secs);
        self
    }

    /// Sends the failure of the last call, or the timeout of the wait, to
    /// the step `step` (listed in this step's `err`) instead of failing the
    /// run.
    #[must_use]
    pub fn catch(mut self, step: &str) -> Self {
        self.0.catch(step);
        self
    }

    /// Passes `state` on to the steps that follow.
    #[must_use]
    pub fn state(mut self, state: Value) -> Self {
        self.0.state = state;
        self
    }

    /// Says what the step did, in a line for people, such as `7 rows
    /// imported from Airtable to Google Sheets`: the host shows it with the
    /// step, and with the run until a later step says another. Only its
    /// first line is kept, cut to [`SUMMARY_MAX_CHARS`] characters.
    #[must_use]
    pub fn summary(mut self, summary: impl Into<String>) -> Self {
        self.0.summary = Some(summary.into());
        self
    }
}

/// The error path: why, and what to do about it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Failure {
    message: String,
    // Boxed: the error path stays small, so `?` stays cheap.
    plan: Box<Plan>,
}

impl Failure {
    /// A failure with a reason. With no calls it ends the run as failed.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            plan: Box::default(),
        }
    }

    /// Calls `tool` of `connector` with `input` to deal with the failure;
    /// the result goes to the step `then`, which the manifest must list in
    /// this step's `err`.
    #[must_use]
    pub fn call(mut self, connector: &str, tool: &str, input: Value, then: &str) -> Self {
        self.plan.call(connector, tool, input, then);
        self
    }

    /// As [`Next::wait`], with `then` in this step's `err`: back off for
    /// an event before dealing with the failure.
    #[must_use]
    pub fn wait(mut self, event: &str, then: &str) -> Self {
        self.plan.wait(Some(event), None, then);
        self
    }

    /// As [`Next::sleep`], with `then` in this step's `err`.
    #[must_use]
    pub fn sleep(mut self, secs: u64, then: &str) -> Self {
        self.plan.wait(None, Some(secs), then);
        self
    }

    /// As [`Next::timeout`].
    #[must_use]
    pub fn timeout(mut self, secs: u64) -> Self {
        self.plan.timeout(secs);
        self
    }

    /// As [`Next::catch`].
    #[must_use]
    pub fn catch(mut self, step: &str) -> Self {
        self.plan.catch(step);
        self
    }

    /// Passes `state` on to the steps that follow.
    #[must_use]
    pub fn state(mut self, state: Value) -> Self {
        self.plan.state = state;
        self
    }

    /// As [`Next::summary`], on the error path: why the step failed, in a
    /// line for people, such as `Airtable refused the API key; nothing was
    /// imported`. Without one the host shows the [`message`](Self::message).
    #[must_use]
    pub fn summary(mut self, summary: impl Into<String>) -> Self {
        self.plan.summary = Some(summary.into());
        self
    }

    /// The reason.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::new(message)
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        Self::new(message)
    }
}

impl From<serde_json::Error> for Failure {
    fn from(error: serde_json::Error) -> Self {
        Self::new(error.to_string())
    }
}

/// What a step function returns: `Ok` is the ok path, `Err` the error path.
pub type StepResult = Result<Next, Failure>;

/// A step function.
pub type StepFn = fn(Step) -> StepResult;

/// The answer the host reads, for `result`.
#[must_use]
pub fn answer(result: StepResult) -> Value {
    let (status, message, plan) = match result {
        Ok(Next(plan)) => ("ok", None, plan),
        Err(Failure { message, plan }) => ("err", Some(message), *plan),
    };
    let mut out = Map::new();
    out.insert("status".into(), json!(status));
    out.insert("state".into(), plan.state);
    out.insert("calls".into(), json!(plan.calls));
    if let Some(wait) = plan.wait {
        out.insert("wait".into(), json!(wait));
    }
    if let Some(done) = plan.done {
        out.insert("done".into(), done);
    }
    if let Some(message) = message {
        out.insert("message".into(), json!(message));
    }
    if let Some(summary) = plan.summary.as_deref().and_then(summary_line) {
        out.insert("summary".into(), json!(summary));
    }
    Value::Object(out)
}

/// Runs the step the host's request names, one of `steps`, and answers as
/// the host reads it. Use it as the whole of `call_tool`.
///
/// # Errors
///
/// [`ConnectorError::NotFound`] for a step not in `steps`, and
/// [`ConnectorError::InvalidInput`] for a body that is not a [`Step`].
pub fn route(
    request: &ToolRequest,
    steps: &[(&str, StepFn)],
) -> Result<ToolResponse, ConnectorError> {
    let Some((_, run)) = steps.iter().find(|(name, _)| *name == request.tool) else {
        return Err(ConnectorError::NotFound(format!(
            "no step {}",
            request.tool
        )));
    };
    let step: Step = request.json()?;
    ToolResponse::structured(&answer(run(step)))
}

#[cfg(test)]
#[path = "workflow_tests.rs"]
mod tests;
