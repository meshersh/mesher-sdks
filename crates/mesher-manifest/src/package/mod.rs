// Copyright 2026 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! An importable workflow: its package, `workflow.json`, and the index of a
//! repository that publishes some, `mesher-workflows.json`.
//!
//! The component's `manifest.json` says *what* a workflow does. The package
//! sits next to it and says what an import has to set up around it: the
//! connectors it calls (or a choice between some), the intakes and events
//! that start it, its schedules, an example of its settings and examples of
//! its input. mesher, the workflows catalog builder and a workflows
//! repository's CI share these checks:
//!
//! - [`validate_package`] runs every rule on a package. The rules that need
//!   only the package's own files run here: the files come through
//!   [`PackageFiles`], and JSON Schema work through the
//!   [`SchemaValidator`]. The rules that need the catalogs (is that
//!   connector in that repository, does that intake write that event) go
//!   through the caller's [`WorkflowCatalog`]; [`NoCatalog`] skips them.
//! - [`validate_index`] runs the index's rules.
//!
//! Every broken rule is a [`PackageViolation`] with its own
//! [`PackageRule`] code, such as `package-uses`.
//!
//! This module needs the crate's `package` feature, which brings in a time
//! zone database for the schedules.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use serde_path_to_error::Segment;

use crate::icon::check_icon;
use crate::taxonomy::{Classification, InvalidClassification};
use crate::violation::pointer;
use crate::workflow::WorkflowSpec;
use crate::{ConnectorId, Manifest, SchemaValidator};

mod cron;

pub use cron::{check_cron, check_time_zone};

/// The `$schema` of a package.
pub const PACKAGE_SCHEMA_URL: &str = "https://mesher.sh/schemas/mesher-workflow/v1.json";

/// The `$schema` of an index.
pub const INDEX_SCHEMA_URL: &str = "https://mesher.sh/schemas/mesher-workflows/v1.json";

/// The file name of a package.
pub const PACKAGE_FILE: &str = "workflow.json";

/// The file name of an index, at the root of its repository.
pub const INDEX_FILE: &str = "mesher-workflows.json";

/// The connectors every mesher has: a workflow may call them without
/// listing them in its package.
pub const BUILT_IN_CONNECTORS: [&str; 8] = [
    "cron",
    "workflows",
    "time",
    "math",
    "hash",
    "strings",
    "slices",
    "manage",
];

/// The most connectors (and choices) a package lists.
pub const MAX_CONNECTORS: usize = 32;

/// The fewest options of a choice.
pub const MIN_CHOICE_OPTIONS: usize = 2;

/// The most options of a choice.
pub const MAX_CHOICE_OPTIONS: usize = 8;

/// The most triggers a package lists.
pub const MAX_TRIGGERS: usize = 8;

/// The most events of one trigger.
pub const MAX_TRIGGER_EVENTS: usize = 8;

/// The most schedules a package lists.
pub const MAX_SCHEDULES: usize = 8;

/// The most examples a package lists.
pub const MAX_EXAMPLES: usize = 8;

/// The most workflows an index lists.
pub const MAX_INDEX_WORKFLOWS: usize = 256;

/// The most bytes of a package's README.
pub const README_MAX_BYTES: usize = 64 * 1024;

/// The most bytes of one example's input file.
pub const EXAMPLE_MAX_BYTES: usize = 256 * 1024;

/// The most bytes of a path in a package or an index.
pub const PATH_MAX_LEN: usize = 255;

/// The most characters of a title (the package's, a schedule's, an
/// example's).
pub const TITLE_MAX_CHARS: usize = 128;

/// The most characters of a package's summary.
pub const SUMMARY_MAX_CHARS: usize = 512;

/// The most characters of a connector's `why`.
pub const WHY_MAX_CHARS: usize = 256;

/// The most characters of a choice's name.
pub const CHOICE_NAME_MAX_LEN: usize = 64;

/// A package, `workflow.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowPackage {
    /// [`PACKAGE_SCHEMA_URL`], for editors.
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// Always 1.
    pub manifest_version: u32,
    /// The workflow's name: its manifest's `name`. Releases are tagged
    /// [`release_tag`] and carry `<name>.wasm` and `<name>.wasm.sha256`.
    pub name: String,
    /// The path of the component's `manifest.json`.
    pub manifest: String,
    /// What a catalog card shows: 1 to [`TITLE_MAX_CHARS`] characters.
    pub title: String,
    /// What the workflow does for the developer: 1 to
    /// [`SUMMARY_MAX_CHARS`] characters.
    pub summary: String,
    /// The path of its README: markdown of at most [`README_MAX_BYTES`].
    pub readme: String,
    /// The path of its icon: a safe SVG (`.svg`) or PNG (`.png`).
    pub icon: String,
    /// Its group, as a manifest's.
    pub group: String,
    /// Its category, one of the group's.
    pub category: String,
    /// The connectors its steps call, or choices between some; at most
    /// [`MAX_CONNECTORS`].
    #[serde(default)]
    pub connectors: Vec<PackageConnector>,
    /// The intakes whose events start it; at most [`MAX_TRIGGERS`].
    #[serde(default)]
    pub triggers: Vec<PackageTrigger>,
    /// The schedules that start it; at most [`MAX_SCHEDULES`].
    #[serde(default)]
    pub schedules: Vec<PackageSchedule>,
    /// Settings that fit the manifest's `workflow.settings`, which the
    /// import offers to start from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_example: Option<Value>,
    /// Inputs to try it with; at most [`MAX_EXAMPLES`].
    #[serde(default)]
    pub examples: Vec<PackageExample>,
}

