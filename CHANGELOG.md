# Changelog

The library crates share one version (see
[CONTRIBUTING.md](CONTRIBUTING.md#releasing)).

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
