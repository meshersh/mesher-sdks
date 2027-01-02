# mesher-hook-sdk

**Deprecated: use [`mesher-intake-sdk`](https://crates.io/crates/mesher-intake-sdk).**
What mesher called a hook is now an *intake*, and the SDK took the new name.
This crate only re-exports the new one, so a hook written against it keeps
compiling with no change, and a hook already published keeps running: the
wasm interface is the same (`ABI_VERSION` 1).

To move a hook to the new crate, change its dependency:

```toml
[dependencies]
mesher-intake-sdk = "0.10"   # was mesher-hook-sdk
```

and the crate's name in its source, `mesher_hook_sdk` to `mesher_intake_sdk`.
Every type and function keeps its name.

## Licence

[Apache-2.0](LICENSE).
