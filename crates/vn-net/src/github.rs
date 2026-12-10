//! GitHub releases and repository listings, as data.
//!
//! Two applications in the suite read a project's releases: the launcher offers an update
//! from the newest tag, and the personal assistant prints what a repository last published.
//! A third reads an account's public repositories, to clone them all. The JSON shape is
//! GitHub's, permissive parsing is deliberate (a field that appears later must not break a
//! build), and nothing here downloads anything — that is `Client::get`.

use serde::Deserialize;

use crate::http::{Client, HttpError};

/// The longest release body kept, in characters.
pub const MAX_NOTES_CHARS: usize = 4_000;

/// One asset attached to a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    /// The file name, as published.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
    /// Where to fetch it.
    pub download_url: String,
    /// The media type GitHub recorded, when it did.
    pub content_type: Option<String>,
}

/// One release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The tag, for example `v0.1.0`.
    pub tag: String,
    /// The release title, when it has one.
    pub name: Option<String>,
    /// The release notes (GitHub's `body`), capped at [`MAX_NOTES_CHARS`].
    ///
    /// The body is what a person reads before choosing to install, so it is part of the
    /// release rather than something every application fetches again. It is capped for
    /// the same reason every other field is: one field in a 4 MB document must not
    /// become the whole document on a screen.
    pub notes: Option<String>,
    /// Whether GitHub marks it as a pre-release.
    pub prerelease: bool,
    /// Whether it is still a draft.
    pub draft: bool,
    /// The human page for it.
    pub html_url: Option<String>,
    /// When it was published, as GitHub's ISO string.
    pub published_at: Option<String>,
    /// The files attached to it.
    pub assets: Vec<Asset>,
}

impl Release {
    /// The asset whose name matches the target, when exactly one does.
    ///
    /// More than one match is `None`: a wrong guess installs the wrong program, and that
    /// is worse than saying "the release does not say which file is for you".
    #[must_use]
    pub fn asset_for(&self, target: &vn_core::target::Target) -> Option<&Asset> {
        let matches: Vec<&Asset> = self
            .assets
            .iter()
            .filter(|asset| target.matches(&asset.name))
            .collect();
        match matches.as_slice() {
            [only] => Some(only),
            _ => None,
        }
    }
}

/// A repository, as `owner/name`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    /// The owner or organisation.
    pub owner: String,
    /// The repository name.
    pub name: String,
}

impl Repo {
    /// Parse `owner/name`; `None` when it is not exactly two non-empty parts.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().trim_matches('/');
        let (owner, name) = text.split_once('/')?;
        if owner.is_empty() || name.is_empty() || name.contains('/') {
            return None;
        }
        Some(Self {
            owner: owner.to_owned(),
            name: name.to_owned(),
        })
    }

    /// The `owner/name` spelling.
    #[must_use]
    pub fn slug(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    /// The releases endpoint, newest first.
    #[must_use]
    pub fn releases_url(&self) -> String {
        format!(
            "https://api.github.com/repos/{}/{}/releases?per_page=20",
            self.owner, self.name
        )
    }

    /// The latest published release endpoint.
    #[must_use]
    pub fn latest_url(&self) -> String {
        format!(
            "https://api.github.com/repos/{}/{}/releases/latest",
            self.owner, self.name
        )
    }
}

/// Whether a name is a person's account or an organisation.
///
/// GitHub answers for the two at different endpoints, and asking the wrong one is a `404`
/// rather than an empty list, so which kind a name is has to be settled before listing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnerKind {
    /// A person's account.
    User,
    /// An organisation.
    Organisation,
}

impl OwnerKind {
    /// The endpoint that lists this kind's public repositories, one page at a time.
    #[must_use]
    pub fn repositories_url(self, owner: &str, page: u32) -> String {
        match self {
            Self::User => {
                format!("https://api.github.com/users/{owner}/repos?per_page=100&type=owner&page={page}")
            }
            Self::Organisation => {
                format!("https://api.github.com/orgs/{owner}/repos?per_page=100&type=public&page={page}")
            }
        }
    }
}

/// The endpoint that answers which kind a name is.
#[must_use]
pub fn owner_url(owner: &str) -> String {
    format!("https://api.github.com/users/{owner}")
}

/// One repository of an owner, as a listing reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    /// The repository name, without the owner.
    pub name: String,
    /// The URL `git clone` takes.
    pub clone_url: String,
}

