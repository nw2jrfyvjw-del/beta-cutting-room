//! The shared job file on a factory server (`beta-marker serve` with `BETA_JOB_FILE`):
//! file storage with a journal, users and sign-in, roles, who did what, and writes from several
//! people at once.
//!
//! - Storage: one process writes the file; the journal is the commit point.
//! - Users (`BETA_JOB_USERS`): a JSON users file. People sign in with a name and password (the
//!   app); scripts and ERP links use a per-user API token. A missing or empty users file starts
//!   first-run setup: the server prints a one-time setup code, and the first person to enter it
//!   in the app becomes the admin (C14-01). A bad users file stops the server at start with the
//!   entry named; a bad edit while it runs keeps the last good list (C14-18).
//! - Roles decide which commands a user may run ([`op_allowed`]); the app shows the same rules.
//! - The signed-in user and the server date are recorded, never a name or date the caller sends
//!   (C14-19).
//! - Several people: a write made on an older revision is applied to the latest project unless
//!   it changes or names a record that someone else changed since (C14-61). Cells of one order
//!   grid merge (C15-14). A page's own earlier writes never conflict with it, and a write by the
//!   same person on another screen is named as "you" (C15-03).
//! - Changes, not the project: a reply and a poll carry only the records and parts changed since
//!   the caller's revision ([`delta`], C15-04). A resend of a request id is answered, not applied
//!   twice (C15-03). The change log survives a restart (`<job file>.changes`).
//! - Sign-in limits per computer, per name and computer, and per name (C15-02, C15-09): no
//!   outsider can keep a user locked out of the computers they normally use; password hashing
//!   runs outside every lock and at most [`HASH_SLOTS`] at a time.
use crate::*;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant, SystemTime},
};

static LOCK: Mutex<()> = Mutex::new(());

/// Opt-in diagnostic spans. Disabled saves allocate no timing records and write no logs.
struct WriteTiming {
    kind: &'static str,
    revision: u64,
    clock: Option<(Instant, Instant)>,
    spans: Vec<(&'static str, u128)>,
}
impl WriteTiming {
    fn new(kind: &'static str, revision: u64) -> Self {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let enabled =
            *ENABLED.get_or_init(|| std::env::var("BETA_WRITE_TIMING").as_deref() == Ok("1"));
        let now = enabled.then(Instant::now);
        Self {
            kind,
            revision,
            clock: now.map(|t| (t, t)),
            spans: Vec::new(),
        }
    }
    fn mark(&mut self, name: &'static str) {
        if let Some((_, previous)) = self.clock.as_mut() {
            let now = Instant::now();
            self.spans
                .push((name, now.duration_since(*previous).as_micros()));
            *previous = now;
        }
    }
}
impl Drop for WriteTiming {
    fn drop(&mut self) {
        if let Some((start, _)) = self.clock {
            eprintln!(
                "BETA_WRITE_TIMING {}",
                json!({"kind": self.kind, "revision": self.revision, "total_us": start.elapsed().as_micros(), "spans_us": self.spans})
            );
        }
    }
}

fn pending(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".journal");
    PathBuf::from(p)
}
/// The job file's project with every change of its journal, read only. A journal that cannot
/// be used (damaged, or of another version of the job file) is an error that says why (C16-11).
pub fn load(path: &Path) -> Result<Project> {
    let loaded = journal::read_job(path)?;
    if let Some(text) = journal::refusal(path, &loaded) {
        bail!(text);
    }
    Ok(loaded.project)
}

// ----- Change journal (C15-04; fix16b C16-10, C16-11): see journal.rs. -----
#[path = "journal.rs"]
mod journal;
pub use journal::{
    Backup, JobStart, OpenMode, Storage, backup, backup_files, backup_name, check_job,
    choose_recovery, lock_job, open_job, restore, start_problem, write_backup,
};
#[cfg(test)]
pub(crate) use journal::{CRASH_AFTER_PERSIST, FAIL_WRITE, fold_now, write_journal_for_test};
use journal::{WAL, commit, wal_path};

// ----- Project cache: polling clients ask for the revision every few seconds. -----

type Stamp = (Option<SystemTime>, u64, bool, u64);
fn stamp(path: &Path) -> Stamp {
    let meta = fs::metadata(path).ok();
    (
        meta.as_ref().and_then(|m| m.modified().ok()),
        meta.map_or(0, |m| m.len()),
        pending(path).exists(),
        fs::metadata(wal_path(path)).map_or(0, |m| m.len()),
    )
}
struct Cached {
    stamp: Stamp,
    project: Arc<Project>,
}
static CACHE: Mutex<BTreeMap<PathBuf, Cached>> = Mutex::new(BTreeMap::new());

/// The current project, read from the file only when the file changed. While this process
/// writes (it holds [`LOCK`]), the files are half-way and the cache is the truth: the writer
/// updates the cache when it is done.
fn current(path: &Path) -> Result<Arc<Project>> {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    // A server already uses its trusted memory while it owns this job. Avoid filesystem
    // metadata calls under the cache lock on every poll. Writers still verify ownership.
    if let Some(c) = cache.get(path)
        && journal::holds_lock(path)
    {
        return Ok(Arc::clone(&c.project));
    }
    // int15: the stamp is read under the cache lock. Read before it, a write that finished in
    // between made the cache look stale with the write lock free: the whole job file was read
    // from disk again (31.6 MB with 200 orders) while every poll waited.
    let now = stamp(path);
    if let Some(c) = cache.get(path)
        && (c.stamp == now || journal::holds_lock(path) || LOCK.try_lock().is_err())
    {
        return Ok(Arc::clone(&c.project));
    }
    let loaded = journal::read_job(path)?;
    if let Some(text) = journal::refusal(path, &loaded) {
        bail!(text);
    }
    // fix16b (C16-11): later writes append only to a journal that continues the job file and
    // ends with a line that reads.
    journal::loaded_state(path, &loaded);
    let project = Arc::new(loaded.project);
    #[cfg(test)]
    {
        *DISK_LOADS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(path.to_path_buf())
            .or_default() += 1;
    }
    cache.insert(
        path.to_path_buf(),
        Cached {
            stamp: now,
            project: Arc::clone(&project),
        },
    );
    Ok(project)
}
/// Tests: how often this process read a job file from disk (int15).
#[cfg(test)]
static DISK_LOADS: Mutex<BTreeMap<PathBuf, usize>> = Mutex::new(BTreeMap::new());
#[cfg(test)]
pub(crate) fn disk_loads(path: &Path) -> usize {
    DISK_LOADS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(path)
        .copied()
        .unwrap_or(0)
}
// ----- Recent writes: conflicts (C14-61), resends (C15-03) and changes (C15-04). -----

/// One accepted write: what it touched, who made it and from which open page.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Written {
    before: u64,
    after: u64,
    user: String,
    at: u64,
    /// What the conflict check compares (see [`crate::audit::touched`]).
    keys: BTreeSet<String>,
    /// Records whose dates, history or user changed without a change the conflict check sees:
    /// sent in deltas only.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    sync: BTreeSet<String>,
    /// The open page that sent it (a random id per page). Its own later writes never conflict
    /// with it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    client: String,
    /// The caller's request id: a resend after a lost reply gets this write's answer (C15-03).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    request: String,
    /// The reply data of that request, when small.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    data: Option<serde_json::Value>,
    /// Audit entries after the write.
    #[serde(default)]
    audit_len: usize,
    /// The write replaced the whole project (open, sample, history import): no delta across it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    whole: bool,
    /// fix16b (C16-10): the project's last audit entry after the write ([`tail`]), so a change
    /// log can be matched to the job file it belongs to.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    tail: String,
}
impl Written {
    fn compact_whole(&mut self) {
        if self.whole {
            // `whole` is a barrier for every stale write and delta. Listing every record
            // adds no information, but can make a 200-order request log exceed 1 MB.
            self.keys.clear();
            self.sync.clear();
        }
    }
}
#[derive(Default, Serialize, Deserialize)]
struct WriteLog {
    /// Revision when the log starts; older revisions cannot be checked or sent as changes.
    start: Option<u64>,
    /// Audit entries at `start`.
    #[serde(default)]
    start_audit: usize,
    items: VecDeque<Written>,
    /// The last audit entry when the log was saved, to recognise the same job file at a restart.
    #[serde(default)]
    tail: String,
}
const LOG_SIZE: usize = 2000;
/// Writes kept in `<job file>.changes` for a restart.
const LOG_FILE_SIZE: usize = 500;
/// Reply data larger than this is not kept for resends (a resend then gets `{"saved": true}`).
const KEEP_DATA: usize = 16_000;
static LOG: Mutex<BTreeMap<PathBuf, WriteLog>> = Mutex::new(BTreeMap::new());

fn log_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".changes");
    PathBuf::from(p)
}
fn tail(p: &Project) -> String {
    p.audit.last().map_or_else(String::new, |h| {
        format!("{}|{}|{}|{}", p.revision, h.at, h.user, h.action)
    })
}

impl WriteLog {
    /// The log of a job file now at `latest` (a restart): the saved log and the writes the
    /// journal names (fix16b, C16-10: a crash between the journal line and the saved log loses no
    /// request id), when together they end at the same revision and audit entry; else a new log
    /// that starts here.
    fn open(path: &Path, latest: &Project) -> Self {
        let t = tail(latest);
        let saved = fs::read(log_path(path))
            .ok()
            .and_then(|b| serde_json::from_slice::<WriteLog>(&b).ok());
        let (journal_audit, journal) = journal::scan_file(path)
            .map(|s| journal::history(&s, latest))
            .unwrap_or_default();
        let fits = |log: &WriteLog| {
            let end = log.items.back().map(|w| w.after).or(log.start);
            let chained = log
                .items
                .iter()
                .try_fold(log.start, |prev, w| {
                    (prev == Some(w.before) && w.before < w.after).then_some(Some(w.after))
                })
                .is_some();
            let audit = log.items.back().map_or(log.start_audit, |w| w.audit_len);
            let same = match log.items.back() {
                Some(w) if !w.tail.is_empty() => w.tail == t,
                _ => log.tail == t,
            };
            end == Some(latest.revision) && chained && audit == latest.audit.len() && same
        };
        if let Some(mut log) = saved {
            // A log saved before a whole-file write that never happened names later revisions.
            log.items.retain(|w| w.after <= latest.revision);
            if let Some(first) = journal.first() {
                log.items.retain(|w| w.after <= first.before);
                log.items.extend(journal.iter().cloned());
            }
            if fits(&log) {
                for written in &mut log.items {
                    written.compact_whole();
                }
                log.tail.clone_from(&t);
                return log;
            }
        }
        if let Some(first) = journal.first() {
            let mut log = Self {
                start: Some(first.before),
                start_audit: journal_audit,
                items: journal.into(),
                tail: t.clone(),
            };
            if fits(&log) {
                for written in &mut log.items {
                    written.compact_whole();
                }
                return log;
            }
        }
        Self {
            start: Some(latest.revision),
            start_audit: latest.audit.len(),
            items: VecDeque::new(),
            tail: t,
        }
    }
    /// The saved log as it is after one more write (fix16b: written before the whole job file,
    /// C16-10).
    fn snapshot_with(&self, extra: &Written, latest: &Project) -> Option<Vec<u8>> {
        let mut items: Vec<Written> = self
            .items
            .iter()
            .skip((self.items.len() + 1).saturating_sub(LOG_FILE_SIZE))
            .cloned()
            .collect();
        let dropped = self.items.len() - items.len();
        let (start, start_audit) = match dropped {
            0 => (self.start, self.start_audit),
            n => (Some(self.items[n - 1].after), self.items[n - 1].audit_len),
        };
        items.push(extra.clone());
        serde_json::to_vec(&WriteLog {
            start,
            start_audit,
            items: items.into(),
            tail: tail(latest),
        })
        .ok()
    }
    fn push(&mut self, mut w: Written) {
        w.compact_whole();
        self.items.push_back(w);
        while self.items.len() > LOG_SIZE {
            if let Some(old) = self.items.pop_front() {
                self.start = Some(old.after);
                self.start_audit = old.audit_len;
            }
        }
    }
    /// The last writes as they go to `<job file>.changes` (made under the log's lock, written
    /// after it by [`save_log`]).
    fn snapshot(&mut self, latest: &Project) -> Option<Vec<u8>> {
        self.tail = tail(latest);
        let skip = self.items.len().saturating_sub(LOG_FILE_SIZE);
        let (start, start_audit) = match skip {
            0 => (self.start, self.start_audit),
            n => (Some(self.items[n - 1].after), self.items[n - 1].audit_len),
        };
        let file = WriteLog {
            start,
            start_audit,
            items: self.items.iter().skip(skip).cloned().collect(),
            tail: self.tail.clone(),
        };
        serde_json::to_vec(&file).ok()
    }
    /// Audit entries at revision `rev`, if the log knows that revision.
    fn audit_at(&self, rev: u64) -> Option<usize> {
        if Some(rev) == self.start {
            return Some(self.start_audit);
        }
        self.items
            .iter()
            .find(|w| w.after == rev)
            .map(|w| w.audit_len)
    }
}

