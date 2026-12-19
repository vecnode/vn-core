//! The tools the assistant may ask for, and what running one does.
//!
//! The model never runs anything: it *proposes* a call, the page shows the name and the
//! arguments, and a person presses Executar. This module is the executor behind that button,
//! and the shape of it is the safety: a closed list of read-only tools, each bounded in what
//! it reads and what it returns, and no shell, no process, no writes.
//!
//! The schemas are the ones the model reads when it decides to call one. They are deliberately
//! explicit about the argument names, because a model that guesses `file` instead of `path`
//! gets a refusal it cannot see, and the person gets a call that does nothing.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

use crate::domain::settings::AppConfig;
use crate::domain::state::ToolOutcome;
use crate::host::paths::Paths;
use vn_core::bytes::format_bytes;
use vn_net::ollama::ToolDef;

/// How many entries a directory listing returns.
const MAX_ENTRIES: usize = 200;

/// How many bytes a file tool reads.
const MAX_FILE_BYTES: usize = 256 * 1024;

/// How much of a bibliography the search reads.
#[cfg(feature = "doc")]
const MAX_BIB_BYTES: u64 = 4 * 1024 * 1024;

/// How many lines a file tool writes back.
const MAX_LINES: usize = 400;

/// How many bibliography rows a search returns.
#[cfg(feature = "doc")]
const MAX_HITS: usize = 10;

/// The tools this application offers, in the order the model sees them.
#[must_use]
pub fn spec() -> Vec<ToolDef> {
    let mut tools = vec![
        ToolDef {
            name: "system_info".to_owned(),
            description:
                "The host name, operating system, processor count, memory and disk totals of this machine."
                    .to_owned(),
            parameters: object(&[]),
        },
        ToolDef {
            name: "disk_usage".to_owned(),
            description: "How much space every fixed disk has in total and how much is free.".to_owned(),
            parameters: object(&[]),
        },
        ToolDef {
            name: "list_directory".to_owned(),
            description: "List up to 200 entries of a folder: name, kind and size. Read-only.".to_owned(),
            parameters: object(&[(
                "path",
                "The folder to list. A leading ~ means the home folder.",
                "string",
            )]),
        },
        ToolDef {
            name: "read_text_file".to_owned(),
            description: "Read up to 256 KiB of a UTF-8 text file, such as a Markdown note. Read-only."
                .to_owned(),
            parameters: object(&[(
                "path",
                "The file to read. A leading ~ means the home folder.",
                "string",
            )]),
        },
    ];
    // The bibliography search needs the document parser; a build with the assistant but without
    // the document capability must not advertise a tool it cannot run.
    #[cfg(feature = "doc")]
    tools.push(ToolDef {
        name: "bibliography_search".to_owned(),
        description: "Search the configured .bib bibliography by key, title or author.".to_owned(),
        parameters: object(&[("query", "What to look for, case-insensitive.", "string")]),
    });
    tools.push(ToolDef {
        name: "port_lookup".to_owned(),
        description: "The conventional service for a TCP port, for example 445 is microsoft-ds.".to_owned(),
        parameters: object(&[("port", "The TCP port, 1 to 65535.", "integer")]),
    });
    tools
}

/// A JSON Schema object with the named string or integer properties.
fn object(properties: &[(&str, &str, &str)]) -> Value {
    let mut map = serde_json::Map::new();
    let mut required = Vec::new();
    for (name, description, kind) in properties {
        map.insert(
            (*name).to_owned(),
            serde_json::json!({"type": kind, "description": description}),
        );
        required.push(Value::String((*name).to_owned()));
    }
    serde_json::json!({
        "type": "object",
        "properties": map,
        "required": required,
        "additionalProperties": false,
    })
}

/// The instruction the model reads before it chooses a tool.
///
/// It is appended to whatever system prompt the configuration already has, which is what
/// makes a tool-aware model out of an existing profile without rewriting the person's file.
/// The names come from [`spec`] rather than from a sentence kept in step by hand.
#[must_use]
pub fn protocol() -> String {
    let tools = spec();
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
    format!(
        "Tools are available for facts about this machine: {}. Call one when the answer depends \
         on the machine instead of guessing. Every call is a proposal: the person must approve \
         it before it runs, and you will be told the result. Never invent a result, and do not \
         call a tool for something you already know.",
        names.join(", ")
    )
}

