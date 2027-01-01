// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! An OAuth 2.0 scope a connector asks for, and what it is for.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// One scope of an `oauth2` scheme: the name sent to the provider and,
/// optionally, what it grants and why the connector needs it. The manifest
/// writes a bare name as a string and a described one as
/// `{"name", "description"}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthScope {
    /// The scope as the provider spells it, e.g.
    /// `https://www.googleapis.com/auth/calendar.events`.
    pub name: String,
    /// What it grants and why the connector asks for it, for the people
    /// who set up the provider's OAuth client and sign in.
    pub description: Option<String>,
}

impl OAuthScope {
    /// A scope with no description.
    #[must_use]
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: None,
        }
    }

    /// The names of `scopes`, in order: what a request asks for.
    #[must_use]
    pub fn names(scopes: &[Self]) -> Vec<String> {
        scopes.iter().map(|scope| scope.name.clone()).collect()
    }
}

impl From<&str> for OAuthScope {
    fn from(name: &str) -> Self {
        Self::named(name)
    }
}

impl From<String> for OAuthScope {
    fn from(name: String) -> Self {
        Self::named(name)
    }
}

/// The two ways a manifest writes a scope.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Written {
    Name(String),
    Described {
        name: String,
        #[serde(default)]
        description: Option<String>,
    },
}

#[derive(Serialize)]
struct DescribedRef<'a> {
    name: &'a str,
    description: &'a str,
}

impl Serialize for OAuthScope {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.description {
            None => serializer.serialize_str(&self.name),
            Some(description) => DescribedRef {
                name: &self.name,
                description,
            }
            .serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for OAuthScope {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Written::deserialize(deserializer)? {
            Written::Name(name) => Self::named(name),
            Written::Described { name, description } => Self { name, description },
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_bare_name_round_trips_as_a_string() {
        let scope: OAuthScope = serde_json::from_value(json!("mail.read")).unwrap();
        assert_eq!(scope, OAuthScope::named("mail.read"));
        assert_eq!(serde_json::to_value(&scope).unwrap(), json!("mail.read"));
    }

    #[test]
    fn a_described_scope_round_trips_as_an_object() {
        let written = json!({ "name": "mail.read", "description": "Read your mail" });
        let scope: OAuthScope = serde_json::from_value(written.clone()).unwrap();
        assert_eq!(scope.description.as_deref(), Some("Read your mail"));
        assert_eq!(serde_json::to_value(&scope).unwrap(), written);
    }

    #[test]
    fn an_object_without_a_description_writes_back_as_a_string() {
        let scope: OAuthScope = serde_json::from_value(json!({ "name": "a" })).unwrap();
        assert_eq!(scope, "a".into());
        assert_eq!(serde_json::to_value(&scope).unwrap(), json!("a"));
    }

    #[test]
    fn anything_else_is_refused() {
        assert!(serde_json::from_value::<OAuthScope>(json!(7)).is_err());
        assert!(serde_json::from_value::<OAuthScope>(json!({ "description": "x" })).is_err());
        let extra = json!({ "name": "a", "why": "x" });
        assert!(serde_json::from_value::<OAuthScope>(extra).is_err());
    }

    #[test]
    fn names_keep_the_order() {
        let scopes = [OAuthScope::from("b".to_owned()), "a".into()];
        assert_eq!(OAuthScope::names(&scopes), ["b", "a"]);
    }
}
