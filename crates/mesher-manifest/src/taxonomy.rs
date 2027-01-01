// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! The groups and categories a connector is filed under: a manifest's
//! `group` and `category`, one slug each, from [`GROUPS`] only.
//!
//! The catalog lists a repository's connectors by them, and a repository
//! keeps its connectors in `connectors/<group>/<category>/<name>/`.

use std::fmt;

/// A group of categories, such as "Work & productivity".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Group {
    /// Its slug, a manifest's `group`.
    pub slug: &'static str,
    /// What a listing shows.
    pub title: &'static str,
    /// Its categories, in the order a listing shows them.
    pub categories: &'static [Category],
}

/// A category of a [`Group`], such as "Email".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Category {
    /// Its slug, a manifest's `category`; unique within its group.
    pub slug: &'static str,
    /// What a listing shows.
    pub title: &'static str,
}

impl Group {
    /// Its category `slug`, if it has one.
    #[must_use]
    pub fn category(&self, slug: &str) -> Option<&'static Category> {
        self.categories
            .iter()
            .find(|category| category.slug == slug)
    }
}

const fn category(slug: &'static str, title: &'static str) -> Category {
    Category { slug, title }
}

/// Every group, in the order a listing shows them, with its categories.
pub const GROUPS: &[Group] = &[
    Group {
        slug: "productivity",
        title: "Work & productivity",
        categories: &[
            category("documents", "Documents"),
            category("cloud-storage", "Cloud storage"),
            category("email", "Email"),
            category("communication", "Communication"),
            category("calendar", "Calendar"),
            category("project-management", "Project management"),
            category("customer-support", "Customer support"),
            category("hr", "HR"),
            category("automation", "Automation"),
        ],
    },
    Group {
        slug: "sales-marketing",
        title: "Sales & marketing",
        categories: &[category("crm", "CRM"), category("marketing", "Marketing")],
    },
    Group {
        slug: "finance",
        title: "Finance",
        categories: &[
            category("payments", "Payments"),
            category("finance", "Finance"),
            category("crypto", "Crypto"),
        ],
    },
    Group {
        slug: "commerce",
        title: "Commerce",
        categories: &[
            category("ecommerce", "E-commerce"),
            category("local-business", "Local business"),
            category("real-estate", "Real estate"),
        ],
    },
    Group {
        slug: "ai",
        title: "AI & Machine Learning",
        categories: &[
            category("ai", "AI"),
            category("agent-orchestration", "Agent orchestration"),
            category("video-audio", "Video & audio"),
            category("design", "Design"),
            category("machine-learning", "Machine learning"),
        ],
    },
    Group {
        slug: "software",
        title: "Software & data",
        categories: &[
            category("developer-tools", "Developer tools"),
            category("cloud-platforms", "Cloud platforms"),
            category("databases", "Databases"),
            category("security", "Security"),
            category("search", "Search"),
            category("iot", "IoT"),
        ],
    },
    Group {
        slug: "data",
        title: "Public data & learning",
        categories: &[
            category("government-legal", "Government & legal"),
            category("health", "Health"),
            category("education", "Education"),
            category("news", "News"),
        ],
    },
    Group {
        slug: "travel",
        title: "Travel & entertainment",
        categories: &[
            category("travel", "Travel"),
            category("entertainment", "Entertainment"),
        ],
    },
    Group {
        slug: "utilities",
        title: "Utilities",
        categories: &[category("utilities", "Utilities")],
    },
    Group {
        slug: "social-media",
        title: "Social media",
        categories: &[category("social-media", "Social media")],
    },
];

/// The group `slug`, if there is one.
#[must_use]
pub fn group(slug: &str) -> Option<&'static Group> {
    GROUPS.iter().find(|group| group.slug == slug)
}

/// A group and one of its categories: where a connector is filed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classification {
    /// The group.
    pub group: &'static Group,
    /// The category, one of the group's.
    pub category: &'static Category,
}