/// Keep the last writes for a restart. If this fails, people load the whole project once after
/// a restart; nothing is lost.
fn save_log(path: &Path, bytes: Option<Vec<u8>>) {
    if let Err(e) = journal::verify_lock(path) {
        eprintln!(
            "The recent request log was not changed because the job lock could not be verified ({e:#})."
        );
        return;
    }
    if let Some(bytes) = bytes
        && let Err(e) = write_atomic_checked(&log_path(path), &bytes, || journal::verify_lock(path))
    {
        eprintln!(
            "The change log could not be saved ({e}). After a restart people load the whole job database once."
        );
    }
}

fn with_log<T>(path: &Path, latest: &Project, f: impl FnOnce(&mut WriteLog) -> T) -> T {
    let mut logs = LOG.lock().unwrap_or_else(|e| e.into_inner());
    let log = logs
        .entry(path.to_path_buf())
        .or_insert_with(|| WriteLog::open(path, latest));
    f(log)
}

/// A write refused because someone else changed the same thing first. HTTP 409.
#[derive(Debug)]
pub struct Conflict(pub String);
impl std::fmt::Display for Conflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Conflict {}

fn ago(now: u64, at: u64) -> String {
    let minutes = now.saturating_sub(at) / 60_000;
    match minutes {
        0 => "just now".into(),
        1 => "1 minute ago".into(),
        m if m < 120 => format!("{m} minutes ago"),
        m => format!("{} hours ago", m / 60),
    }
}

/// Plain words for a conflict key.
fn what(key: &str, p: &Project) -> String {
    if let Some(rest) = key.strip_prefix("records/") {
        let id = rest.split('/').next().unwrap_or(rest);
        let mut name = p
            .records
            .get(id)
            .map_or_else(|| format!("record {id}"), crate::audit::describe);
        if let Some(cell) = rest.split_once("/quantities/").map(|(_, c)| c) {
            name = format!("{} ({})", name, cell.replace('/', " "));
        }
        return name;
    }
    let parts: Vec<&str> = key.split('/').collect();
    match parts.as_slice() {
        ["floor", "lays", id, ..] => format!("floor lay {id}"),
        ["floor", "register", ..] => "the floor roll list".into(),
        ["floor", ..] => "the floor records".into(),
        ["stock", "remnants", id, ..] => format!("remnant {id}"),
        ["stock", ..] => "the stock records".into(),
        _ => "the same records".into(),
    }
}

/// An order-grid cell key is `records/<order>/quantities/<colour>/<size>`: (record key, cell).
fn record_part(key: &str) -> (&str, bool) {
    match key.find("/quantities/") {
        Some(i) if key.starts_with("records/") => (&key[..i], true),
        _ => (key, false),
    }
}
/// Two changes clash when they touch the same key, or one changes a whole record and the other
/// a cell of it. Two different cells of one order grid do not clash (C15-14).
fn clash(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let ((ra, ca), (rb, cb)) = (record_part(a), record_part(b));
    ra == rb && !(ca && cb)
}

/// Records whose dates, user or history changed while `touched` saw no change (a save of the
/// same values): the delta still sends them, so every screen holds what the server holds.
fn synced(before: &Project, after: &Project, keys: &BTreeSet<String>) -> BTreeSet<String> {
    // int15: only records that are not the very same one in both versions can differ (fix15a's
    // shared records), so the 53,802 records of a big job database are not compared one by one.
    after
        .records
        .pointer_changes(&before.records)
        .into_iter()
        .filter_map(|(id, a, b)| Some((id, a?, b?)))
        .filter(|(_, a, b)| {
            Some(&***b).is_some_and(|b| {
                let last = |r: &Record| r.history.last().map(|h| (h.at, h.action.clone()));
                (
                    b.updated_at,
                    b.created_at,
                    &b.user,
                    b.history.len(),
                    last(b),
                ) != (
                    a.updated_at,
                    a.created_at,
                    &a.user,
                    a.history.len(),
                    last(a),
                )
            })
        })
        .map(|(id, _, _)| format!("records/{id}"))
        .filter(|k| !keys.iter().any(|key| record_part(key).0 == k))
        .collect()
}

/// One whole top-level part of the project, as a delta sends it.
fn part(p: &Project, name: &str) -> Option<serde_json::Value> {
    Some(match name {
        "floor" => serde_json::to_value(&p.floor).ok()?,
        "stock" => serde_json::to_value(&p.stock).ok()?,
        "floor_links" => serde_json::to_value(&p.floor_links).ok()?,
        "pattern_basis" => serde_json::to_value(&p.pattern_basis).ok()?,
        "stale" => serde_json::to_value(&p.stale).ok()?,
        "imports" => serde_json::to_value(&p.imports).ok()?,
        "name" => json!(p.name),
        _ => return None,
    })
}

/// What changed between revision `base` and `latest`, from the change log (C15-04): changed or
/// new records (null = deleted), whole top-level parts that changed, and for admins the audit
/// entries added since (`audit_from` is the index of the first one). None when the log cannot
/// tell (base older than the log, a whole-project write since): then the caller gets the project.
fn delta(log: &WriteLog, latest: &Project, base: u64, admin: bool) -> Option<serde_json::Value> {
    let start = log.start?;
    if base < start || base > latest.revision {
        return None;
    }
    let audit_from = log.audit_at(base)?;
    let mut prev = base;
    let mut keys = BTreeSet::new();
    for w in log
        .items
        .iter()
        .filter(|w| w.after > base && w.after <= latest.revision)
    {
        if w.whole || w.before != prev {
            return None;
        }
        prev = w.after;
        keys.extend(w.keys.iter().chain(&w.sync).cloned());
    }
    if prev != latest.revision || audit_from > latest.audit.len() {
        return None;
    }
    let (records, parts) = changed_parts(latest, keys.iter())?;
    // fix16b (C16-09): what the page's copy must look like after applying this.
    let check = check_value(latest, &records);
    Some(json!({
        "from": base,
        "to": latest.revision,
        "records": records,
        "parts": parts,
        "audit": if admin { serde_json::to_value(&latest.audit[audit_from..]).ok()? } else { json!([]) },
        "audit_from": if admin { json!(audit_from) } else { serde_json::Value::Null },
        "check": check,
    }))
}

/// fix16b (C16-09): `{revision, state, records}` for a change: the revision, the hash of this
/// project version and the hash of the changed records as the server holds them (see
/// [`crate::check`]).
fn check_value(
    latest: &Project,
    records: &serde_json::Map<String, serde_json::Value>,
) -> serde_json::Value {
    json!({
        "revision": latest.revision,
        "state": crate::check::state(&tail(latest)),
        "records": crate::check::records(records.iter()),
    })
}
/// The hash of the latest project version, for polls and whole-project answers (C16-09).
pub fn state(path: &Path) -> Result<(u64, String)> {
    let p = current(path)?;
    Ok((p.revision, crate::check::state(&tail(&p))))
}

/// The records (null = deleted) and whole parts named by change keys, as they are in `latest`.
/// None when a key names a part a delta cannot carry.
fn changed_parts<'a>(
    latest: &Project,
    keys: impl Iterator<Item = &'a String>,
) -> Option<(
    serde_json::Map<String, serde_json::Value>,
    serde_json::Map<String, serde_json::Value>,
)> {
    let mut records = serde_json::Map::new();
    let mut parts = serde_json::Map::new();
    for key in keys {
        if let Some(rest) = key.strip_prefix("records/") {
            let id = rest.split('/').next().unwrap_or(rest);
            if !records.contains_key(id) {
                let value = match latest.records.get(id) {
                    Some(r) => serde_json::to_value(r).ok()?,
                    None => serde_json::Value::Null,
                };
                records.insert(id.to_string(), value);
            }
        } else {
            let name = key.split('/').next().unwrap_or(key);
            if !parts.contains_key(name) {
                parts.insert(name.to_string(), part(latest, name)?);
            }
        }
    }
    Some((records, parts))
}

/// One write as a journal line: what changed from `before` to `after`, with its audit entries.
fn change_value<'a>(
    before: &Project,
    after: &Project,
    keys: impl Iterator<Item = &'a String>,
) -> Option<serde_json::Value> {
    let (records, parts) = changed_parts(after, keys)?;
    let from = before.audit.len().min(after.audit.len());
    Some(json!({
        "from": before.revision,
        "to": after.revision,
        "records": records,
        "parts": parts,
        "audit": serde_json::to_value(&after.audit[from..]).ok()?,
        "audit_from": from,
    }))
}

/// Options of one command from the app (C15-03, C15-04, C15-13).
#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    /// The caller's id for this request (8 to 100 letters, digits or `-`). A resend with the same
    /// id by the same user gets the first answer and changes nothing.
    pub request_id: String,
    /// A random id of the open page. Its own earlier writes never conflict with it.
    pub client: String,
    /// Admins get the audit entries in deltas; other roles do not see the audit log.
    pub admin: bool,
}
/// The answer to one command for the app.
#[derive(Debug, Clone)]
pub struct RunReply {
    pub data: serde_json::Value,
    /// The project revision after the command.
    pub revision: u64,
    /// For a write, what changed since the caller's base revision (its own change and other
    /// people's). None for reads, and for writes when the whole project must be sent.
    pub delta: Option<serde_json::Value>,
    /// The caller's screen must change: the command changed the project, or the caller was behind.
    pub behind: bool,
    /// This request id was answered before; nothing was applied again.
    pub repeat: bool,
}

/// Run one command against the shared file. `base` is the revision the caller's screen shows.
/// Reads run against the latest project. A write on an older revision is applied to the latest
/// project when it does not change or name anything changed since `base`; otherwise it is
/// refused with [`Conflict`]. Commands that replace the whole project need the latest revision.
pub fn run(path: &Path, command: Command, base: u64, user: &str, now: u64) -> Result<Response> {
    let (project, reply) = run_with(path, command, base, user, now, &RunOptions::default())?;
    Ok(Response {
        project: (*project).clone(),
        data: reply.data,
    })
}

/// Requests being applied now (user, request id): a page that lost the answer is told to wait.
static RUNNING: Mutex<BTreeSet<(String, String)>> = Mutex::new(BTreeSet::new());
struct Running(Option<(String, String)>);
impl Drop for Running {
    fn drop(&mut self) {
        if let Some(key) = self.0.take() {
            RUNNING
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&key);
        }
    }
}

/// Forget what this process keeps in memory for a job file (fix16b: before [`open_job`] reads it
/// from disk).
fn forget_job(job: &Path) {
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).remove(job);
    LOG.lock().unwrap_or_else(|e| e.into_inner()).remove(job);
    WAL.lock().unwrap_or_else(|e| e.into_inner()).remove(job);
    let mut bytes = BYTES.lock().unwrap_or_else(|e| e.into_inner());
    bytes.remove(&(job.to_path_buf(), true));
    bytes.remove(&(job.to_path_buf(), false));
}
/// Tests: forget what this process keeps in memory for a job file and a users file, as after a
/// restart (the lock on the job file too).
#[cfg(test)]
pub(crate) fn forget_memory(job: &Path, users: Option<&Path>) {
    forget_job(job);
    journal::release_lock(job);
    if let Some(users) = users {
        AUTH.lock().unwrap_or_else(|e| e.into_inner()).remove(users);
    }
}