/// An entry of a package's `connectors`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum PackageConnector {
    /// One connector the workflow calls.
    Connector(ConnectorRef),
    /// A choice between connectors: the import installs the one picked.
    Choice(ConnectorChoice),
}

impl<'de> Deserialize<'de> for PackageConnector {
    /// An object with `choice` is a [`ConnectorChoice`], any other a
    /// [`ConnectorRef`].
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(input)?;
        let entry = if value.get("choice").is_some() {
            serde_json::from_value(value).map(Self::Choice)
        } else {
            serde_json::from_value(value).map(Self::Connector)
        };
        entry.map_err(serde::de::Error::custom)
    }
}

/// A connector a workflow calls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectorRef {
    /// Its name, as the workflow calls it.
    pub name: String,
    /// The repository that publishes it, `owner/name`.
    pub repo: String,
    /// What the workflow uses it for: 1 to [`WHY_MAX_CHARS`] characters.
    pub why: String,
    /// The workflow works without it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
}

/// A choice between connectors that do the same job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectorChoice {
    /// The choice's name, which an import's `choices` keys on, such as
    /// `llm`.
    pub choice: String,
    /// The JSON pointer in the settings that the picked option's `name`
    /// goes to, such as `/llm/provider`.
    pub setting: String,
    /// What the workflow uses it for: 1 to [`WHY_MAX_CHARS`] characters.
    pub why: String,
    /// The connectors to pick from: [`MIN_CHOICE_OPTIONS`] to
    /// [`MAX_CHOICE_OPTIONS`].
    pub options: Vec<ChoiceOption>,
}

/// A connector a choice offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChoiceOption {
    /// Its name, as the workflow calls it.
    pub name: String,
    /// The repository that publishes it, `owner/name`.
    pub repo: String,
}

/// An intake whose events start the workflow.
///
/// A package names the intake in `intake`, or in `hook`, the key's older
/// name; a trigger with both is refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", try_from = "TriggerJson")]
pub struct PackageTrigger {
    /// The intake's name. Read from `intake` or `hook`, and still written
    /// as `hook`: a mesher server from before `intake` refuses a key it
    /// does not know.
    // To write `intake` once no such server is left: rename = "intake"
    // here. Reading goes through TriggerJson and does not change.
    pub hook: String,
    /// The repository that publishes it, `owner/name`.
    pub repo: String,
    /// The events that start a run: 1 to [`MAX_TRIGGER_EVENTS`], each one
    /// the intake's `intake.json` (or `hook.json`) declares.
    pub events: Vec<String>,
    /// The import may leave it out.
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
}

/// [`PackageTrigger`] as a package has it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TriggerJson {
    #[serde(default, deserialize_with = "present")]
    intake: Option<String>,
    #[serde(default, deserialize_with = "present")]
    hook: Option<String>,
    repo: String,
    events: Vec<String>,
    #[serde(default)]
    optional: bool,
}

/// A key that is there holds a `T`: `null` is not the same as leaving it out.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    input: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(input).map(Some)
}

impl TryFrom<TriggerJson> for PackageTrigger {
    type Error = &'static str;

    fn try_from(raw: TriggerJson) -> Result<Self, Self::Error> {
        let hook = match (raw.intake, raw.hook) {
            (Some(name), None) | (None, Some(name)) => name,
            (Some(_), Some(_)) => {
                return Err("a trigger names its intake in `intake` or in `hook`, not in both");
            }
            (None, None) => return Err("missing field `intake`"),
        };
        Ok(Self {
            hook,
            repo: raw.repo,
            events: raw.events,
            optional: raw.optional,
        })
    }
}

/// A schedule that starts the workflow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageSchedule {
    /// What it is for: 1 to [`TITLE_MAX_CHARS`] characters.
    pub title: String,
    /// When: a cron expression ([`check_cron`]).
    pub schedule: String,
    /// The IANA time zone it runs in, UTC when left out; the import lets
    /// the user change it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
    /// The run's input, which fits the manifest's `workflow.input`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    /// The import may leave it off.
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
}

/// An input to try the workflow with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageExample {
    /// What it shows: 1 to [`TITLE_MAX_CHARS`] characters.
    pub title: String,
    /// The path of a JSON file holding a `startRun` input that fits the
    /// manifest's `workflow.input`.
    pub input: String,
}

/// The index of a repository's workflows, `mesher-workflows.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowsIndex {
    /// [`INDEX_SCHEMA_URL`], for editors.
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// Always 1.
    pub manifest_version: u32,
    /// Its packages: 1 to [`MAX_INDEX_WORKFLOWS`].
    pub workflows: Vec<IndexEntry>,
}

/// A workflow an index lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IndexEntry {
    /// The path of its `workflow.json`, from the repository's root.
    pub package: String,
}

