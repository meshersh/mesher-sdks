// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use std::fmt;

use serde::{Deserialize, Serialize};

/// An MCP specification revision the host serves (docs/PLAN.md §5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum McpRevision {
    /// The current, stateless revision.
    #[serde(rename = "2026-07-28")]
    V2026_07_28,
    /// The previous revision, served for legacy clients.
    #[serde(rename = "2025-11-25")]
    V2025_11_25,
}

impl McpRevision {
    /// Every served revision, newest first.
    pub const ALL: [Self; 2] = [Self::V2026_07_28, Self::V2025_11_25];

    /// The revision's date string, e.g. `2026-07-28`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::V2026_07_28 => "2026-07-28",
            Self::V2025_11_25 => "2025-11-25",
        }
    }
}

impl fmt::Display for McpRevision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_serde() {
        for revision in McpRevision::ALL {
            let json = serde_json::to_string(&revision).unwrap();
            assert_eq!(json, format!("\"{revision}\""));
            assert_eq!(
                serde_json::from_str::<McpRevision>(&json).unwrap(),
                revision
            );
        }
    }
}