fn valid_id(id: &str) -> bool {
    (8..=100).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// [`run`] for the app: request ids, the page id and the changes the caller needs. Returns the
/// latest project too (shared, not copied).
pub fn run_with(
    path: &Path,
    command: Command,
    base: u64,
    user: &str,
    now: u64,
    opts: &RunOptions,
) -> Result<(Arc<Project>, RunReply)> {
    let mut timing = WriteTiming::new("run", base);
    ensure!(
        opts.request_id.is_empty() || valid_id(&opts.request_id),
        "The request id must have 8 to 100 letters, digits or dashes."
    );
    ensure!(
        opts.client.is_empty() || valid_id(&opts.client),
        "The page id must have 8 to 100 letters, digits or dashes."
    );
    // Writers take LOCK for the whole command, so the change log cannot change under them. The
    // log's own lock is held only for short steps: polls never wait for a slow write.
    let _guard = LOCK
        .lock()
        .map_err(|_| anyhow::anyhow!("Project lock failed"))?;
    timing.mark("write_lock_wait");
    let latest = current(path)?;
    timing.mark("current");
    let write = command.is_write();
    // A resend after a lost reply (C15-03): answer it, never apply it twice.
    if write && !opts.request_id.is_empty() {
        let repeat = with_log(path, &latest, |log| {
            log.items
                .iter()
                .rev()
                .find(|w| w.request == opts.request_id && w.user == user)
                .map(|w| RunReply {
                    data: w.data.clone().unwrap_or_else(|| json!({"saved": true})),
                    revision: latest.revision,
                    delta: delta(log, &latest, base, opts.admin),
                    behind: base != latest.revision,
                    repeat: true,
                })
        });
        if let Some(reply) = repeat {
            return Ok((latest, reply));
        }
    }
    let _running = Running((write && !opts.request_id.is_empty()).then(|| {
        let key = (user.to_string(), opts.request_id.clone());
        RUNNING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone());
        key
    }));
    let replaces = matches!(
        command,
        Command::OpenProject { .. } | Command::OpenSample | Command::MigrationCommit { .. }
    );
    let cell = match &command {
        Command::SetOrderQuantity {
            order_id,
            colour,
            size,
            ..
        } => Some((
            format!("records/{order_id}"),
            format!("records/{order_id}/quantities/{colour}/{size}"),
        )),
        _ => None,
    };
    let stale = write && base != latest.revision;
    let named = (stale && !replaces)
        .then(|| serde_json::to_value(&command).map(|c| crate::audit::mentioned(&c, &latest)))
        .transpose()?;
    if stale {
        let refused = with_log(path, &latest, |log| {
            let start = *log.start.get_or_insert(latest.revision);
            (replaces
                || base < start
                || base > latest.revision
                || log.items.iter().any(|w| w.whole && w.after > base))
            .then(|| {
                log.items
                    .back()
                    .map(|w| {
                        let who = if w.user == user { "you" } else { &w.user };
                        format!(" ({who}, {})", ago(now, w.at))
                    })
                    .unwrap_or_default()
            })
        });
        if let Some(by) = refused {
            return Err(Conflict(format!(
                "The job database changed since your screen was loaded{by}. Your change was not saved. Load the latest data and do it again."
            ))
            .into());
        }
    }
    timing.mark("retry_and_conflict_setup");
    let execution_project = (*latest).clone();
    timing.mark("clone_project");
    let response = execute(Request {
        project: execution_project,
        command,
        user: user.into(),
        now,
    })?;
    timing.mark("execute");
    if !write || response.project.revision == latest.revision {
        let reply = RunReply {
            data: response.data,
            revision: latest.revision,
            delta: if stale {
                with_log(path, &latest, |log| delta(log, &latest, base, opts.admin))
            } else {
                None
            },
            behind: stale,
            repeat: false,
        };
        return Ok((latest, reply));
    }
    let mut keys = crate::audit::touched(&latest, &response.project);
    let mut named = named;
    // One cell of an order grid (C15-14): it merges with other cells of the same order.
    if let Some((record, cell)) = &cell {
        if keys.remove(record) {
            keys.insert(cell.clone());
        }
        if let Some(named) = named.as_mut()
            && named.remove(record)
        {
            named.insert(cell.clone());
        }
    }
    if let Some(named) = &named {
        let mine: Vec<&String> = keys.iter().chain(named).collect();
        let mut by_record: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for m in &mine {
            by_record.entry(record_part(m).0).or_default().push(m);
        }
        let found = with_log(path, &latest, |log| {
            log.items
                .iter()
                .filter(|w| w.after > base && (opts.client.is_empty() || w.client != opts.client))
                .find_map(|w| {
                    w.keys
                        .iter()
                        .find(|k| {
                            by_record
                                .get(record_part(k).0)
                                .is_some_and(|list| list.iter().any(|m| clash(k, m)))
                        })
                        .map(|k| (w.user.clone(), w.at, k.clone()))
                })
        });
        if let Some((who, at, key)) = found {
            let thing = what(&key, &latest);
            let when = ago(now, at);
            let text = if who == user {
                format!(
                    "You changed {thing} {when} in another window or on another computer, after this screen was loaded. This change was not saved. The screen now shows the latest data: check it and do it again."
                )
            } else {
                format!(
                    "{who} changed {thing} {when}, after your screen was loaded. Your change was not saved. The screen now shows the latest data: check it and do it again."
                )
            };
            return Err(Conflict(text).into());
        }
    }
    timing.mark("touched_and_conflicts");
    let sync = synced(&latest, &response.project, &keys);
    let saved: BTreeSet<String> = keys.iter().chain(&sync).cloned().collect();
    let data = response.data;
    let project = Arc::new(response.project);
    let small = serde_json::to_vec(&data).is_ok_and(|b| b.len() <= KEEP_DATA);
    let mut written = Written {
        before: latest.revision,
        after: project.revision,
        user: user.into(),
        at: now,
        keys,
        sync,
        client: opts.client.clone(),
        request: opts.request_id.clone(),
        data: small.then(|| data.clone()),
        audit_len: project.audit.len(),
        whole: replaces,
        tail: tail(&project),
    };
    written.compact_whole();
    // Save, record the write in the change log, then show the new project. Polls meanwhile get
    // the cached project (this process holds LOCK), never the files half-way, and never a
    // project the change log cannot describe.
    let (change, snapshot_bytes) = {
        timing.mark("prepare_written");
        commit(path, &latest, &project, &saved, replaces, &written)?;
        timing.mark("commit");
        let logged = with_log(path, &latest, |log| {
            log.push(written);
            debug_assert!(log.items.iter().all(|w| w.before < w.after));
            (
                delta(log, &project, base, opts.admin),
                log.snapshot(&project),
            )
        });
        timing.mark("delta_and_log_snapshot");
        CACHE.lock().unwrap_or_else(|e| e.into_inner()).insert(
            path.to_path_buf(),
            Cached {
                stamp: stamp(path),
                project: Arc::clone(&project),
            },
        );
        timing.mark("publish_cache");
        logged
    };
    save_log(path, snapshot_bytes);
    timing.mark("save_recent_log");
    let reply = RunReply {
        data,
        revision: project.revision,
        delta: change,
        behind: true,
        repeat: false,
    };
    Ok((project, reply))
}
// The ERP/API form: a whole `Request`; its project revision is the caller's base revision.
/// The file is replaced in one step (written beside it, then renamed), so a crash leaves the
/// old or the new project, never half of one.
pub fn request(path: &Path, req: Request) -> Result<Response> {
    run(path, req.command, req.project.revision, &req.user, req.now)
}

/// Revision of the shared file, for clients that poll for changes. Reads the file only when
/// it changed.
pub fn revision(path: &Path) -> Result<serde_json::Value> {
    let p = current(path)?;
    let last = p.audit.last();
    Ok(serde_json::json!({
        "revision": p.revision,
        "user": last.map(|h| h.user.clone()),
        "at": last.map(|h| h.at),
        // fix16b (C16-09): a page at the same revision with another history loads again.
        "state": crate::check::state(&tail(&p)),
    }))
}

/// Serialized projects per job file, revision and audience (admins see the audit log, C15-13):
/// thirty people opening the app at once share one copy.
type Bytes = Arc<Vec<u8>>;
static BYTES: Mutex<BTreeMap<(PathBuf, bool), (u64, Bytes)>> = Mutex::new(BTreeMap::new());

/// The whole shared project as JSON bytes, with its revision. Only admins get the audit log.
pub fn project_bytes(path: &Path, admin: bool) -> Result<(u64, Bytes)> {
    let p = current(path)?;
    let key = (path.to_path_buf(), admin);
    if let Some((rev, bytes)) = BYTES.lock().unwrap_or_else(|e| e.into_inner()).get(&key)
        && *rev == p.revision
    {
        return Ok((*rev, Arc::clone(bytes)));
    }
    let bytes = Arc::new(if admin || p.audit.is_empty() {
        serde_json::to_vec(&*p)?
    } else {
        let mut view = (*p).clone();
        view.audit.clear();
        serde_json::to_vec(&view)?
    });
    BYTES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, (p.revision, Arc::clone(&bytes)));
    Ok((p.revision, bytes))
}

/// The whole shared project (what the app shows), or only its revision when the caller
/// already has it. With the audit log (for admins and the shared token).
pub fn project_json(path: &Path, known: Option<u64>) -> Result<Vec<u8>> {
    let p = current(path)?;
    if known == Some(p.revision) {
        return Ok(serde_json::to_vec(
            &serde_json::json!({"unchanged": true, "revision": p.revision}),
        )?);
    }
    Ok(project_bytes(path, true)?.1.to_vec())
}

/// What a polling page needs (C15-04).
pub enum Changes {
    /// The page has the latest revision.
    Unchanged(u64),
    /// The changes since the page's revision (see [`delta`]).
    Delta(u64, serde_json::Value),
    /// The server cannot tell what changed (for example the page's revision is older than this
    /// server's change log): send the whole project.
    Whole(u64),
}
/// Changes since revision `since`, for the app's poll.
pub fn changes(path: &Path, since: u64, admin: bool) -> Result<Changes> {
    let latest = current(path)?;
    if since == latest.revision {
        return Ok(Changes::Unchanged(since));
    }
    Ok(
        match with_log(path, &latest, |log| delta(log, &latest, since, admin)) {
            Some(d) => Changes::Delta(latest.revision, d),
            None => Changes::Whole(latest.revision),
        },
    )
}

/// Is the write with this request id being applied right now (it waits for the project lock or
/// runs)? A page that lost the answer then asks again a little later.
pub fn request_running(request_id: &str, user: &str) -> bool {
    RUNNING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&(user.to_string(), request_id.to_string()))
}

/// Was the write with this request id saved? `Some((revision after it, reply data))` when the
/// change log still knows it (C15-03). A page asks this after a lost reply.
pub fn request_status(
    path: &Path,
    request_id: &str,
    user: &str,
) -> Result<Option<(u64, serde_json::Value)>> {
    ensure!(
        valid_id(request_id),
        "The request id must have 8 to 100 letters, digits or dashes."
    );
    let latest = current(path)?;
    Ok(with_log(path, &latest, |log| {
        log.items
            .iter()
            .rev()
            .find(|w| w.request == request_id && w.user == user)
            .map(|w| {
                (
                    w.after,
                    w.data.clone().unwrap_or_else(|| json!({"saved": true})),
                )
            })
    }))
}

pub fn read_api(path: &Path, kind: &str) -> Result<serde_json::Value> {
    let p = current(path)?;
    let p = &*p;
    Ok(match kind {
        "orders" => serde_json::to_value(search(
            p,
            &Filter {
                kind: Some("order".into()),
                ..Default::default()
            },
        ))?,
        "bundles" => serde_json::to_value(search(
            p,
            &Filter {
                kind: Some("bundle".into()),
                ..Default::default()
            },
        ))?,
        "cut-status" => serde_json::to_value(
            p.records
                .values()
                .filter(|r| r.entity.kind() == "order")
                .map(|r| Ok(serde_json::json!({"order_id":r.id,"progress":progress(p,&r.id)?,"totals":crate::engine::totals(p,Some(&r.id))?})))
                .collect::<Result<Vec<_>>>()?,
        )?,
        "consumption" => consumption(p)?,
        _ => anyhow::bail!("Unknown ERP route"),
    })
}

// ----- Roles -----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Admin,
    Pattern,
    Marker,
    Cutting,
    Store,
    Viewer,
}
impl Role {
    pub const ALL: [Role; 6] = [
        Role::Admin,
        Role::Pattern,
        Role::Marker,
        Role::Cutting,
        Role::Store,
        Role::Viewer,
    ];
    /// The name people see.
    pub fn label(self) -> &'static str {
        match self {
            Role::Admin => "Admin",
            Role::Pattern => "Pattern",
            Role::Marker => "Marker",
            Role::Cutting => "Cutting",
            Role::Store => "Store",
            Role::Viewer => "Viewer",
        }
    }
    /// What the role is for, in one line.
    pub fn summary(self) -> &'static str {
        match self {
            Role::Admin => "Everything, including orders, users and the audit log",
            Role::Pattern => "Styles, pattern revisions and sample notes",
            Role::Marker => "Styles and markers",
            Role::Cutting => "Cut plans, lays, floor records and stock issues",
            Role::Store => "Rolls, flaws and stock",
            Role::Viewer => "Looks at everything, changes nothing",
        }
    }
}

/// A signed-in person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalUser {
    pub name: String,
    pub role: Role,
}

