# Contributing to the mesher SDKs

Pull requests to this repository are closed by default. Contributions come in
three forms, and none of them is a code pull request:

| Your intent | What to do |
|---|---|
| **Bug report or security issue** | [Open a GitHub issue](https://github.com/meshersh/mesher-sdks/issues/new). No PR. |
| **Feature request** | Open an issue that says what you want and why. |
| **Change to the WIT or the manifest rules** | Open an issue describing the change; these touch every connector and the host, so they are decided in the issue first. |

If we agree on a change, we write the code ourselves. When we do ask you for a
pull request, it is made under the
[Contributor License Agreement](https://github.com/meshersh/mesher/blob/main/CLA.md):
on your first one a bot asks you to sign it, which you do by commenting

> I have read the CLA Document and I hereby sign the CLA

You sign once, for every repository in the
[meshersh](https://github.com/meshersh) organization.

Building a **connector, workflow or intake** with these SDKs is not a
contribution to this repository and needs nothing from us: no permission, no
review and no registry. Publish it from your own repository, as the
[mesher README](https://github.com/meshersh/mesher#publishing-a-connector)
describes.

## Why we work this way

Coding agents write most of the code now, so we would rather get ideas as
human-written text than as generated pull requests. Keep it informal: a few
honest paragraphs, the way you would put an idea to a coworker, beat a formal
document with headings for "Motivation" and "Alternatives Considered". We are
reading for the idea, not the format.

It helps to know:

- What problem are you hitting, and what do you do about it today?
- Roughly what should happen instead?
- Anything that would obviously break, if you can see it from where you sit?

## Bugs

Just open an issue, with the SDK version (the commit you depend on) and the
smallest manifest or code that shows it. We appreciate this a lot, and will
credit you as reporter.

## What happens next

We read it and reply on the issue. If we are aligned, we pick up the
implementation; you do not need to write the code. If we are not, we say so
and why; the issue still stays useful as a record of something we considered.

## Releasing

The library crates (`mesher-manifest`, `mesher-sdk-macros`, `mesher-sdk`,
`mesher-intake-sdk`, and `mesher-hook-sdk`, its deprecated older name) share one
version, `workspace.package.version` in
`Cargo.toml`, and go to crates.io together. `hooks/generic` is a binary
mesher.sh embeds, with a version of its own, and is never published
(`publish = false`).

To release:

1. Bump `workspace.package.version` and the `version` of each path entry in
   `[workspace.dependencies]` to the same value (crates.io drops the path and
   keeps the version), run `cargo check` so `Cargo.lock` follows, and merge it.
2. Tag the merge commit `v<version>` and push the tag:
   `git tag v0.10.0 && git push origin v0.10.0`.

`.github/workflows/release.yml` runs on the tag: `scripts/ci.sh package`, then
[`rust-lang/crates-io-auth-action`](https://github.com/rust-lang/crates-io-auth-action)
swaps the job's GitHub OIDC token (`id-token: write`) for a crates.io token
that lives 30 minutes, and `scripts/publish.sh` publishes. No crates.io token
is stored in this repository. `scripts/publish.sh` refuses a tag that does not
name the crates' version and skips a crate already published at it, so a run
that failed part-way can be re-run. `scripts/publish.sh --dry-run` packages and
verifies everything without uploading.

### Setting up a new crate

crates.io sets up trusted publishing only on a crate that exists, so the first
release of a new crate goes through a short-lived API token instead. The
workflow still does the upload:

1. On crates.io, Account Settings > API Tokens > New Token, signed in as the
   account that should own the crates: expiry 7 days, scopes `publish-new` and
   `publish-update`, crates `mesher-*`.
2. Store it as the repository secret `CRATES_IO_BOOTSTRAP_TOKEN`:
   `gh secret set CRATES_IO_BOOTSTRAP_TOKEN -R meshersh/mesher-sdks`.
3. Push the release tag. While the secret is set, `release.yml` publishes with
   it and skips the OIDC exchange (the run carries a warning saying so).
4. For each new crate on crates.io: Settings > Trusted Publishing > Add:
   GitHub, repository `meshersh/mesher-sdks`, workflow `release.yml`, no
   environment. Then `cargo owner --add github:meshersh:<team> <crate>`, so
   the crate does not depend on one person's account.
5. Delete the secret (`gh secret delete CRATES_IO_BOOTSTRAP_TOKEN -R
   meshersh/mesher-sdks`) and revoke the token. Every release after that
   uses trusted publishing alone.

By hand instead: `cargo login` with the same token, then `scripts/publish.sh`
from a clean checkout of the tagged commit.