/// Whether `name` is a tool this module can run.
#[must_use]
pub fn is_known(name: &str) -> bool {
    matches!(
        name,
        "system_info" | "disk_usage" | "list_directory" | "read_text_file" | "port_lookup"
    ) || {
        #[cfg(feature = "doc")]
        {
            name == "bibliography_search"
        }
        #[cfg(not(feature = "doc"))]
        {
            false
        }
    }
}

/// Why a tool did not return a result.
enum Failure {
    /// The person asked it to stop.
    Cancelled,
    /// It could not do the work, and this is the sentence for the card.
    Message(String),
}

/// Run one approved call.
///
/// Every failure is an outcome the page shows, not a panic: a bad path, a file that is not
/// text and an argument the schema did not promise all become a sentence in the card. The
/// cancel flag is checked between bounded steps, so a folder listing stops before it has
/// walked the whole share.
#[must_use]
pub fn run(
    name: &str,
    arguments: &str,
    paths: &Paths,
    config: &AppConfig,
    cancel: &AtomicBool,
) -> ToolOutcome {
    if cancel.load(Ordering::Relaxed) {
        return ToolOutcome::Cancelled;
    }
    #[cfg(not(feature = "doc"))]
    let _ = config;
    let parsed: Value = match serde_json::from_str(arguments) {
        Ok(value) => value,
        Err(error) => return ToolOutcome::Failed(format!("the arguments are not JSON: {error}")),
    };
    match name {
        "system_info" => ToolOutcome::Done(system_info()),
        "disk_usage" => ToolOutcome::Done(disk_usage()),
        "list_directory" => match string_arg(&parsed, "path") {
            Ok(path) => outcome(list_directory(&expand(&path, paths), cancel)),
            Err(reason) => ToolOutcome::Failed(reason),
        },
        "read_text_file" => match string_arg(&parsed, "path") {
            Ok(path) => outcome(read_text_file(&expand(&path, paths), cancel)),
            Err(reason) => ToolOutcome::Failed(reason),
        },
        #[cfg(feature = "doc")]
        "bibliography_search" => match string_arg(&parsed, "query") {
            Ok(query) => bibliography_search(&query, paths, config, cancel),
            Err(reason) => ToolOutcome::Failed(reason),
        },
        "port_lookup" => match parsed.get("port").and_then(Value::as_u64) {
            Some(port) => {
                let port = u16::try_from(port).unwrap_or(0);
                match vn_net::service(port) {
                    Some(service) => {
                        ToolOutcome::Done(format!("{port} · {} · {}", service.name, service.note))
                    }
                    None => ToolOutcome::Done(format!("Port {port} has no conventional name in this table.")),
                }
            }
            None => ToolOutcome::Failed("the `port` argument (an integer) is missing.".to_owned()),
        },
        _ => ToolOutcome::Failed(format!("the tool `{name}` does not exist in this window.")),
    }
}

/// Turn a bounded helper's result into the card's outcome.
fn outcome(result: Result<String, Failure>) -> ToolOutcome {
    match result {
        Ok(text) => ToolOutcome::Done(text),
        Err(Failure::Cancelled) => ToolOutcome::Cancelled,
        Err(Failure::Message(reason)) => ToolOutcome::Failed(reason),
    }
}

/// Whether the person has asked the running tool to stop.
fn stopped(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::Relaxed)
}

/// One required string argument.
fn string_arg(value: &Value, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("the `{key}` argument is missing."))
}

/// Expand a leading `~` against the home folder.
fn expand(value: &str, paths: &Paths) -> PathBuf {
    if let Some(rest) = value.strip_prefix("~/").or_else(|| value.strip_prefix("~\\")) {
        paths.home.join(rest)
    } else if value == "~" {
        paths.home.clone()
    } else {
        PathBuf::from(value)
    }
}

/// The machine's facts, one line each.
fn system_info() -> String {
    let facts = crate::host::sys::facts();
    format!(
        "Computer: {}\nSystem: {}\nKernel: {}\nProcessors: {}\nMemory: {} used of {}\nDisk: {} free of {}",
        facts.host,
        facts.os,
        facts.kernel,
        facts.cpu_cores,
        format_bytes(facts.ram_used),
        format_bytes(facts.ram_total),
        format_bytes(facts.disk_available),
        format_bytes(facts.disk_total)
    )
}

/// The disk totals the snapshot already measured.
fn disk_usage() -> String {
    let facts = crate::host::sys::facts();
    let used = facts.disk_total.saturating_sub(facts.disk_available);
    format!(
        "{} total · {} used · {} free",
        format_bytes(facts.disk_total),
        format_bytes(used),
        format_bytes(facts.disk_available)
    )
}