/// Commands that only read. Everything else changes the project (see [`Command::is_write`]).
pub const READ_OPS: &[&str] = &[
    "search",
    "progress",
    "totals",
    "alerts",
    "statuses",
    "next_version",
    "overview",
    "stock_suggest",
    "stock_list",
    "stock_ticket",
    "reconcile",
    "revision_history",
    "compare_revisions",
    "migration_preview",
    "plan_markers",
    "roll_register",
    "validate",
    // int15: fix15a's over-order read (C15-01); every role may read it, like the app's READ_OPS.
    "order_surplus",
];
/// Commands that change the project, in the order the app lists them.
pub const WRITE_OPS: &[&str] = &[
    "set_order_quantity",
    "import_orders",
    "save_style",
    "approve_pattern_revision",
    "add_sample_note",
    "save_production_plan",
    "plan_colours",
    "floor",
    "migrate_floor",
    "receive_rolls",
    "roll_add_defect",
    "roll_defect_decision",
    "correct_roll",
    "stock_issue",
    "stock_return",
    "stock_verify",
    "stock_allocate",
    "approve_overcut",
    "cancel_lay",
    "shorten_lay",
    "cancel_order",
    "withdraw_approval",
    "delete",
    "open_sample",
    "open_project",
    "migration_commit",
];
/// Record kinds a `put` can write.
pub const PUT_KINDS: &[&str] = &[
    "style",
    "order",
    "marker_order",
    "marker",
    "cut_plan",
    "lay",
    "roll",
    "bundle",
    "floor_record",
];

/// The one role table. Commands not named here are for admins only, so a new command is safe
/// until someone gives it a rule.
pub fn op_allowed(role: Role, op: &str, put_kind: Option<&str>) -> bool {
    use Role::*;
    if READ_OPS.contains(&op) || role == Admin {
        return true;
    }
    match op {
        // Store keeps cloth; cutting plans and spreads; overcut needs an admin decision.
        "stock_issue" | "stock_return" | "stock_verify" | "stock_allocate" => {
            matches!(role, Store | Cutting)
        }
        "plan_colours" | "save_production_plan" | "floor" => role == Cutting,
        // fix14a (C14-04): cutting cancels or shortens lays; the marker maker (or an admin)
        // takes back a marker approval; an order is cancelled by an admin only.
        "cancel_lay" | "shorten_lay" => role == Cutting,
        "withdraw_approval" => role == Marker,
        "receive_rolls" | "roll_add_defect" => role == Store,
        // Accepting a flaw is a quality decision: store (inspection) or an admin.
        "roll_defect_decision" => role == Store,
        "save_style" => matches!(role, Pattern | Marker),
        "approve_pattern_revision" | "add_sample_note" => role == Pattern,
        "put" => match role {
            Pattern => put_kind == Some("style"),
            Marker => matches!(put_kind, Some("marker_order" | "marker")),
            Cutting => matches!(
                put_kind,
                Some("cut_plan" | "lay" | "bundle" | "floor_record")
            ),
            Store => put_kind == Some("roll"),
            _ => false,
        },
        _ => false,
    }
}

/// What a refused command was about, for the message.
fn subject(op: &str, put_kind: Option<&str>) -> &'static str {
    match (op, put_kind) {
        ("set_order_quantity" | "import_orders", _) | ("put", Some("order")) => "orders",
        ("save_style", _) | ("put", Some("style")) => "styles",
        ("approve_pattern_revision" | "add_sample_note", _) => "pattern revisions",
        ("put", Some("marker" | "marker_order")) => "markers",
        ("save_production_plan" | "plan_colours", _) | ("put", Some("cut_plan" | "lay")) => {
            "cut plans and lays"
        }
        ("floor" | "migrate_floor", _) | ("put", Some("bundle" | "floor_record")) => {
            "floor records"
        }
        ("receive_rolls" | "roll_add_defect" | "roll_defect_decision" | "correct_roll", _)
        | ("put", Some("roll")) => "rolls",
        ("stock_issue" | "stock_return" | "stock_verify" | "stock_allocate", _) => "stock",
        ("approve_overcut", _) => "overcut approvals",
        ("cancel_lay" | "shorten_lay", _) => "lays",
        ("cancel_order", _) => "orders",
        ("withdraw_approval", _) => "markers",
        ("open_sample" | "open_project" | "migration_commit", _) => {
            "the whole job database (open, sample, history import)"
        }
        ("delete", _) => "deleted drafts",
        _ => "this record",
    }
}

/// The plain reason shown on a disabled button and in a refusal.
pub fn refusal(role: Role, op: &str, put_kind: Option<&str>) -> String {
    if role == Role::Viewer {
        return "Your role is Viewer: you can look at everything but not change it.".into();
    }
    format!(
        "Your role ({}) cannot change {}. Ask an admin.",
        role.label(),
        subject(op, put_kind)
    )
}

fn op_of(command: &Command) -> Result<(String, Option<&'static str>)> {
    let v = serde_json::to_value(command)?;
    let op = v["op"].as_str().context("Command without op")?.to_string();
    let kind = match command {
        Command::Put { entity, .. } => Some(entity.kind()),
        _ => None,
    };
    Ok((op, kind))
}

pub fn authorize(user: &LocalUser, command: &Command) -> Result<()> {
    // Every role may read everything; the table decides who may change what.
    if !command.is_write() {
        return Ok(());
    }
    let (op, kind) = op_of(command)?;
    ensure!(
        op_allowed(user.role, &op, kind),
        "{}",
        refusal(user.role, &op, kind)
    );
    Ok(())
}

/// The role table for one role, for the app: `{ "<op>": {allowed, reason} }` for every write
/// command, and `put:<kind>` for each record kind.
pub fn permissions(role: Role) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    let mut add = |key: String, op: &str, kind: Option<&str>| {
        let allowed = op_allowed(role, op, kind);
        out.insert(
            key,
            serde_json::json!({"allowed": allowed, "reason": if allowed { String::new() } else { refusal(role, op, kind) }}),
        );
    };
    for op in WRITE_OPS {
        add(op.to_string(), op, None);
    }
    for kind in PUT_KINDS {
        add(format!("put:{kind}"), "put", Some(kind));
    }
    serde_json::Value::Object(out)
}

// ----- Who and when (C14-19) -----