/// Parse the answer to [`owner_url`].
///
/// # Errors
///
/// The answer is not JSON, or it does not name the type of account at all — which is what
/// GitHub sends for a name that does not exist.
pub fn parse_owner(json: &str) -> Result<OwnerKind, String> {
    let wire: WireOwner = serde_json::from_str(json).map_err(|error| error.to_string())?;
    match wire.kind.as_deref() {
        Some("Organization") => Ok(OwnerKind::Organisation),
        Some(_) => Ok(OwnerKind::User),
        None => Err("the answer does not say which kind of account it is".to_owned()),
    }
}

/// Parse one page of a repository listing.
///
/// An entry with no name or no clone URL is skipped rather than failing the page: one odd row
/// must not hide the ninety-nine that are usable.
///
/// # Errors
///
/// The answer is not JSON, or it is not a list.
pub fn parse_repositories(json: &str) -> Result<Vec<Repository>, String> {
    let wire: Vec<WireRepository> = serde_json::from_str(json).map_err(|error| error.to_string())?;
    Ok(wire
        .into_iter()
        .filter_map(|repository| {
            let name = repository.name?;
            let clone_url = repository.clone_url?;
            Some(Repository { name, clone_url })
        })
        .collect())
}

#[derive(Debug, Deserialize)]
struct WireOwner {
    #[serde(rename = "type", default)]
    kind: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WireRepository {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    clone_url: Option<String>,
}

/// Why a release list could not be read.
#[derive(Debug)]
pub enum GitHubError {
    /// The request itself failed.
    Http(HttpError),
    /// The answer was not the JSON shape expected.
    Parse(String),
}

impl std::fmt::Display for GitHubError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Http(error) => write!(formatter, "{error}"),
            Self::Parse(message) => write!(formatter, "the releases answer is not readable: {message}"),
        }
    }
}

impl std::error::Error for GitHubError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Http(error) => Some(error),
            Self::Parse(_) => None,
        }
    }
}

/// The releases of a repository, newest first.
///
/// A repository with no releases is an empty list, not an error.
///
/// # Errors
///
/// The request failed, or the answer is not the expected JSON.
pub fn releases(client: &Client, repo: &Repo) -> Result<Vec<Release>, GitHubError> {
    let reply = client.get(&repo.releases_url()).map_err(GitHubError::Http)?;
    if reply.status == 404 {
        return Ok(Vec::new());
    }
    if !reply.is_success() {
        return Err(GitHubError::Http(HttpError::Status {
            url: repo.releases_url(),
            status: reply.status,
        }));
    }
    parse_releases(&reply.body).map_err(GitHubError::Parse)
}

/// The latest published release, or `None` when there is none.
///
/// # Errors
///
/// The request failed, or the answer is not the expected JSON.
pub fn latest(client: &Client, repo: &Repo) -> Result<Option<Release>, GitHubError> {
    let reply = client.get(&repo.latest_url()).map_err(GitHubError::Http)?;
    if reply.status == 404 {
        return Ok(None);
    }
    if !reply.is_success() {
        return Err(GitHubError::Http(HttpError::Status {
            url: repo.latest_url(),
            status: reply.status,
        }));
    }
    let wire: WireRelease = serde_json::from_str(&reply.body)
        .map_err(|error| GitHubError::Parse(format!("{}: {error}", repo.latest_url())))?;
    Ok(Some(wire.into_release()))
}

/// Parse a releases array.
///
/// # Errors
///
/// The text is not a JSON array of releases.
pub fn parse_releases(json: &str) -> Result<Vec<Release>, String> {
    let wire: Vec<WireRelease> =
        serde_json::from_str(json).map_err(|error| format!("not a releases array: {error}"))?;
    Ok(wire.into_iter().map(WireRelease::into_release).collect())
}

#[derive(Debug, Deserialize)]
struct WireRelease {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<WireAsset>,
}

#[derive(Debug, Deserialize)]
struct WireAsset {
    #[serde(default)]
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    content_type: Option<String>,
}