// serde hands the field by reference.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// The tag of the release of the workflow `name` at `version`, the version
/// of its manifest: `<name>-v<version>`.
#[must_use]
pub fn release_tag(name: &str, version: &str) -> String {
    format!("{name}-v{version}")
}

/// The rule a package or an index broke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackageRule {
    /// The package is not JSON of the package's shape, or its
    /// `manifestVersion` is not 1.
    Shape,
    /// A path is not relative, holds an empty, `.` or `..` segment or a
    /// backslash, or is longer than [`PATH_MAX_LEN`].
    Path,
    /// A file the package names is not there.
    File,
    /// The linked manifest is not JSON, breaks a manifest rule, or is not a
    /// workflow.
    Manifest,
    /// `name` is not a connector id, or not the manifest's `name`.
    Name,
    /// A title, summary or `why` is blank or too long.
    Text,
    /// `group` and `category` are not a group and one of its categories.
    Classification,
    /// The README is over [`README_MAX_BYTES`] or not UTF-8.
    Readme,
    /// The icon is not a safe SVG or PNG.
    Icon,
    /// More than [`MAX_CONNECTORS`] connectors.
    Connectors,
    /// A connector's name is not a connector id, or a connector is listed
    /// twice.
    Connector,
    /// A `repo` is not `owner/name`.
    Repo,
    /// A choice's name is not lowercase letters, digits, `-` and `_`, or two
    /// choices share one.
    Choice,
    /// A choice has fewer than [`MIN_CHOICE_OPTIONS`] or more than
    /// [`MAX_CHOICE_OPTIONS`] options.
    ChoiceOptions,
    /// A choice's `setting` is not a JSON pointer, two choices share one,
    /// or the settings example has a value there that is not an option.
    ChoiceSetting,
    /// The manifest's `workflow.uses` names a connector that is neither
    /// listed (directly or as an option) nor built in.
    Uses,
    /// More than [`MAX_TRIGGERS`] triggers.
    Triggers,
    /// A trigger's intake is not an intake name, or two triggers name the
    /// same intake of the same repository.
    Trigger,
    /// A trigger has no events, more than [`MAX_TRIGGER_EVENTS`], or one
    /// twice.
    TriggerEvents,
    /// More than [`MAX_SCHEDULES`] schedules.
    Schedules,
    /// A schedule is not a cron expression.
    Cron,
    /// A schedule's time zone is not an IANA time zone.
    TimeZone,
    /// A schedule's input does not fit the manifest's `workflow.input`.
    ScheduleInput,
    /// The settings example does not fit `workflow.settings`, or is there
    /// without one.
    SettingsExample,
    /// More than [`MAX_EXAMPLES`] examples.
    Examples,
    /// An example's input is not JSON, over [`EXAMPLE_MAX_BYTES`], or does
    /// not fit the manifest's `workflow.input`.
    ExampleInput,
    /// The catalog does not list a connector in the repository named.
    UnknownConnector,
    /// The catalog does not list an intake in the repository named.
    UnknownHook,
    /// A trigger's event is not one its intake declares.
    HookEvent,
    /// The index is not JSON of the index's shape, or its `manifestVersion`
    /// is not 1.
    IndexShape,
    /// A package path of the index breaks the path rules or does not end
    /// in [`PACKAGE_FILE`].
    IndexPath,
    /// The index lists a package twice.
    IndexDuplicate,
    /// The index lists no workflows, or more than [`MAX_INDEX_WORKFLOWS`].
    IndexWorkflows,
}

impl PackageRule {
    /// The rule's code, such as `package-uses`.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Shape => "package-shape",
            Self::Path => "package-path",
            Self::File => "package-file",
            Self::Manifest => "package-manifest",
            Self::Name => "package-name",
            Self::Text => "package-text",
            Self::Classification => "package-classification",
            Self::Readme => "package-readme",
            Self::Icon => "package-icon",
            Self::Connectors => "package-connectors",
            Self::Connector => "package-connector",
            Self::Repo => "package-repo",
            Self::Choice => "package-choice",
            Self::ChoiceOptions => "package-choice-options",
            Self::ChoiceSetting => "package-choice-setting",
            Self::Uses => "package-uses",
            Self::Triggers => "package-triggers",
            Self::Trigger => "package-trigger",
            Self::TriggerEvents => "package-trigger-events",
            Self::Schedules => "package-schedules",
            Self::Cron => "package-cron",
            Self::TimeZone => "package-time-zone",
            Self::ScheduleInput => "package-schedule-input",
            Self::SettingsExample => "package-settings-example",
            Self::Examples => "package-examples",
            Self::ExampleInput => "package-example-input",
            Self::UnknownConnector => "package-unknown-connector",
            Self::UnknownHook => "package-unknown-hook",
            Self::HookEvent => "package-hook-event",
            Self::IndexShape => "index-shape",
            Self::IndexPath => "index-path",
            Self::IndexDuplicate => "index-duplicate",
            Self::IndexWorkflows => "index-workflows",
        }
    }
}