/// Days since 1970-01-01 of a YYYY-MM-DD date.
fn day_number(date: &str) -> Option<i64> {
    let mut parts = date.trim().splitn(3, '-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// A date a person enters for something done now must be today where they are: within one
/// day of the server's UTC date (time zones run from UTC-12 to UTC+14).
fn check_today(date: &str, now: u64, what: &str) -> Result<()> {
    let today = (now / 86_400_000) as i64;
    let ok = day_number(date).is_some_and(|d| (d - today).abs() <= 1);
    ensure!(
        ok,
        "The date of the {what} must be today. On a shared server BETA records the date of the change itself."
    );
    Ok(())
}

fn on_behalf(given: &str, user: &str, text: &str) -> String {
    let given = given.trim();
    if given.is_empty() || given == user {
        return text.to_string();
    }
    let note = format!("On behalf of {given}.");
    if text.trim().is_empty() {
        note
    } else {
        format!("{note} {}", text.trim())
    }
}

/// On a shared server, the signed-in user is the person who decided, approved or cancelled,
/// and the date is today. A different name the caller typed is kept as an "On behalf of …" note.
/// Works on the command's fields, so commands added later with a `by` field are covered too:
/// a top-level `by` (flaw decisions, overcut approvals, cancellations, withdrawals), sample
/// notes (`note`, `sample_notes`) and a floor action's `over_order` acceptance. Old records a
/// command carries (an imported file, a roll list) are never touched.
pub fn bind_identity(command: &mut Command, user: &LocalUser, now: u64) -> Result<()> {
    fn bind(
        o: &mut serde_json::Map<String, serde_json::Value>,
        user: &str,
        now: u64,
    ) -> Result<()> {
        let Some(given) = o.get("by").and_then(|v| v.as_str()).map(str::to_string) else {
            return Ok(());
        };
        if let Some(date) = o.get("date").and_then(|v| v.as_str()) {
            check_today(date, now, "decision")?;
        }
        if given.trim() != user && !given.trim().is_empty() {
            let field = ["note", "reason", "text"]
                .into_iter()
                .find(|k| o.get(*k).is_some_and(serde_json::Value::is_string))
                .unwrap_or("note");
            let old = o
                .get(field)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            o.insert(field.into(), json!(on_behalf(&given, user, &old)));
        }
        o.insert("by".into(), json!(user));
        Ok(())
    }
    let mut v = serde_json::to_value(&*command)?;
    let Some(top) = v.as_object_mut() else {
        return Ok(());
    };
    bind(top, &user.name, now)?;
    if let Some(note) = top.get_mut("note").and_then(|n| n.as_object_mut()) {
        bind(note, &user.name, now)?;
    }
    if let Some(notes) = top.get_mut("sample_notes").and_then(|n| n.as_array_mut()) {
        for note in notes.iter_mut().filter_map(|n| n.as_object_mut()) {
            bind(note, &user.name, now)?;
        }
    }
    if let Some(accept) = top
        .get_mut("data")
        .and_then(|d| d.get_mut("over_order"))
        .and_then(|a| a.as_object_mut())
    {
        bind(accept, &user.name, now)?;
    }
    *command = serde_json::from_value(v)?;
    Ok(())
}

// ----- Users file, passwords and sessions -----

/// One person in the users file. `token` is for scripts and ERP links; `password` (a salted
/// PBKDF2-SHA256 hash written by the app) is for signing in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserEntry {
    pub name: String,
    pub role: Role,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Users {
    pub users: Vec<UserEntry>,
}

/// Placeholder and low-variety tokens never work (C11-54).
fn weak(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    [
        "replace",
        "random-token",
        "example",
        "changeme",
        "placeholder",
        "openssl",
    ]
    .iter()
    .any(|w| lower.contains(w))
        || token.bytes().collect::<BTreeSet<_>>().len() < 8
}

const HASH_PREFIX: &str = "pbkdf2-sha256";
/// OWASP's 2023 figure for PBKDF2-HMAC-SHA256.
pub const PASSWORD_ITERATIONS: u32 = 600_000;

fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    use hmac::{Hmac, Mac};
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC takes any key size");
    for p in parts {
        mac.update(p);
    }
    mac.finalize().into_bytes().into()
}

/// PBKDF2-HMAC-SHA256 (RFC 8018), one 32-byte block.
pub fn pbkdf2_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut u = hmac_sha256(password, &[salt, &1u32.to_be_bytes()]);
    let mut out = u;
    for _ in 1..iterations {
        u = hmac_sha256(password, &[&u]);
        for (o, x) in out.iter_mut().zip(u) {
            *o ^= x;
        }
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn unhex(s: &str) -> Option<Vec<u8>> {
    s.len()
        .is_multiple_of(2)
        .then(|| {
            (0..s.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
                .collect()
        })
        .flatten()
}
fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("No random numbers: {e}"))?;
    Ok(b)
}
fn same(a: &[u8], b: &[u8]) -> bool {
    // Every byte is compared, so the time does not tell where a guess went wrong.
    let diff = a.iter().enumerate().fold(a.len() ^ b.len(), |d, (i, x)| {
        d | usize::from(x ^ b.get(i).copied().unwrap_or(0))
    });
    diff == 0
}
/// Compare two secrets (tokens, codes) in constant time for their length.
pub fn same_secret(expected: &str, supplied: &str) -> bool {
    same(expected.as_bytes(), supplied.as_bytes())
}

/// A stored password: `pbkdf2-sha256$<iterations>$<salt hex>$<hash hex>`.
pub fn hash_password(password: &str, iterations: u32) -> Result<String> {
    let salt = random_bytes::<16>()?;
    Ok(format!(
        "{HASH_PREFIX}${iterations}${}${}",
        hex(&salt),
        hex(&pbkdf2_sha256(password.as_bytes(), &salt, iterations))
    ))
}
fn parse_hash(stored: &str) -> Option<(u32, Vec<u8>, Vec<u8>)> {
    let mut parts = stored.split('$');
    (parts.next()? == HASH_PREFIX).then_some(())?;
    let iterations: u32 = parts.next()?.parse().ok()?;
    let salt = unhex(parts.next()?)?;
    let hash = unhex(parts.next()?)?;
    (parts.next().is_none()
        && (1_000..=10_000_000).contains(&iterations)
        && salt.len() >= 8
        && hash.len() == 32)
        .then_some((iterations, salt, hash))
}
pub fn verify_password(password: &str, stored: &str) -> bool {
    parse_hash(stored)
        .is_some_and(|(n, salt, hash)| same(&pbkdf2_sha256(password.as_bytes(), &salt, n), &hash))
}

/// Passwords people pick first (public lists of leaked passwords, plus local favourites). A
/// password is refused when, without digits and signs at the start and end and with look-alike
/// signs read as letters (p@ssw0rd), it is one of these.
const COMMON_PASSWORDS: &[&str] = &[
    "password",
    "passwort",
    "passcode",
    "pass",
    "pwd",
    "qwerty",
    "qwertz",
    "azerty",
    "asdf",
    "zxcv",
    "qazwsx",
    "qweasd",
    "abc",
    "abcd",
    "abcde",
    "iloveyou",
    "loveyou",
    "love",
    "welcome",
    "admin",
    "administrator",
    "root",
    "user",
    "guest",
    "login",
    "letmein",
    "monkey",
    "dragon",
    "sunshine",
    "princess",
    "football",
    "baseball",
    "cricket",
    "soccer",
    "master",
    "shadow",
    "superman",
    "batman",
    "trustno",
    "hello",
    "hi",
    "freedom",
    "whatever",
    "michael",
    "computer",
    "secret",
    "changeme",
    "default",
    "test",
    "tester",
    "testing",
    "demo",
    "sample",
    "temp",
    "temporary",
    "starwars",
    "pokemon",
    "killer",
    "jordan",
    "hunter",
    "ranger",
    "buster",
    "harley",
    "charlie",
    "thomas",
    "robert",
    "ashley",
    "bailey",
    "access",
    "flower",
    "summer",
    "winter",
    "spring",
    "autumn",
    "cheese",
    "ginger",
    "cookie",
    "chocolate",
    "pepper",
    "orange",
    "banana",
    "purple",
    "matrix",
    "mustang",
    "corvette",
    "mercedes",
    "ferrari",
    "internet",
    "google",
    "facebook",
    "instagram",
    "whatsapp",
    "samsung",
    "nokia",
    "apple",
    "microsoft",
    "windows",
    "india",
    "indian",
    "bharat",
    "hindustan",
    "jaihind",
    "krishna",
    "radhakrishna",
    "ganesh",
    "ganesha",
    "shiva",
    "omnamahshivaya",
    "sairam",
    "omsairam",
    "jaimatadi",
    "jaishreeram",
    "jaihanuman",
    "waheguru",
    "allah",
    "bismillah",
    "jesus",
    "mumbai",
    "delhi",
    "bangalore",
    "chennai",
    "kolkata",
    "tirupur",
    "ludhiana",
    "surat",
    "noida",
    "gurgaon",
    "sachin",
    "dhoni",
    "virat",
    "beta",
    "betacut",
    "cutting",
    "factory",
    "garment",
    "garments",
    "fabric",
    "tailor",
    "fashion",
    "export",
    "exports",
    "company",
    "office",
    "manager",
    "supervisor",
    "server",
    "network",
    "wifi",
    "system",
    "database",
    "baby",
    "babygirl",
    "angel",
    "family",
    "friends",
    "lovely",
    "sweety",
    "sweetheart",
    "darling",
    "money",
    "lucky",
    "happy",
    "smile",
    "silver",
    "golden",
    "diamond",
    "fuckyou",
    "asshole",
    "biteme",
    "player",
    "naruto",
    "ninja",
    "zaq",
    "zaqxsw",
    "aaa",
    "abc123",
    "a1b2c3",
    "iloveu",
    "qwertyuiop",
    "asdfghjkl",
    "zxcvbnm",
    "1q2w3e4r",
    "1qaz2wsx",
];

/// Runs on a keyboard or in the alphabet ("abcdefgh", "qwertyui", "87654321").
fn simple_run(s: &str) -> bool {
    const ROWS: [&str; 5] = [
        "abcdefghijklmnopqrstuvwxyz",
        "qwertyuiopasdfghjklzxcvbnm",
        "01234567890",
        "qazwsxedcrfvtgbyhnujmikolp",
        "1qaz2wsx3edc4rfv5tgb6yhn7ujm8ik9ol0p",
    ];
    let reversed: String = s.chars().rev().collect();
    s.chars().count() >= 4
        && ROWS
            .iter()
            .any(|row| row.contains(s) || row.contains(reversed.as_str()))
}

/// A new password must be hard to guess over the network (C15-09). The rule people see:
/// at least 8 characters; not only digits; not one character repeated; not a run such as
/// abcdefgh or qwertyui; not a common password such as password123; not the user name.
pub fn check_password(name: &str, password: &str) -> Result<()> {
    const RULE: &str = "Use at least 8 characters that are hard to guess: not only digits, not one character repeated, not a run such as abcdefgh or qwertyui, not a common password such as password123, and not your user name.";
    let count = password.chars().count();
    ensure!(count >= 8, "The password is too short. {RULE}");
    ensure!(count <= 200, "Use a password of at most 200 characters.");
    let lower = password.trim().to_lowercase();
    let name = name.trim().to_lowercase();
    ensure!(
        !lower.chars().all(|c| c.is_ascii_digit()),
        "The password has only digits. {RULE}"
    );
    let first = lower.chars().next().unwrap_or(' ');
    ensure!(
        !lower.chars().all(|c| c == first),
        "The password is one character repeated. {RULE}"
    );
    // The core: look-alike signs read as letters, then digits and signs cut from both ends.
    let read: String = lower
        .chars()
        .map(|c| match c {
            '0' => 'o',
            '1' | '!' => 'i',
            '3' => 'e',
            '4' | '@' => 'a',
            '5' | '$' => 's',
            '7' => 't',
            c => c,
        })
        .collect();
    let trim = |s: &str| -> String {
        s.trim_matches(|c: char| !c.is_alphanumeric() || c.is_ascii_digit())
            .to_string()
    };
    let core = trim(&lower);
    let core_read = trim(&read);
    ensure!(
        !core.is_empty(),
        "The password has only digits and signs. {RULE}"
    );
    let squeeze = |s: &str| -> String { s.chars().filter(|c| c.is_alphanumeric()).collect() };
    for candidate in [
        &lower,
        &read,
        &core,
        &core_read,
        &squeeze(&core),
        &squeeze(&core_read),
    ] {
        ensure!(
            !candidate.is_empty() && !COMMON_PASSWORDS.contains(&candidate.as_str()),
            "That password is on the list of common passwords. {RULE}"
        );
        ensure!(
            name.is_empty() || candidate.as_str() != name,
            "The password must not be your user name. {RULE}"
        );
    }
    ensure!(
        !simple_run(&lower) && !simple_run(&core),
        "The password is a simple run of keys or letters. {RULE}"
    );
    Ok(())
}
fn check_name(name: &str) -> Result<()> {
    let n = name.trim();
    ensure!(
        !n.is_empty() && n == name,
        "Type a user name without spaces at the start or end."
    );
    ensure!(
        n.chars().count() <= 60 && !n.chars().any(char::is_control),
        "Use a user name of at most 60 characters."
    );
    Ok(())
}

/// Where admins manage users in the app.
pub const USERS_MENU: &str = "status bar › your name › Users";

/// Check a whole users file. The message names the entry and says how to fix it (C14-18).
pub fn check_users(users: &Users) -> Result<()> {
    let mut names = BTreeSet::new();
    let mut tokens = BTreeSet::new();
    for (i, u) in users.users.iter().enumerate() {
        let at = format!("Users file entry {} ({:?})", i + 1, u.name);
        check_name(&u.name).with_context(|| at.clone())?;
        ensure!(
            names.insert(u.name.to_lowercase()),
            "{at}: another entry has the same name."
        );
        ensure!(
            u.token.is_some() || u.password.is_some(),
            "{at}: give the user a password (an admin sets it in the app: {USERS_MENU}) or a \"token\" for scripts."
        );
        if let Some(t) = &u.token {
            ensure!(
                t.len() >= 32 && t.bytes().all(|b| b.is_ascii_graphic()),
                "{at}: the token has {} characters; a token needs at least 32 visible characters without spaces. Make one with: openssl rand -hex 32",
                t.len()
            );
            ensure!(
                !weak(t),
                "{at}: the token looks like an example or has too few different characters. Make one with: openssl rand -hex 32"
            );
            ensure!(
                tokens.insert(t.clone()),
                "{at}: another entry has the same token."
            );
        }
        if let Some(p) = &u.password {
            ensure!(
                parse_hash(p).is_some(),
                "{at}: the password is not a hash written by BETA. Remove the \"password\" line, and an admin sets the password again in the app ({USERS_MENU})."
            );
        }
    }
    Ok(())
}
fn has_admin(users: &Users) -> bool {
    users
        .users
        .iter()
        .any(|u| u.role == Role::Admin && !u.disabled)
}
/// A short fingerprint of the users list: two admins changing users at once are told (C15-15).
fn users_revision(users: &Users) -> String {
    hex(&Sha256::digest(
        serde_json::to_vec(users).unwrap_or_default(),
    ))[..16]
        .to_string()
}

pub(super) fn read_users(path: &Path) -> Result<Users> {
    if !path.exists() {
        return Ok(Users::default());
    }
    ensure!(
        fs::metadata(path).map_err(|_| anyhow::anyhow!(
            "The users file {} cannot be inspected. Check its path and permissions before starting the service.", path.display()))?.len() < 1_000_000,
        "The users file {} is larger than 1 MB. Correct it or restore the users-file backup.", path.display()
    );
    let text = fs::read_to_string(path).map_err(|_| anyhow::anyhow!(
        "The users file {} cannot be read as UTF-8 text. Check its permissions and encoding, or restore the users-file backup.", path.display()))?;
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Ok(Users::default());
    }
    let users: Users = serde_json::from_str(text).map_err(|_| {
        anyhow::anyhow!(
            "The users file {} is damaged or is not valid JSON. Restore the users-file backup, or correct the file before starting the service.", path.display()
        )
    })?;
    check_users(&users)?;
    Ok(users)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic_checked(path, bytes, || Ok(()))
}
fn write_atomic_checked(path: &Path, bytes: &[u8], check: impl Fn() -> Result<()>) -> Result<()> {
    check()?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    check()?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Session {
    /// SHA-256 of the session token; the token itself is never stored.
    hash: String,
    name: String,
    expires: u64,
    /// "Stay signed in on this computer" was ticked: a week; otherwise 12 hours.
    #[serde(default = "remembered")]
    remember: bool,
}
fn remembered() -> bool {
    true
}
/// A sign-in with "Stay signed in on this computer" lasts a week, then the app asks again.
pub const SESSION_MS: u64 = 7 * 24 * 3_600_000;
/// A sign-in for this browser window only lasts 12 hours (one shift and overtime).
pub const SHORT_SESSION_MS: u64 = 12 * 3_600_000;
/// How far a clock may go back before sign-ins made with it end (C15-07).
const CLOCK_SLACK_MS: u64 = 24 * 3_600_000;
/// A session is valid until it expires. One that ends further ahead than a new one could was
/// made while the clock was wrong (ahead), so it ends now that the clock is right.
fn session_valid(s: &Session, now: u64) -> bool {
    now < s.expires && s.expires <= now.saturating_add(SESSION_MS + CLOCK_SLACK_MS)
}

// ----- Sign-in limits (C15-02, C15-09) -----

/// Wrong sign-ins (any name) from one computer within [`ADDRESS_WINDOW`] before it must wait.
const ADDRESS_FAILURES: usize = 20;
const ADDRESS_WINDOW: Duration = Duration::from_secs(10 * 60);
/// Wrong passwords for one name on one computer before a one-minute pause. After the pause the
/// count starts again: one more wrong password does not lock the name again.
const PAIR_FAILURES: u32 = 5;
const PAIR_LOCK: Duration = Duration::from_secs(60);
/// Wrong passwords for one name from all computers within [`NAME_WINDOW`]; then the name signs
/// in only on computers where it signed in before, until the window has passed.
const NAME_FAILURES: usize = 30;
const NAME_WINDOW: Duration = Duration::from_secs(15 * 60);
/// A computer where a name signed in stays "known" for that name for 60 days.
const KNOWN_MS: u64 = 60 * 24 * 3_600_000;
/// fix16b (C16-25): a name known on a computer is not kept out by other people's wrong sign-ins
/// there; it has its own allowance of wrong passwords on that computer within
/// [`ADDRESS_WINDOW`].
const KNOWN_PAIR_FAILURES: usize = 10;
/// Sign-ins from one computer checked at the same time. `serve` lets four sign-ins in at once
/// (two hash at a time); several people on one computer (a terminal server, five browsers at
/// shift start) wait their turn there instead of being refused (C15-02).
const INFLIGHT_PER_ADDRESS: usize = 8;
/// Password hashes computed at the same time (each takes about half a second of one core).
pub const HASH_SLOTS: usize = 2;
/// How long a sign-in waits for a free hashing slot before the server says it is busy.
const HASH_WAIT: Duration = Duration::from_secs(20);

/// A sign-in refused before the password was checked: too many attempts (HTTP 429) or too many
/// sign-ins at the same moment (HTTP 503).
#[derive(Debug)]
pub struct Refused {
    pub status: u16,
    pub message: String,
}
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Refused {}
fn refused(status: u16, message: impl Into<String>) -> anyhow::Error {
    Refused {
        status,
        message: message.into(),
    }
    .into()
}

#[derive(Default)]
struct Limits {
    address: HashMap<String, VecDeque<Instant>>,
    pair: HashMap<(String, String), (u32, Option<Instant>)>,
    /// fix16b (C16-25): wrong passwords per name and computer within [`ADDRESS_WINDOW`].
    pair_recent: HashMap<(String, String), VecDeque<Instant>>,
    name: HashMap<String, VecDeque<Instant>>,
    inflight: HashMap<String, usize>,
}
/// Drop times older than `window`; the number left.
fn recent(list: &mut VecDeque<Instant>, window: Duration, now: Instant) -> usize {
    while list
        .front()
        .is_some_and(|t| now.duration_since(*t) > window)
    {
        list.pop_front();
    }
    list.len()
}
fn minutes(d: Duration) -> u64 {
    d.as_secs().div_ceil(60).max(1)
}
impl Limits {
    /// Forget old entries so a flood of made-up names cannot fill the memory.
    fn prune(&mut self, now: Instant) {
        if self.pair.len() + self.address.len() + self.name.len() < 4096 {
            return;
        }
        self.address
            .retain(|_, l| recent(l, ADDRESS_WINDOW, now) > 0);
        self.pair_recent
            .retain(|_, l| recent(l, ADDRESS_WINDOW, now) > 0);
        self.name.retain(|_, l| recent(l, NAME_WINDOW, now) > 0);
        self.pair
            .retain(|_, (_, lock)| lock.is_some_and(|t| t > now));
    }
    /// May this computer try this name now? `known` = the name signed in here before.
    fn check(&mut self, key: &str, address: &str, known: bool, now: Instant) -> Result<()> {
        self.prune(now);
        let pair = (key.to_string(), address.to_string());
        // fix16b (C16-25): a name that signed in on this computer before is not kept out by other
        // people's wrong sign-ins here, as long as its own wrong passwords stay few.
        let own = self
            .pair_recent
            .get_mut(&pair)
            .map_or(0, |l| recent(l, ADDRESS_WINDOW, now));
        if let Some(list) = self.address.get_mut(address)
            && recent(list, ADDRESS_WINDOW, now) >= ADDRESS_FAILURES
            && (!known || own >= KNOWN_PAIR_FAILURES)
        {
            let wait = ADDRESS_WINDOW.saturating_sub(now.duration_since(list[0]));
            return Err(refused(
                429,
                format!(
                    "Too many wrong sign-ins from this computer. Wait {} minutes and try again, or ask an admin to clear the pause ({USERS_MENU} › Clear sign-in pauses). People who signed in on this computer before can still sign in.",
                    minutes(wait)
                ),
            ));
        }
        if let Some((count, lock)) = self.pair.get_mut(&pair) {
            match lock {
                Some(until) if *until > now => {
                    return Err(refused(
                        429,
                        "Too many wrong passwords for this name on this computer. Wait one minute and try again.",
                    ));
                }
                // The pause is over: the count starts again.
                Some(_) => {
                    *count = 0;
                    *lock = None;
                }
                None => {}
            }
        }
        if !known
            && let Some(list) = self.name.get_mut(key)
            && recent(list, NAME_WINDOW, now) >= NAME_FAILURES
        {
            return Err(refused(
                429,
                "Many wrong passwords were typed for this name from other computers, so for 15 minutes it can sign in only on a computer where it signed in before. Use one of those computers, or try again later.",
            ));
        }
        let inflight = self.inflight.entry(address.to_string()).or_default();
        if *inflight >= INFLIGHT_PER_ADDRESS {
            return Err(refused(
                429,
                "This computer is already signing in. Wait for that answer.",
            ));
        }
        *inflight += 1;
        Ok(())
    }
    fn done(&mut self, address: &str) {
        if let Some(n) = self.inflight.get_mut(address) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                self.inflight.remove(address);
            }
        }
    }
    /// Count a wrong password. True when this one paused the name on this computer.
    fn failed(&mut self, key: &str, address: &str, now: Instant) -> bool {
        self.address
            .entry(address.to_string())
            .or_default()
            .push_back(now);
        self.name.entry(key.to_string()).or_default().push_back(now);
        self.pair_recent
            .entry((key.to_string(), address.to_string()))
            .or_default()
            .push_back(now);
        let entry = self
            .pair
            .entry((key.to_string(), address.to_string()))
            .or_insert((0, None));
        entry.0 += 1;
        if entry.0 >= PAIR_FAILURES {
            entry.1 = Some(now + PAIR_LOCK);
            return true;
        }
        false
    }
    fn succeeded(&mut self, key: &str, address: &str) {
        self.pair.remove(&(key.to_string(), address.to_string()));
    }
    /// fix16b (C16-25): computers and names paused now.
    fn paused(&mut self, now: Instant) -> (usize, usize) {
        let computers = self
            .address
            .values_mut()
            .map(|l| recent(l, ADDRESS_WINDOW, now))
            .filter(|n| *n >= ADDRESS_FAILURES)
            .count();
        let names = self
            .pair
            .values()
            .filter(|(_, lock)| lock.is_some_and(|t| t > now))
            .count()
            + self
                .name
                .values_mut()
                .map(|l| recent(l, NAME_WINDOW, now))
                .filter(|n| *n >= NAME_FAILURES)
                .count();
        (computers, names)
    }
    /// fix16b (C16-25): an admin clears every pause: the counts start again.
    fn clear(&mut self) {
        self.address.clear();
        self.pair.clear();
        self.pair_recent.clear();
        self.name.clear();
    }
}

