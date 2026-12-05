# The log

One logger per process, one file per application, one live view per window. The design is
three layers because the three questions are different: **what a record is** (pure),
**where it goes** (the machine), and **how it is read** (the frame).

```
vn-core::log        Level, Record, Line, Filter, Directive    pure, no clock, no I/O
      ▲
vn-platform::log    LogConfig, LogHandle, tail                writer thread, file, clock
      ▲
vn-shell::logs      Logs                                     bounded view, filters, search
```

The facade is the `log` crate, already used by every crate in the suite. A record's
`target` is the module path, which is why a filter such as `vn_net::http=warn` is a filter
over modules and not a second logging system.

## The line

Text, the default:

```text
2026-12-05T10:43:14.123Z INFO  vn_net::http: GET https://example.invalid
```

```
<timestamp with milliseconds> <LEVEL padded to 5> <target>: <message>
```

`vn_core::log::parse_line` reads it back into a borrowed `Line` (no allocation). A line
that is not this shape is refused, not guessed; `tail` skips it.

JSONL, with `LogConfig::json()`:

```json
{"time_unix_ms":1764921794123,"time":"2026-12-05T10:43:14.123Z","level":"INFO","target":"vn_net::http","message":"GET https://example.invalid","file":"crates/vn-net/src/http.rs","line":142}
```

The field names are the contract `tail` reads. A record with no source location writes
`null` for `file` and `line`.

## The writer

`log::info!` formats the record on the caller's thread and hands it to a writer thread
through a bounded queue (`CHANNEL_CAPACITY`, 4 096). The hand-over is `try_send`:

- the queue has room: the record is written;
- the queue is full, or the writer is gone: the record is **dropped and counted**. The
  caller never waits. `LogHandle::dropped()` is the count, the Log page shows it, and a
  log with a gap says so instead of pretending.

The writer batches up to 256 records, writes once, flushes once, and echoes to stderr when
`mirror_stderr` is on (development). Rotation happens on the writer thread, so a frame never
pays for a rename. A message longer than `MAX_MESSAGE_CHARS` is elided once, at the door.

This is the "real-time safe" contract of `docs/UPSTREAM-CANDIDATES.md` §3 applied to a
side effect: the frame's call is class F (format and a bounded send), the writer is class
P (bounded batches), and the file is class A (an action the person can wait for at exit).

## Levels and directives

| Level | Means |
| --- | --- |
| `error` | something failed |
| `warn` | worth looking at, did not fail |
| `info` | ordinary progress |
| `debug` | detail a developer asked for |
| `trace` | detail for one module at a time |

The filter's default is the level the application installs (`warn` in a release window,
`info` in a development one). A directive raises or lowers one target:

```text
RUST_LOG=info,vn_net::http=debug,vn_platform::log=warn
```

Matching rules, each tested:

- the **longest** matching target wins, so the second directive above beats the first for
  `vn_platform::log`;
- a target matches only at a module boundary: `vn_net` covers `vn_net::http` and not
  `vn_network`;
- a token that is neither a level nor `target=level` is reported through
  `vn_core::Problems` and skipped. One typo does not disable the rest, and it is not
  silent.

`init(app, dir, level)` reads `RUST_LOG` and keeps the old signature. `init_with` takes the
whole `LogConfig` for an application that wants JSONL, a different retention, or a fixed
directive set.

## The file

`<data>/logs/<app>.log`, beside the application's data, so "send me the log" is one file a
person can find.

- Rotation at `LogConfig::max_bytes` (8 MiB by default), keeping `keep` previous files
  (`<app>.log.1` … `<app>.log.N`, default 3).
- The writer closes the file before renaming it: an open file cannot be moved on Windows.
- The first install in a process owns the stream. A second `init` returns a handle naming
  the same file and counter but no stream; a process has one log.

## Following it

**In the window.** `vn_shell::logs::Logs` keeps the last 5 000 records (a `Window`, so it
allocates once), drains the writer's bounded queue with `try_recv` (at most 4 096 records,
the queue's own capacity), and draws at most 400 rows.
The toolbar filters by level (a floor chip), by module (a target prefix), and by a folded
search that finds `ação` from `acao`. Follow, pause, newest-first, clear and "reveal file"
are there. The view requests a repaint every 500 ms while it is open; it never blocks on a
file and never reads one on a paint pass.

Pausing stops the drain, not the writer. The writer's file still has every record; the
queue is bounded, so a long pause loses the oldest live records first, and the dropped
counter is the truth about it.

**From a terminal.** `vn-platform::log::tail(path, offset, max_bytes)` returns
`Tail { records, offset, reset }`:

- only complete lines are returned; an unfinished last line is left for the next call;
- `offset` is where the next call starts;
- a file shorter than the offset was truncated or rotated: `reset` is `true`, the read
  starts at the beginning, and the caller re-reads instead of guessing;
- `max_bytes` bounds one call. A single line longer than the budget is not read at all.

A CLI follows a running window with:

```rust
let mut offset = 0;
loop {
    std::thread::sleep(Duration::from_millis(250));
    let chunk = vn_platform::log::tail(&path, offset, 256 * 1024)?;
    for record in &chunk.records { println!("{record}"); }
    offset = chunk.offset;
}
```

No socket, no second log file, no protocol. The file is the transport.

**A panic.** `init_with` installs a hook that writes one `ERROR` record under the target
`panic`, with the message and `file:line`, then calls the previous hook. A crash is in the
same file as the records that led to it.

## What not to log

The logger does not redact. A log that hides what it was given is worse than one that does
not, and a redactor that guesses turns a token into a plausible-looking secret.

- log identifiers, paths of the application's own folders, counts, durations and states;
- never a token, a password, a cookie, an authorization header, or a URL with credentials
  in it;
- a document's text is the document's content, not a log line;
- `vn_core::text::safe` is for what a *screen* draws, not for what the file stores. The
  file is for a person debugging; the screen is for a person reading.

## Limits

| Budget | Value | Where |
| --- | --- | --- |
| records waiting for the writer | 4 096 | `CHANNEL_CAPACITY` |
| one message | 4 096 characters | `MAX_MESSAGE_CHARS` |
| one text line read | 64 KiB | `vn_core::log::MAX_LINE_BYTES` |
| records in the window | 5 000 | `vn_shell::logs::CAPACITY` |
| rows drawn per frame | 400 | `vn_shell::logs::VISIBLE` |
| file before rotation | 8 MiB | `MAX_LOG_BYTES` |
| rotated files kept | 3 | `LogConfig::keep` |

## What it is not

- not a network sink: no syslog, no OpenTelemetry, no remote endpoint;
- not a metrics system: a counter belongs in `vn_core::window`, not in a log line;
- not an audit log: an append-only, hash-chained record is `vn_platform::journal`
  (candidate, see `docs/UPSTREAM-CANDIDATES.md` wave five);
- not a second dependency: the writer uses `std` and the `log` facade the suite already
  had.