impl fmt::Display for PackageRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// One way a package or an index is invalid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageViolation {
    /// JSON Pointer (RFC 6901) into the package or index; empty for its
    /// root.
    pub path: String,
    /// The rule that was broken.
    pub rule: PackageRule,
    /// What is wrong, for a human.
    pub message: String,
}

impl fmt::Display for PackageViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = if self.path.is_empty() {
            "/"
        } else {
            &self.path
        };
        write!(f, "{path}: {} [{}]", self.message, self.rule)
    }
}

/// The files of a package, by path relative to its `workflow.json`. Paths
/// are checked first: never absolute, never `..`.
pub trait PackageFiles {
    /// The file at `path`; `None` when there is none.
    fn read(&self, path: &str) -> Option<Vec<u8>>;
}

impl<F: Fn(&str) -> Option<Vec<u8>>> PackageFiles for F {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self(path)
    }
}

/// What a catalog says about a connector or an intake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listing<T> {
    /// It is listed, with what the catalog knows of it.
    Listed(T),
    /// The catalog covers that repository and does not list it.
    NotListed,
    /// The catalog cannot say: the check is skipped.
    Unknown,
}

/// The checks that need the catalogs, which the caller brings: mesher
/// asks its connector and intakes catalogs, the catalog builder the ones it
/// built in the same run.
pub trait WorkflowCatalog {
    /// Whether the repository `repo` publishes the connector `name` (a
    /// component or a remote server).
    fn connector(&self, repo: &str, name: &str) -> Listing<()>;

    /// The events the intake `hook` of the repository `repo` declares in its
    /// `intake.json` (or `hook.json`).
    fn hook_events(&self, repo: &str, hook: &str) -> Listing<Vec<String>>;
}

/// A catalog that knows nothing: [`validate_package`] runs only the
/// checks that need the package alone.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoCatalog;

impl WorkflowCatalog for NoCatalog {
    fn connector(&self, _: &str, _: &str) -> Listing<()> {
        Listing::Unknown
    }

    fn hook_events(&self, _: &str, _: &str) -> Listing<Vec<String>> {
        Listing::Unknown
    }
}

impl WorkflowPackage {
    /// The package in `raw`, with nothing checked but its shape.
    ///
    /// # Errors
    ///
    /// A [`PackageRule::Shape`] violation at the value that does not fit.
    pub fn from_json(raw: &Value) -> Result<Self, PackageViolation> {
        parse(raw, PackageRule::Shape)
    }

    /// The names of every connector the package lists, directly or as a
    /// choice's option.
    #[must_use]
    pub fn connector_names(&self) -> BTreeSet<&str> {
        let mut names = BTreeSet::new();
        for entry in &self.connectors {
            match entry {
                PackageConnector::Connector(connector) => {
                    names.insert(connector.name.as_str());
                }
                PackageConnector::Choice(choice) => {
                    names.extend(choice.options.iter().map(|option| option.name.as_str()));
                }
            }
        }
        names
    }
}

impl WorkflowsIndex {
    /// The index in `raw`, with nothing checked but its shape.
    ///
    /// # Errors
    ///
    /// A [`PackageRule::IndexShape`] violation at the value that does not
    /// fit.
    pub fn from_json(raw: &Value) -> Result<Self, PackageViolation> {
        parse(raw, PackageRule::IndexShape)
    }
}

/// `raw` as a `T`, or a `rule` violation at the part that does not fit.
fn parse<T: for<'de> Deserialize<'de>>(
    raw: &Value,
    rule: PackageRule,
) -> Result<T, PackageViolation> {
    serde_path_to_error::deserialize(raw).map_err(|err| {
        let path = err
            .path()
            .iter()
            .fold(String::new(), |path, segment| match segment {
                Segment::Seq { index } => pointer(&path, index),
                Segment::Map { key } => pointer(&path, key),
                Segment::Enum { variant } => pointer(&path, variant),
                // A key that is not text has no pointer.
                Segment::Unknown => path,
            });
        PackageViolation {
            path,
            rule,
            message: err.into_inner().to_string(),
        }
    })
}

/// Runs every rule of the index `raw` and returns all violations found.
#[must_use]
pub fn validate_index(raw: &Value) -> Vec<PackageViolation> {
    let index = match WorkflowsIndex::from_json(raw) {
        Ok(index) => index,
        Err(violation) => return vec![violation],
    };
    let mut found = Found::default();
    if index.manifest_version != 1 {
        found.push(
            "/manifestVersion",
            PackageRule::IndexShape,
            "manifestVersion is 1",
        );
    }
    let count = index.workflows.len();
    if count == 0 || count > MAX_INDEX_WORKFLOWS {
        found.push(
            "/workflows",
            PackageRule::IndexWorkflows,
            format!("an index lists 1 to {MAX_INDEX_WORKFLOWS} workflows, not {count}"),
        );
    }
    let mut seen = BTreeSet::new();
    for (index, entry) in index.workflows.iter().enumerate() {
        let at = format!("/workflows/{index}/package");
        if let Err(why) = check_path(&entry.package) {
            found.push(&at, PackageRule::IndexPath, why);
        } else if entry.package != PACKAGE_FILE
            && !entry.package.ends_with(&format!("/{PACKAGE_FILE}"))
        {
            found.push(
                &at,
                PackageRule::IndexPath,
                format!("{:?} is not a {PACKAGE_FILE}", entry.package),
            );
        }
        if !seen.insert(entry.package.as_str()) {
            found.push(
                &at,
                PackageRule::IndexDuplicate,
                format!("{:?} is listed twice", entry.package),
            );
        }
    }
    found.0
}