/// At most [`HASH_SLOTS`] password hashes at the same time, outside every lock: a flood of
/// sign-ins cannot stop the other routes (C15-02).
struct HashSlots {
    busy: Mutex<usize>,
    free: Condvar,
}
static HASHING: HashSlots = HashSlots {
    busy: Mutex::new(0),
    free: Condvar::new(),
};
struct HashSlot;
impl Drop for HashSlot {
    fn drop(&mut self) {
        let mut busy = HASHING.busy.lock().unwrap_or_else(|e| e.into_inner());
        *busy = busy.saturating_sub(1);
        HASHING.free.notify_one();
    }
}
fn hash_slot(wait: Duration) -> Option<HashSlot> {
    let deadline = Instant::now() + wait;
    let mut busy = HASHING.busy.lock().unwrap_or_else(|e| e.into_inner());
    while *busy >= HASH_SLOTS {
        let left = deadline.checked_duration_since(Instant::now())?;
        busy = HASHING
            .free
            .wait_timeout(busy, left)
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
    *busy += 1;
    Some(HashSlot)
}
fn busy_signing_in() -> anyhow::Error {
    refused(
        503,
        "Many people are signing in at the same moment. Try again in a few seconds.",
    )
}

struct Auth {
    path: PathBuf,
    users: Users,
    stamp: Stamp,
    /// Set while the users file has no users, or no admin who can sign in (recovery): the code
    /// the server printed.
    setup_code: Option<String>,
    /// The setup code makes an admin in a users file that has users but no admin (C15-15).
    recovery: bool,
    sessions: HashMap<String, Session>,
    limits: Limits,
    /// Name (lower case) -> computer address -> last sign-in (ms).
    known: BTreeMap<String, BTreeMap<String, u64>>,
    /// The last problem with the users file: logged once and shown on the admin's Users screen.
    problem: Option<String>,
}
/// One sign-in state per users file (a server has one; tests use several).
static AUTH: Mutex<BTreeMap<PathBuf, Auth>> = Mutex::new(BTreeMap::new());

fn sessions_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".sessions");
    PathBuf::from(p)
}
fn signins_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".signins");
    PathBuf::from(p)
}
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
fn setup_code() -> Result<String> {
    // 12 letters and digits without look-alikes (0/O, 1/I/L), in groups of four.
    const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let raw = random_bytes::<12>()?;
    let chars: String = raw
        .iter()
        .map(|b| ALPHABET[usize::from(*b) % ALPHABET.len()] as char)
        .collect();
    Ok(format!(
        "{}-{}-{}",
        &chars[0..4],
        &chars[4..8],
        &chars[8..12]
    ))
}

/// What `serve` prints at start.
#[derive(Debug, Clone)]
pub struct Startup {
    pub users: usize,
    pub admins: usize,
    pub setup_code: Option<String>,
    /// The users file has users but no admin who can sign in: `setup_code` makes one.
    pub recovery: bool,
}

impl Auth {
    fn open(path: &Path) -> Result<Self> {
        let users = read_users(path)?;
        let now = now_ms();
        let sessions = fs::read(sessions_path(path))
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<Session>>(&b).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|s| session_valid(s, now))
            .map(|s| (s.hash.clone(), s))
            .collect();
        let known = fs::read(signins_path(path))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let recovery = !users.users.is_empty() && !has_admin(&users);
        let setup_code = (users.users.is_empty() || recovery)
            .then(setup_code)
            .transpose()?;
        Ok(Self {
            path: path.to_path_buf(),
            stamp: stamp(path),
            users,
            setup_code,
            recovery,
            sessions,
            limits: Limits::default(),
            known,
            problem: None,
        })
    }
    /// Pick up hand edits of the users file. A bad edit keeps the last good list (C14-18) and is
    /// shown to admins. Sign-ins of people whose password or token changed, or who were stopped,
    /// removed or renamed, end at once.
    fn refresh(&mut self) {
        let now = stamp(&self.path);
        if now == self.stamp {
            return;
        }
        self.stamp = now;
        match read_users(&self.path) {
            Ok(users) => {
                if users.users.is_empty()
                    && self.setup_code.is_none()
                    && !self.users.users.is_empty()
                {
                    // Users were removed by hand: keep the old list rather than open setup to anyone.
                    let msg = "The users file is now empty. BETA keeps the last good list; restart the server to run first-run setup again.".to_string();
                    if self.problem.as_deref() != Some(&msg) {
                        eprintln!("{msg}");
                        self.problem = Some(msg);
                    }
                    return;
                }
                let ended: Vec<String> = self
                    .users
                    .users
                    .iter()
                    .filter(
                        |old| match users.users.iter().find(|u| u.name == old.name) {
                            None => true,
                            Some(u) => {
                                u.password != old.password
                                    || u.token != old.token
                                    || (u.disabled && !old.disabled)
                            }
                        },
                    )
                    .map(|u| u.name.clone())
                    .collect();
                self.users = users;
                self.problem = None;
                for name in ended {
                    self.end_sessions_of(&name);
                }
                if has_admin(&self.users) {
                    if self.recovery {
                        self.setup_code = None;
                        self.recovery = false;
                    }
                    if !self.users.users.is_empty() {
                        self.setup_code = None;
                    }
                } else if !self.users.users.is_empty() {
                    // Every admin was stopped or removed by hand: print a recovery code.
                    if self.setup_code.is_none()
                        && let Ok(code) = setup_code()
                    {
                        eprintln!(
                            "The users file has no admin who can sign in. Recovery: open the app and enter this code to make an admin: {code}"
                        );
                        self.setup_code = Some(code);
                    }
                    self.recovery = self.setup_code.is_some();
                }
                eprintln!("Users file reloaded: {} users.", self.users.users.len());
            }
            Err(e) => {
                let msg = format!(
                    "The users file changed but is not valid: {e:#}. BETA keeps the last good list ({} users) until it is fixed.",
                    self.users.users.len()
                );
                if self.problem.as_deref() != Some(&msg) {
                    eprintln!("{msg}");
                    self.problem = Some(msg);
                }
            }
        }
    }
    fn save_users(&mut self) -> Result<()> {
        check_users(&self.users)?;
        let mut bytes = serde_json::to_vec_pretty(&self.users)?;
        bytes.push(b'\n');
        write_atomic(&self.path, &bytes)?;
        self.stamp = stamp(&self.path);
        Ok(())
    }
    fn save_sessions(&mut self) {
        let now = now_ms();
        self.sessions.retain(|_, s| session_valid(s, now));
        let list: Vec<&Session> = self.sessions.values().collect();
        if let Ok(bytes) = serde_json::to_vec(&list)
            && let Err(e) = write_atomic(&sessions_path(&self.path), &bytes)
        {
            eprintln!("Sign-ins could not be saved ({e}); people sign in again after a restart.");
        }
    }
    fn knows(&self, key: &str, address: &str) -> bool {
        let now = now_ms();
        self.known
            .get(key)
            .and_then(|m| m.get(address))
            .is_some_and(|at| now.saturating_sub(*at) < KNOWN_MS && *at <= now + CLOCK_SLACK_MS)
    }
    fn remember_address(&mut self, key: &str, address: &str) {
        let now = now_ms();
        let list = self.known.entry(key.to_string()).or_default();
        let fresh = list
            .get(address)
            .is_some_and(|at| now.saturating_sub(*at) < 24 * 3_600_000 && *at <= now);
        if fresh {
            return;
        }
        list.insert(address.to_string(), now);
        list.retain(|_, at| now.saturating_sub(*at) < KNOWN_MS && *at <= now + CLOCK_SLACK_MS);
        while list.len() > 20 {
            let oldest = list
                .iter()
                .min_by_key(|(_, at)| **at)
                .map(|(a, _)| a.clone());
            if let Some(a) = oldest {
                list.remove(&a);
            }
        }
        if let Ok(bytes) = serde_json::to_vec(&self.known)
            && let Err(e) = write_atomic(&signins_path(&self.path), &bytes)
        {
            eprintln!("Known sign-in computers could not be saved ({e}).");
        }
    }
    fn user(&self, name: &str) -> Option<&UserEntry> {
        self.users
            .users
            .iter()
            .find(|u| u.name.eq_ignore_ascii_case(name.trim()))
    }
    fn signed_in(&self, u: &UserEntry) -> LocalUser {
        LocalUser {
            name: u.name.clone(),
            role: u.role,
        }
    }
    fn session(&self, bearer: &str) -> Option<&Session> {
        let hash = hex(&Sha256::digest(bearer.as_bytes()));
        self.sessions.get(&hash)
    }
    fn authenticate(&mut self, bearer: &str) -> Result<LocalUser> {
        self.refresh();
        let hash = hex(&Sha256::digest(bearer.as_bytes()));
        if let Some(s) = self.sessions.get(&hash) {
            if !session_valid(s, now_ms()) {
                self.sessions.remove(&hash);
                bail!("Your sign-in has ended. Sign in again.");
            }
            let name = s.name.clone();
            return match self.user(&name) {
                Some(u) if !u.disabled => Ok(self.signed_in(u)),
                _ => bail!("This user can no longer sign in. Ask an admin."),
            };
        }
        let mut found = None;
        for u in &self.users.users {
            if let Some(t) = &u.token
                && same(t.as_bytes(), bearer.as_bytes())
                && !u.disabled
            {
                found = Some(self.signed_in(u));
            }
        }
        found.ok_or_else(|| anyhow::anyhow!("Invalid user token"))
    }
    fn new_session(&mut self, name: &str, remember: bool) -> Result<String> {
        let token = hex(&random_bytes::<32>()?);
        let hash = hex(&Sha256::digest(token.as_bytes()));
        let life = if remember {
            SESSION_MS
        } else {
            SHORT_SESSION_MS
        };
        self.sessions.insert(
            hash.clone(),
            Session {
                hash,
                name: name.into(),
                expires: now_ms() + life,
                remember,
            },
        );
        self.save_sessions();
        Ok(token)
    }
    fn end_sessions_of(&mut self, name: &str) {
        self.sessions
            .retain(|_, s| !s.name.eq_ignore_ascii_case(name));
        self.save_sessions();
    }
}

