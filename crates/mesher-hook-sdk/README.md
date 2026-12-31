# mesher-hook-sdk

Write webhook hooks in Rust. A hook is a WASI preview1 command
(`wasm32-wasip1`) that [mesher.sh](https://mesher.sh) runs when a request
reaches one of its URLs: it checks the request, usually a signature against a
secret, and turns it into events, each carrying the body as the service sent
it for mesher's workflows to read and, optionally, a key against duplicates.

```toml
[dependencies]
mesher-hook-sdk = "0.9"
```

```rust,no_run
use mesher_hook_sdk::{EventOut, HandleInput, Input, Manifest, Output, equal};

fn manifest() -> Manifest {
    Manifest::new("example", "1.0.0")
        .input(Input::string("token", "Shared secret").secret().required())
        .event("received", "A request came")
}

fn handle(input: &HandleInput) -> Output {
    let token = input.input_str("token").unwrap_or_default();
    let given = input.request.header("x-token").unwrap_or_default();
    if !equal(token.as_bytes(), given.as_bytes()) {
        return Output::reject("wrong token");
    }
    Output::accept(vec![EventOut::new("received", input.request.body_json())])
}

fn main() {
    std::process::exit(mesher_hook_sdk::run(&manifest(), handle));
}
```

Build it with `cargo build --target wasm32-wasip1 --release`. A hook cannot
reach the network, the files or the environment; it has the clock,
randomness, 32 MiB of memory and 250 ms.
[meshersh/mesher-hooks](https://github.com/meshersh/mesher-hooks) has the
hooks built on it; `generic`, the one mesher.sh embeds, is
[beside this crate](https://github.com/meshersh/mesher-sdks/tree/main/hooks/generic).

Some vendors check a URL with a challenge before sending events to it, and
want the answer at once. A hook declares how to answer it, and the host
answers without running the hook:

```rust,ignore
Manifest::new("agentrq", "1.0.0")
    .handshake(Handshake::json(
        "/type", "webhook.verification", 200, [("challenge", "/data/challenge")],
    ))
```

That is `"handshake": {"when": {"pointer": "/type", "equals":
"webhook.verification"}, "respond": {"status": 200, "json": {"challenge":
"/data/challenge"}}}` in the manifest. `Handshake::text` answers with
`"text": "<pointer>"` instead. The status must be 200 to 299, a JSON answer
has 1 to 8 fields, and every value is a JSON pointer into the request's body,
never a value of its own. `hook manifest` refuses a handshake that breaks
these rules (`Handshake::violations`).

## Licence

[Apache-2.0](LICENSE).