/// Checks a path of a package or an index: `/`-separated and relative,
/// with no empty, `.` or `..` segment and no backslash, at most
/// [`PATH_MAX_LEN`] bytes.
///
/// # Errors
///
/// Says what is wrong.
pub fn check_path(path: &str) -> Result<(), String> {
    let relative = !path.is_empty()
        && path.len() <= PATH_MAX_LEN
        && !path.contains('\\')
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|segment| !matches!(segment, "" | "." | ".."));
    if relative {
        Ok(())
    } else {
        Err(format!(
            "{path:?} is not a relative path of at most {PATH_MAX_LEN} bytes with no empty, \
             `.` or `..` segment and no backslash"
        ))
    }
}

/// Checks a repository name: `owner/name`, as GitHub has them.
///
/// # Errors
///
/// Says what is wrong.
pub fn check_repo(repo: &str) -> Result<(), String> {
    let owner_ok = |owner: &str| {
        (1..=39).contains(&owner.len())
            && owner
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            && !owner.starts_with('-')
    };
    let name_ok = |name: &str| {
        (1..=100).contains(&name.len())
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
            && !matches!(name, "." | "..")
    };
    match repo.split_once('/') {
        Some((owner, name)) if owner_ok(owner) && name_ok(name) => Ok(()),
        _ => Err(format!("{repo:?} is not a repository, owner/name")),
    }
}

/// Whether `text` is a JSON pointer (RFC 6901): empty, or `/` tokens in
/// which `~` is only `~0` or `~1`.
#[must_use]
pub fn is_json_pointer(text: &str) -> bool {
    (text.is_empty() || text.starts_with('/'))
        && text
            .split('~')
            .skip(1)
            .all(|rest| rest.starts_with('0') || rest.starts_with('1'))
}

#[derive(Default)]
struct Found(Vec<PackageViolation>);

impl Found {
    fn push(&mut self, path: &str, rule: PackageRule, message: impl Into<String>) {
        self.0.push(PackageViolation {
            path: path.to_owned(),
            rule,
            message: message.into(),
        });
    }

    fn text(&mut self, path: &str, text: &str, max: usize) {
        let chars = text.chars().count();
        if text.trim().is_empty() || chars > max {
            self.push(
                path,
                PackageRule::Text,
                format!("1 to {max} characters, not blank; this is {chars}"),
            );
        }
    }

    fn repo(&mut self, path: &str, repo: &str) {
        if let Err(why) = check_repo(repo) {
            self.push(path, PackageRule::Repo, why);
        }
    }
}

/// The checks that read the package's files.
struct Package<'a> {
    files: &'a dyn PackageFiles,
    schemas: &'a dyn SchemaValidator,
    found: Found,
}