fn with_auth<T>(path: &Path, f: impl FnOnce(&mut Auth) -> Result<T>) -> Result<T> {
    let mut guard = AUTH.lock().unwrap_or_else(|e| e.into_inner());
    if !guard.contains_key(path) {
        let auth = Auth::open(path)?;
        guard.insert(path.to_path_buf(), auth);
    }
    f(guard.get_mut(path).expect("opened"))
}

/// Check the users file when the server starts. An error stops the server (C14-18).
pub fn start(path: &Path) -> Result<Startup> {
    let mut guard = AUTH.lock().unwrap_or_else(|e| e.into_inner());
    let auth = Auth::open(path)?;
    let info = Startup {
        users: auth.users.users.len(),
        admins: auth
            .users
            .users
            .iter()
            .filter(|u| u.role == Role::Admin && !u.disabled)
            .count(),
        setup_code: auth.setup_code.clone(),
        recovery: auth.recovery,
    };
    guard.insert(path.to_path_buf(), auth);
    Ok(info)
}

/// The user of a session token or an API token.
pub fn authenticate(path: &Path, bearer: &str) -> Result<LocalUser> {
    with_auth(path, |a| a.authenticate(bearer))
}

/// True while setup is open: the users file has no users yet, or no admin who can sign in.
pub fn setup_needed(path: &Path) -> Result<bool> {
    Ok(setup_kind(path)?.is_some())
}
/// "first-run" (no users yet) or "recovery" (users but no admin who can sign in), while the
/// printed setup code works.
pub fn setup_kind(path: &Path) -> Result<Option<&'static str>> {
    with_auth(path, |a| {
        a.refresh();
        Ok(if a.users.users.is_empty() {
            Some("first-run")
        } else if a.recovery && a.setup_code.is_some() {
            Some("recovery")
        } else {
            None
        })
    })
}

/// Sign in with a name and password; returns a session token for `Authorization: Bearer`.
pub fn sign_in(path: &Path, name: &str, password: &str) -> Result<(String, LocalUser)> {
    sign_in_from(path, name, password, "", true)
}

/// Sign in from the computer at `address` (the TCP peer, or the proxy's forwarded address).
/// Limits per computer, per name and computer, and per name keep guessing slow without letting
/// anyone keep a user out of the computers they use (C15-09). The password hash is checked
/// outside every lock, at most [`HASH_SLOTS`] at a time (C15-02).
pub fn sign_in_from(
    path: &Path,
    name: &str,
    password: &str,
    address: &str,
    remember: bool,
) -> Result<(String, LocalUser)> {
    let key = name.trim().to_lowercase();
    ensure!(
        !key.is_empty() && key.chars().count() <= 60,
        "Wrong user name or password."
    );
    ensure!(
        password.chars().count() <= 200,
        "Wrong user name or password."
    );
    // 1. Under the lock: the limits, then a copy of the stored hash.
    let (user, stored) = with_auth(path, |a| {
        a.refresh();
        let known = a.knows(&key, address);
        a.limits.check(&key, address, known, Instant::now())?;
        let user = a.user(name).filter(|u| !u.disabled).cloned();
        let stored = user.as_ref().and_then(|u| u.password.clone());
        Ok((user, stored))
    })?;
    let finish = |a: &mut Auth| a.limits.done(address);
    // 2. Without any lock: the slow hash. An unknown name costs the same time.
    let ok = {
        let Some(_slot) = hash_slot(HASH_WAIT) else {
            with_auth(path, |a| {
                finish(a);
                Ok(())
            })?;
            return Err(busy_signing_in());
        };
        match &stored {
            Some(stored) => verify_password(password, stored),
            None => {
                let _ = pbkdf2_sha256(
                    password.as_bytes(),
                    b"no-such-user-salt",
                    PASSWORD_ITERATIONS,
                );
                false
            }
        }
    };
    // 3. Under the lock again: count the result.
    with_auth(path, |a| {
        finish(a);
        let now = Instant::now();
        // The user may have been stopped or got a new password while the hash ran.
        let still = a
            .user(name)
            .filter(|u| !u.disabled && u.password == stored)
            .cloned();
        match (ok, still, user) {
            (true, Some(u), Some(_)) => {
                a.limits.succeeded(&key, address);
                a.remember_address(&key, address);
                let token = a.new_session(&u.name, remember)?;
                Ok((token, a.signed_in(&u)))
            }
            _ => {
                if a.limits.failed(&key, address, now) {
                    bail!(
                        "Wrong user name or password. That was the fifth wrong password for this name on this computer: wait one minute before you try again."
                    );
                }
                bail!("Wrong user name or password.")
            }
        }
    })
}

/// Sign in in the app with a per-user API token: the token is checked (wrong ones count like
/// wrong passwords) and a session is made, so the browser keeps a session, never the API token.
pub fn sign_in_token(
    path: &Path,
    token: &str,
    address: &str,
    remember: bool,
) -> Result<(String, LocalUser)> {
    let key = "<api token>";
    with_auth(path, |a| {
        a.refresh();
        a.limits.check(key, address, true, Instant::now())?;
        a.limits.done(address);
        match a.authenticate(token) {
            Ok(user) => {
                a.limits.succeeded(key, address);
                let t = a.new_session(&user.name, remember)?;
                Ok((t, user))
            }
            Err(_) => {
                a.limits.failed(key, address, Instant::now());
                bail!("That token is not valid on this server.")
            }
        }
    })
}

/// End one sign-in.
pub fn sign_out(path: &Path, bearer: &str) -> Result<()> {
    with_auth(path, |a| {
        let hash = hex(&Sha256::digest(bearer.as_bytes()));
        a.sessions.remove(&hash);
        a.save_sessions();
        Ok(())
    })
}

/// First-run setup: the person with the code the server printed becomes the first admin.
pub fn setup(path: &Path, code: &str, name: &str, password: &str) -> Result<(String, LocalUser)> {
    setup_from(path, code, name, password, "", true).map(|(t, u, _)| (t, u))
}

/// First-run setup or recovery (C15-15) from the computer at `address`. With users but no admin
/// who can sign in, the code makes `name` an admin: an existing user gets the Admin role, sign-in
/// back and the new password; a new name is added. Returns the token, the user and the words
/// for the audit log.
pub fn setup_from(
    path: &Path,
    code: &str,
    name: &str,
    password: &str,
    address: &str,
    remember: bool,
) -> Result<(String, LocalUser, String)> {
    let typed: String = code
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_uppercase();
    let key = "<setup code>";
    with_auth(path, |a| {
        a.refresh();
        let Some(expected) = a
            .setup_code
            .clone()
            .filter(|_| a.users.users.is_empty() || a.recovery)
        else {
            bail!("This server is already set up. Sign in with your user name and password.");
        };
        a.limits.check(key, address, true, Instant::now())?;
        a.limits.done(address);
        let wanted: String = expected
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        if !same(typed.as_bytes(), wanted.as_bytes()) {
            a.limits.failed(key, address, Instant::now());
            bail!(
                "That is not the setup code. The code is in the window where the server was started."
            );
        }
        check_name(name)?;
        check_password(name, password)?;
        Ok(())
    })?;
    let hash = {
        let Some(_slot) = hash_slot(HASH_WAIT) else {
            return Err(busy_signing_in());
        };
        hash_password(password, PASSWORD_ITERATIONS)?
    };
    with_auth(path, |a| {
        let open = a.setup_code.is_some() && (a.users.users.is_empty() || a.recovery);
        ensure!(
            open,
            "This server is already set up. Sign in with your user name and password."
        );
        let before = a.users.clone();
        let text = if a.users.users.is_empty() {
            a.users.users.push(UserEntry {
                name: name.into(),
                role: Role::Admin,
                token: None,
                password: Some(hash),
                disabled: false,
            });
            "first-run setup: first admin".to_string()
        } else if let Some(u) = a
            .users
            .users
            .iter_mut()
            .find(|u| u.name.eq_ignore_ascii_case(name.trim()))
        {
            u.role = Role::Admin;
            u.disabled = false;
            u.password = Some(hash);
            format!(
                "recovery with the server's code: made {} an admin with a new password",
                u.name
            )
        } else {
            a.users.users.push(UserEntry {
                name: name.into(),
                role: Role::Admin,
                token: None,
                password: Some(hash),
                disabled: false,
            });
            format!("recovery with the server's code: added {name} as Admin")
        };
        if let Err(e) = a.save_users() {
            a.users = before;
            return Err(e);
        }
        a.setup_code = None;
        a.recovery = false;
        let stored = a.user(name).cloned().context("saved")?;
        a.end_sessions_of(&stored.name);
        let token = a.new_session(&stored.name, remember)?;
        Ok((token, a.signed_in(&stored), text))
    })
}

