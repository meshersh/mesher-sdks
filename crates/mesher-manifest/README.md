# mesher-manifest

The rules of a [mesher](https://mesher.sh) connector's `manifest.json`: its
model, every check the host runs on it, and its skills and workflow steps.

The mesher host and [`mesher-sdk`](https://crates.io/crates/mesher-sdk)'s
build-time macros share this crate, so a manifest that compiles is one the
host accepts. JSON Schema checks need the schemas the host vendors, so they
come in through a `SchemaValidator`:

```rust,ignore
let violations = mesher_manifest::validate(&manifest_json, &my_schema_validator);
```

Every manifest files its connector under one group and one of that group's
categories, by slug, such as `"group": "ai", "category": "machine-learning"`.
The table is `mesher_manifest::taxonomy::GROUPS`; nothing else is accepted:

| Group | Categories |
| --- | --- |
| `productivity` (Work & productivity) | `documents`, `cloud-storage`, `email`, `communication`, `calendar`, `project-management`, `customer-support`, `hr`, `automation` |
| `sales-marketing` (Sales & marketing) | `crm`, `marketing` |
| `finance` (Finance) | `payments`, `finance`, `crypto` |
| `commerce` (Commerce) | `ecommerce`, `local-business`, `real-estate` |
| `ai` (AI & Machine Learning) | `ai`, `agent-orchestration`, `video-audio`, `design`, `machine-learning` |
| `software` (Software & data) | `developer-tools`, `cloud-platforms`, `databases`, `security`, `search`, `iot` |
| `data` (Public data & learning) | `government-legal`, `health`, `education`, `news` |
| `travel` (Travel & entertainment) | `travel`, `entertainment` |
| `utilities` (Utilities) | `utilities` |
| `social-media` (Social media) | `social-media` |

Every connector carries its icon: at least one `data:` icon in `icons`,
checked here, so the build fails on a bad one. A host loads a component
without going to the network, so it does not fetch a component's `https:`
icons. A workflow, and a remote server's manifest, which the host builds,
need none; the host fetches and checks a remote server's `https:` icons.
Either way the icon must be:

- **PNG** (`image/png`): 16 to 1024 pixels a side. Every chunk CRC must
  match, the `IDAT` chunks come together last, and nothing may follow
  `IEND`. Only the chunks that draw the picture are allowed (`IHDR`,
  `PLTE`, `IDAT`, `IEND`, `tRNS`, `gAMA`, `cHRM`, `sRGB`, `pHYs`, `bKGD`,
  `sBIT`), each once and at the size its fields take. Text, EXIF, ICC profiles and
  animation are refused: `oxipng --strip all icon.png` removes them.
- **SVG** (`image/svg+xml`): plain UTF-8 XML (no DTD, entities, CDATA, or `>` in a comment) with an
  `<svg xmlns="http://www.w3.org/2000/svg">` root. It may hold only shapes,
  paths, gradients, clip paths, masks, groups, `<use>`, `<symbol>`, text,
  `<title>` and `<desc>`, with presentation attributes. Every `href` and
  `url()` must point to an `#id` inside the icon, and no reference may
  lead back to itself or draw more than 65536 elements in all. `style`
  sets only those presentation properties, and values call only `url`,
  `rgb(a)`, `hsl(a)`, `calc` and the transform functions. Scripts, `on*`
  handlers, `<style>`, `class`, `<foreignObject>`, `<image>`, links and anything
  in another namespace are refused (Inkscape's or Illustrator's extra
  elements and attributes included: export as plain SVG).
- At most 64 KiB, decoded. In a `data:` URI that is not base64, write
  `#` as `%23`.

`mesher_manifest::icon::check_icon(mime_type, bytes)` runs the same
checks on any icon.

A connector that signs in with a key says where the user makes one, and a
service that wants two keys (Datadog's API key and application key) names
the second key's header; the two are one credential, given and replaced
together:

```json
"auth": {
  "required": true,
  "keyUrl": "https://docs.datadoghq.com/account_management/api-app-keys/",
  "schemes": [{ "type": "header", "name": "DD-API-KEY",
                "second": { "name": "DD-APPLICATION-KEY" } }]
}
```

`keyUrl` must be an `https:` URL of at most 2048 printable ASCII
characters, and a `header`, `bearer`, `query` or `basic` scheme must take
the key. Each header name of a `header` scheme is an RFC 9110 token of at
most 128 characters, and not one the host sets (`Host`, `Content-Length`,
`Content-Type`, `Transfer-Encoding`, `Connection`, `Upgrade`, `TE`,
`Trailer`, `Cookie`, `Accept`, `Mcp-Session-Id`, `Mcp-Protocol-Version`,
`Last-Event-ID`). A prefix is at most 32 printable ASCII characters,
does not start with a space and does not end with a letter or digit
(`"Bearer "`, not `"Bearer"`). The second header must differ from the
first, ignoring case.

A service that takes only HTTP Basic (RFC 7617) uses a `basic` scheme. The
host builds `Authorization: Basic base64(username ":" password)` from the
user's credential, because a connector never sees the secret:

| Scheme | The user gives | For |
|---|---|---|
| `{ "type": "basic" }` | a username and a password (two keys, like a `header` scheme with `second`) | Aircall (`api_id` : `api_token`) |
| `{ "type": "basic", "password": "X" }` | only the username, such as an API key; the password is fixed | Freshdesk (`api_key` : `X`) |
| `{ "type": "basic", "password": "" }` | only the username; the password is empty | Geckoboard (`api_key` : empty) |

`usernameSuffix` is text the host appends to the username the user gives:
`{ "type": "basic", "usernameSuffix": "/token" }` sends Zendesk's
`you@example.com/token` when the user types their email. A fixed `password`
is at most 64 printable ASCII characters (it is not a secret: it is in the
manifest), and a `usernameSuffix` is 1 to 64 of them, without `:`, which
ends a Basic username (rule `auth-basic`). `AuthScheme::takes_two_keys()`
tells a host which schemes take a two-key credential. The `basic` scheme is
new in 0.8.0: a host built on an older `mesher-manifest` refuses it.

Some remote MCP servers list their tools for any key and refuse a wrong one
only when a tool is called. Their `remote` block can name a read-only tool
that the host calls, with its arguments, when a key is saved, so a wrong key
is refused there rather than at the first call:

```json
"remote": {
  "url": "https://mcp.example.com/mcp",
  "keyCheck": { "tool": "list_workspaces", "arguments": {} }
}
```

`tool` is the tool's name on the server: 1 to 128 ASCII letters, digits,
`_`, `-` or `.`, as MCP recommends. `arguments` is an object of at most 4096
bytes as JSON, empty when left out. A `header`, `bearer`, `query` or `basic`
scheme must take the key it checks.

A workflow may declare **settings**: `workflow.settings` is a JSON Schema
(2020-12, `"type": "object"`, at most 32 KiB as JSON, `default`s allowed) of
an object kept per profile, which every run gets as `run.settings`, whatever
started it. Settings are shown and stored in the clear, so the schema may
not hold a secret: `writeOnly: true`, `format: "password"`, and a property
whose name holds `token`, `secret`, `password` or `api key` (`apiKey`,
`api_key`, `api-key`), in any case and anywhere in the schema, break rule
`workflow-settings`. Credentials belong to connectors. That name rule also
catches `maxTokens`, so call a length setting something like `maxOutput`.

A string setting whose choices only the person's own account knows, such as
a workspace, a project or a model, names the tool that lists them in
**`x-options`**, and a form offers what the tool answers:

```json
"workspaceId": {
  "type": "string",
  "x-options": {
    "connector": "tracker",
    "tool": "listWorkspaces",
    "input": {},
    "items": "/workspaces",
    "value": "/id",
    "label": "/name",
    "detail": "/folder",
    "search": "/q",
    "missing": "A new task has no workspace to go to."
  }
}
```

`connector` is one of `workflow.uses`, or `{"setting": "/llm/provider"}`:
the connector that setting names. `items` is a JSON pointer to the list in
the answer; `value`, `label` and `detail` point into an item (an empty
`value` is the item itself). `search` points into the input, to where the
words of a search go. `missing` is what to tell the person while the setting
is empty. On a map's `propertyNames`, `x-options` lists its keys. A mistake
in it breaks rule `workflow-settings`; a host that does not know the keyword
ignores it and shows a text field, and a value that is not in the list is
never refused. `mesher_manifest::options` reads it.

```json
"workflow": {
  "start": "read",
  "steps": [{ "name": "read" }],
  "settings": {
    "type": "object",
    "required": ["llm"],
    "properties": {
      "llm": { "type": "object", "properties": {
        "provider": { "enum": ["anthropic", "openai"], "default": "anthropic" }
      } }
    }
  }
}
```

## Workflow packages

With the `package` feature, `mesher_manifest::package` has the rules of an
importable workflow: its package, `workflow.json`, beside the component's
`manifest.json`, and a repository's index, `mesher-workflows.json`. mesher,
the workflows catalog builder and a workflows repository's CI all run them:

```rust,ignore
use mesher_manifest::package::{NoCatalog, validate_index, validate_package};

let read = |path: &str| std::fs::read(dir.join(path)).ok();
let violations = validate_package(&package_json, &read, &my_schema_validator, &NoCatalog);
let violations = validate_index(&index_json);
```

`validate_package` runs every rule that needs only the package's own files:
`name` is the manifest's, every connector in the manifest's `workflow.uses`
is listed (directly or as a choice's option) or built in (`cron`,
`workflows`, `time`, `math`, `hash`, `strings`, `slices`, `manage`), the
settings example fits `workflow.settings`, and the schedule and example
inputs fit `workflow.input`. It also checks the limits (32 connectors, 8
triggers of 1 to 8 events, 8 schedules, 8 examples, 2 to 8 options to a
choice), the cron syntax and IANA time zones of the schedules, the paths
(relative, no `..`), a README of at most 64 KiB and the icon. The rules that
need the catalogs go through the caller's `WorkflowCatalog`: whether a
repository publishes a connector, and which events an intake declares.
`NoCatalog` skips them. Each rule has its own code, `package-*` or
`index-*`. The JSON Schemas are `mesher-workflow.schema.json` and
`mesher-workflows.schema.json`, beside the manifest's in
[meshersh/mesher](https://github.com/meshersh/mesher/tree/main/schemas).

A trigger names the intake whose events start the workflow:

```json
"triggers": [
  { "intake": "github", "repo": "meshersh/mesher-intakes", "events": ["ci.failed"] }
]
```

`hook`, the key's older name, is accepted in place of `intake`; a trigger with
both is refused. `PackageTrigger` still writes `hook`, and a published
`workflow.json` should too for now, with mesher's own intakes under their
repository's older name, `"repo": "meshersh/mesher-hooks"`: mesher servers
released before `intake` refuse a key they do not know and compare the
repository's name exactly.

Connector authors do not need this crate directly: `mesher-sdk`'s
`manifest!` runs it at build time.

## Licence

[Apache-2.0](LICENSE).
