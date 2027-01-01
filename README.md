# mesher SDKs

The crates for writing [mesher](https://mesher.sh) connectors, workflows and
intakes in Rust, and the WIT interface a connector implements.

| Path | What it is |
| --- | --- |
| [`crates/mesher-sdk`](crates/mesher-sdk) | Guest SDK: write a connector or workflow as a `wasm32-wasip2` component. |
| [`crates/mesher-sdk-macros`](crates/mesher-sdk-macros) | `manifest!` and `skills!`: check `manifest.json` and skills at build time and embed them in the component. |
| [`crates/mesher-manifest`](crates/mesher-manifest) | The manifest rules. The host runs the same ones, so a manifest that compiles is one the host accepts. |
| [`crates/mesher-intake-sdk`](crates/mesher-intake-sdk) | Write webhook intakes: WASI preview1 commands that mesher.sh runs. |
| [`crates/mesher-hook-sdk`](crates/mesher-hook-sdk) | Deprecated, the older name of `mesher-intake-sdk`: re-exports it, so existing hooks keep compiling. |
| [`hooks/generic`](hooks/generic) | The `generic` intake, built into every mesher.sh: for any sender that can add a header but not sign. It checks a shared token and passes the body on. The intakes for a service (GitHub, Jira, Sentry and more) live in [meshersh/mesher-intakes](https://github.com/meshersh/mesher-intakes). |
| [`crates/mesher-sdk/wit`](crates/mesher-sdk/wit) | `mesher:connector`, the world a connector implements, with the WASI 0.2.12 packages it uses. It ships inside `mesher-sdk`. |

## Use

The library crates are on crates.io:

```toml
[dependencies]
mesher-sdk = "0.9"          # connectors and workflows
mesher-intake-sdk = "0.9"   # webhook intakes
```

`mesher-sdk-macros` and `mesher-manifest` come with `mesher-sdk`. To build
against an unreleased commit, depend on this repository instead:
`mesher-sdk = { git = "https://github.com/meshersh/mesher-sdks" }`.

## Develop

`scripts/ci.sh` runs every check a change must pass: formatting, the licence
notice, clippy (host, `wasm32-wasip2`, `wasm32-wasip1`), the tests, the docs
(as docs.rs builds them), each crate packaged as crates.io gets it and built
on its wasm target, and `cargo deny check` ([`deny.toml`](deny.toml): RustSec advisories, an
Apache-2.0-compatible licence allowlist, bans, crates.io only);
`scripts/ci.sh fmt clippy` runs only those jobs
(`notice fmt clippy test doc package deny`).
GitHub Actions runs the same jobs on every pull request and push to `main`
(`.github/workflows/ci.yml`; `license-review.yml` for `deny`, also weekly).
Dependabot (`.github/dependabot.yml`) bumps every crate and action weekly.
The toolchain is pinned in `rust-toolchain.toml`. Releases go to crates.io
from a `v*` tag: see [CONTRIBUTING.md](CONTRIBUTING.md#releasing).

Every source file starts with:

```rust
// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0
```

## Contributing

Pull requests are closed by default: report bugs and propose changes in an
issue. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

[Apache-2.0](LICENSE).
