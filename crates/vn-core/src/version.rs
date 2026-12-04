//! A release tag, and whether it is newer.
//!
//! The suite consumes itself by tag: `vn-core` is pinned at `v0.1.0` in four
//! `Cargo.toml` files, and the launcher reads other projects' releases. Comparing two
//! tags correctly is the difference between offering an update that exists and offering
//! one that does not, so the comparison is total and says "unknown" rather than guessing.

/// A release tag such as `v0.1.0`, `0.2.1` or `v1.0.0-rc.1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    /// The tag as written, without a leading `v`.
    text: String,
    /// The numeric parts, in order.
    parts: Vec<u64>,
    /// Whether the tag carries a pre-release suffix.
    prerelease: bool,
}

impl Tag {
    /// Parse a tag. `None` when it has no leading number at all.
    ///
    /// The prefix `v` (either case) is optional, because both spellings exist in the
    /// wild. A suffix after `-` or `+` is recorded but not ordered: this suite only
    /// needs to know that `1.0.0-rc.1` precedes `1.0.0`, and that any pre-release
    /// precedes its release.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        let without_prefix = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        let (core, suffix) = match without_prefix.find(['-', '+']) {
            Some(index) => (&without_prefix[..index], Some(&without_prefix[index..])),
            None => (without_prefix, None),
        };
        let mut parts = Vec::new();
        for part in core.split('.') {
            if part.is_empty() {
                continue;
            }
            // A component may carry a letter (`1.2.3b`); the number is what orders.
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            if digits.is_empty() {
                return None;
            }
            parts.push(digits.parse().ok()?);
        }
        if parts.is_empty() {
            return None;
        }
        Some(Self {
            text: without_prefix.to_owned(),
            parts,
            prerelease: suffix.is_some_and(|suffix| suffix.starts_with('-')),
        })
    }

    /// The tag as written, without the leading `v`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether this is a pre-release (`-rc.1`, `-beta`).
    #[must_use]
    pub fn is_prerelease(&self) -> bool {
        self.prerelease
    }

    /// Whether this tag is newer than `other`.
    ///
    /// `None` when the two cannot be ordered — which happens only when one of them has no
    /// numeric part, and such a tag never parses in the first place. The `Option` is kept
    /// so a caller cannot accidentally read "not newer" out of "not comparable".
    #[must_use]
    pub fn is_newer(&self, other: &Self) -> Option<bool> {
        let length = self.parts.len().max(other.parts.len());
        for index in 0..length {
            let left = self.parts.get(index).copied().unwrap_or(0);
            let right = other.parts.get(index).copied().unwrap_or(0);
            if left != right {
                return Some(left > right);
            }
        }
        // Same numbers: a release is newer than its own pre-release.
        Some(other.prerelease && !self.prerelease)
    }
}

impl std::fmt::Display for Tag {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(text: &str) -> Tag {
        Tag::parse(text).unwrap_or_else(|| Tag::parse("0").unwrap_or_else(|| unreachable!()))
    }

    #[test]
    fn a_v_prefix_is_optional() {
        assert_eq!(Tag::parse("v1.2.3"), Tag::parse("1.2.3"));
        assert_eq!(tag("v1.2.3").as_str(), "1.2.3");
    }

    #[test]
    fn versions_order_numerically_not_lexically() {
        assert_eq!(tag("0.10.0").is_newer(&tag("0.9.0")), Some(true));
        assert_eq!(tag("0.9.0").is_newer(&tag("0.10.0")), Some(false));
        assert_eq!(tag("1.0.0").is_newer(&tag("1.0.0")), Some(false));
    }

    #[test]
    fn a_short_version_is_padded_with_zeros() {
        assert_eq!(tag("1.2").is_newer(&tag("1.2.0")), Some(false));
        assert_eq!(tag("1.2.1").is_newer(&tag("1.2")), Some(true));
    }

    #[test]
    fn a_release_is_newer_than_its_own_prerelease() {
        assert_eq!(tag("1.0.0").is_newer(&tag("1.0.0-rc.1")), Some(true));
        assert_eq!(tag("1.0.0-rc.1").is_newer(&tag("1.0.0")), Some(false));
    }

    #[test]
    fn a_tag_without_a_number_does_not_parse() {
        assert!(Tag::parse("nightly").is_none());
        assert!(Tag::parse("").is_none());
    }
}