impl Package<'_> {
    fn push(&mut self, path: &str, rule: PackageRule, message: impl Into<String>) {
        self.found.push(path, rule, message);
    }

    /// The file at `path`, the value at `at`: `None`, and a violation,
    /// when the path is bad or there is no such file.
    fn read(&mut self, at: &str, path: &str) -> Option<Vec<u8>> {
        if let Err(why) = check_path(path) {
            self.push(at, PackageRule::Path, why);
            return None;
        }
        let bytes = self.files.read(path);
        if bytes.is_none() {
            self.push(at, PackageRule::File, format!("there is no file {path:?}"));
        }
        bytes
    }

    /// The linked manifest, when it is a valid workflow's.
    fn manifest(&mut self, path: &str) -> Option<Manifest> {
        let bytes = self.read("/manifest", path)?;
        let raw: Value = match serde_json::from_slice(&bytes) {
            Ok(raw) => raw,
            Err(err) => {
                self.push(
                    "/manifest",
                    PackageRule::Manifest,
                    format!("{path} is not JSON: {err}"),
                );
                return None;
            }
        };
        let manifest = match Manifest::from_json(&raw, self.schemas) {
            Ok(manifest) => manifest,
            Err(violations) => {
                for violation in violations.into_vec() {
                    self.push(
                        "/manifest",
                        PackageRule::Manifest,
                        format!("{path}: {violation}"),
                    );
                }
                return None;
            }
        };
        if manifest.workflow.is_none() {
            self.push(
                "/manifest",
                PackageRule::Manifest,
                format!("{path} is not a workflow's: it has no workflow block"),
            );
            return None;
        }
        Some(manifest)
    }

    fn readme(&mut self, path: &str) {
        let Some(bytes) = self.read("/readme", path) else {
            return;
        };
        if bytes.len() > README_MAX_BYTES {
            self.push(
                "/readme",
                PackageRule::Readme,
                format!(
                    "{path} has {} bytes, over the limit of {README_MAX_BYTES}",
                    bytes.len()
                ),
            );
        } else if std::str::from_utf8(&bytes).is_err() {
            self.push(
                "/readme",
                PackageRule::Readme,
                format!("{path} is not UTF-8 text"),
            );
        }
    }

    fn icon(&mut self, path: &str) {
        let extension = path
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase());
        let mime_type = match extension.as_deref() {
            Some("svg") => "image/svg+xml",
            Some("png") => "image/png",
            _ => {
                return self.push(
                    "/icon",
                    PackageRule::Icon,
                    format!("{path:?} is neither an .svg nor a .png"),
                );
            }
        };
        let Some(bytes) = self.read("/icon", path) else {
            return;
        };
        if let Err(err) = check_icon(mime_type, &bytes) {
            self.push("/icon", PackageRule::Icon, format!("{path}: {err}"));
        }
    }

    /// Checks `instance` against `schema`, with each error under `at`.
    fn fits(&mut self, at: &str, rule: PackageRule, schema: &Value, instance: &Value) {
        for error in self.schemas.validate_instance(schema, instance) {
            self.push(&format!("{at}{}", error.path), rule, error.message);
        }
    }

    fn examples(&mut self, package: &WorkflowPackage, input: Option<&Value>) {
        if package.examples.len() > MAX_EXAMPLES {
            self.push(
                "/examples",
                PackageRule::Examples,
                format!(
                    "a package has at most {MAX_EXAMPLES} examples, not {}",
                    package.examples.len()
                ),
            );
        }
        for (index, example) in package.examples.iter().enumerate() {
            let at = format!("/examples/{index}");
            self.found
                .text(&format!("{at}/title"), &example.title, TITLE_MAX_CHARS);
            let at = format!("{at}/input");
            let Some(bytes) = self.read(&at, &example.input) else {
                continue;
            };
            if bytes.len() > EXAMPLE_MAX_BYTES {
                self.push(
                    &at,
                    PackageRule::ExampleInput,
                    format!(
                        "{} has {} bytes, over the limit of {EXAMPLE_MAX_BYTES}",
                        example.input,
                        bytes.len()
                    ),
                );
                continue;
            }
            match serde_json::from_slice::<Value>(&bytes) {
                Ok(value) => {
                    if let Some(schema) = input {
                        self.fits(&at, PackageRule::ExampleInput, schema, &value);
                    }
                }
                Err(err) => self.push(
                    &at,
                    PackageRule::ExampleInput,
                    format!("{} is not JSON: {err}", example.input),
                ),
            }
        }
    }
}

/// Runs every rule of a package and returns all violations found.
///
/// `raw` is the package, `workflow.json`. `files` reads the files it names
/// (its manifest, README, icon and examples), by path relative to it.
/// `schemas` checks the linked manifest, as [`validate`](crate::validate)
/// does, and the settings example and inputs against the manifest's
/// schemas. `catalog` answers what the catalogs know; [`NoCatalog`] skips
/// those checks.
#[must_use]
pub fn validate_package(
    raw: &Value,
    files: &dyn PackageFiles,
    schemas: &dyn SchemaValidator,
    catalog: &dyn WorkflowCatalog,
) -> Vec<PackageViolation> {
    let package = match WorkflowPackage::from_json(raw) {
        Ok(package) => package,
        Err(violation) => return vec![violation],
    };
    let mut check = Package {
        files,
        schemas,
        found: Found::default(),
    };
    if package.manifest_version != 1 {
        check.push(
            "/manifestVersion",
            PackageRule::Shape,
            "manifestVersion is 1",
        );
    }
    check.found.text("/title", &package.title, TITLE_MAX_CHARS);
    check
        .found
        .text("/summary", &package.summary, SUMMARY_MAX_CHARS);
    if let Err(err) = Classification::parse(&package.group, &package.category) {
        let path = if matches!(err, InvalidClassification::Group(_)) {
            "/group"
        } else {
            "/category"
        };
        check.push(path, PackageRule::Classification, err.to_string());
    }
    if let Err(err) = ConnectorId::parse(package.name.as_str()) {
        check.push("/name", PackageRule::Name, err.to_string());
    }
    let manifest = check.manifest(&package.manifest);
    if let Some(manifest) = &manifest
        && manifest.name.as_str() != package.name
    {
        check.push(
            "/name",
            PackageRule::Name,
            format!(
                "{:?} is not the manifest's name, {:?}",
                package.name,
                manifest.name.as_str()
            ),
        );
    }
    check.readme(&package.readme);
    check.icon(&package.icon);
    let workflow = manifest.and_then(|manifest| manifest.workflow);
    let input = workflow.as_ref().and_then(|w| w.input.as_ref());

    connectors(&mut check.found, &package, catalog);
    if let Some(workflow) = &workflow {
        let listed = package.connector_names();
        for (index, used) in workflow.uses.iter().enumerate() {
            let name = used.as_str();
            if !listed.contains(name) && !BUILT_IN_CONNECTORS.contains(&name) {
                check.push(
                    "/connectors",
                    PackageRule::Uses,
                    format!(
                        "the manifest's workflow.uses/{index} is {name}, which is neither \
                         listed here (directly or as an option) nor built in ({})",
                        BUILT_IN_CONNECTORS.join(", ")
                    ),
                );
            }
        }
    }
    triggers(&mut check.found, raw, &package, catalog);
    schedules(&mut check, &package, input);
    settings_example(&mut check, &package, workflow.as_ref());
    check.examples(&package, input);
    check.found.0
}

