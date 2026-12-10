//! The GitHub backup: list a public account or organisation, then clone or update it all.
//!
//! The endpoints and the row are `vn_net::github`'s data; the fetch goes through the strict
//! client, so a listing is subject to the same address policy as a download. The cloning and
//! the updating are `git`'s own command line, streamed through the platform's runner.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use vn_core::output::LogEntry;
use vn_net::github::{OwnerKind, Repository, owner_url, parse_owner, parse_repositories};
use vn_platform::runner;

use crate::domain::state::JobOutcome;
use crate::host::media;

/// What one sync did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Summary {
    /// Repositories cloned for the first time.
    pub cloned: usize,
    /// Repositories that already existed and were updated.
    pub pulled: usize,
    /// Repositories that could not be brought in.
    pub failed: usize,
}

/// Clone or update every public repository of every owner into `target`.
///
/// # Errors
///
/// No owner was named, an owner does not resolve, the listing failed, or `target` cannot be
/// created.
pub fn sync(
    owners: &[String],
    target: &Path,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(LogEntry),
) -> anyhow::Result<Summary> {
    if owners.is_empty() {
        anyhow::bail!("nenhuma conta ou organização foi indicada");
    }
    std::fs::create_dir_all(target)
        .map_err(|error| anyhow::anyhow!("não consegui criar {}: {error}", target.display()))?;
    let mut summary = Summary::default();
    for owner in owners {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let kind = resolve(owner, cancel)?;
        let repositories = list(owner, kind, cancel)?;
        report(LogEntry::Info(format!(
            "[GIT] {owner} · {} repositório(s) público(s)",
            repositories.len()
        )));
        for repository in repositories {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            match sync_one(&repository, target, cancel, report) {
                Ok(true) => summary.cloned += 1,
                Ok(false) => summary.pulled += 1,
                Err(error) => {
                    summary.failed += 1;
                    report(LogEntry::Error(format!("[GIT] {} · {error}", repository.name)));
                }
            }
        }
    }
    Ok(summary)
}

/// Whether a name is an account or an organisation.
///
/// # Errors
///
/// The name does not exist, or GitHub could not be read.
pub fn resolve(owner: &str, cancel: &AtomicBool) -> anyhow::Result<OwnerKind> {
    let text = fetch(&owner_url(owner), cancel)?;
    parse_owner(&text).map_err(|error| anyhow::anyhow!("{error}"))
}

/// Every public repository of one owner, one page at a time.
fn list(owner: &str, kind: OwnerKind, cancel: &AtomicBool) -> anyhow::Result<Vec<Repository>> {
    let mut repositories = Vec::new();
    let mut seen = BTreeSet::new();
    for page in 1..=50 {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let text = fetch(&kind.repositories_url(owner, page), cancel)?;
        let parsed = parse_repositories(&text)
            .map_err(|error| anyhow::anyhow!("GitHub respondeu com algo ilegível: {error}"))?;
        if parsed.is_empty() {
            break;
        }
        for repository in parsed {
            if seen.insert(repository.name.clone()) {
                repositories.push(repository);
            }
        }
    }
    repositories.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(repositories)
}

/// Clone one repository, or pull it when the folder already is one.
///
/// Returns whether it was cloned (true) or pulled (false).
fn sync_one(
    repository: &Repository,
    target: &Path,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(LogEntry),
) -> anyhow::Result<bool> {
    let folder = target.join(&repository.name);
    if folder.join(".git").is_dir() {
        let args = vn_platform::git::pull_argv(&folder);
        let outcome = runner::run_streaming("git", &args, None, &[], cancel, report);
        if outcome != JobOutcome::Ok {
            anyhow::bail!("o pull não terminou ({outcome:?})");
        }
        return Ok(false);
    }
    if folder.exists() {
        anyhow::bail!("{} existe e não é um repositório git", folder.display());
    }
    if let Some(parent) = folder.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| anyhow::anyhow!("não consegui criar {}: {error}", parent.display()))?;
    }
    let args = vn_platform::git::clone_argv(&repository.clone_url, &folder)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    let outcome = runner::run_streaming("git", &args, None, &[], cancel, report);
    if outcome != JobOutcome::Ok {
        anyhow::bail!("o clone não terminou ({outcome:?})");
    }
    Ok(true)
}

/// Read one GitHub URL through the strict client.
///
/// A `GITHUB_TOKEN` in the environment is used when it is there — it lifts the anonymous rate
/// limit — and is never written to the log, the window or an error message.
fn fetch(url: &str, cancel: &AtomicBool) -> anyhow::Result<String> {
    let token = std::env::var("GITHUB_TOKEN")
        .ok()
        .map(|token| token.trim().to_owned())
        .filter(|token| !token.is_empty());
    let authorization = token.map(|token| format!("Bearer {token}"));
    let mut headers = vec![("Accept", "application/vnd.github+json")];
    if let Some(value) = &authorization {
        headers.push(("Authorization", value.as_str()));
    }
    media::get_text(url, &headers, cancel)
        .map_err(|error| anyhow::anyhow!("não consegui falar com o GitHub: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_kinds_of_owner_ask_different_endpoints() {
        assert!(
            OwnerKind::User
                .repositories_url("ana", 1)
                .contains("/users/ana/repos")
        );
        assert!(
            OwnerKind::Organisation
                .repositories_url("vecnode", 1)
                .contains("/orgs/vecnode/repos")
        );
    }
}
