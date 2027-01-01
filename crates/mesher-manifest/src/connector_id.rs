// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use std::fmt;

use serde::{Deserialize, Serialize};

/// The identifier of a connector: `^[a-z][a-z0-9-]{0,62}$`.
///
/// It is the manifest `name` and the prefix of every command (`gmail.tools`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ConnectorId(String);

/// The most characters a [`ConnectorId`] may have.
pub const CONNECTOR_ID_MAX_LEN: usize = 63;

/// Why a string is not a [`ConnectorId`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidConnectorId(String);

impl fmt::Display for InvalidConnectorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} is not a connector id: use a lowercase letter, then up to {} lowercase \
             letters, digits or '-'",
            self.0,
            CONNECTOR_ID_MAX_LEN - 1
        )
    }
}

impl std::error::Error for InvalidConnectorId {}

impl ConnectorId {
    /// Parses `value` as a connector id.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidConnectorId`] when `value` does not match
    /// `^[a-z][a-z0-9-]{0,62}$`.
    pub fn parse(value: impl Into<String>) -> Result<Self, InvalidConnectorId> {
        let value = value.into();
        let mut chars = value.chars();
        let valid = chars.next().is_some_and(|c| c.is_ascii_lowercase())
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && value.len() <= CONNECTOR_ID_MAX_LEN;
        if valid {
            Ok(Self(value))
        } else {
            Err(InvalidConnectorId(value))
        }
    }

    /// The id as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The secret store's key for the GitHub account the catalog signs in
    /// with. It is not a valid id, so no connector can be installed under
    /// it and read the token.
    #[must_use]
    pub fn catalog_account() -> Self {
        Self("@github".to_owned())
    }
}

impl TryFrom<String> for ConnectorId {
    type Error = InvalidConnectorId;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(value)
    }
}

impl From<ConnectorId> for String {
    fn from(id: ConnectorId) -> Self {
        id.0
    }
}

impl fmt::Display for ConnectorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_ids() {
        let longest = format!("a{}", "b".repeat(62));
        for id in [
            "a",
            "gmail",
            "google-drive",
            "s3",
            "a-1-b",
            longest.as_str(),
        ] {
            let parsed = ConnectorId::parse(id).unwrap();
            assert_eq!(parsed.as_str(), id);
            assert_eq!(parsed.to_string(), id);
            assert_eq!(String::from(parsed), id);
        }
    }

    #[test]
    fn rejects_invalid_ids() {
        let too_long = format!("a{}", "b".repeat(63));
        for id in [
            "",
            "Gmail",
            "1gmail",
            "-gmail",
            "g_mail",
            "g.mail",
            "gmäil",
            too_long.as_str(),
        ] {
            let err = ConnectorId::parse(id).unwrap_err();
            assert!(err.to_string().contains("is not a connector id"), "{err}");
        }
    }

    #[test]
    fn the_catalog_account_is_no_connector() {
        let account = ConnectorId::catalog_account();
        assert_eq!(account.as_str(), "@github");
        assert!(ConnectorId::parse(account.as_str()).is_err());
    }

    #[test]
    fn serde_round_trips_and_validates() {
        let id: ConnectorId = serde_json::from_str(r#""gmail""#).unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), r#""gmail""#);
        assert!(serde_json::from_str::<ConnectorId>(r#""Gmail""#).is_err());
        assert_eq!(ConnectorId::try_from("x".to_owned()).unwrap().as_str(), "x");
    }
}