/// The `connectors` rules, catalog ones included.
fn connectors(found: &mut Found, package: &WorkflowPackage, catalog: &dyn WorkflowCatalog) {
    if package.connectors.len() > MAX_CONNECTORS {
        found.push(
            "/connectors",
            PackageRule::Connectors,
            format!(
                "a package lists at most {MAX_CONNECTORS} connectors, not {}",
                package.connectors.len()
            ),
        );
    }
    let mut names = BTreeSet::new();
    let mut choices = BTreeSet::new();
    let mut settings = BTreeSet::new();
    let mut connector = |found: &mut Found, at: &str, name: &str, repo: &str| {
        if let Err(err) = ConnectorId::parse(name) {
            found.push(
                &pointer(at, "name"),
                PackageRule::Connector,
                err.to_string(),
            );
        }
        if !names.insert(name.to_owned()) {
            found.push(
                &pointer(at, "name"),
                PackageRule::Connector,
                format!("{name} is listed twice"),
            );
        }
        found.repo(&pointer(at, "repo"), repo);
        if catalog.connector(repo, name) == Listing::NotListed {
            found.push(
                at,
                PackageRule::UnknownConnector,
                format!("{repo} publishes no connector {name}"),
            );
        }
    };
    for (index, entry) in package.connectors.iter().enumerate() {
        let at = format!("/connectors/{index}");
        match entry {
            PackageConnector::Connector(entry) => {
                found.text(&pointer(&at, "why"), &entry.why, WHY_MAX_CHARS);
                connector(found, &at, &entry.name, &entry.repo);
            }
            PackageConnector::Choice(choice) => {
                found.text(&pointer(&at, "why"), &choice.why, WHY_MAX_CHARS);
                if !is_choice_name(&choice.choice) {
                    found.push(
                        &pointer(&at, "choice"),
                        PackageRule::Choice,
                        format!(
                            "{:?} is not a choice name: lowercase letters, digits, `-` and \
                             `_`, starting with a letter, at most {CHOICE_NAME_MAX_LEN}",
                            choice.choice
                        ),
                    );
                }
                if !choices.insert(choice.choice.as_str()) {
                    found.push(
                        &pointer(&at, "choice"),
                        PackageRule::Choice,
                        format!("two choices are called {}", choice.choice),
                    );
                }
                if choice.setting.is_empty() || !is_json_pointer(&choice.setting) {
                    found.push(
                        &pointer(&at, "setting"),
                        PackageRule::ChoiceSetting,
                        format!(
                            "{:?} is not a JSON pointer into the settings, such as /llm/provider",
                            choice.setting
                        ),
                    );
                } else if !settings.insert(choice.setting.as_str()) {
                    found.push(
                        &pointer(&at, "setting"),
                        PackageRule::ChoiceSetting,
                        format!("two choices set {}", choice.setting),
                    );
                }
                let count = choice.options.len();
                if !(MIN_CHOICE_OPTIONS..=MAX_CHOICE_OPTIONS).contains(&count) {
                    found.push(
                        &pointer(&at, "options"),
                        PackageRule::ChoiceOptions,
                        format!(
                            "a choice has {MIN_CHOICE_OPTIONS} to {MAX_CHOICE_OPTIONS} options, \
                             not {count}"
                        ),
                    );
                }
                for (n, option) in choice.options.iter().enumerate() {
                    let at = format!("{at}/options/{n}");
                    connector(found, &at, &option.name, &option.repo);
                }
            }
        }
    }
}

/// Whether `name` is a choice's name: a lowercase letter, then lowercase
/// letters, digits, `-` and `_`, at most [`CHOICE_NAME_MAX_LEN`].
fn is_choice_name(name: &str) -> bool {
    name.len() <= CHOICE_NAME_MAX_LEN
        && name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
}

/// Whether `name` is an intake's or an event's name:
/// `^[a-z][a-z0-9._-]{0,63}$` (an intake's has no `.`).
fn is_intake_name(name: &str, dots: bool) -> bool {
    name.len() <= 64
        && name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && name.chars().all(|c| {
            c.is_ascii_lowercase()
                || c.is_ascii_digit()
                || matches!(c, '-' | '_')
                || (dots && c == '.')
        })
}

/// The repository `repo` by the name comparisons use: mesher's intakes are
/// at `meshersh/mesher-intakes`, and were at `meshersh/mesher-hooks`.
fn same_repo(repo: &str) -> &str {
    if repo == "meshersh/mesher-hooks" {
        "meshersh/mesher-intakes"
    } else {
        repo
    }
}