/// A user as the admin screen shows it (never the token or password hash).
#[derive(Debug, Clone, Serialize)]
pub struct UserView {
    pub name: String,
    pub role: Role,
    pub role_label: &'static str,
    pub password: bool,
    pub token: bool,
    pub disabled: bool,
}
fn views(users: &Users) -> Vec<UserView> {
    users
        .users
        .iter()
        .map(|u| UserView {
            name: u.name.clone(),
            role: u.role,
            role_label: u.role.label(),
            password: u.password.is_some(),
            token: u.token.is_some(),
            disabled: u.disabled,
        })
        .collect()
}
pub fn list_users(path: &Path) -> Result<Vec<UserView>> {
    Ok(users_state(path)?.users)
}
/// The admin's Users screen: the users, the list's revision (sent back with a change) and a
/// problem with the users file, if a hand edit broke it (C15-15).
#[derive(Debug, Clone, Serialize)]
pub struct UsersState {
    pub users: Vec<UserView>,
    pub revision: String,
    pub problem: Option<String>,
    /// fix16b (C16-25): computers and names whose sign-in is paused now.
    pub paused: (usize, usize),
}
pub fn users_state(path: &Path) -> Result<UsersState> {
    with_auth(path, |a| {
        a.refresh();
        Ok(UsersState {
            users: views(&a.users),
            revision: users_revision(&a.users),
            problem: a.problem.clone(),
            paused: a.limits.paused(Instant::now()),
        })
    })
}

/// One change to the users file by an admin.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum UserChange {
    Add {
        name: String,
        role: Role,
        password: String,
    },
    Role {
        name: String,
        role: Role,
    },
    Password {
        name: String,
        password: String,
    },
    Disable {
        name: String,
    },
    Enable {
        name: String,
    },
    Remove {
        name: String,
    },
    /// fix16b (C16-25): end every sign-in pause (wrong passwords on a shared computer).
    ClearPauses,
}

/// Apply a change from the admin screen. Keeps at least one admin who can sign in. Returns
/// the audit text ("added Kiran as Cutting").
pub fn change_users(path: &Path, by: &LocalUser, change: UserChange) -> Result<String> {
    change_users_at(path, by, change, None)
}

/// The old and new values of a users change for the audit log (C15-19). Passwords are never
/// shown, only that one was set.
pub fn users_change_rows(change: &UserChange, before: &[UserView]) -> Vec<Change> {
    let row = |field: String, old: &str, new: &str| Change {
        record: "users".into(),
        field,
        old: old.into(),
        new: new.into(),
    };
    let find = |name: &str| {
        before
            .iter()
            .find(|u| u.name.eq_ignore_ascii_case(name.trim()))
    };
    match change {
        UserChange::Add { name, role, .. } => vec![row(
            format!("user {name}"),
            "",
            &format!("{} (password set)", role.label()),
        )],
        UserChange::Role { name, role } => vec![row(
            format!("role of {name}"),
            find(name).map_or("", |u| u.role_label),
            role.label(),
        )],
        UserChange::Password { name, .. } => {
            vec![row(format!("password of {name}"), "", "new password set")]
        }
        UserChange::Disable { name } => {
            vec![row(format!("sign-in of {name}"), "allowed", "stopped")]
        }
        UserChange::Enable { name } => {
            vec![row(format!("sign-in of {name}"), "stopped", "allowed")]
        }
        UserChange::Remove { name } => vec![row(
            format!("user {name}"),
            find(name).map_or("", |u| u.role_label),
            "removed",
        )],
        UserChange::ClearPauses => vec![row("sign-in pauses".into(), "", "cleared")],
    }
}

/// [`change_users`] with the list revision the admin's screen showed (C15-15): if another admin
/// changed the users since, the change is refused and the screen shows the new list. Password
/// hashes are made before the lock.
pub fn change_users_at(
    path: &Path,
    by: &LocalUser,
    change: UserChange,
    revision: Option<&str>,
) -> Result<String> {
    ensure!(by.role == Role::Admin, "Only an admin can change users.");
    let hash = match &change {
        UserChange::Add { name, password, .. } | UserChange::Password { name, password } => {
            check_name(name.trim())?;
            check_password(name, password)?;
            let Some(_slot) = hash_slot(HASH_WAIT) else {
                return Err(busy_signing_in());
            };
            Some(hash_password(password, PASSWORD_ITERATIONS)?)
        }
        _ => None,
    };
    with_auth(path, |a| {
        a.refresh();
        if let Some(seen) = revision
            && seen != users_revision(&a.users)
        {
            return Err(Conflict(
                "Another admin changed the users a moment ago. The list now shows their change: check it and do yours again if it is still needed.".into(),
            )
            .into());
        }
        let before = a.users.clone();
        // Sign-ins to end once the change is saved (new password, stopped or removed user).
        let mut end = None;
        let find = |a: &mut Auth, name: &str| -> Result<usize> {
            a.users
                .users
                .iter()
                .position(|u| u.name.eq_ignore_ascii_case(name.trim()))
                .with_context(|| format!("There is no user called {name}."))
        };
        let text = match change {
            UserChange::Add { name, role, .. } => {
                check_name(&name)?;
                ensure!(
                    a.user(&name).is_none(),
                    "There is already a user called {name}."
                );
                a.users.users.push(UserEntry {
                    name: name.clone(),
                    role,
                    token: None,
                    password: hash,
                    disabled: false,
                });
                format!("added user {name} as {}", role.label())
            }
            UserChange::Role { name, role } => {
                let i = find(a, &name)?;
                let old = a.users.users[i].role;
                a.users.users[i].role = role;
                format!(
                    "changed the role of {} from {} to {}",
                    a.users.users[i].name,
                    old.label(),
                    role.label()
                )
            }
            UserChange::Password { name, .. } => {
                let i = find(a, &name)?;
                let n = a.users.users[i].name.clone();
                a.users.users[i].password = hash;
                end = Some(n.clone());
                format!("set a new password for {n}")
            }
            UserChange::Disable { name } => {
                let i = find(a, &name)?;
                let n = a.users.users[i].name.clone();
                a.users.users[i].disabled = true;
                end = Some(n.clone());
                format!("stopped sign-in for {n}")
            }
            UserChange::Enable { name } => {
                let i = find(a, &name)?;
                a.users.users[i].disabled = false;
                format!("allowed sign-in for {} again", a.users.users[i].name)
            }
            UserChange::Remove { name } => {
                let i = find(a, &name)?;
                let n = a.users.users.remove(i).name;
                end = Some(n.clone());
                format!("removed user {n}")
            }
            UserChange::ClearPauses => {
                let (computers, names) = a.limits.paused(Instant::now());
                a.limits.clear();
                format!(
                    "cleared the sign-in pauses ({computers} computer{}, {names} name{})",
                    if computers == 1 { "" } else { "s" },
                    if names == 1 { "" } else { "s" }
                )
            }
        };
        if has_admin(&before) && !has_admin(&a.users) {
            a.users = before;
            bail!("Keep at least one admin who can sign in.");
        }
        if let Err(e) = a.save_users() {
            a.users = before;
            return Err(e);
        }
        if let Some(name) = end {
            a.end_sessions_of(&name);
        }
        Ok(text)
    })
}

/// A signed-in person changes their own password (C15-09): the current password is checked
/// (wrong ones count like wrong sign-ins), every sign-in of the person ends, and the caller gets
/// a new one. Returns the new session token.
pub fn change_own_password(
    path: &Path,
    user: &LocalUser,
    current_password: &str,
    new_password: &str,
    bearer: &str,
    address: &str,
) -> Result<String> {
    let key = user.name.to_lowercase();
    check_password(&user.name, new_password)?;
    ensure!(
        current_password != new_password,
        "The new password is the same as the current one."
    );
    let (stored, remember) = with_auth(path, |a| {
        a.refresh();
        a.limits.check(&key, address, true, Instant::now())?;
        let stored = a
            .user(&user.name)
            .filter(|u| !u.disabled)
            .and_then(|u| u.password.clone());
        let remember = a.session(bearer).is_none_or(|s| s.remember);
        if stored.is_none() {
            a.limits.done(address);
            bail!(
                "This user signs in with an API token, not a password. An admin can set a password ({USERS_MENU})."
            );
        }
        Ok((stored.unwrap_or_default(), remember))
    })?;
    let (ok, hash) = {
        let Some(_slot) = hash_slot(HASH_WAIT) else {
            with_auth(path, |a| {
                a.limits.done(address);
                Ok(())
            })?;
            return Err(busy_signing_in());
        };
        let ok = verify_password(current_password, &stored);
        (
            ok,
            ok.then(|| hash_password(new_password, PASSWORD_ITERATIONS)),
        )
    };
    with_auth(path, |a| {
        a.limits.done(address);
        if !ok {
            a.limits.failed(&key, address, Instant::now());
            bail!("The current password is wrong. Your password was not changed.");
        }
        let i = a
            .users
            .users
            .iter()
            .position(|u| u.name == user.name && u.password.as_deref() == Some(&stored))
            .context("Your user changed meanwhile. Sign in again.")?;
        let before = a.users.clone();
        a.users.users[i].password = Some(hash.context("hash")??);
        if let Err(e) = a.save_users() {
            a.users = before;
            return Err(e);
        }
        a.limits.succeeded(&key, address);
        a.end_sessions_of(&user.name);
        a.new_session(&user.name, remember)
    })
}

/// Record a users-file change in the shared project's audit log (no project data changes).
pub fn audit_users_change(path: &Path, by: &LocalUser, text: &str, now: u64) -> Result<()> {
    audit_users_change_with(path, by, text, Vec::new(), now)
}

/// [`audit_users_change`] with the old and new values (C15-19).
pub fn audit_users_change_with(
    path: &Path,
    by: &LocalUser,
    text: &str,
    changes: Vec<Change>,
    now: u64,
) -> Result<()> {
    let _guard = LOCK
        .lock()
        .map_err(|_| anyhow::anyhow!("Project lock failed"))?;
    let latest = current(path)?;
    let mut p = (*latest).clone();
    let mut entry = History::new(now, by.name.clone(), format!("users:{text}"));
    entry.changes = changes;
    p.audit.push(entry);
    p.revision = p.revision.checked_add(1).context("Revision overflow")?;
    let p = Arc::new(p);
    let written = Written {
        before: latest.revision,
        after: p.revision,
        user: by.name.clone(),
        at: now,
        keys: BTreeSet::new(),
        sync: BTreeSet::new(),
        client: String::new(),
        request: String::new(),
        data: None,
        audit_len: p.audit.len(),
        whole: false,
        tail: tail(&p),
    };
    commit(path, &latest, &p, &BTreeSet::new(), false, &written)?;
    let saved = with_log(path, &latest, |log| {
        log.push(written);
        log.snapshot(&p)
    });
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).insert(
        path.to_path_buf(),
        Cached {
            stamp: stamp(path),
            project: Arc::clone(&p),
        },
    );
    save_log(path, saved);
    Ok(())
}

pub fn consumption(p: &Project) -> Result<serde_json::Value> {
    let mut sums: std::collections::BTreeMap<(String, String), (f64, f64, f64)> =
        Default::default();
    for r in p.records.values() {
        if let Entity::Lay {
            marker_id,
            assigned_rolls,
            ..
        } = &r.entity
            && let Entity::Marker {
                marker_order_id, ..
            } = &p.records[marker_id].entity
            && let Entity::MarkerOrder {
                order_id,
                fabric_group_id,
                ..
            } = &p.records[marker_order_id].entity
            && let Entity::Order { fabric_groups, .. } = &p.records[order_id].entity
        {
            let f = fabric_groups
                .iter()
                .find(|f| &f.id == fabric_group_id)
                .ok_or_else(|| anyhow::anyhow!("Missing group"))?;
            let metres = assigned_rolls.iter().map(|r| r.length_m).sum::<f64>();
            let kg = metres * f.width_mm / 1000. * f64::from(f.lay_type.layers()) * f.gsm / 1000.;
            let cost = f.price
                * match f.price_unit {
                    PriceUnit::PerM => metres,
                    PriceUnit::PerKg => kg,
                };
            let v = sums
                .entry((order_id.clone(), fabric_group_id.clone()))
                .or_default();
            v.0 += metres;
            v.1 += kg;
            v.2 += cost;
        }
    }
    // fix16a (C16-16): a GSM or price nobody typed is 0; say so, so 0 kg or 0 cost is not read as fact.
    let set = |order_id: &str, group: &str| -> (bool, bool) {
        match p.records.get(order_id).map(|r| &r.entity) {
            Some(Entity::Order { fabric_groups, .. }) => fabric_groups
                .iter()
                .find(|f| f.id == group)
                .map_or((false, false), |f| (f.gsm > 0.0, f.price > 0.0)),
            _ => (false, false),
        }
    };
    Ok(serde_json::json!(sums.into_iter().map(|((order_id,fabric_group_id),(metres,kg,cost))|{let (gsm_set,price_set)=set(&order_id,&fabric_group_id);serde_json::json!({"order_id":order_id,"fabric_group_id":fabric_group_id,"allocated_m":metres,"allocated_kg":kg,"allocated_cost":cost,"gsm_set":gsm_set,"price_set":price_set})}).collect::<Vec<_>>()))
}