/// Why a group and category do not name a [`Classification`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvalidClassification {
    /// No such group.
    Group(String),
    /// The group has no such category.
    Category {
        /// The group.
        group: &'static Group,
        /// The category it lacks.
        category: String,
    },
}

impl fmt::Display for InvalidClassification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Group(slug) => {
                let slugs: Vec<&str> = GROUPS.iter().map(|group| group.slug).collect();
                write!(
                    f,
                    "{slug:?} is not a group: use one of {}",
                    slugs.join(", ")
                )
            }
            Self::Category { group, category } => {
                let slugs: Vec<&str> = group.categories.iter().map(|c| c.slug).collect();
                write!(
                    f,
                    "{category:?} is not a category of {}: use one of {}",
                    group.slug,
                    slugs.join(", ")
                )
            }
        }
    }
}

impl std::error::Error for InvalidClassification {}

impl Classification {
    /// The classification of category `category` in group `group`.
    ///
    /// # Errors
    ///
    /// There is no such group, or the group has no such category.
    pub fn parse(group: &str, category: &str) -> Result<Self, InvalidClassification> {
        let group = self::group(group).ok_or_else(|| InvalidClassification::Group(group.into()))?;
        let category = group
            .category(category)
            .ok_or_else(|| InvalidClassification::Category {
                group,
                category: category.into(),
            })?;
        Ok(Self { group, category })
    }

    /// `<group>/<category>`, the folder a repository keeps it in.
    #[must_use]
    pub fn path(&self) -> String {
        format!("{}/{}", self.group.slug, self.category.slug)
    }
}

impl fmt::Display for Classification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.group.slug, self.category.slug)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_slug_is_a_unique_path_segment() {
        let mut groups = HashSet::new();
        for group in GROUPS {
            assert!(groups.insert(group.slug), "{} twice", group.slug);
            assert_ne!(group.categories, [] as [Category; 0]);
            let mut categories = HashSet::new();
            for category in group.categories {
                assert!(categories.insert(category.slug), "{} twice", category.slug);
            }
            for slug in std::iter::once(group.slug).chain(categories) {
                assert!(
                    slug.chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                        && !slug.starts_with('-')
                        && !slug.ends_with('-'),
                    "{slug}"
                );
            }
        }
        assert_eq!(GROUPS.len(), 10);
    }

    #[test]
    fn parses_a_group_and_one_of_its_categories() {
        let found = Classification::parse("ai", "machine-learning").unwrap();
        assert_eq!(found.group.title, "AI & Machine Learning");
        assert_eq!(found.category.title, "Machine learning");
        assert_eq!(found.path(), "ai/machine-learning");
        assert_eq!(found.to_string(), "ai/machine-learning");
        let found = Classification::parse("ai", "agent-orchestration").unwrap();
        assert_eq!(found.category.title, "Agent orchestration");
        assert_eq!(found.path(), "ai/agent-orchestration");
        assert_eq!(
            group("social-media").and_then(|g| g.category("social-media")),
            Some(&category("social-media", "Social media"))
        );
        // Social media is a group of its own, not a category of another.
        assert_eq!(
            group("sales-marketing").unwrap().category("social-media"),
            None
        );
        assert_eq!(group("nope"), None);
    }

    #[test]
    fn refuses_what_the_table_lacks() {
        let error = Classification::parse("games", "ai").unwrap_err();
        assert_eq!(error, InvalidClassification::Group("games".into()));
        assert_eq!(
            error.to_string(),
            "\"games\" is not a group: use one of productivity, sales-marketing, finance, \
             commerce, ai, software, data, travel, utilities, social-media"
        );
        let error = Classification::parse("finance", "email").unwrap_err();
        assert_eq!(
            error.to_string(),
            "\"email\" is not a category of finance: use one of payments, finance, crypto"
        );
        let error = Classification::parse("ai", "agents").unwrap_err();
        assert_eq!(
            error.to_string(),
            "\"agents\" is not a category of ai: use one of ai, agent-orchestration, \
             video-audio, design, machine-learning"
        );
        // A category of another group is not one of this group's.
        assert!(Classification::parse("utilities", "ai").is_err());
    }
}