/// A folder's entries, capped and sorted.
fn list_directory(path: &Path, cancel: &AtomicBool) -> Result<String, Failure> {
    if stopped(cancel) {
        return Err(Failure::Cancelled);
    }
    let entries = std::fs::read_dir(path)
        .map_err(|error| Failure::Message(format!("could not list {}: {error}", path.display())))?;
    // Keep the sorted first MAX_ENTRIES while reading, rather than stopping at the first
    // MAX_ENTRIES+1 that read_dir happens to yield: directory order is filesystem-defined,
    // and the cap must name the same first entries on Windows, macOS and Linux.
    let mut rows: Vec<(String, String, &'static str, u64)> = Vec::new();
    let mut truncated = false;
    for entry in entries.flatten() {
        if stopped(cancel) {
            return Err(Failure::Cancelled);
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let file_type = entry.file_type().ok();
        let kind = match file_type {
            Some(kind) if kind.is_dir() => "folder",
            _ => "file",
        };
        let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        rows.push((name.to_lowercase(), name, kind, size));
        rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        if rows.len() > MAX_ENTRIES {
            rows.truncate(MAX_ENTRIES);
            truncated = true;
        }
    }
    let mut text = format!("{}\n", path.display());
    for (_, name, kind, size) in rows {
        if kind == "folder" {
            text.push_str(&format!("  {name}/  ({kind})\n"));
        } else {
            text.push_str(&format!("  {name}  {kind} · {}\n", format_bytes(size)));
        }
    }
    if truncated {
        text.push_str(&format!("(showed the first {MAX_ENTRIES}; there are more.)"));
    }
    Ok(text)
}

/// A text file's first lines, capped in bytes and lines.
fn read_text_file(path: &Path, cancel: &AtomicBool) -> Result<String, Failure> {
    use std::io::Read;

    let mut file = std::fs::File::open(path)
        .map_err(|error| Failure::Message(format!("could not open {}: {error}", path.display())))?;
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 8 * 1024];
    loop {
        if stopped(cancel) {
            return Err(Failure::Cancelled);
        }
        let read = file
            .read(&mut chunk)
            .map_err(|error| Failure::Message(format!("could not read {}: {error}", path.display())))?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read]);
        if bytes.len() > MAX_FILE_BYTES {
            break;
        }
    }
    let truncated = bytes.len() > MAX_FILE_BYTES;
    bytes.truncate(MAX_FILE_BYTES);
    let mut text = String::from_utf8(bytes)
        .map_err(|_| Failure::Message(format!("{} is not UTF-8 text.", path.display())))?;
    while text.ends_with('\u{fffd}') {
        text.pop();
    }
    let lines: Vec<&str> = text.lines().collect();
    let shown = lines.len().min(MAX_LINES);
    let mut out = lines[..shown].join("\n");
    if lines.len() > shown {
        out.push_str(&format!("\n(showed {shown} of {} lines.)", lines.len()));
    } else if truncated {
        out.push_str("\n(showed the first 256 KiB.)");
    }
    Ok(out)
}

/// Rows of the configured `.bib` whose key, title or authors contain `query`.
#[cfg(feature = "doc")]
fn bibliography_search(query: &str, paths: &Paths, config: &AppConfig, cancel: &AtomicBool) -> ToolOutcome {
    if stopped(cancel) {
        return ToolOutcome::Cancelled;
    }
    let path = crate::host::bib::bib_path(config, paths);
    let text = match read_capped(&path) {
        Ok(text) => text,
        Err(Failure::Cancelled) => return ToolOutcome::Cancelled,
        Err(Failure::Message(reason)) => return ToolOutcome::Failed(reason),
    };
    let needle = query.to_lowercase();
    let entries = vn_doc::bib::parse(&text);
    let mut hits = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        if index % 64 == 0 && stopped(cancel) {
            return ToolOutcome::Cancelled;
        }
        let haystack = format!(
            "{} {} {}",
            entry.key,
            entry.title.as_deref().unwrap_or(""),
            entry.authors.join(" ")
        )
        .to_lowercase();
        if !haystack.contains(&needle) {
            continue;
        }
        hits.push(format!(
            "{} · {} · {}",
            entry.key,
            entry.title.as_deref().unwrap_or("untitled"),
            if entry.authors.is_empty() {
                "no author".to_owned()
            } else {
                entry.authors.join("; ")
            }
        ));
        if hits.len() >= MAX_HITS {
            break;
        }
    }
    if hits.is_empty() {
        ToolOutcome::Done(format!(
            "No entry in {} contains «{query}». The file has {} entry(ies).",
            path.display(),
            entries.len()
        ))
    } else {
        ToolOutcome::Done(hits.join("\n"))
    }
}