/// The `triggers` rules, catalog ones included, of `package`, read from
/// `raw`.
fn triggers(
    found: &mut Found,
    raw: &Value,
    package: &WorkflowPackage,
    catalog: &dyn WorkflowCatalog,
) {
    if package.triggers.len() > MAX_TRIGGERS {
        found.push(
            "/triggers",
            PackageRule::Triggers,
            format!(
                "a package lists at most {MAX_TRIGGERS} triggers, not {}",
                package.triggers.len()
            ),
        );
    }
    let mut intakes = BTreeSet::new();
    for (index, trigger) in package.triggers.iter().enumerate() {
        let at = format!("/triggers/{index}");
        // The key the package itself uses.
        let intake_at = pointer(&at, "intake");
        let name_at = if raw.pointer(&intake_at).is_some() {
            intake_at
        } else {
            pointer(&at, "hook")
        };
        if !is_intake_name(&trigger.hook, false) {
            found.push(
                &name_at,
                PackageRule::Trigger,
                format!("{:?} is not an intake name", trigger.hook),
            );
        }
        if !intakes.insert((same_repo(&trigger.repo), trigger.hook.as_str())) {
            found.push(
                &name_at,
                PackageRule::Trigger,
                format!(
                    "{} of {} is a trigger twice: list its events once",
                    trigger.hook, trigger.repo
                ),
            );
        }
        found.repo(&pointer(&at, "repo"), &trigger.repo);
        let count = trigger.events.len();
        if !(1..=MAX_TRIGGER_EVENTS).contains(&count) {
            found.push(
                &pointer(&at, "events"),
                PackageRule::TriggerEvents,
                format!("a trigger has 1 to {MAX_TRIGGER_EVENTS} events, not {count}"),
            );
        }
        let mut events = BTreeSet::new();
        for (n, event) in trigger.events.iter().enumerate() {
            let event_at = format!("{at}/events/{n}");
            if !is_intake_name(event, true) {
                found.push(
                    &event_at,
                    PackageRule::TriggerEvents,
                    format!("{event:?} is not an event name"),
                );
            }
            if !events.insert(event.as_str()) {
                found.push(
                    &event_at,
                    PackageRule::TriggerEvents,
                    format!("{event} is listed twice"),
                );
            }
        }
        match catalog.hook_events(&trigger.repo, &trigger.hook) {
            Listing::NotListed => found.push(
                &at,
                PackageRule::UnknownHook,
                format!("{} publishes no intake {}", trigger.repo, trigger.hook),
            ),
            Listing::Listed(declared) => {
                for (n, event) in trigger.events.iter().enumerate() {
                    if !declared.contains(event) {
                        found.push(
                            &format!("{at}/events/{n}"),
                            PackageRule::HookEvent,
                            format!("the intake {} declares no event {event}", trigger.hook),
                        );
                    }
                }
            }
            Listing::Unknown => {}
        }
    }
}

/// The `schedules` rules.
fn schedules(check: &mut Package<'_>, package: &WorkflowPackage, input: Option<&Value>) {
    if package.schedules.len() > MAX_SCHEDULES {
        check.push(
            "/schedules",
            PackageRule::Schedules,
            format!(
                "a package lists at most {MAX_SCHEDULES} schedules, not {}",
                package.schedules.len()
            ),
        );
    }
    for (index, schedule) in package.schedules.iter().enumerate() {
        let at = format!("/schedules/{index}");
        check
            .found
            .text(&pointer(&at, "title"), &schedule.title, TITLE_MAX_CHARS);
        if let Err(why) = check_cron(&schedule.schedule) {
            check.push(&pointer(&at, "schedule"), PackageRule::Cron, why);
        }
        if let Some(zone) = &schedule.time_zone
            && let Err(why) = check_time_zone(zone)
        {
            check.push(&pointer(&at, "timeZone"), PackageRule::TimeZone, why);
        }
        if let (Some(value), Some(schema)) = (&schedule.input, input) {
            check.fits(
                &pointer(&at, "input"),
                PackageRule::ScheduleInput,
                schema,
                value,
            );
        }
    }
}

/// The settings example fits the settings schema, and names an option of
/// each choice it sets.
fn settings_example(
    check: &mut Package<'_>,
    package: &WorkflowPackage,
    workflow: Option<&WorkflowSpec>,
) {
    let Some(example) = &package.settings_example else {
        return;
    };
    // Without the manifest's workflow there is nothing to fit.
    match workflow.map(|workflow| workflow.settings.as_ref()) {
        Some(Some(schema)) => check.fits(
            "/settingsExample",
            PackageRule::SettingsExample,
            schema,
            example,
        ),
        Some(None) => check.push(
            "/settingsExample",
            PackageRule::SettingsExample,
            "the manifest declares no workflow.settings for it to fit",
        ),
        None => {}
    }
    let mut options: BTreeMap<&str, (usize, Vec<&str>)> = BTreeMap::new();
    for (index, entry) in package.connectors.iter().enumerate() {
        if let PackageConnector::Choice(choice) = entry
            && !choice.setting.is_empty()
            && is_json_pointer(&choice.setting)
        {
            options.entry(choice.setting.as_str()).or_insert((
                index,
                choice.options.iter().map(|o| o.name.as_str()).collect(),
            ));
        }
    }
    for (setting, (index, names)) in options {
        let Some(value) = example.pointer(setting) else {
            continue;
        };
        if !value.as_str().is_some_and(|name| names.contains(&name)) {
            check.push(
                &format!("/connectors/{index}/setting"),
                PackageRule::ChoiceSetting,
                format!(
                    "the settings example has {value} at {setting}, not one of the options ({})",
                    names.join(", ")
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests;