impl WireRelease {
    fn into_release(self) -> Release {
        Release {
            tag: self.tag_name,
            name: self.name,
            notes: self
                .body
                .map(|body| vn_core::text::elide(&body, MAX_NOTES_CHARS).into_owned()),
            prerelease: self.prerelease,
            draft: self.draft,
            html_url: self.html_url,
            published_at: self.published_at,
            assets: self
                .assets
                .into_iter()
                .map(|asset| Asset {
                    name: asset.name,
                    size: asset.size,
                    download_url: asset.browser_download_url,
                    content_type: asset.content_type,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_core::target::{Arch, Os, Target};

    const SAMPLE: &str = r#"[
      {
        "tag_name": "v0.2.0",
        "name": "Second",
        "prerelease": false,
        "draft": false,
        "html_url": "https://github.com/vecnode/vn-core/releases/tag/v0.2.0",
        "published_at": "2026-12-04T00:00:00Z",
        "assets": [
          {"name": "app-0.2.0-windows-x86_64.zip", "size": 10, "browser_download_url": "https://example.com/win.zip", "content_type": "application/zip"},
          {"name": "app-0.2.0-linux-x86_64.zip", "size": 11, "browser_download_url": "https://example.com/linux.zip", "content_type": "application/zip"}
        ]
      }
    ]"#;

    #[test]
    fn a_repository_parses_only_as_two_parts() {
        assert_eq!(
            Repo::parse("vecnode/vn-core"),
            Some(Repo {
                owner: "vecnode".to_owned(),
                name: "vn-core".to_owned()
            })
        );
        assert!(Repo::parse("vecnode").is_none());
        assert!(Repo::parse("a/b/c").is_none());
    }

    #[test]
    fn the_sample_parses_and_keeps_its_assets() {
        let releases = parse_releases(SAMPLE).expect("the sample is valid");
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].tag, "v0.2.0");
        assert_eq!(releases[0].assets.len(), 2);
        assert_eq!(releases[0].assets[1].size, 11);
    }

    #[test]
    fn the_release_body_is_kept_and_capped() {
        let body = "x".repeat(MAX_NOTES_CHARS + 100);
        let json = format!(r#"[{{"tag_name":"v1","body":"{body}"}}]"#);
        let releases = parse_releases(&json).expect("valid");
        let notes = releases[0].notes.as_ref().expect("the body is kept");
        assert!(notes.chars().count() <= MAX_NOTES_CHARS, "the cap holds");
        assert!(notes.ends_with('…'), "a cut says it is one");
    }

    #[test]
    fn the_asset_for_a_target_is_the_one_that_names_it() {
        let release = &parse_releases(SAMPLE).expect("valid")[0];
        let windows = Target {
            os: Os::Windows,
            arch: Arch::X64,
        };
        assert_eq!(
            release.asset_for(&windows).map(|asset| asset.name.as_str()),
            Some("app-0.2.0-windows-x86_64.zip")
        );
        let macos = Target {
            os: Os::MacOs,
            arch: Arch::Arm64,
        };
        assert_eq!(release.asset_for(&macos), None);
    }

    #[test]
    fn a_missing_field_does_not_break_the_parse() {
        let releases = parse_releases(r#"[{"tag_name":"v1"}]"#).expect("permissive");
        assert_eq!(releases[0].tag, "v1");
        assert!(!releases[0].prerelease);
        assert!(releases[0].assets.is_empty());
    }

    #[test]
    fn text_that_is_not_a_releases_array_is_an_error() {
        assert!(parse_releases("{}").is_err());
    }

    #[test]
    fn an_account_and_an_organisation_ask_different_endpoints() {
        assert!(
            OwnerKind::User
                .repositories_url("ana", 2)
                .contains("/users/ana/repos")
        );
        assert!(
            OwnerKind::Organisation
                .repositories_url("vecnode", 2)
                .contains("/orgs/vecnode/repos")
        );
        assert!(OwnerKind::User.repositories_url("ana", 2).ends_with("page=2"));
        assert_eq!(owner_url("ana"), "https://api.github.com/users/ana");
    }

    #[test]
    fn the_account_kind_is_read_from_the_answer() {
        assert_eq!(
            parse_owner(r#"{"login":"ana","type":"Organization"}"#),
            Ok(OwnerKind::Organisation)
        );
        assert_eq!(
            parse_owner(r#"{"login":"ana","type":"User"}"#),
            Ok(OwnerKind::User)
        );
        assert!(parse_owner(r#"{"message":"Not Found"}"#).is_err());
    }

    #[test]
    fn a_listing_skips_a_row_it_cannot_use_and_keeps_the_rest() {
        let json = r#"[
            {"name":"a","clone_url":"https://github.com/ana/a.git"},
            {"name":"b"},
            {"clone_url":"https://github.com/ana/c.git"},
            {"name":"d","clone_url":"https://github.com/ana/d.git","fork":true}
        ]"#;
        let repositories = parse_repositories(json).expect("a listing");
        assert_eq!(
            repositories,
            vec![
                Repository {
                    name: "a".to_owned(),
                    clone_url: "https://github.com/ana/a.git".to_owned(),
                },
                Repository {
                    name: "d".to_owned(),
                    clone_url: "https://github.com/ana/d.git".to_owned(),
                },
            ]
        );
        assert!(parse_repositories("{}").is_err());
    }
}