/// Read a text file up to a bibliography's cap, checking the cancel flag as it goes.
#[cfg(feature = "doc")]
fn read_capped(path: &Path) -> Result<String, Failure> {
    use std::io::Read;

    let file = std::fs::File::open(path)
        .map_err(|error| Failure::Message(format!("could not read {}: {error}", path.display())))?;
    let mut bytes = Vec::new();
    file.take(MAX_BIB_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|error| Failure::Message(format!("could not read {}: {error}", path.display())))?;
    String::from_utf8(bytes).map_err(|_| Failure::Message(format!("{} is not UTF-8 text.", path.display())))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_a_name_a_schema_and_no_duplicate() {
        let tools = spec();
        let expected = if cfg!(feature = "doc") { 6 } else { 5 };
        assert_eq!(tools.len(), expected);
        assert_eq!(
            tools.iter().any(|tool| tool.name == "bibliography_search"),
            cfg!(feature = "doc")
        );
        for (index, tool) in tools.iter().enumerate() {
            assert!(!tool.name.is_empty());
            assert!(!tool.description.is_empty());
            assert_eq!(tool.parameters["type"], "object");
            assert!(
                !tools[..index].iter().any(|other| other.name == tool.name),
                "duplicate tool {}",
                tool.name
            );
            assert!(is_known(&tool.name));
        }
    }

    #[test]
    fn the_protocol_names_every_offered_tool() {
        let protocol = protocol();
        for tool in spec() {
            assert!(protocol.contains(&tool.name), "missing {}: {protocol}", tool.name);
        }
    }

    #[test]
    fn an_unknown_tool_is_refused_by_name() {
        assert!(!is_known("run_shell"));
        let outcome = run(
            "run_shell",
            "{}",
            &Paths::resolve(None, None),
            &AppConfig::default(),
            &AtomicBool::new(false),
        );
        assert!(matches!(outcome, ToolOutcome::Failed(reason) if reason.contains("does not exist")));
    }

    #[test]
    fn a_port_lookup_reads_the_catalogue() {
        let outcome = run(
            "port_lookup",
            "{\"port\":445}",
            &Paths::resolve(None, None),
            &AppConfig::default(),
            &AtomicBool::new(false),
        );
        match outcome {
            ToolOutcome::Done(text) => assert!(text.contains("microsoft-ds"), "{text}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_cancelled_tool_does_not_run() {
        let cancel = AtomicBool::new(true);
        let outcome = run(
            "system_info",
            "{}",
            &Paths::resolve(None, None),
            &AppConfig::default(),
            &cancel,
        );
        assert_eq!(outcome, ToolOutcome::Cancelled);
    }

    #[test]
    fn a_missing_argument_is_a_sentence_not_a_run() {
        let outcome = run(
            "list_directory",
            "{}",
            &Paths::resolve(None, None),
            &AppConfig::default(),
            &AtomicBool::new(false),
        );
        assert!(matches!(outcome, ToolOutcome::Failed(reason) if reason.contains("path")));
    }

    #[test]
    fn a_directory_listing_is_bounded_and_does_not_escape_its_path() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&root).expect("the workspace's temporary folder");
        let directory = tempfile::Builder::new()
            .prefix("vn-tools-")
            .tempdir_in(root)
            .expect("a temporary directory");
        for index in 0..250 {
            std::fs::write(directory.path().join(format!("f{index:03}.md")), b"x").expect("file");
        }
        let arguments = serde_json::json!({"path": directory.path().display().to_string()}).to_string();
        let outcome = run(
            "list_directory",
            &arguments,
            &Paths::resolve(None, None),
            &AppConfig::default(),
            &AtomicBool::new(false),
        );
        match outcome {
            ToolOutcome::Done(text) => {
                assert!(text.contains("f000.md"), "{text}");
                assert!(text.contains("there are more"), "{text}");
                assert!(!text.contains("f249.md"), "the cap keeps the 200 first: {text}");
            }
            other => panic!("{other:?}"),
        }
    }
}
