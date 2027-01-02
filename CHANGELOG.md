# Changelog

The library crates share one version (see
[CONTRIBUTING.md](CONTRIBUTING.md#releasing)).

## Unreleased

- **mesher-manifest**: a setting of a workflow may say which tool lists its
  choices, in the `x-options` keyword of its schema (module `options`, rule
  `workflow-settings`). A mesher server from before it ignores the keyword.
  `is_json_pointer` no longer needs the `package` feature.

## 0.10.0

Inputs with choices. Only code that builds an `Input` field by field has to
change: it has a new public field, `choices`.

- **mesher-manifest**: an input may have an `enum`, the only values its text
  may have: `{ "name": "security", "type": "string", "enum": ["TLS",
  "STARTTLS"] }`. Forms offer them as choices (`Input::choices`, rule
  `input-enum`). A mesher server from before it refuses a manifest with one.

## 0.9.1

Hooks are now called intakes. Nothing built on 0.9.0 has to change.

- **mesher-intake-sdk**: a new crate, `mesher-hook-sdk` under its new name:
  the same types, functions and wasm interface (`ABI_VERSION` 1).
- **mesher-hook-sdk**: deprecated. It re-exports `mesher-intake-sdk`, so an
  existing hook compiles with no change.
- **mesher-manifest** (the `package` feature):
  - A trigger of a `workflow.json` names its intake in `intake`; `hook`, the
    older key, is still read, and a trigger with both is refused
    (`package-shape`). `PackageTrigger` keeps its field `hook` and is still
    written with the key `hook`, which released mesher servers read.
  - The messages say intake, and a violation points at the key the package
    uses. The rule codes stay, `package-unknown-hook` and
    `package-hook-event` included.
  - `meshersh/mesher-intakes` and `meshersh/mesher-hooks` are one repository
    where two triggers are compared.

## 0.9.0

The key-value store of a profile, for any connector.

- **mesher-sdk**: the module `kv`: `get`, `get_text`, `put` with an optional
  time to live, and `del`, on the store of the calling profile. Every
  connector of the profile that asks for it shares the keys.
- **mesher-manifest**:
  - **Breaking:** `Permissions::kv`, `"permissions": { "kv": true }`: the
    connector uses that store. It needs no acknowledgement at install. A
    manifest that asks for it needs a host built on this version: an older
    one refuses it.
  - Rule `remote-kv` (`Rule::RemoteKv`, a new variant): a remote connector
    cannot ask for it. A workflow cannot either (rule `workflow-shape`): it
    calls the built-in `kv` connector in a step.

## 0.8.0

HTTP Basic auth, built by the host.

- **mesher-manifest**:
  - **Breaking:** `AuthScheme::Basic { password, username_suffix }`, the
    `basic` scheme (RFC 7617). The host sends
    `Authorization: Basic base64(username ":" password)`. Without a fixed
    `password` the user gives a username and a password; with one (`"X"`, or
    `""` for an empty password) only the username, such as an API key.
    `usernameSuffix` (such as Zendesk's `/token`) is appended to the username
    the user gives. A manifest with a `basic` scheme needs a host built on
    this version: an older one refuses it.
  - Rule `auth-basic` (`Rule::AuthBasic`, a new variant): a fixed password
    is at most 64 printable ASCII characters (`BASIC_PASSWORD_MAX_LEN`), and
    a `usernameSuffix` is 1 to 64 of them (`BASIC_USERNAME_SUFFIX_MAX_LEN`),
    without `:`.
  - A `basic` scheme takes a key, for `auth.keyUrl` (rule `key-url`) and
    `remote.keyCheck` (rule `key-check`).
  - `AuthScheme::takes_key()` (every scheme but `oauth2`) and
    `AuthScheme::takes_two_keys()` (a `header` scheme with `second`, or a
    `basic` scheme without a fixed password).

## 0.7.0

Workflow settings and importable workflow packages.

- **mesher-sdk**: `RunInfo.settings`, the workflow's settings as the run
  started with them. A missing value (from an older host) or `null` reads
  as `{}`. `Step::settings_as::<T>()` and `Step::setting_at::<T>(pointer)`
  return a `Failure` that names the JSON pointer of a missing value or one of
  the wrong type. `RunInfo` implements `Default`, for building steps in tests.
- **mesher-manifest**:
  - `workflow.settings` (`WorkflowSpec::settings`) is an optional JSON
    Schema with an object root, at most 32 KiB
    (`workflow::SETTINGS_SCHEMA_MAX_BYTES`). It may hold no secrets: rule
    `workflow-settings` (`Rule::WorkflowSettings`, via
    `workflow::settings_violations` and `workflow::is_secret_name`) refuses
    `writeOnly: true`, `format: "password"`, and a property named like a
    token, secret, password or API key. The values are limited to 64 KiB
    (`workflow::SETTINGS_MAX_BYTES`), which the host checks.
  - **Breaking:** `SchemaValidator` has a new required method,
    `validate_instance(schema, instance)`.
  - The `package` feature adds `package`: the types of a workflow package
    (`WorkflowPackage`, `workflow.json`) and of an index (`WorkflowsIndex`,
    `mesher-workflows.json`), `validate_package` and `validate_index`, each
    rule with its own `PackageRule` code, and the `WorkflowCatalog` trait for
    the checks that need the catalogs (`NoCatalog` skips them).
- **mesher-hook-sdk**: an optional `handshake` in the manifest
  (`Handshake`, `HandshakeWhen`, `HandshakeRespond`, `HandshakeBody`), a
  verification challenge that the host answers itself.
  `Handshake::violations` checks it, and `hook manifest` refuses an invalid
  one.
