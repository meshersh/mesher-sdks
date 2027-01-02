# mesher-sdk

Write [mesher](https://mesher.sh) connectors and workflows in Rust, as
`wasm32-wasip2` components. mesher serves every connector it hosts as an MCP
server and as a command-line app.

```toml
[dependencies]
mesher-sdk = "0.10"
```

A connector implements `Connector`, exports it with `export_connector!` and
embeds its manifest with `manifest!`, which checks `manifest.json` against
the host's rules at build time (among them: a `group` and one of its
`category` slugs, from the table in
[`mesher-manifest`](https://crates.io/crates/mesher-manifest)):

```rust,ignore
use mesher_sdk::{Connector, ConnectorError, ToolRequest, ToolResponse};

mesher_sdk::manifest!("manifest.json");

struct Hello;

impl Connector for Hello {
    fn call_tool(request: ToolRequest) -> Result<ToolResponse, ConnectorError> {
        Ok(ToolResponse::text(format!("hello from {}", request.tool)))
    }
}

mesher_sdk::export_connector!(Hello);
```

Build it with `cargo build --target wasm32-wasip2 --release`. Everything but
the raw WIT bindings also builds for the host, so connector logic can be
unit-tested with `cargo test`.

A connector whose manifest has `"permissions": { "kv": true }` can keep small
values between calls, for the calling profile, with `mesher_sdk::kv`:

```rust,ignore
use std::time::Duration;
use mesher_sdk::kv;

let last = kv::get_text("github/last-issue")?;
kv::put("github/last-issue", "4127", None)?;
kv::put("weather/berlin", "4 C", Some(Duration::from_secs(3600)))?;
kv::del("github/last-issue")?;
```

Every connector of the profile that asks for it shares the keys, and values
are not encrypted: keep no passwords or tokens there. It is new in 0.9.0 and
needs a mesher host with the key-value store for connectors.

A workflow reads its settings, the object its manifest's
`workflow.settings` describes, from the run: `step.settings_as::<T>()` or
`step.setting_at::<T>("/llm/provider")`, which fail naming the pointer of a
value that is missing or of the wrong type. A host older than settings
gives `{}`.

The crate carries the WIT world a connector implements
(`mesher:connector`, in [`wit/`](wit)) with the WASI 0.2.12 packages it uses.

[meshersh/mesher-templates](https://github.com/meshersh/mesher-templates) has
ready-to-copy connectors (API key, OAuth 2.0, workflows, files, skills).

## Licence

[Apache-2.0](LICENSE).
