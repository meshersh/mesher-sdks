// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! The `mesher:connector/host` imports: logging and non-secret config.
//!
//! Off wasm (in unit tests) there is no host: [`log`] writes to stderr and
//! [`config`] finds nothing.

/// A log level (WIT `level`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Very detailed tracing.
    Trace,
    /// Debugging detail.
    Debug,
    /// Normal operation.
    Info,
    /// Something unexpected that the connector handled.
    Warn,
    /// A failure.
    Error,
}

/// Writes `message` to the host's log, tagged with the connector id.
pub fn log(level: Level, message: &str) {
    imp::log(level, message);
}

/// A non-secret input from the manifest's `inputs`. Secrets are never
/// readable: the host injects them into outgoing requests instead.
#[must_use]
pub fn config(key: &str) -> Option<String> {
    imp::config(key)
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::Level;
    use crate::bindings::mesher::connector::host::{self, Level as Wit};

    pub(super) fn log(level: Level, message: &str) {
        let level = match level {
            Level::Trace => Wit::Trace,
            Level::Debug => Wit::Debug,
            Level::Info => Wit::Info,
            Level::Warn => Wit::Warn,
            Level::Error => Wit::Error,
        };
        host::log(level, message);
    }

    pub(super) fn config(key: &str) -> Option<String> {
        host::config(key)
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::Level;

    pub(super) fn log(level: Level, message: &str) {
        eprintln!("[{level:?}] {message}");
    }

    pub(super) fn config(_: &str) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_functions_work_off_wasm() {
        for level in [
            Level::Trace,
            Level::Debug,
            Level::Info,
            Level::Warn,
            Level::Error,
        ] {
            log(level, "test");
        }
        assert_eq!(config("anything"), None);
    }
}
