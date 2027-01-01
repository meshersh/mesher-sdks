// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! The `mesher:connector/machine` imports: tools of the host's machine
//! (docs/PLAN.md §6.11), such as a headless browser (obscura, rustwright) or
//! ffmpeg.
//!
//! A connector reaches only the tools its manifest lists under
//! `permissions.commands`, and only while the host's setup offers them.
//! Each runs in the connector's own directory, `/data`, the only place it
//! can write: pass paths under `/data`, and the tool gets their real place.
//!
//! ```ignore
//! let clip = mesher_sdk::machine::run("ffmpeg", &["-i", "/data/in.mp4", "/data/out.webm"], b"")?;
//! let tools = mesher_sdk::machine::mcp("obscura", "tools/list", "{}")?;
//! ```
//!
//! Off wasm (in unit tests) there is no host: both fail.

/// How a command line tool ended, and what it printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// Its exit status; -1 when a signal ended it.
    pub status: i32,
    /// What it wrote to stdout.
    pub stdout: Vec<u8>,
    /// What it wrote to stderr.
    pub stderr: Vec<u8>,
}

impl Output {
    /// Whether it exited with status 0.
    #[must_use]
    pub fn success(&self) -> bool {
        self.status == 0
    }

    /// Its stdout as text, invalid UTF-8 replaced.
    #[must_use]
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// Its stderr as text, invalid UTF-8 replaced.
    #[must_use]
    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

/// Runs the command line tool `tool` with `args` after those the host's
/// setup gives it, with `stdin` as its input.
///
/// # Errors
///
/// The manifest does not list the tool, the host does not offer it, it
/// could not start, or it ran past the call's time limit.
pub fn run(tool: &str, args: &[&str], stdin: &[u8]) -> Result<Output, String> {
    imp::run(tool, args, stdin)
}

/// Sends the JSON-RPC request `method` with `params` (a JSON object) to
/// the MCP server `tool` and returns its `result` as JSON, such as
/// `mcp("browser", "tools/call", r#"{"name":"browser_navigate","arguments":{"url":"https://example.com"}}"#)`.
/// The host starts the server on first use and keeps it for the profile.
///
/// # Errors
///
/// As [`run`], or the server answered with an error.
pub fn mcp(tool: &str, method: &str, params: &str) -> Result<String, String> {
    imp::mcp(tool, method, params)
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::Output;
    use crate::bindings::mesher::connector::machine;

    pub(super) fn run(tool: &str, args: &[&str], stdin: &[u8]) -> Result<Output, String> {
        let args: Vec<String> = args.iter().map(|&arg| arg.to_owned()).collect();
        let output = machine::run(tool, &args, stdin)?;
        Ok(Output {
            status: output.status,
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }

    pub(super) fn mcp(tool: &str, method: &str, params: &str) -> Result<String, String> {
        machine::mcp(tool, method, params)
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::Output;

    const NO_HOST: &str = "machine tools need the mesher host";

    pub(super) fn run(_: &str, _: &[&str], _: &[u8]) -> Result<Output, String> {
        Err(NO_HOST.into())
    }

    pub(super) fn mcp(_: &str, _: &str, _: &str) -> Result<String, String> {
        Err(NO_HOST.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_tools_need_the_host() {
        assert!(run("echo", &["hi"], b"").is_err());
        assert!(mcp("browser", "tools/list", "{}").is_err());
        let output = Output {
            status: 0,
            stdout: b"hi\n".to_vec(),
            stderr: vec![0xff],
        };
        assert!(output.success());
        assert_eq!(output.stdout_text(), "hi\n");
        assert_eq!(output.stderr_text(), "\u{fffd}");
        assert!(
            !Output {
                status: 1,
                ..output
            }
            .success()
        );
    }
}
