# mesher-sdk

Write [mesher](https://mesher.sh) connectors and workflows in Rust, as
`wasm32-wasip2` components. mesher serves every connector it hosts as an MCP
server and as a command-line app.

```toml
[dependencies]
mesher-sdk = "0.7"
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
