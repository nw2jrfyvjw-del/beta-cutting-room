//! fix16b (C16-10, C16-11): the change journal beside a shared job file, the checks at start, a
//! lock against a second server, and consistent backups.
//!
//! - `<job file>.wal`, format 2: each line is `<json>\t<sum>`, where `sum` is the first 16 hex
//!   digits of the SHA-256 of `<json>`. The first line names the job file version the journal
//!   continues (revision and last audit entry). Each other line is one write: what it changed,
//!   the job's last audit entry after it, and who made it from which page with which request id.
//!   A line is on disk before its write is answered, so the change log of a restarted server
//!   knows every confirmed request again (C16-10).
//! - At start ([`open_job`]) the server locks the job file (`<job file>.lock`: a second server
//!   on the same file is refused) and reads the journal. It applies a journal that continues the
//!   job file; it cuts off a part-written last line (a write a crash interrupted, so never
//!   confirmed); it removes a journal that is already in the job file (a crash while the job file
//!   was written whole). A journal that cannot be read, or that belongs to another version of the
//!   job file, stops the start with a plain explanation and the command that sets it aside
//!   (`beta-marker jobdb repair`). Nothing is skipped in silence, and nothing is ever written
//!   after a line nobody checked (C16-11).
//! - A full disk: a journal line that could not be written is cut back, and the change is refused
//!   as not saved. When the whole job file cannot be written, the journal keeps the changes and
//!   the server tries again a minute later.
//! - Backups ([`backup`], [`backup_files`]): one whole job file of one revision, made from the
//!   server's copy or from the files while the server writes them. [`restore`] puts a backup back
//!   while the server is stopped and keeps the files it replaces.
use super::*;
use std::io::{self, Read};

/// `<job file>` + `suffix`.
pub(super) fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(suffix);
    PathBuf::from(p)
}
pub(super) fn wal_path(path: &Path) -> PathBuf {
    suffixed(path, ".wal")
}

/// The whole job file is written after this many journal lines,
pub(super) const WAL_ENTRIES: usize = 400;
/// or when the journal is this big,
pub(super) const WAL_BYTES: u64 = 24 * 1024 * 1024;
/// or when its first change is this old (backups of the job file alone then lag at most about
/// this much).
pub(super) const WAL_AGE: Duration = Duration::from_secs(60);
/// After the whole job file could not be written (a full disk), the next try waits this long;
/// the journal keeps the changes meanwhile.
const FOLD_RETRY: Duration = Duration::from_secs(60);

#[derive(Serialize, Deserialize)]
struct WalHead {
    snapshot: u64,
    tail: String,
    /// 2 for this format; 0 (missing) for format 1 of the 1.0.0 candidate.
    #[serde(default)]
    v: u32,
}
#[derive(Serialize, Deserialize)]
pub(super) struct WalEntry {
    from: u64,
    to: u64,
    delta: serde_json::Value,
    /// The job's last audit entry after this write ([`tail`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    tail: String,
    /// Who made the write, from which page, with which request id (C16-10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    w: Option<Written>,
}

/// Durable confirmation point, independent of a journal that may be shortened outside BETA.
/// The job snapshot covers this point after compaction. Journal checks use normalized lines
/// so a harmless UTF-8 BOM or CRLF conversion does not invalidate confirmed changes.
#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Confirmation {
    base: u64,
    revision: u64,
    changes: usize,
    bytes: u64,
    identity: String,
    checksum: String,
}
fn confirm(path: &Path, c: &Confirmation) -> Result<()> {
    confirm_locked(path, c, None)
}
fn confirm_locked(path: &Path, c: &Confirmation, owner: Option<&fs::File>) -> Result<()> {
    write_atomic_checked(
        &suffixed(path, ".confirmed"),
        &serde_json::to_vec(c)?,
        || verify_owner(path, owner),
    )
}
fn confirmation_problem(path: &Path, l: &Loaded) -> Result<Option<String>> {
    let file = suffixed(path, ".confirmed");
    let bytes = match fs::read(&file) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if l.applied > 0 {
                return Ok(Some(format!(
                    "The confirmation file {} is missing. Run beta-marker jobdb repair \"{}\" to recover readable changes; their original confirmation cannot be verified.",
                    file.display(),
                    path.display()
                )));
            }
            // Upgrades from earlier servers have no confirmation sidecar. Their recent
            // request log can still prove that a shortened journal lost confirmed work.
            if let Some(log) = fs::read(log_path(path))
                .ok()
                .and_then(|b| serde_json::from_slice::<WriteLog>(&b).ok())
            {
                let missing = log
                    .items
                    .iter()
                    .filter(|w| w.after > l.project.revision)
                    .count();
                if missing > 0 {
                    return Ok(Some(format!(
                        "{missing} recorded changes are missing from {} and its journal. The server did not start. Run beta-marker jobdb repair \"{}\" or restore the backup with beta-marker jobdb restore <backup file> \"{}\".",
                        path.display(),
                        path.display(),
                        path.display()
                    )));
                }
            }
            return Ok(None);
        }
        Err(_) => bail!(
            "The confirmation file {} cannot be read. Run jobdb repair to recover readable changes, or restore the backup with jobdb restore.",
            file.display()
        ),
    };
    let c: Confirmation = serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).map_err(|_| {
        anyhow::anyhow!(
            "The confirmation file {} is damaged. Run jobdb repair to recover readable changes, or restore the backup with jobdb restore.",
            file.display()
        )
    })?;
    confirmation_problem_for(path, l, &c)
}
fn confirmation_problem_for(path: &Path, l: &Loaded, c: &Confirmation) -> Result<Option<String>> {
    // A snapshot already covers the confirmation point; replayed entries must
    // still belong to the expected journal.
    if l.project.revision >= c.revision && (l.applied == 0 || c.changes == 0) {
        return Ok(None);
    }
    let readable = if matches!(l.fit, Fit::Replay(_) | Fit::Folded) {
        l.scan
            .entries
            .iter()
            .filter(|e| e.from >= c.base && e.to <= c.revision)
            .count()
    } else {
        // Readable lines from another snapshot cannot recover this job's confirmed writes.
        0
    };
    let missing = c.changes.saturating_sub(readable);
    let identity = l.scan.identity.as_deref();
    let (checksum, canonical_bytes) = l
        .scan
        .points
        .get(&c.revision)
        .map(|(hash, len)| (hash.as_str(), *len))
        .unwrap_or(("", 0));
    if l.project.revision < c.revision
        || (c.changes > 0
            && (identity != Some(c.identity.as_str())
                || checksum != c.checksum.as_str()
                || canonical_bytes != c.bytes))
    {
        let count = if missing > 0 {
            format!(
                "{missing} confirmed change{} {} missing or damaged",
                if missing == 1 { "" } else { "s" },
                if missing == 1 { "is" } else { "are" }
            )
        } else {
            format!(
                "{} confirmed changes cannot be verified: the journal differs from its confirmed identity, length or checksum",
                c.changes
            )
        };
        return Ok(Some(format!(
            "{count} in the change journal {} (expected revision {}). The server did not start. Run beta-marker jobdb repair \"{}\" to keep the readable changes, or beta-marker jobdb restore <backup file> \"{}\" with the service stopped.",
            wal_path(path).display(),
            c.revision,
            path.display(),
            path.display()
        )));
    }
    Ok(None)
}

/// Protect every readable change before startup/check can report it as saved.
/// A crash may have flushed a complete line before publishing its confirmation.
fn confirm_replayed(path: &Path, l: &Loaded) -> Result<()> {
    confirm_replayed_locked(path, l, None)
}
fn confirm_replayed_locked(path: &Path, l: &Loaded, owner: Option<&fs::File>) -> Result<()> {
    verify_owner(path, owner)?;
    if l.scan.torn && matches!(l.fit, Fit::Replay(0)) {
        OpenOptions::new().write(true).open(wal_path(path)).map_err(|_| anyhow::anyhow!(
            "The change journal {} cannot be opened for writing to remove its unfinished last line. Check its permissions, then run jobdb check again.", wal_path(path).display()))?;
    }
    let needs_snapshot = matches!(l.fit, Fit::Replay(k) if k > 0)
        || (matches!(l.fit, Fit::Replay(0))
            && (l.applied > WAL_ENTRIES || l.scan.good > WAL_BYTES || l.scan.v1));
    if needs_snapshot {
        #[cfg(windows)]
        ensure!(
            !fs::metadata(path).is_ok_and(|m| m.permissions().readonly()),
            "The job file {} is read-only. Make it writable before startup can save the recovered journal.",
            path.display()
        );
        let tmp = suffixed(path, ".tmp");
        let existed = tmp.exists();
        OpenOptions::new().create(true).truncate(false).write(true).open(&tmp)
            .map_err(|_| anyhow::anyhow!("The recovered job file cannot be written beside {}. Check folder permissions and free space.", path.display()))?;
        if !existed {
            fs::remove_file(tmp)?;
        }
    }
    if l.applied == 0 {
        return Ok(());
    }
    let head = l
        .scan
        .head
        .as_ref()
        .context("The journal has no readable starting point. Restore the backup.")?;
    let (checksum, bytes) = l
        .scan
        .points
        .get(&l.project.revision)
        .context("The journal has no readable final confirmation point. Restore the backup.")?;
    let next = Confirmation {
        base: head.snapshot,
        revision: l.project.revision,
        changes: l.scan.entries.len(),
        bytes: *bytes,
        identity: l.scan.identity.clone().unwrap_or_default(),
        checksum: checksum.clone(),
    };
    let same = fs::read(suffixed(path, ".confirmed"))
        .ok()
        .and_then(|b| {
            serde_json::from_slice::<Confirmation>(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b))
                .ok()
        })
        .is_some_and(|c| c == next);
    if !same {
        verify_owner(path, owner)?;
        OpenOptions::new()
            .write(true)
            .open(wal_path(path))?
            .sync_all()?;
        confirm_locked(path, &next, owner).map_err(|_| anyhow::anyhow!(
            "The confirmation file {} could not record the recovered changes. Check permissions and free space before starting the server. The job data was not changed.",
            suffixed(path, ".confirmed").display()))?;
    }
    sync_parent(path)?;
    Ok(())
}

/// What this process knows about a job file's journal.
#[derive(Clone, Copy)]
pub(super) struct WalState {
    /// Journal lines that are not in the job file yet.
    pub(super) lines: usize,
    /// When the first of them was written.
    pub(super) since: Instant,
    /// The journal's length when this process last wrote or checked it. A line is appended
    /// only when the file still has exactly this length (C16-11).
    verified: u64,
    /// The last failed try to write the whole job file.
    fold_failed: Option<Instant>,
}
impl WalState {
    fn new() -> Self {
        Self {
            lines: 0,
            since: Instant::now(),
            verified: 0,
            fold_failed: None,
        }
    }
}
fn journal_recovery_notice(state: WalState) -> &'static str {
    if state.verified == u64::MAX {
        "The last failed save left an unverified change journal. Any journal that remained was kept untouched in before-replace archives and the trusted server copy was saved. Check the server disk and the latest changes."
    } else {
        "The change journal changed outside BETA. Any journal that remained was kept untouched in before-replace archives and the trusted server copy was saved. Check the server disk and the latest changes."
    }
}
pub(super) static WAL: Mutex<BTreeMap<PathBuf, WalState>> = Mutex::new(BTreeMap::new());
fn wal_state(path: &Path) -> WalState {
    WAL.lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(path)
        .copied()
        .unwrap_or_else(WalState::new)
}
struct TrustedWal {
    identity: String,
    hash: Sha256,
    // Validated bytes, normally bounded by WAL_BYTES before compaction. Keep this buffer
    // across appends; neither clone nor re-hash its prefix for each new change.
    bytes: Vec<u8>,
}
static TRUSTED_WAL: Mutex<BTreeMap<PathBuf, TrustedWal>> = Mutex::new(BTreeMap::new());
#[cfg(test)]
fn remember_wal(path: &Path) {
    let wal = wal_path(path);
    let mut trusted = TRUSTED_WAL.lock().unwrap_or_else(|e| e.into_inner());
    if let (Ok(f), Ok(bytes)) = (fs::File::open(&wal), fs::read(&wal)) {
        WAL.lock().unwrap_or_else(|e| e.into_inner()).insert(
            path.to_path_buf(),
            WalState {
                verified: bytes.len() as u64,
                ..WalState::new()
            },
        );
        trusted.insert(
            path.to_path_buf(),
            TrustedWal {
                identity: file_identity(&f).unwrap_or_default(),
                hash: Sha256::new_with_prefix(&bytes),
                bytes,
            },
        );
    } else {
        trusted.remove(path);
    }
}
fn trust_scan(path: &Path, scan: &Scan) {
    let mut trusted = TRUSTED_WAL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(identity) = &scan.file_identity {
        trusted.insert(
            path.to_path_buf(),
            TrustedWal {
                identity: identity.clone(),
                hash: scan.raw_checksum.clone(),
                bytes: scan.raw_bytes.clone(),
            },
        );
    } else {
        trusted.remove(path);
    }
}
fn seed_loaded_log(path: &Path, project: &Project, scan: &Scan) {
    let (audit, entries) = history(scan, project);
    if let Some(boundary) = entries.first().map(|w| w.before) {
        with_log(path, project, |log| {
            log.items.retain(|w| w.after <= boundary);
            if log.items.back().map(|w| w.after).or(log.start) != Some(boundary) {
                log.items.clear();
                log.start = Some(boundary);
                log.start_audit = audit;
            }
            for entry in entries {
                log.push(entry);
            }
            log.tail = tail(project);
        });
    }
}
fn metadata_handle(path: &Path) -> io::Result<fs::File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.access_mode(0x80); // FILE_READ_ATTRIBUTES: identity checks do not read file contents.
    }
    options.open(path)
}
fn trusted_wal_metadata(path: &Path) -> bool {
    let trusted = TRUSTED_WAL.lock().unwrap_or_else(|e| e.into_inner());
    match trusted.get(path) {
        Some(expected) => metadata_handle(&wal_path(path)).is_ok_and(|f| {
            f.metadata()
                .is_ok_and(|m| m.len() == wal_state(path).verified)
                && file_identity(&f).is_ok_and(|actual| actual == expected.identity)
        }),
        None => !wal_path(path).exists(),
    }
}
fn trusted_wal(path: &Path) -> bool {
    let trusted = TRUSTED_WAL.lock().unwrap_or_else(|e| e.into_inner());
    match trusted.get(path) {
        Some(expected) => {
            fs::File::open(wal_path(path)).is_ok_and(|f| {
                f.metadata()
                    .is_ok_and(|m| m.len() == wal_state(path).verified)
                    && file_identity(&f).is_ok_and(|i| i == expected.identity)
            }) && fs::read(wal_path(path))
                .is_ok_and(|b| Sha256::digest(b) == expected.hash.clone().finalize())
        }
        None => !wal_path(path).exists(),
    }
}
fn set_wal_state(path: &Path, state: WalState) {
    if state.verified == 0 {
        TRUSTED_WAL
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(path);
    }
    WAL.lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(path.to_path_buf(), state);
}

// ----- Lines -----

fn sum(json: &[u8]) -> String {
    hex(&Sha256::digest(json)[..8])
}
fn frame(json: &[u8]) -> Vec<u8> {
    let mut line = Vec::with_capacity(json.len() + 18);
    line.extend_from_slice(json);
    line.push(b'\t');
    line.extend_from_slice(sum(json).as_bytes());
    line.push(b'\n');
    line
}
/// The JSON of one line, and whether it is format 2: None when its sum is wrong.
fn unframe(line: &[u8]) -> Option<(&[u8], bool)> {
    match line.iter().rposition(|b| *b == b'\t') {
        Some(i) => (line[i + 1..] == *sum(&line[..i]).as_bytes()).then_some((&line[..i], true)),
        // Format 1: JSON never holds a raw tab.
        None => Some((line, false)),
    }
}
/// What a journal file holds, read only.
#[derive(Default)]
pub(super) struct Scan {
    file_identity: Option<String>,
    raw_checksum: Sha256,
    raw_bytes: Vec<u8>,
    /// Checks over the original JSON payloads, with BOM and line endings normalized.
    identity: Option<String>,
    checksum: String,
    canonical_bytes: u64,
    points: BTreeMap<u64, (String, u64)>,
    exists: bool,
    head: Option<WalHead>,
    /// The lines that read and continue each other, in order.
    pub(super) entries: Vec<WalEntry>,
    /// Bytes up to the end of the last line that reads.
    good: u64,
    len: u64,
    /// The last line does not read: a write that a crash (or a full disk) interrupted. It was
    /// never answered, so it is no confirmed change.
    torn: bool,
    /// A line that does not read with more lines after it: (line number from 1, lines from there
    /// to the end). Those were confirmed changes.
    damaged: Option<(usize, usize)>,
    /// Format 1 (the 1.0.0 candidate): no request ids, no sums.
    v1: bool,
}

pub(super) fn scan_bytes(bytes: &[u8]) -> Scan {
    let original = bytes;
    let mut s = Scan {
        exists: true,
        len: bytes.len() as u64,
        ..Scan::default()
    };
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let segments: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
    let mut pos = s.len - bytes.len() as u64;
    let mut prev: Option<u64> = None;
    for (i, seg) in segments.iter().enumerate() {
        // The part after the last newline was not finished.
        let terminated = i + 1 < segments.len();
        let end = pos + seg.len() as u64 + u64::from(terminated);
        if seg.is_empty() {
            pos = end;
            continue;
        }
        let seg = seg.strip_suffix(b"\r").unwrap_or(seg);
        if terminated && read_line(seg, &mut s, &mut prev) {
            s.good = end;
            pos = end;
            continue;
        }
        let rest = segments[i + 1..].iter().filter(|x| !x.is_empty()).count();
        if rest == 0 && !terminated {
            s.torn = true;
        } else {
            s.damaged = Some((i + 1, rest + 1));
        }
        break;
    }
    let end = if s.torn || s.damaged.is_some() {
        s.good as usize
    } else {
        original.len()
    };
    s.raw_checksum = Sha256::new_with_prefix(&original[..end]);
    s.raw_bytes = original[..end].to_vec();
    s
}
/// Read one finished line into the scan. False when it does not read or does not continue the
/// line before it.
fn read_line(seg: &[u8], s: &mut Scan, prev: &mut Option<u64>) -> bool {
    if s.head.is_none() {
        let Some((json, v2)) = unframe(seg) else {
            return false;
        };
        let Ok(head) = serde_json::from_slice::<WalHead>(json) else {
            return false;
        };
        s.v1 = !v2;
        s.identity = Some(sum(json));
        s.checksum = sum(json);
        s.canonical_bytes = frame(json).len() as u64;
        *prev = Some(head.snapshot);
        s.head = Some(head);
        return true;
    }
    // A 1.0.0 candidate appended the next line right after a part-written one (no newline in
    // between): the confirmed change is the end of that line.
    let found = parse_entry(seg).or_else(|| {
        let start = b"{\"from\":";
        (1..seg.len().saturating_sub(start.len()))
            .filter(|at| seg[*at..].starts_with(start))
            .find_map(|at| parse_entry(&seg[at..]))
    });
    let Some((e, json)) = found else {
        return false;
    };
    if Some(e.from) != *prev || e.to <= e.from {
        return false;
    }
    *prev = Some(e.to);
    s.checksum = sum(&[s.checksum.as_bytes(), json].concat());
    s.canonical_bytes += frame(json).len() as u64;
    s.points
        .insert(e.to, (s.checksum.clone(), s.canonical_bytes));
    s.entries.push(e);
    true
}
fn parse_entry(seg: &[u8]) -> Option<(WalEntry, &[u8])> {
    let (json, _) = unframe(seg)?;
    Some((serde_json::from_slice::<WalEntry>(json).ok()?, json))
}
pub(super) fn scan_file(path: &Path) -> Result<Scan> {
    match fs::File::open(wal_path(path)) {
        Ok(mut file) => {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).with_context(|| {
                format!(
                    "The change journal {} could not be read",
                    wal_path(path).display()
                )
            })?;
            let mut scan = scan_bytes(&bytes);
            scan.file_identity = Some(file_identity(&file)?);
            Ok(scan)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Scan::default()),
        Err(e) => Err(e).with_context(|| {
            format!(
                "The change journal {} could not be read",
                wal_path(path).display()
            )
        }),
    }
}

/// How a journal fits the job file beside it.
pub(super) enum Fit {
    /// No journal, or no line that reads.
    Empty,
    /// The journal continues the job file: apply its lines from this one on.
    Replay(usize),
    /// The job file already holds every line (the server stopped while it wrote it whole).
    Folded,
    /// The journal belongs to an older version of the job file, whose changes the job file holds.
    Older,
    /// The journal holds changes the job file does not have and cannot take.
    Mismatch,
}
fn fit(scan: &Scan, job: &Project) -> Fit {
    let Some(head) = &scan.head else {
        return Fit::Empty;
    };
    let t = tail(job);
    if head.snapshot == job.revision && head.tail == t {
        return Fit::Replay(0);
    }
    if let Some(k) = scan
        .entries
        .iter()
        .rposition(|e| e.to == job.revision && !e.tail.is_empty() && e.tail == t)
    {
        return if k + 1 == scan.entries.len() {
            Fit::Folded
        } else {
            Fit::Replay(k + 1)
        };
    }
    let (rev, last) = scan
        .entries
        .last()
        .map_or((head.snapshot, head.tail.as_str()), |e| {
            (e.to, e.tail.as_str())
        });
    // The job file went on from the journal's last version: that version's last audit entry is
    // in the job file's audit log.
    let holds = last.is_empty()
        || job
            .audit
            .iter()
            .rev()
            .any(|h| format!("{rev}|{}|{}|{}", h.at, h.user, h.action) == last);
    if job.revision >= rev && holds {
        Fit::Older
    } else {
        Fit::Mismatch
    }
}

fn when(at: u64) -> String {
    let days = (at / 86_400_000) as i64;
    let (y, m, d) = civil(days);
    let secs = (at / 1000) % 86_400;
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        secs / 3600,
        (secs / 60) % 60
    )
}
/// Howard Hinnant's civil_from_days.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}
/// `20261113-081530`, for the names of files set aside.
fn file_stamp(at: u64) -> String {
    let (y, m, d) = civil((at / 86_400_000) as i64);
    let secs = (at / 1000) % 86_400;
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        secs / 3600,
        (secs / 60) % 60,
        secs % 60
    )
}
fn last_change(p: &Project) -> String {
    p.audit.last().map_or_else(String::new, |h| {
        format!(" (last change {} by {})", when(h.at), h.user)
    })
}

/// The job file's project with its journal applied, read only, and what was found.
pub(super) struct Loaded {
    pub(super) project: Project,
    pub(super) scan: Scan,
    fit: Fit,
    /// Journal lines applied.
    pub(super) applied: usize,
}
fn read_project(path: &Path) -> Result<Project> {
    ensure!(
        fs::metadata(path)?.len() <= 50_000_000,
        "Project exceeds 50 MB"
    );
    let bytes = fs::read(path)?;
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    open(bytes).map_err(|_| anyhow::anyhow!(
        "The job file {} is empty, damaged, or is not a valid BETA job file. Stop the service and run beta-marker jobdb restore <backup file> \"{}\". Keep the damaged file for recovery.",
        path.display(), path.display()))
}
pub(super) fn read_job(path: &Path) -> Result<Loaded> {
    read_job_locked(path, None)
}
fn read_job_locked(path: &Path, owner: Option<&fs::File>) -> Result<Loaded> {
    verify_owner(path, owner)?;
    if suffixed(path, ".replace").exists() {
        let t = read_replacement(path)?;
        ensure!(
            !t.manual,
            "An incomplete restore was found. The server did not start. Run beta-marker jobdb repair \"{}\" to finish it.",
            path.display()
        );
        ensure!(
            owner.is_some() || holds_lock(path),
            "An incomplete file replacement needs jobdb check or jobdb repair before it can be read."
        );
        finish_replace_locked(path, owner).context("An interrupted file replacement could not finish. Stop the service, check permissions and free space, then run jobdb repair.")?;
    }
    let legacy = super::pending(path);
    let project = if legacy.exists() {
        read_project(&legacy)?
    } else if path.exists() {
        read_project(path)?
    } else {
        Project::default()
    };
    let scan = scan_file(path)?;
    with_journal(project, scan)
}
fn with_journal(mut project: Project, scan: Scan) -> Result<Loaded> {
    let fit = fit(&scan, &project);
    let mut applied = 0;
    if let Fit::Replay(k) = fit {
        for (n, e) in scan.entries.iter().enumerate().skip(k) {
            apply_delta(&mut project, &e.delta)
                .with_context(|| format!("change journal, change {}", n + 1))?;
            applied += 1;
        }
    }
    Ok(Loaded {
        project,
        scan,
        fit,
        applied,
    })
}

/// Why no server may start on these files, in plain words, or None.
pub(super) fn refusal(path: &Path, l: &Loaded) -> Option<String> {
    refusal_with_confirmation(path, l, confirmation_problem(path, l))
}
fn refusal_with_confirmation(
    path: &Path,
    l: &Loaded,
    confirmation: Result<Option<String>>,
) -> Option<String> {
    match confirmation {
        Ok(Some(problem)) => {
            return Some(match l.scan.damaged {
                Some((line, _)) => {
                    format!("{problem} The journal cannot be read from line {line} on.")
                }
                None => problem,
            });
        }
        Err(e) => return Some(e.to_string()),
        Ok(None) => {}
    }
    let wal = wal_path(path);
    let repair = format!(
        "The server did not start, so nothing more is lost. To start with the job file as it is now (the journal is kept beside it as {}.<kind>-<time>), run:\n  beta-marker jobdb repair \"{}\"\nOr put back your last backup with the service stopped:\n  beta-marker jobdb restore <backup file> \"{}\"\n(SELF-HOSTING.md, \"Backup and restore\").",
        wal.display(),
        path.display(),
        path.display()
    );
    if let Some((line, unread)) = l.scan.damaged {
        return Some(format!(
            "The change journal {} cannot be read from line {line} on: {unread} line{} there do not read (damaged on disk, or changed by hand). Each line is a change the server had confirmed, so up to {unread} confirmed change{} would be missing{}.\n{repair}",
            wal.display(),
            if unread == 1 { "" } else { "s" },
            if unread == 1 { "" } else { "s" },
            l.scan
                .entries
                .last()
                .and_then(|e| e.w.as_ref())
                .map_or_else(String::new, |w| format!(
                    " after the change of {} by {}",
                    when(w.at),
                    w.user
                )),
        ));
    }
    if let (Fit::Mismatch, Some(head)) = (&l.fit, &l.scan.head) {
        let last = l.scan.entries.last().map_or(head.snapshot, |e| e.to);
        let gap = if l.project.revision < head.snapshot {
            format!(
                " Revisions {} to {} are in neither file.",
                l.project.revision + 1,
                head.snapshot
            )
        } else {
            String::new()
        };
        return Some(format!(
            "The change journal {} does not belong to the job file {}: the journal continues revision {} and ends at revision {last}; the job file is at revision {}{}. The journal holds changes the job file does not have.{gap} This happens when the job file and its journal were copied at different times, or one of them was put back from a backup. No change was applied.\n{repair}",
            wal.display(),
            path.display(),
            head.snapshot,
            l.project.revision,
            last_change(&l.project),
        ));
    }
    None
}

/// The state of the journal after loading it without changing any file (a page's first
/// request, or a job file replaced while the server runs). Lines are appended only to a journal
/// that continues the job file and ends with a line that reads; otherwise the next write writes
/// the job file whole.
pub(super) fn loaded_state(path: &Path, l: &Loaded) {
    seed_loaded_log(path, &l.project, &l.scan);
    trust_scan(path, &l.scan);
    let clean = matches!(l.fit, Fit::Replay(0)) && !l.scan.torn && l.scan.damaged.is_none();
    set_wal_state(
        path,
        WalState {
            lines: l.applied,
            verified: if clean { l.scan.len } else { 0 },
            ..WalState::new()
        },
    );
}

/// Apply one change (the shape of [`delta`], with the audit entries) to a project.
pub(super) fn apply_delta(p: &mut Project, d: &serde_json::Value) -> Result<()> {
    let from = |v: &serde_json::Value| v.clone();
    for (id, r) in d["records"]
        .as_object()
        .context("change journal: records")?
    {
        if r.is_null() {
            p.records.remove(id);
        } else {
            p.records
                .insert(id.clone(), serde_json::from_value(from(r))?);
        }
    }
    for (name, v) in d["parts"].as_object().context("change journal: parts")? {
        match name.as_str() {
            "floor" => p.floor = serde_json::from_value(from(v))?,
            "stock" => p.stock = serde_json::from_value(from(v))?,
            "floor_links" => p.floor_links = serde_json::from_value(from(v))?,
            "pattern_basis" => p.pattern_basis = serde_json::from_value(from(v))?,
            "stale" => p.stale = serde_json::from_value(from(v))?,
            "imports" => p.imports = serde_json::from_value(from(v))?,
            "name" => p.name = serde_json::from_value(from(v))?,
            other => bail!("change journal: unknown part {other}"),
        }
    }
    if let Some(at) = d["audit_from"].as_u64() {
        ensure!(
            at as usize == p.audit.len(),
            "change journal: the audit log does not continue"
        );
        let added: Vec<History> = serde_json::from_value(from(&d["audit"]))?;
        p.audit.extend(added);
    }
    p.revision = d["to"].as_u64().context("change journal: revision")?;
    Ok(())
}

/// The writes of a journal that ends at `latest`, for the change log (C16-10): the audit entries
/// at its first revision, and the writes. Empty when it does not end there or is format 1.
pub(super) fn history(scan: &Scan, latest: &Project) -> (usize, Vec<Written>) {
    let t = tail(latest);
    let Some(k) = scan
        .entries
        .iter()
        .rposition(|e| e.to == latest.revision && e.tail == t)
    else {
        return (0, Vec::new());
    };
    let entries = &scan.entries[..=k];
    if entries.iter().any(|e| e.w.is_none()) {
        return (0, Vec::new());
    }
    let start_audit = entries[0].delta["audit_from"].as_u64().unwrap_or(0) as usize;
    let items = entries
        .iter()
        .filter_map(|e| {
            let mut w = e.w.clone()?;
            w.before = e.from;
            w.after = e.to;
            w.tail.clone_from(&e.tail);
            Some(w)
        })
        .collect();
    (start_audit, items)
}

// ----- Writing -----

/// The disk refused a write. HTTP 507; the message states whether cutback succeeded or the outcome is unknown.
#[derive(Debug)]
pub struct Storage(pub String);
impl std::fmt::Display for Storage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Storage {}
fn storage(e: &io::Error) -> anyhow::Error {
    let full =
        e.kind() == io::ErrorKind::StorageFull || matches!(e.raw_os_error(), Some(28 | 39 | 112));
    Storage(if full {
        "The server could not save this change: its disk is full. Nothing was changed. Ask the admin to free disk space on the server, then make the change again.".into()
    } else {
        format!(
            "The server could not save this change: its disk refused the write ({e}). Nothing was changed. Ask the admin to check the server's disk, then make the change again."
        )
    })
    .into()
}

/// Tests: the next writes to this file (path, bytes written before the failure, how many
/// writes) stop with "disk full".
#[cfg(test)]
pub(crate) static FAIL_WRITE: Mutex<BTreeMap<PathBuf, (usize, usize)>> =
    Mutex::new(BTreeMap::new());
#[cfg(test)]
static FAIL_ROLLBACK: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
#[cfg(test)]
static FAIL_APPEND_SYNC: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
pub(super) fn write_bytes(f: &mut fs::File, bytes: &[u8], target: &Path) -> io::Result<()> {
    #[cfg(test)]
    {
        let mut fail = FAIL_WRITE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((keep, times)) = fail.get_mut(target) {
            let keep = *keep;
            *times -= 1;
            if *times == 0 {
                fail.remove(target);
            }
            drop(fail);
            f.write_all(&bytes[..keep.min(bytes.len())])?;
            return Err(io::Error::new(
                io::ErrorKind::StorageFull,
                "No space left on device (test)",
            ));
        }
    }
    let _ = target;
    f.write_all(bytes)
}

/// Save one write: a journal line (flushed), or the whole job file when it is due. `keys` are
/// the write's conflict keys and synced records; `whole` = the write replaced the project.
pub(super) fn commit(
    path: &Path,
    before: &Project,
    after: &Project,
    keys: &BTreeSet<String>,
    whole: bool,
    written: &Written,
) -> Result<()> {
    let mut timing = WriteTiming::new("commit", after.revision);
    ensure!(
        !suffixed(path, ".replace").exists(),
        "An incomplete file replacement is pending. No new change was confirmed. Stop the service and run jobdb repair to finish it before saving more changes."
    );
    verify_lock(path)?;
    let wal = wal_path(path);
    let st = wal_state(path);
    let on_disk = fs::metadata(&wal).ok().map(|m| m.len());
    let due = st.lines >= WAL_ENTRIES
        || on_disk.unwrap_or(0) >= WAL_BYTES
        || (st.lines > 0 && st.since.elapsed() >= WAL_AGE);
    let waiting = st.fold_failed.is_some_and(|t| t.elapsed() < FOLD_RETRY);
    timing.mark("lock_and_metadata");
    let change = (!whole)
        .then(|| change_value(before, after, keys.iter()))
        .flatten();
    timing.mark("build_delta");
    let append_path = change.is_some() && (!due || waiting);
    // The append handle verifies the running checksum exactly once, while held without
    // write/delete sharing on Windows. Whole-file paths verify before selecting their state.
    let ours = trusted_wal_metadata(path)
        && match on_disk {
            None => st.lines == 0,
            Some(len) => len == st.verified && len > 0,
        };
    if !ours || (!append_path && !trusted_wal(path)) {
        let notice = journal_recovery_notice(st);
        snapshot(path, before)?;
        set_wal_state(path, WalState::new());
        PROBLEMS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(path.to_path_buf(), notice.into());
        bail!(notice);
    }
    timing.mark("journal_metadata");
    if let Some(change) = &change
        && append_path
    {
        return append(path, before, after, change, written, on_disk, st);
    }
    // The whole job file. The change log with this write goes first, so its request id is known
    // after a crash at any moment (C16-10).
    let log = with_log(path, before, |log| log.snapshot_with(written, after));
    match snapshot_with_log(path, after, log) {
        Ok(()) => Ok(()),
        Err(e) => match &change {
            Some(change) if ours && !suffixed(path, ".replace").exists() => {
                eprintln!(
                    "The job file could not be written whole ({e:#}). The change journal keeps the changes; the server tries again in a minute."
                );
                let st = WalState {
                    fold_failed: Some(Instant::now()),
                    ..st
                };
                append(path, before, after, change, written, on_disk, st)
            }
            _ => Err(e),
        },
    }
}

fn append(
    path: &Path,
    before: &Project,
    after: &Project,
    change: &serde_json::Value,
    written: &Written,
    on_disk: Option<u64>,
    st: WalState,
) -> Result<()> {
    let mut timing = WriteTiming::new("append", after.revision);
    #[cfg(test)]
    {
        let mut check = before.clone();
        apply_delta(&mut check, change)?;
        assert_eq!(
            serde_json::to_value(&check)?,
            serde_json::to_value(after)?,
            "the journal line rebuilds the project"
        );
    }
    verify_lock(path)?;
    timing.mark("lock_identity");
    let wal = wal_path(path);
    let mut text = Vec::new();
    if on_disk.is_none() {
        // A new journal continues the job file as it is on disk now (`before`).
        text.extend(frame(&serde_json::to_vec(&WalHead {
            snapshot: before.revision,
            tail: tail(before),
            v: 2,
        })?));
    }
    let entry = serde_json::to_vec(&WalEntry {
        from: before.revision,
        to: after.revision,
        delta: change.clone(),
        tail: tail(after),
        w: Some(written.clone()),
    })?;
    text.extend(frame(&entry));
    let prior_digest = TRUSTED_WAL
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(path)
        .map(|expected| expected.hash.clone());
    let mut written_identity = String::new();
    let mut began_write = false;
    let mut integrity_mismatch = false;
    let mut confirmation_published = false;
    timing.mark("serialize");
    let written_ok = (|| -> io::Result<()> {
        let mut options = OpenOptions::new();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1); // readers only while validating and confirming this append.
        }
        let mut f = options.create(true).read(true).append(true).open(&wal)?;
        timing.mark("open_handle");
        if on_disk.is_some() {
            let trusted = TRUSTED_WAL.lock().unwrap_or_else(|e| e.into_inner());
            let valid = trusted
                .get(path)
                .is_some_and(|expected| file_identity(&f).is_ok_and(|i| i == expected.identity))
                && f.metadata()?.len() == on_disk.unwrap_or(0);
            if !valid {
                integrity_mismatch = true;
                return Err(io::Error::other(
                    "The journal identity changed before append",
                ));
            }
        }
        timing.mark("identity_and_length");
        if on_disk.is_some() {
            let trusted = TRUSTED_WAL.lock().unwrap_or_else(|e| e.into_inner());
            let valid = match trusted.get(path) {
                Some(expected) => matches_confirmed_bytes(&mut f, &expected.bytes)?,
                None => false,
            };
            if !valid {
                integrity_mismatch = true;
                return Err(io::Error::other(
                    "The journal contents changed before append",
                ));
            }
        }
        timing.mark("compare_confirmed_bytes");
        written_identity = file_identity(&f).map_err(io::Error::other)?;
        began_write = true;
        write_bytes(&mut f, &text, &wal)?;
        f.sync_all()?;
        timing.mark("write_and_fsync");
        let named = metadata_handle(&wal)?;
        if file_identity(&named).map_err(io::Error::other)? != written_identity
            || named.metadata()?.len() != on_disk.unwrap_or(0) + text.len() as u64
        {
            integrity_mismatch = true;
            return Err(io::Error::other(
                "The journal identity changed during append",
            ));
        }
        verify_lock(path).map_err(io::Error::other)?;
        timing.mark("named_identity_and_lock");
        let (base, changes, identity, checksum, bytes) = if on_disk.is_none() {
            let head = WalHead {
                snapshot: before.revision,
                tail: tail(before),
                v: 2,
            };
            (
                before.revision,
                1,
                sum(&serde_json::to_vec(&head).map_err(io::Error::other)?),
                sum(&[
                    sum(&serde_json::to_vec(&head).map_err(io::Error::other)?).as_bytes(),
                    &entry,
                ]
                .concat()),
                (frame(&serde_json::to_vec(&head).map_err(io::Error::other)?).len()
                    + frame(&entry).len()) as u64,
            )
        } else {
            // This small file avoids rereading the growing journal on every write.
            let prior = fs::read(suffixed(path, ".confirmed")).ok().and_then(|b| {
                serde_json::from_slice::<Confirmation>(
                    b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b),
                )
                .ok()
            });
            if let Some(c) = prior.filter(|c| c.changes > 0 && c.revision == before.revision) {
                (
                    c.base,
                    c.changes + 1,
                    c.identity,
                    sum(&[c.checksum.as_bytes(), &entry].concat()),
                    c.bytes + frame(&entry).len() as u64,
                )
            } else {
                let scan = scan_file(path).map_err(io::Error::other)?;
                let head = scan
                    .head
                    .as_ref()
                    .ok_or_else(|| io::Error::other("The journal header is missing"))?;
                let identity = scan
                    .identity
                    .clone()
                    .ok_or_else(|| io::Error::other("The journal identity is missing"))?;
                let (checksum, bytes) =
                    scan.points.get(&after.revision).cloned().ok_or_else(|| {
                        io::Error::other("The journal confirmation point is missing")
                    })?;
                (head.snapshot, scan.entries.len(), identity, checksum, bytes)
            }
        };
        timing.mark("prepare_confirmation");
        confirm(
            path,
            &Confirmation {
                base,
                revision: after.revision,
                changes,
                bytes,
                identity,
                checksum,
            },
        )
        .map_err(io::Error::other)?;
        timing.mark("confirmation_replace");
        confirmation_published = true;
        let result = sync_append_parent(path);
        timing.mark("parent_sync");
        result
    })();
    if let Err(e) = written_ok {
        if confirmation_published {
            set_wal_state(
                path,
                WalState {
                    verified: u64::MAX,
                    ..st
                },
            );
            return Err(Storage(format!("The server could not confirm the final step of saving this change ({e}). The change may have reached disk. Reload the latest data and check this change before trying again.")).into());
        }
        if integrity_mismatch {
            snapshot(path, before)?;
            bail!(
                "The journal changed before this save could be confirmed. The trusted server copy was saved and any suspect journal was kept untouched in an archive. Check the server disk and retry the change."
            );
        }
        // An open/identity check that failed before writing must never shorten a different file.
        if !began_write {
            if !trusted_wal(path) {
                snapshot(path, before)?;
                bail!(
                    "The journal changed before it could be opened for saving. The trusted server copy was saved and any suspect journal was kept untouched in an archive. Check the server disk and retry the change."
                );
            }
            return Err(storage(&e));
        }
        let same_file = fs::File::open(&wal)
            .is_ok_and(|f| file_identity(&f).is_ok_and(|id| id == written_identity));
        let prefix_ok = on_disk.is_none_or(|len| {
            fs::read(&wal).is_ok_and(|b| {
                b.len() as u64 >= len
                    && prior_digest.as_ref().is_some_and(|expected| {
                        Sha256::digest(&b[..len as usize]) == expected.clone().finalize()
                    })
            })
        });
        if !same_file || !prefix_ok {
            snapshot(path, before)?;
            bail!(
                "The journal changed during a failed save. The trusted server copy was saved and any suspect journal was kept untouched in an archive. Check the server disk and retry the change."
            );
        }
        // Cut the journal back to its last good line, so nothing is ever written after a
        // broken one (C16-11).
        let undone = rollback_append(path, on_disk);
        if let Err(u) = undone {
            eprintln!(
                "The failed save could not be undone ({u}); further journal appends are stopped until the job file can be written whole."
            );
            set_wal_state(
                path,
                WalState {
                    verified: u64::MAX,
                    ..st
                },
            );
            return Err(Storage(format!("The server could not confirm this save: its disk refused the write ({e}) and could not undo it ({u}). The change may have reached disk. Reload the latest data and check this change before trying again.")).into());
        }
        return Err(storage(&e));
    }
    set_wal_state(
        path,
        WalState {
            lines: st.lines + 1,
            since: if st.lines == 0 {
                Instant::now()
            } else {
                st.since
            },
            verified: on_disk.unwrap_or(0) + text.len() as u64,
            fold_failed: st.fold_failed,
        },
    );
    let mut expected = prior_digest.unwrap_or_default();
    expected.update(&text);
    let mut trusted = TRUSTED_WAL.lock().unwrap_or_else(|e| e.into_inner());
    let saved = trusted
        .entry(path.to_path_buf())
        .or_insert_with(|| TrustedWal {
            identity: String::new(),
            hash: Sha256::new(),
            bytes: Vec::new(),
        });
    saved.identity = written_identity;
    saved.hash = expected;
    saved.bytes.extend_from_slice(&text);
    drop(trusted);
    flusher(path);
    Ok(())
}

/// Compare every previously validated byte, including the prefix. Checking only the tail
/// would miss equal-length edits to older confirmed lines. The running SHA-256 only consumes
/// new bytes after this check; the temporary read buffer is fixed-size.
fn matches_confirmed_bytes(file: &mut fs::File, expected: &[u8]) -> io::Result<bool> {
    use std::io::{Seek, SeekFrom};
    if file.metadata()?.len() != expected.len() as u64 {
        return Ok(false);
    }
    file.seek(SeekFrom::Start(0))?;
    let mut buffer = [0u8; 64 * 1024];
    for chunk in expected.chunks(buffer.len()) {
        file.read_exact(&mut buffer[..chunk.len()])?;
        if &buffer[..chunk.len()] != chunk {
            return Ok(false);
        }
    }
    Ok(file.metadata()?.len() == expected.len() as u64)
}

fn sync_append_parent(path: &Path) -> io::Result<()> {
    #[cfg(test)]
    if FAIL_APPEND_SYNC
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(path)
    {
        return Err(io::Error::other("test: directory flush refused"));
    }
    sync_parent(path).map_err(io::Error::other)
}
fn rollback_append(path: &Path, previous: Option<u64>) -> io::Result<()> {
    verify_lock(path).map_err(io::Error::other)?;
    #[cfg(test)]
    if FAIL_ROLLBACK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(path)
    {
        return Err(io::Error::other("test: journal cutback refused"));
    }
    let wal = wal_path(path);
    let result = match previous {
        None => fs::remove_file(&wal).or_else(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                Ok(())
            } else {
                Err(e)
            }
        }),
        Some(len) => OpenOptions::new()
            .write(true)
            .open(&wal)
            .and_then(|f| f.set_len(len).and_then(|()| f.sync_all())),
    };
    result?;
    sync_parent(path).map_err(io::Error::other)
}

/// Move a file aside as `<name>.<kind>-<time>`; the new name.
fn set_aside(file: &Path, kind: &str) -> Result<PathBuf> {
    let mut to = suffixed(file, &format!(".{kind}-{}", file_stamp(super::now_ms())));
    let mut n = 1;
    while to.exists() {
        n += 1;
        to = suffixed(
            file,
            &format!(".{kind}-{}-{n}", file_stamp(super::now_ms())),
        );
    }
    fs::rename(file, &to)
        .with_context(|| format!("{} could not be moved aside", file.display()))?;
    Ok(to)
}

/// Write the whole job file and start a new journal. A journal that is not this process's own
/// is moved aside, never deleted. Once the job file is written the change is saved, whatever
/// happens to the journal.
pub(super) fn snapshot(path: &Path, p: &Project) -> Result<()> {
    let log = with_log(path, p, |log| log.snapshot(p));
    snapshot_with_log(path, p, log)
}
fn snapshot_with_log(path: &Path, p: &Project, log: Option<Vec<u8>>) -> Result<()> {
    verify_lock(path)?;
    let mut files = replacement_files(p, &[".wal", ".journal"])?;
    files.push((".changes".into(), Some(log.context("The recent request log could not be staged. The journal was kept; no change was confirmed.")?)));
    let trusted = trusted_wal(path);
    let prior = wal_state(path);
    let changed = prior.lines > 0 && !trusted;
    safe_replace(
        path,
        files,
        changed || (wal_path(path).exists() && !trusted),
    )?;
    if changed {
        PROBLEMS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(path.to_path_buf(), journal_recovery_notice(prior).into());
    }
    #[cfg(test)]
    if CRASH_AFTER_PERSIST
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(path)
    {
        bail!("test: the process stopped right after the job file was written");
    }
    let next = WalState::new();
    set_wal_state(path, next);
    Ok(())
}

/// Tests: the next whole-file write of this job file stops right after the new job file is in
/// place, as if the process died there.
#[cfg(test)]
pub(crate) static CRASH_AFTER_PERSIST: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
/// Tests: write the journal into the job file now, as the background thread does after a minute.
#[cfg(test)]
pub(crate) fn fold_now(path: &Path) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let p = current(path)?;
    snapshot(path, &p)?;
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).insert(
        path.to_path_buf(),
        Cached {
            stamp: stamp(path),
            project: p,
        },
    );
    Ok(())
}

/// Tests: write the job file `base` and a journal of these commands in one go (no flush per
/// line), as a long run of writes leaves them when the job file could not be written whole.
/// Returns the revision after the last command.
#[cfg(test)]
pub(crate) fn write_journal_for_test(
    path: &Path,
    base: &Project,
    commands: impl Iterator<Item = Command>,
    user: &str,
    mut now: u64,
) -> Result<u64> {
    persist(path, base)?;
    let mut text = frame(&serde_json::to_vec(&WalHead {
        snapshot: base.revision,
        tail: tail(base),
        v: 2,
    })?);
    let mut p = base.clone();
    for command in commands {
        now += 1;
        let next = execute(Request {
            project: p.clone(),
            command,
            user: user.into(),
            now,
        })?
        .project;
        if next.revision == p.revision {
            continue;
        }
        let keys = crate::audit::touched(&p, &next);
        let change = change_value(&p, &next, keys.iter()).context("no change line")?;
        let w = Written {
            before: p.revision,
            after: next.revision,
            user: user.into(),
            at: now,
            keys,
            sync: BTreeSet::new(),
            client: String::new(),
            request: format!("test-{now}"),
            data: None,
            audit_len: next.audit.len(),
            whole: false,
            tail: tail(&next),
        };
        text.extend(frame(&serde_json::to_vec(&WalEntry {
            from: p.revision,
            to: next.revision,
            delta: change,
            tail: tail(&next),
            w: Some(w),
        })?));
        p = next;
    }
    fs::write(wal_path(path), text)?;
    Ok(p.revision)
}

/// One background thread per job file folds a journal older than [`WAL_AGE`] into the job file,
/// also when nobody writes any more.
fn flusher(path: &Path) {
    static STARTED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
    if !STARTED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(path.to_path_buf())
    {
        return;
    }
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(15));
            let st = wal_state(&path);
            let due = st.lines > 0
                && st.since.elapsed() >= WAL_AGE
                && st.fold_failed.is_none_or(|t| t.elapsed() >= FOLD_RETRY);
            if !due {
                continue;
            }
            let Ok(_guard) = LOCK.lock() else { continue };
            let Ok(p) = current(&path) else { continue };
            match snapshot(&path, &p) {
                Ok(()) => {
                    CACHE.lock().unwrap_or_else(|e| e.into_inner()).insert(
                        path.clone(),
                        Cached {
                            stamp: stamp(&path),
                            project: p,
                        },
                    );
                }
                Err(e) => {
                    eprintln!(
                        "The job file could not be written whole ({e:#}); the change journal keeps every change. The server tries again in a minute."
                    );
                    set_wal_state(
                        &path,
                        WalState {
                            fold_failed: Some(Instant::now()),
                            ..wal_state(&path)
                        },
                    );
                }
            }
        }
    });
}

/// Write the project in one step: a temporary file beside it, flushed to disk, then renamed
/// over the job file. A journal left by an older version (the old commit point) is removed
/// once the new file is in place.
#[cfg(test)]
static REPLACE_FAULT: Mutex<BTreeMap<PathBuf, usize>> = Mutex::new(BTreeMap::new());
fn replacement_step(path: &Path) -> Result<()> {
    #[cfg(test)]
    {
        let mut faults = REPLACE_FAULT.lock().unwrap();
        if let Some(left) = faults.get_mut(path) {
            if *left == 0 {
                faults.remove(path);
                bail!(
                    "test: replacement interrupted; run jobdb repair if a replacement marker exists"
                );
            }
            *left -= 1;
        }
    }
    let _ = path;
    Ok(())
}
#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Replacement {
    manual: bool,
    archive: String,
    files: Vec<(String, Option<String>)>,
}
type ReplacementFiles = Vec<(String, Option<Vec<u8>>)>;
struct VerifiedReplacement<'a> {
    manifest: &'a Replacement,
    files: &'a [(String, Option<Vec<u8>>)],
}
fn sync_parent(path: &Path) -> Result<()> {
    #[cfg(unix)]
    fs::File::open(
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?
    .sync_all()?;
    let _ = path;
    Ok(())
}
/// Stage and verify every replacement before publishing the recovery marker. Source files
/// stay live until the marker is durable. Recovery always finishes forward, idempotently.
fn staging_storage(e: io::Error, path: &Path) -> anyhow::Error {
    Storage(format!("The replacement could not be staged ({e}). Live job and journal files were not moved. Check free disk space and permissions. If a staging path is a folder, stop the service and run beta-marker jobdb repair \"{}\" --keep-current to preserve it aside. For a new backup or restore destination, choose a new file name and repeat the command.", path.display())).into()
}
fn safe_replace(path: &Path, files: ReplacementFiles, preserve: bool) -> Result<()> {
    safe_replace_locked(path, files, preserve, None)
}
fn safe_replace_locked(
    path: &Path,
    files: ReplacementFiles,
    preserve: bool,
    owner: Option<&fs::File>,
) -> Result<()> {
    let mut timing = WriteTiming::new("replace", 0);
    verify_owner(path, owner)?;
    ensure!(
        !suffixed(path, ".replace").exists(),
        "An incomplete replacement needs recovery. Stop the service and run beta-marker jobdb repair \"{}\" before another write.",
        path.display()
    );
    ensure!(
        !path.is_dir(),
        "The job or backup destination is a folder. Choose a file path; the folder contents were not changed."
    );
    for (suffix, bytes) in &files {
        verify_owner(path, owner)?;
        if let Some(bytes) = bytes {
            let target = suffixed(path, suffix);
            let tmp = suffixed(&target, ".tmp");
            let mut options = OpenOptions::new();
            options.read(true).write(true).create(true).truncate(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.share_mode(1);
            }
            let mut f = options.open(&tmp).map_err(|e| staging_storage(e, path))?;
            replacement_step(path)?;
            if let Err(e) = write_bytes(&mut f, bytes, &tmp) {
                drop(f);
                let _ = fs::remove_file(&tmp);
                return Err(staging_storage(e, path));
            }
            replacement_step(path)?;
            if let Err(e) = f.sync_all() {
                drop(f);
                let _ = fs::remove_file(&tmp);
                return Err(staging_storage(e, path));
            }
            replacement_step(path)?;
            ensure!(
                matches_confirmed_bytes(&mut f, bytes)?,
                "The staged replacement did not read back correctly; live files were not changed."
            );
        }
    }
    timing.mark("stage_flush_and_readback");
    let transaction = Replacement {
        manual: files
            .iter()
            .any(|(s, bytes)| s == ".changes" && bytes.is_none()),
        archive: format!(
            ".before-replace-{}",
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ),
        files: files
            .iter()
            .map(|(s, b)| {
                (
                    s.clone(),
                    b.as_ref().map(|bytes| hex(&Sha256::digest(bytes))),
                )
            })
            .collect(),
    };
    timing.mark("manifest_hashes");
    // Copy originals, never move them before all replacement bytes are durable.
    for (suffix, _) in &transaction.files {
        let source = suffixed(path, suffix);
        if preserve && source.is_file() {
            let archive = suffixed(path, &format!("{}{suffix}", transaction.archive));
            if let Err(e) = fs::copy(&source, &archive) {
                let _ = fs::remove_file(&archive);
                return Err(staging_storage(e, path));
            }
            replacement_step(path)?;
            OpenOptions::new().write(true).open(archive)?.sync_all()?;
            replacement_step(path)?;
        }
    }
    timing.mark("preserve_originals");
    verify_owner(path, owner)?;
    let marker = suffixed(path, ".replace");
    let marker_tmp = suffixed(&marker, ".tmp");
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&marker_tmp)?;
        replacement_step(path)?;
        f.write_all(&serde_json::to_vec(&transaction)?)?;
        replacement_step(path)?;
        f.sync_all()?;
        replacement_step(path)?;
    }
    verify_owner(path, owner)?;
    fs::rename(marker_tmp, marker)?;
    replacement_step(path)?;
    sync_parent(path)?;
    replacement_step(path)?;
    timing.mark("publish_marker");
    let result = finish_replace_verified(path, owner, Some(VerifiedReplacement {
        manifest: &transaction,
        files: &files,
    })).context("The replacement is incomplete. Run beta-marker jobdb repair on the job file to finish it before starting the service.");
    timing.mark("install_and_verify");
    result
}
/// Explicit administrator choice when replacement metadata cannot prove either state.
/// Keep every candidate byte before removing the transaction from the live namespace.
pub fn choose_recovery(path: &Path, use_staged: bool) -> Result<PathBuf> {
    let lock_path = suffixed(path, ".lock");
    if lock_path.is_dir() {
        let kept = suffixed(
            &lock_path,
            &format!(
                ".recovery-choice-{}",
                SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_nanos()
            ),
        );
        fs::rename(&lock_path, kept)?;
    }
    let _lock = lock_job(path)?;
    let selected = if use_staged {
        suffixed(path, ".tmp")
    } else {
        path.to_path_buf()
    };
    read_project(&selected).context("The chosen job file cannot be read. Keep this folder and restore a checked backup to a new job filename.")?;
    let archive = preserve_recovery_candidates(path)?;
    let suffixes = recovery_suffixes();
    for suffix in &suffixes {
        let candidate = suffixed(path, suffix);
        if candidate.is_dir() {
            fs::rename(
                &candidate,
                archive.join(
                    candidate
                        .file_name()
                        .context("The candidate needs a file name")?,
                ),
            )?;
        }
    }
    if use_staged {
        fs::copy(&selected, path)?;
        for suffix in [".wal", ".confirmed", ".changes", ".journal"] {
            let target = suffixed(path, suffix);
            if target.exists() {
                fs::remove_file(target)?;
            }
        }
    }
    for suffix in [
        ".replace",
        ".tmp",
        ".wal.tmp",
        ".confirmed.tmp",
        ".changes.tmp",
        ".journal.tmp",
        ".replace.tmp",
    ] {
        let candidate = suffixed(path, suffix);
        if candidate.is_file() {
            fs::remove_file(candidate)?;
        }
    }
    sync_parent(path)?;
    super::forget_job(path);
    Ok(archive)
}
fn recovery_suffixes() -> [&'static str; 12] {
    [
        "",
        ".wal",
        ".confirmed",
        ".changes",
        ".journal",
        ".replace",
        ".tmp",
        ".wal.tmp",
        ".confirmed.tmp",
        ".changes.tmp",
        ".journal.tmp",
        ".replace.tmp",
    ]
}
fn preserve_recovery_candidates(path: &Path) -> Result<PathBuf> {
    let archive = suffixed(
        path,
        &format!(
            ".recovery-choice-{}",
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ),
    );
    fs::create_dir(&archive)?;
    let suffixes = recovery_suffixes();
    // Rename only after all regular files have been copied and synced. Directories are
    // moved whole; neither their contents nor candidate file bytes are edited.
    for suffix in &suffixes {
        let candidate = suffixed(path, suffix);
        if candidate.is_file() {
            let copy = archive.join(
                candidate
                    .file_name()
                    .context("The candidate needs a file name")?,
            );
            let mut output = fs::File::create(copy)?;
            output.write_all(&fs::read(&candidate)?)?;
            output.sync_all()?;
        }
    }
    sync_parent(&archive.join("entry"))?;
    Ok(archive)
}
fn recovery_choice_message(path: &Path) -> String {
    let files = [
        "",
        ".wal",
        ".confirmed",
        ".changes",
        ".journal",
        ".replace",
        ".tmp",
        ".confirmed.tmp",
    ]
    .iter()
    .map(|suffix| {
        let p = suffixed(path, suffix);
        format!(
            "{}: {}",
            p.display(),
            if p.is_dir() {
                "directory"
            } else if p.exists() {
                "file"
            } else {
                "missing"
            }
        )
    })
    .collect::<Vec<_>>()
    .join("; ");
    format!(
        "Recovery metadata cannot prove a complete replacement. Candidates: {files}. Stop the service. To keep the current job and its readable journal, run beta-marker jobdb repair \"{}\" --keep-current. To select the staged whole job instead, run beta-marker jobdb repair \"{}\" --use-staged. Each choice preserves all candidate bytes. If that chosen job is unreadable, restore a checked backup to a new job filename.",
        path.display(),
        path.display()
    )
}
fn read_replacement(path: &Path) -> Result<Replacement> {
    fs::read(suffixed(path, ".replace"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or_else(|| anyhow::anyhow!(recovery_choice_message(path)))
}
fn finish_replace(path: &Path) -> Result<()> {
    finish_replace_locked(path, None)
}
fn finish_replace_locked(path: &Path, owner: Option<&fs::File>) -> Result<()> {
    finish_replace_verified(path, owner, None)
}
fn finish_replace_verified(
    path: &Path,
    owner: Option<&fs::File>,
    verified: Option<VerifiedReplacement<'_>>,
) -> Result<()> {
    let marker = suffixed(path, ".replace");
    let t = read_replacement(path)?;
    let mut names = BTreeSet::new();
    ensure!(
        t.files
            .iter()
            .any(|(suffix, bytes)| suffix.is_empty() && bytes.is_some())
            && t.files.iter().all(|(suffix, hash)| {
                names.insert(suffix)
                    && hash
                        .as_ref()
                        .is_none_or(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            }),
        "The replacement record is damaged or does not name a complete job file. Keep the job folder and restore a checked backup into a separate folder."
    );
    if let Some(known) = &verified {
        ensure!(
            t == *known.manifest,
            "The replacement record changed while its files were being saved. Keep the job folder and run jobdb repair before starting the service."
        );
    }
    ensure!(
        t.archive.starts_with(".before-replace-")
            && t.archive[16..]
                .chars()
                .all(|c| c.is_ascii_digit() || c == '-'),
        "The replacement archive name is damaged. Keep the job folder and restore a backup."
    );
    // Cold recovery checks every payload before the first install. The hot path
    // already verified all staged bytes before publishing the manifest.
    if verified.is_none() {
        for (suffix, hash) in &t.files {
            ensure!(
                ["", ".confirmed", ".wal", ".changes", ".journal"].contains(&suffix.as_str()),
                "{}",
                recovery_choice_message(path)
            );
            if let Some(expected) = hash {
                let target = suffixed(path, suffix);
                let tmp = suffixed(&target, ".tmp");
                let candidate = if tmp.exists() { tmp } else { target };
                ensure!(
                    replacement_payload_matches(&candidate, expected, None).unwrap_or(false),
                    "{}",
                    recovery_choice_message(path)
                );
            }
        }
    }
    if verified.is_none() {
        preserve_recovery_candidates(path)?;
    }
    for (suffix, replace) in &t.files {
        verify_owner(path, owner)?;
        let target = suffixed(path, suffix);
        let tmp = suffixed(&target, ".tmp");
        ensure!(
            ["", ".confirmed", ".wal", ".changes", ".journal"].contains(&suffix.as_str()),
            "The replacement marker names an unexpected file. Stop and check the job folder."
        );
        if let Some(expected) = replace {
            // During this call, immutable serialized bytes and their manifest are still
            // available. Compare every byte before and after the move, without hashing the
            // same large payload twice more. Cold recovery has no such proof and uses SHA-256.
            let known_bytes = verified
                .as_ref()
                .and_then(|known| known.files.iter().find(|(s, _)| s == suffix)?.1.as_deref());
            if tmp.exists() {
                ensure!(
                    replacement_payload_matches(&tmp, expected, known_bytes)?,
                    "The staged replacement is damaged. Keep the job folder and restore a backup."
                );
                if target.is_dir() {
                    fs::rename(&target, suffixed(path, &format!("{}{suffix}", t.archive)))?;
                    replacement_step(path)?;
                }
                fs::rename(tmp, &target)?;
                replacement_step(path)?;
            }
            ensure!(
                replacement_payload_matches(&target, expected, known_bytes)?,
                "The installed replacement does not match its recovery marker. Keep the job folder and restore a backup."
            );
        } else if target.exists() {
            if target.is_dir() {
                fs::rename(&target, suffixed(path, &format!("{}{suffix}", t.archive)))?;
                replacement_step(path)?;
            } else {
                fs::remove_file(&target)?;
                replacement_step(path)?;
            }
        }
        sync_parent(path)?;
        replacement_step(path)?;
    }
    verify_owner(path, owner)?;
    fs::remove_file(marker)?;
    replacement_step(path)?;
    sync_parent(path)?;
    replacement_step(path)?;
    Ok(())
}
fn replacement_payload_matches(
    path: &Path,
    expected_hash: &str,
    known_bytes: Option<&[u8]>,
) -> Result<bool> {
    if let Some(expected) = known_bytes {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1);
        }
        return Ok(matches_confirmed_bytes(&mut options.open(path)?, expected)?);
    }
    Ok(hex(&Sha256::digest(fs::read(path)?)) == expected_hash)
}
fn replacement_files(p: &Project, clear: &[&str]) -> Result<Vec<(String, Option<Vec<u8>>)>> {
    let bytes = serde_json::to_vec(p)?;
    let c = Confirmation {
        base: p.revision,
        revision: p.revision,
        changes: 0,
        bytes: 0,
        identity: tail(p),
        checksum: sum(&bytes),
    };
    let mut files = vec![
        (String::new(), Some(bytes)),
        (".confirmed".into(), Some(serde_json::to_vec(&c)?)),
    ];
    files.extend(clear.iter().map(|s| ((*s).into(), None)));
    Ok(files)
}
#[cfg(test)]
pub(super) fn persist(path: &Path, p: &Project) -> Result<()> {
    safe_replace(path, replacement_files(p, &[".journal"])?, false)
}

// ----- One server per job file -----

static HELD: Mutex<BTreeMap<PathBuf, fs::File>> = Mutex::new(BTreeMap::new());

/// Lock a job file for this process (`<job file>.lock`, released when the process ends): a
/// second server or a restore on the same file is refused.
pub fn lock_job(path: &Path) -> Result<fs::File> {
    let lock = suffixed(path, ".lock");
    let mut options = OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(3); // FILE_SHARE_READ | FILE_SHARE_WRITE, never DELETE.
    }
    let mut f = options
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock)
        .with_context(|| format!("The lock file {} could not be opened. Stop the service. If it is a folder, run beta-marker jobdb repair \"{}\" --keep-current to keep it aside. Otherwise grant write access to this file and its parent folder, then repeat the command", lock.display(), path.display()))?;
    match f.try_lock() {
        Ok(()) => {
            // Lock text is informational only. Keep damaged/nonempty metadata bytes
            // untouched; the operating-system lock is the ownership authority.
            if f.metadata()?.len() == 0 {
                let _ = writeln!(
                    f,
                    "BETA Cutting Room: process {} uses {}",
                    std::process::id(),
                    path.display()
                );
            }
            Ok(f)
        }
        Err(fs::TryLockError::WouldBlock) => bail!(
            "Another BETA server or BETA command is using the job file {} now (lock {}). Stop it first: two programs writing one job file would lose changes.",
            path.display(),
            lock.display()
        ),
        Err(fs::TryLockError::Error(e)) => bail!(
            "The job file {} could not be locked ({e}). Keep the job file on a local disk of the server.",
            path.display()
        ),
    }
}
fn file_identity(file: &fs::File) -> Result<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = file.metadata()?;
        Ok(format!("{}:{}", m.dev(), m.ino()))
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        #[repr(C)]
        #[derive(Default)]
        struct Info {
            attributes: u32,
            created: [u32; 2],
            accessed: [u32; 2],
            written: [u32; 2],
            volume: u32,
            size_high: u32,
            size_low: u32,
            links: u32,
            index_high: u32,
            index_low: u32,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetFileInformationByHandle(handle: *mut std::ffi::c_void, info: *mut Info) -> i32;
        }
        let mut info = Info::default();
        // SAFETY: the handle lives for this call and info has the documented Win32 layout.
        ensure!(
            unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } != 0,
            "The file identity could not be read."
        );
        Ok(format!(
            "{}:{}:{}",
            info.volume, info.index_high, info.index_low
        ))
    }
    #[cfg(not(any(unix, windows)))]
    {
        bail!("This platform cannot safely verify job file identity.")
    }
}
pub(super) fn holds_lock(path: &Path) -> bool {
    HELD.lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains_key(path)
}
#[cfg(test)]
static LOST_LOCK: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
pub(super) fn verify_lock(path: &Path) -> Result<()> {
    verify_owner(path, None)
}
fn verify_owner(path: &Path, owner: Option<&fs::File>) -> Result<()> {
    #[cfg(test)]
    ensure!(
        !LOST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(path),
        "The job lock identity was lost. No more changes can be confirmed. Stop the service and check the job folder."
    );
    let held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(file) = owner.or_else(|| held.get(path)) {
        ensure!(
            metadata_handle(&suffixed(path, ".lock"))
                .ok()
                .is_some_and(|named| file_identity(&named).ok() == file_identity(file).ok()),
            "The job lock was removed or replaced. No more changes can be confirmed. Stop the service and check the job folder."
        );
    }
    Ok(())
}
fn hold_lock(path: &Path) -> Result<()> {
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    if !held.contains_key(path) {
        held.insert(path.to_path_buf(), lock_job(path)?);
    }
    drop(held);
    verify_lock(path)
}
/// Tests: give the lock back, as when the process ends.
#[cfg(test)]
pub(crate) fn release_lock(path: &Path) {
    HELD.lock().unwrap_or_else(|e| e.into_inner()).remove(path);
}

// ----- Start -----

/// What the server found when it opened its job file.
#[derive(Debug, Default)]
pub struct JobStart {
    /// Lines for the server's window.
    pub lines: Vec<String>,
    /// What admins must be told in the app (a journal that was set aside), or None.
    pub problem: Option<String>,
}
/// [`open_job`] for a server (refuses a journal that cannot be used) or for
/// `beta-marker jobdb repair` (sets it aside and goes on).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenMode {
    Serve,
    Repair,
}
static PROBLEMS: Mutex<BTreeMap<PathBuf, String>> = Mutex::new(BTreeMap::new());
/// What the admins of this job file must be told since the server started, or None.
pub fn start_problem(path: &Path) -> Option<String> {
    PROBLEMS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(path)
        .cloned()
}

/// Open a job file for a server (C16-11): lock it, read its journal, bring the files into one
/// consistent state and rebuild the change log (C16-10). A journal that cannot be used stops
/// [`OpenMode::Serve`] with the reason and the repair command.
pub fn open_job(path: &Path, mode: OpenMode) -> Result<JobStart> {
    hold_lock(path)?;
    check_start_users()?;
    let _guard = LOCK
        .lock()
        .map_err(|_| anyhow::anyhow!("Project lock failed"))?;
    let started = Instant::now();
    if mode == OpenMode::Repair
        && !suffixed(path, ".replace").exists()
        && [
            ".tmp",
            ".confirmed.tmp",
            ".wal.tmp",
            ".changes.tmp",
            ".journal.tmp",
            ".replace.tmp",
        ]
        .iter()
        .any(|suffix| suffixed(path, suffix).is_dir())
    {
        bail!(
            "The replacement could not be staged because a staging path is a folder. {}",
            recovery_choice_message(path)
        );
    }
    let recovery_archive = if mode == OpenMode::Repair {
        Some(preserve_recovery_candidates(path).context("Recovery candidates could not be preserved. Correct the reported disk or permission problem and repeat jobdb repair; no candidate was intentionally removed.")?)
    } else {
        None
    };
    if mode == OpenMode::Repair && suffixed(path, ".replace").exists() {
        finish_replace(path).with_context(|| recovery_choice_message(path))?;
    }
    let loaded = read_job(path)?;
    let refused = refusal(path, &loaded).or_else(|| {
        (mode == OpenMode::Repair && !suffixed(path, ".confirmed").exists() && loaded.applied > 0)
            .then(|| "The confirmation file is missing.".into())
    });
    let confirmation_warning = mode == OpenMode::Repair
        && refused.is_some()
        && confirmation_problem(path, &loaded).map_or(true, |p| p.is_some());
    if mode == OpenMode::Serve
        && let Some(text) = refused
    {
        bail!(text);
    }
    if refused.is_none() {
        confirm_replayed(path, &loaded)?;
    }
    super::forget_job(path);
    let Loaded {
        mut project,
        scan,
        fit,
        applied,
    } = loaded;
    let wal = wal_path(path);
    // The change log from `.changes` and the journal's lines, before the journal is written into
    // the job file or set aside (C16-10).
    seed_loaded_log(path, &project, &scan);
    let (known, saved) = with_log(path, &project, |log| {
        (
            log.items.iter().filter(|w| !w.request.is_empty()).count(),
            log.snapshot(&project),
        )
    });
    save_log(path, saved);
    let mut out = JobStart::default();
    if let Some(archive) = recovery_archive {
        out.lines.push(format!(
            "Recovery candidates are kept in {}.",
            archive.display()
        ));
    }
    let mut keep = false;
    let torn = "The change journal ended with a part-written change: the server stopped while it saved it, so it was never confirmed. That part was removed.";
    if refused.is_some() {
        // `beta-marker jobdb repair`: keep what reads, set the journal aside, tell the admins.
        let now = super::now_ms();
        let (_kind, text) = match scan.damaged {
            Some((line, unread)) => (
                "damaged",
                format!(
                    "journal repair: the change journal could not be read from line {line} on, so up to {unread} confirmed change{} after revision {} are missing. The {applied} change{} before that line were kept.",
                    if unread == 1 { "" } else { "s" },
                    project.revision,
                    if applied == 1 { "" } else { "s" },
                ),
            ),
            None => (
                "unmatched",
                format!(
                    "journal repair: the change journal did not belong to the job file (it continues revision {}; the job file is at revision {}), so its {} change{} were not applied.",
                    scan.head.as_ref().map_or(0, |h| h.snapshot),
                    project.revision,
                    scan.entries.len(),
                    if scan.entries.len() == 1 { "" } else { "s" },
                ),
            ),
        };
        let kept_journal =
            "The original files are kept beside the job file as before-replace archives.";
        let c = fs::read(suffixed(path, ".confirmed")).ok().and_then(|b| {
            serde_json::from_slice::<Confirmation>(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b))
                .ok()
        });
        let text = if let Some(c) = c {
            let readable = scan
                .entries
                .iter()
                .filter(|e| e.from >= c.base && e.to <= c.revision)
                .count();
            let missing = c.changes.saturating_sub(readable.min(applied));
            let kept = format!(
                "{applied} readable change{}",
                if applied == 1 { "" } else { "s" }
            );
            if missing > 0 {
                format!(
                    "journal repair: kept {kept}; {missing} confirmed change{} {} missing or damaged. Restore the backup to recover them.",
                    if missing == 1 { "" } else { "s" },
                    if missing == 1 { "is" } else { "are" }
                )
            } else if confirmation_warning {
                format!(
                    "journal repair: kept {kept}; none were unreadable or could not be applied, but their original confirmed contents cannot be verified. Check these changes against a backup before continuing."
                )
            } else {
                format!(
                    "journal repair: kept {kept}; 0 confirmed changes are missing. Extra or damaged journal data was set aside."
                )
            }
        } else {
            format!(
                "journal repair: kept {applied} readable changes; the confirmation file could not verify their original confirmed contents. Check these changes against a backup. {text}"
            )
        };
        let text = format!("{text} {kept_journal} Check the latest changes, or put back a backup.");
        let before = project.revision;
        project
            .audit
            .push(History::new(now, "Server", text.clone()));
        project.revision = project
            .revision
            .checked_add(1)
            .context("Revision overflow")?;
        let repair_write = Written {
            before,
            after: project.revision,
            user: "Server".into(),
            at: now,
            keys: BTreeSet::new(),
            sync: BTreeSet::new(),
            client: String::new(),
            request: String::new(),
            data: None,
            audit_len: project.audit.len(),
            // Every page loads the whole job database again.
            whole: true,
            tail: tail(&project),
        };
        let mut files = replacement_files(&project, &[".wal", ".journal"])?;
        let requests = with_log(path, &project, |log| log.snapshot_with(&repair_write, &project)).context("The recent request log could not be staged. Source files were kept; repair was not completed.")?;
        files.push((".changes".into(), Some(requests)));
        safe_replace(path, files, true)?;
        with_log(path, &project, |log| log.push(repair_write));
        out.lines.push(format!("Repaired: {text}"));
        out.problem = Some(text);
    } else {
        match fit {
            Fit::Empty => {
                if scan.exists {
                    fs::remove_file(&wal)?;
                    if scan.torn {
                        out.lines.push(torn.into());
                    }
                }
            }
            Fit::Replay(0) => {
                keep = true;
                if scan.torn {
                    OpenOptions::new()
                        .write(true)
                        .open(&wal)
                        .and_then(|f| f.set_len(scan.good).and_then(|()| f.sync_all()))
                        .with_context(|| {
                            format!("The change journal {} could not be cut", wal.display())
                        })?;
                    out.lines.push(torn.into());
                }
            }
            Fit::Replay(_) => {
                snapshot(path, &project)?;
                out.lines.push(format!(
                    "The job file was older than its change journal (it was copied or put back separately): the {applied} later change{} in the journal were applied and the job file was written whole.",
                    if applied == 1 { "" } else { "s" }
                ));
            }
            Fit::Folded => {
                fs::remove_file(&wal)?;
                out.lines.push("The change journal was already in the job file (the server had stopped while it wrote the job file); it was removed.".into());
            }
            Fit::Older => {
                let aside = set_aside(&wal, "old")?;
                out.lines.push(format!(
                    "The change journal belonged to an older version of the job file, whose changes the job file holds. It was moved aside as {}.",
                    aside.display()
                ));
            }
            Fit::Mismatch => unreachable!("refused above"),
        }
        // A long journal (or one of the old format) is written into the job file at once, so
        // the next start is quick.
        if keep && (applied > WAL_ENTRIES || scan.good > WAL_BYTES || scan.v1) {
            snapshot(path, &project)?;
            keep = false;
        }
    }
    if super::pending(path).exists() {
        snapshot(path, &project)?;
        keep = false;
    }
    set_wal_state(
        path,
        WalState {
            lines: if keep { applied } else { 0 },
            verified: if !keep {
                0
            } else if scan.torn {
                scan.good
            } else {
                scan.len
            },
            ..WalState::new()
        },
    );
    if keep {
        trust_scan(path, &scan);
    }
    // A repair in the last week is shown to admins after every start, until it is a week old.
    if out.problem.is_none()
        && let Some(h) = project.audit.iter().rev().find(|h| {
            h.action.starts_with("journal repair:")
                && super::now_ms().saturating_sub(h.at) < 7 * 86_400_000
        })
    {
        out.problem = Some(format!("{} ({})", h.action, when(h.at)));
    }
    let records = project.records.len();
    let revision = project.revision;
    let project = Arc::new(project);
    let saved = with_log(path, &project, |log| log.snapshot(&project));
    save_log(path, saved);
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).insert(
        path.to_path_buf(),
        Cached {
            stamp: stamp(path),
            project,
        },
    );
    if keep {
        flusher(path);
    }
    let secs = started.elapsed().as_secs_f64();
    out.lines.insert(
        0,
        format!(
            "Job file: revision {revision}, {records} records{}{}.",
            if applied > 0 {
                format!(
                    "; {applied} change{} read from the change journal{}",
                    if applied == 1 { "" } else { "s" },
                    if known > 0 {
                        format!("; the change log knows the last {known} request ids")
                    } else {
                        String::new()
                    }
                )
            } else {
                String::new()
            },
            if secs >= 0.5 {
                format!(" in {secs:.1} s")
            } else {
                String::new()
            }
        ),
    );
    let mut problems = PROBLEMS.lock().unwrap_or_else(|e| e.into_inner());
    match &out.problem {
        Some(p) => {
            problems.insert(path.to_path_buf(), p.clone());
        }
        None => {
            problems.remove(path);
        }
    }
    Ok(out)
}

/// Check startup without changing job data; briefly acquire the same file lock.
fn check_start_users() -> Result<()> {
    if let Some(users) = std::env::var_os("BETA_JOB_USERS") {
        read_users(Path::new(&users))?;
    }
    Ok(())
}
pub fn check_job(path: &Path) -> Result<(bool, Vec<String>)> {
    match check_job_inner(path) {
        Ok(report) => Ok(report),
        Err(e) => Ok((false, vec![format!("A server would NOT start: {e:#}")])),
    }
}
fn check_job_inner(path: &Path) -> Result<(bool, Vec<String>)> {
    let _lock = lock_job(path)?;
    check_start_users()?;
    let l = read_job_locked(path, Some(&_lock))?;
    if refusal(path, &l).is_none() {
        confirm_replayed_locked(path, &l, Some(&_lock))?;
    }
    let mut lines = vec![format!(
        "Job file {}: revision {}, {} records{}.",
        path.display(),
        l.project.revision - l.applied as u64,
        l.project.records.len(),
        last_change(&l.project)
    )];
    let s = &l.scan;
    lines.push(if !s.exists {
        "Change journal: none (every change is in the job file).".into()
    } else {
        format!(
            "Change journal: {} change{} ({} bytes, format {}){}{}.",
            s.entries.len(),
            if s.entries.len() == 1 { "" } else { "s" },
            s.len,
            if s.v1 { 1 } else { 2 },
            if s.torn {
                "; a part-written last line (never confirmed; cut off at start)"
            } else {
                ""
            },
            match l.fit {
                Fit::Replay(_) => format!(
                    "; {} of them continue the job file (revision {} after them)",
                    l.applied, l.project.revision
                ),
                Fit::Folded => "; all of them are already in the job file".into(),
                Fit::Older => "; it belongs to an older version of the job file".into(),
                Fit::Mismatch | Fit::Empty => String::new(),
            }
        )
    });
    let refused = refusal(path, &l);
    let ok = refused.is_none();
    match refused {
        Some(text) => lines.push(format!("A server would NOT start: {text}")),
        None => lines.push("A server would start on these files.".into()),
    }
    Ok((ok, lines))
}

// ----- Backup and restore -----

/// One consistent copy of the shared job database: a whole job file of one revision.
pub struct Backup {
    pub revision: u64,
    pub records: usize,
    pub bytes: Arc<Vec<u8>>,
    /// SHA-256 of `bytes`, hex.
    pub sha256: String,
}
/// The file name of a backup: `<job file name>-<UTC date>-<time>-revision-<n>.betajob`.
pub fn backup_name(path: &Path, revision: u64) -> String {
    let stem: String = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("factory")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c))
        .collect();
    format!(
        "{}-{}-revision-{revision}.betajob",
        if stem.is_empty() { "factory" } else { &stem },
        file_stamp(super::now_ms())
    )
}
fn backup_of(p: &Project, bytes: Arc<Vec<u8>>) -> Backup {
    Backup {
        revision: p.revision,
        records: p.records.len(),
        sha256: hex(&Sha256::digest(&bytes[..])),
        bytes,
    }
}
/// A backup from the running server's copy (`GET /api/jobdb/backup`): the job file with every
/// change of the journal, at one revision, with the audit log.
pub fn backup(path: &Path) -> Result<Backup> {
    // One shared, unchanging copy: writes made meanwhile make new copies.
    let p = current(path)?;
    let bytes = Arc::new(serde_json::to_vec(&*p)?);
    Ok(backup_of(&p, bytes))
}
/// A backup from the files (`beta-marker jobdb backup`), also while a server writes them: the
/// job file and its journal are read again until they belong together.
pub fn backup_files(path: &Path) -> Result<Backup> {
    let meta = |p: &Path| fs::metadata(p).ok().map(|m| (m.len(), m.modified().ok()));
    let mut last = None;
    for _ in 0..100 {
        if suffixed(path, ".replace").exists() {
            let t = match read_replacement(path) {
                Ok(t) => t,
                Err(error) => {
                    // A running compaction can remove its marker between the two reads.
                    if !suffixed(path, ".replace").exists() {
                        continue;
                    }
                    return Err(error);
                }
            };
            ensure!(
                !t.manual,
                "An incomplete restore was found. Stop the service and run beta-marker jobdb repair \"{}\" before making a backup.",
                path.display()
            );
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        let m1 = meta(path);
        ensure!(m1.is_some(), "There is no job file {}.", path.display());
        let confirmed_file = suffixed(path, ".confirmed");
        let confirmed = match fs::read(&confirmed_file) {
            Ok(bytes) => Some(serde_json::from_slice::<Confirmation>(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).map_err(|_| {
                anyhow::anyhow!(
                    "The confirmation file {} is damaged. Run jobdb repair to recover readable changes, or restore the backup with jobdb restore.",
                    confirmed_file.display()
                )
            })?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(_) => bail!(
                "The confirmation file {} could not be read. Check its permissions.",
                confirmed_file.display()
            ),
        };
        let job = fs::read(path)?;
        let wal = match fs::read(wal_path(path)) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        if meta(path) != m1 {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        let project = open(job.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&job))
            .map_err(|_| anyhow::anyhow!("The job file {} is empty, damaged, or is not a valid BETA job file. Run jobdb repair to recover readable changes, or restore the backup with jobdb restore.", path.display()))?;
        let mut scan = wal.map_or_else(Scan::default, |b| scan_bytes(&b));
        if let Some(c) = &confirmed {
            if project.revision >= c.revision {
                // This whole snapshot already covers the captured confirmation point.
                scan = Scan::default();
            } else {
                // Do not include a complete line that was flushed after the captured
                // boundary but has not yet received its own durable confirmation.
                scan.entries.retain(|e| e.to <= c.revision);
                scan.damaged = None;
                scan.torn = false;
            }
        } else if confirmed_file.exists() {
            continue;
        }
        let l = with_journal(project, scan)?;
        let problem = confirmed
            .as_ref()
            .map_or(Ok(None), |c| confirmation_problem_for(path, &l, c));
        match refusal_with_confirmation(path, &l, problem) {
            // The server wrote the job file whole between the two reads: read again.
            Some(text) if l.scan.damaged.is_none() => {
                last = Some(text);
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            Some(text) => bail!(text),
            None => {}
        }
        let bytes = Arc::new(serde_json::to_vec(&l.project)?);
        return Ok(backup_of(&l.project, bytes));
    }
    ensure!(
        !suffixed(path, ".replace").exists(),
        "A replacement is still pending. Stop the service and run beta-marker jobdb repair \"{}\", then repeat the backup command.",
        path.display()
    );
    bail!(last.unwrap_or_else(|| format!(
        "The job file {} kept changing; no consistent copy could be read. Repeat the backup command when writes have settled.",
        path.display()
    )))
}
/// Write a backup to a file in one step and read it back.
pub fn write_backup(b: &Backup, to: &Path) -> Result<()> {
    safe_replace(to, vec![(String::new(), Some((*b.bytes).clone()))], false).map_err(|_| anyhow::anyhow!(
        "The backup file {} could not be written. Check that its folder exists, is writable and has free space.", to.display()))?;
    let again = fs::read(to)?;
    ensure!(
        hex(&Sha256::digest(&again)) == b.sha256 && open(&again)?.revision == b.revision,
        "The backup {} did not read back the same; check the disk.",
        to.display()
    );
    Ok(())
}

/// Put a backup back as the job file (`beta-marker jobdb restore`), with no server running. A
/// backup file with a journal beside it (a pair copied by hand) is checked like a server start.
/// The job file, journal and change log it replaces are kept as `<name>.before-restore-<time>`.
pub fn restore(backup: &Path, path: &Path) -> Result<Vec<String>> {
    let _lock = lock_job(path)
        .map_err(|e| anyhow::anyhow!("{e:#} Stop the BETA service before a restore."))?;
    ensure!(
        backup.exists(),
        "There is no backup file {}. Choose an existing checked backup file and repeat jobdb restore.",
        backup.display()
    );
    let l =
        read_job(backup).with_context(|| format!("{} is not a BETA job file", backup.display()))?;
    if let Some(text) = refusal(backup, &l) {
        bail!("The backup cannot be used as it is. {text}");
    }
    safe_replace_locked(
        path,
        replacement_files(&l.project, &[".wal", ".changes", ".journal"])?,
        true,
        Some(&_lock),
    )?;
    let kept = ["before-replace archives beside the job file".to_string()];
    let mut lines = vec![format!(
        "Restored revision {} ({} records{}) from {} into {}.",
        l.project.revision,
        l.project.records.len(),
        last_change(&l.project),
        backup.display(),
        path.display()
    )];
    if !kept.is_empty() {
        lines.push(format!(
            "The files it replaced are kept: {}.",
            kept.join(", ")
        ));
    }
    lines.push(
        "Start the service again. Pages that are open load the restored data by themselves.".into(),
    );
    Ok(lines)
}

#[cfg(test)]
mod replacement_tests {
    use super::*;
    fn folder(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fix18b-{tag}-{}-{}",
            std::process::id(),
            super::super::now_ms()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn replacement_fixture() -> (Replacement, ReplacementFiles) {
        let files = vec![(String::new(), Some(b"new".to_vec()))];
        let manifest = Replacement {
            manual: false,
            archive: ".before-replace-123".into(),
            files: vec![(String::new(), Some(hex(&Sha256::digest(b"new"))))],
        };
        (manifest, files)
    }
    #[test]
    fn damaged_metadata_choices_preserve_original_bytes() {
        let base = crate::sample::factory().unwrap();
        let original = serde_json::to_vec(&base).unwrap();
        let (manifest, _) = replacement_fixture();
        let valid = serde_json::to_vec(&manifest).unwrap();
        let mut forms = vec![
            b"garbage".to_vec(),
            [b"\xef\xbb\xbf".as_slice(), valid.as_slice()].concat(),
        ];
        // Every byte boundary, including empty and the last missing byte.
        forms.extend((0..valid.len()).map(|i| valid[..i].to_vec()));
        for (i, bytes) in forms.iter().enumerate() {
            for staged in [false, true] {
                let dir = folder(&format!("metadata-{i}-{staged}"));
                let path = dir.join("job");
                fs::write(&path, &original).unwrap();
                fs::write(suffixed(&path, ".tmp"), &original).unwrap();
                fs::write(suffixed(&path, ".replace"), bytes).unwrap();
                let (ok, lines) = check_job(&path).unwrap();
                assert!(!ok);
                assert!(lines.join(" ").contains("--keep-current"));
                assert!(
                    backup_files(&path)
                        .err()
                        .unwrap()
                        .to_string()
                        .contains("--keep-current")
                );
                let archive = choose_recovery(&path, staged).unwrap();
                assert_eq!(fs::read(archive.join("job")).unwrap(), original);
                assert_eq!(fs::read(archive.join("job.replace")).unwrap(), *bytes);
                let _lock = lock_job(&path).unwrap();
                assert!(read_job_locked(&path, Some(&_lock)).is_ok());
                drop(_lock);
                fs::remove_dir_all(dir).unwrap();
            }
        }
        eprintln!("Metadata marker damage: {} choices passed", forms.len() * 2);
    }
    #[test]
    fn cold_recovery_keeps_current_and_staged_bytes_even_without_an_old_archive() {
        let dir = folder("cold-candidates");
        let path = dir.join("job");
        let (manifest, _) = replacement_fixture();
        fs::write(&path, b"old").unwrap();
        fs::write(suffixed(&path, ".tmp"), b"new").unwrap();
        fs::write(
            suffixed(&path, ".replace"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        finish_replace(&path).unwrap();
        let archive = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.is_dir())
            .unwrap();
        assert_eq!(fs::read(archive.join("job")).unwrap(), b"old");
        assert_eq!(fs::read(archive.join("job.tmp")).unwrap(), b"new");
        assert_eq!(fs::read(&path).unwrap(), b"new");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn cached_and_cold_replacement_checks_reject_changed_payloads() {
        for cached in [false, true] {
            for installed in [false, true] {
                let dir = folder("replacement-payload");
                let path = dir.join("job");
                let (manifest, files) = replacement_fixture();
                fs::write(&path, if installed { b"BAD" } else { b"old" }).unwrap();
                if !installed {
                    fs::write(suffixed(&path, ".tmp"), b"BAD").unwrap();
                }
                fs::write(
                    suffixed(&path, ".replace"),
                    serde_json::to_vec(&manifest).unwrap(),
                )
                .unwrap();
                let context = cached.then_some(VerifiedReplacement {
                    manifest: &manifest,
                    files: &files,
                });
                assert!(finish_replace_verified(&path, None, context).is_err());
                assert_eq!(
                    fs::read(&path).unwrap(),
                    if installed { b"BAD" } else { b"old" }
                );
                assert!(suffixed(&path, ".replace").exists());
                fs::remove_dir_all(dir).unwrap();
            }
        }
    }
    #[test]
    fn active_replacement_rejects_a_changed_manifest_before_moving_files() {
        let dir = folder("replacement-manifest");
        let path = dir.join("job");
        let (manifest, files) = replacement_fixture();
        let mut changed: Replacement =
            serde_json::from_slice(&serde_json::to_vec(&manifest).unwrap()).unwrap();
        changed.archive.push('4');
        fs::write(&path, b"old").unwrap();
        fs::write(suffixed(&path, ".tmp"), b"new").unwrap();
        fs::write(
            suffixed(&path, ".replace"),
            serde_json::to_vec(&changed).unwrap(),
        )
        .unwrap();
        let error = finish_replace_verified(
            &path,
            None,
            Some(VerifiedReplacement {
                manifest: &manifest,
                files: &files,
            }),
        )
        .unwrap_err();
        assert!(error.to_string().contains("record changed"));
        assert_eq!(fs::read(&path).unwrap(), b"old");
        assert_eq!(fs::read(suffixed(&path, ".tmp")).unwrap(), b"new");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn damaged_recovery_record_cannot_delete_the_live_job_file() {
        let dir = folder("replacement-no-root");
        let path = dir.join("job");
        let (mut manifest, _) = replacement_fixture();
        manifest.files[0].1 = None;
        fs::write(&path, b"old confirmed job").unwrap();
        fs::write(
            suffixed(&path, ".replace"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        assert!(finish_replace(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old confirmed job");
        assert!(suffixed(&path, ".replace").exists());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn cached_journal_check_detects_prefix_middle_tail_and_length_damage() {
        let dir = folder("byte-cache");
        let path = dir.join("journal");
        let original: Vec<u8> = (0..256 * 1024).map(|i| (i % 251) as u8).collect();
        fs::write(&path, &original).unwrap();
        assert!(matches_confirmed_bytes(&mut fs::File::open(&path).unwrap(), &original).unwrap());
        for position in [0, 1, 64 * 1024, 130 * 1024, original.len() - 1] {
            let mut damaged = original.clone();
            damaged[position] ^= 1;
            fs::write(&path, damaged).unwrap();
            assert!(
                !matches_confirmed_bytes(&mut fs::File::open(&path).unwrap(), &original).unwrap()
            );
        }
        fs::write(&path, &original[..original.len() - 1]).unwrap();
        assert!(!matches_confirmed_bytes(&mut fs::File::open(&path).unwrap(), &original).unwrap());
        let mut longer = original.clone();
        longer.push(1);
        fs::write(&path, longer).unwrap();
        assert!(!matches_confirmed_bytes(&mut fs::File::open(&path).unwrap(), &original).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn every_replacement_checkpoint_keeps_complete_old_or_new_files() {
        let template = folder("confirmed-template");
        let template_path = template.join("factory.betajob");
        let base = crate::sample::factory().unwrap();
        let (colour, size) = match &base.records["order0"].entity {
            Entity::Order { quantities, .. } => {
                (quantities[0].colour.clone(), quantities[0].size.clone())
            }
            _ => unreachable!(),
        };
        let now = base.records.values().map(|r| r.updated_at).max().unwrap() + 1;
        write_journal_for_test(
            &template_path,
            &base,
            (0..2).map(|i| Command::SetOrderQuantity {
                order_id: "order0".into(),
                colour: colour.clone(),
                size: size.clone(),
                quantity: 1700 + i,
            }),
            "Admin",
            now,
        )
        .unwrap();
        let l = read_job(&template_path).unwrap();
        confirm_replayed(&template_path, &l).unwrap();
        let old = l.project;
        let originals: Vec<_> = ["", ".wal", ".confirmed"]
            .into_iter()
            .map(|suffix| (suffix, fs::read(suffixed(&template_path, suffix)).unwrap()))
            .collect();
        let mut new = old.clone();
        new.revision += 1;
        new.audit.push(History::new(
            super::super::now_ms(),
            "Admin",
            "replacement test",
        ));
        for operation in [
            "compaction",
            "backup",
            "restore",
            "repair",
            "repair-directory",
        ] {
            let mut interrupted = 0;
            for step in 0..40 {
                let dir = folder(&format!("{operation}-{step}"));
                let path = dir.join("factory.betajob");
                for (suffix, bytes) in &originals {
                    fs::write(suffixed(&path, suffix), bytes).unwrap();
                }
                loaded_state(&path, &read_job(&path).unwrap());
                with_log(&path, &old, |log| log.snapshot(&old));
                let backup = dir.join("backup.betajob");
                fs::write(&backup, serde_json::to_vec(&new).unwrap()).unwrap();
                if operation.starts_with("repair") {
                    fs::remove_file(suffixed(&path, ".confirmed")).unwrap();
                    if operation == "repair-directory" {
                        fs::create_dir(suffixed(&path, ".confirmed")).unwrap();
                    } else {
                        fs::write(suffixed(&path, ".confirmed"), b"garbage").unwrap();
                    }
                }
                REPLACE_FAULT.lock().unwrap().insert(path.clone(), step);
                let result = match operation {
                    "compaction" => snapshot(&path, &old),
                    "backup" => write_backup(
                        &backup_of(&new, Arc::new(serde_json::to_vec(&new).unwrap())),
                        &path,
                    ),
                    "restore" => restore(&backup, &path).map(|_| ()),
                    _ => open_job(&path, OpenMode::Repair).map(|_| ()),
                };
                release_lock(&path);
                let exhausted = REPLACE_FAULT.lock().unwrap().remove(&path).is_some();
                if let Err(error) = result {
                    interrupted += 1;
                    assert!(!error.to_string().contains("Nothing was changed"));
                }
                if suffixed(&path, ".replace").exists() {
                    let manual = serde_json::from_slice::<Replacement>(
                        &fs::read(suffixed(&path, ".replace")).unwrap(),
                    )
                    .unwrap()
                    .manual;
                    if manual {
                        assert!(!check_job(&path).unwrap().0);
                        assert!(open_job(&path, OpenMode::Serve).is_err());
                        release_lock(&path);
                    }
                    finish_replace(&path).unwrap();
                }
                if operation.starts_with("repair") && !check_job(&path).unwrap().0 {
                    open_job(&path, OpenMode::Repair).unwrap();
                }
                let loaded = read_job(&path).unwrap();
                assert!(
                    loaded.project.revision == old.revision
                        || loaded.project.revision == new.revision
                );
                let expected = if loaded.project.revision == old.revision {
                    &old
                } else {
                    &new
                };
                if operation.starts_with("repair") {
                    assert_eq!(
                        serde_json::to_value(&loaded.project.records).unwrap(),
                        serde_json::to_value(&old.records).unwrap()
                    );
                    assert_eq!(loaded.project.revision, new.revision);
                    assert!(
                        loaded
                            .project
                            .audit
                            .last()
                            .unwrap()
                            .action
                            .starts_with("journal repair:")
                    );
                    open_job(&path, OpenMode::Repair).unwrap();
                    assert_eq!(load(&path).unwrap().revision, new.revision);
                } else {
                    assert_eq!(
                        serde_json::to_value(&loaded.project).unwrap(),
                        serde_json::to_value(expected).unwrap()
                    );
                }
                crate::server::forget_memory(&path, None);
                assert!(check_job(&path).unwrap().0);
                open_job(&path, OpenMode::Serve).unwrap();
                if operation == "compaction" || operation.starts_with("repair") {
                    for at in [now + 1, now + 2] {
                        assert!(
                            request_status(&path, &format!("test-{at}"), "Admin")
                                .unwrap()
                                .is_some(),
                            "{operation} checkpoint {step} lost a confirmed request identity"
                        );
                    }
                }
                // Recovery is idempotent and all old confirmed records and history remain.
                assert_eq!(load(&path).unwrap().revision, expected.revision);
                crate::server::forget_memory(&path, None);
                fs::remove_dir_all(&dir).unwrap();
                if exhausted {
                    break;
                }
            }
            eprintln!("{operation}: {interrupted} injected interruption checkpoints passed");
            assert!(
                interrupted >= 8,
                "{operation}: only {interrupted} fault points tested"
            );
        }
        fs::remove_dir_all(template).unwrap();
    }
    #[test]
    fn repair_invalid_confirmation_keeps_all_readable_changes_and_is_repeatable() {
        let base = crate::sample::factory().unwrap();
        for mode in ["missing", "empty", "short", "garbage", "directory", "bom"] {
            let dir = folder(mode);
            let path = dir.join("factory.betajob");
            let (colour, size) = match &base.records["order0"].entity {
                Entity::Order { quantities, .. } => {
                    (quantities[0].colour.clone(), quantities[0].size.clone())
                }
                _ => unreachable!(),
            };
            let now = base.records.values().map(|r| r.updated_at).max().unwrap() + 1;
            let expected = write_journal_for_test(
                &path,
                &base,
                (0..8).map(|i| Command::SetOrderQuantity {
                    order_id: "order0".into(),
                    colour: colour.clone(),
                    size: size.clone(),
                    quantity: 700 + i,
                }),
                "Admin",
                now,
            )
            .unwrap();
            let loaded = read_job(&path).unwrap();
            confirm_replayed(&path, &loaded).unwrap();
            let sidecar = suffixed(&path, ".confirmed");
            let bytes = fs::read(&sidecar).unwrap();
            fs::remove_file(&sidecar).unwrap();
            match mode {
                "missing" => (),
                "directory" => fs::create_dir(&sidecar).unwrap(),
                "bom" => {
                    fs::write(&sidecar, [b"\xef\xbb\xbf".as_slice(), &bytes].concat()).unwrap()
                }
                "short" => fs::write(&sidecar, &bytes[..10]).unwrap(),
                "empty" => fs::write(&sidecar, []).unwrap(),
                _ => fs::write(&sidecar, b"garbage").unwrap(),
            }
            if mode != "bom" {
                assert!(!check_job(&path).unwrap().0);
            }
            open_job(&path, OpenMode::Repair).unwrap();
            let repaired = load(&path).unwrap();
            assert!(repaired.revision >= expected);
            assert_eq!(
                serde_json::to_value(&repaired.records).unwrap(),
                serde_json::to_value(&loaded.project.records).unwrap()
            );
            open_job(&path, OpenMode::Repair).unwrap();
            assert_eq!(load(&path).unwrap().revision, repaired.revision);
            crate::server::forget_memory(&path, None);
            fs::remove_dir_all(&dir).unwrap();
        }
    }
    #[test]
    fn same_length_journal_damage_and_file_replacement_are_detected() {
        let dir = folder("identity");
        let path = dir.join("factory.betajob");
        let wal = wal_path(&path);
        fs::write(&wal, b"confirmed journal bytes").unwrap();
        remember_wal(&path);
        assert!(trusted_wal(&path));
        fs::write(&wal, b"Confirmed journal bytes").unwrap();
        assert!(!trusted_wal(&path));
        fs::write(&wal, b"confirmed journal bytes").unwrap();
        remember_wal(&path);
        fs::rename(&wal, dir.join("original")).unwrap();
        fs::write(&wal, b"confirmed journal bytes").unwrap();
        assert!(!trusted_wal(&path));
        fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn held_windows_lock_cannot_be_removed_or_replaced() {
        let dir = folder("lock");
        let path = dir.join("factory.betajob");
        hold_lock(&path).unwrap();
        assert!(fs::remove_file(suffixed(&path, ".lock")).is_err());
        assert!(fs::rename(suffixed(&path, ".lock"), dir.join("moved")).is_err());
        assert!(lock_job(&path).is_err());
        verify_lock(&path).unwrap();
        release_lock(&path);
        fs::remove_dir_all(dir).unwrap();
    }
    struct ConfirmedFixture {
        dir: PathBuf,
        path: PathBuf,
        project: Project,
        now: u64,
        colour: String,
        size: String,
    }
    fn confirmed_fixture(tag: &str) -> ConfirmedFixture {
        let dir = folder(tag);
        let path = dir.join("factory.betajob");
        let base = crate::sample::factory().unwrap();
        let (colour, size) = match &base.records["order0"].entity {
            Entity::Order { quantities, .. } => {
                (quantities[0].colour.clone(), quantities[0].size.clone())
            }
            _ => unreachable!(),
        };
        let now = base.records.values().map(|r| r.updated_at).max().unwrap() + 1;
        write_journal_for_test(
            &path,
            &base,
            (0..2).map(|i| Command::SetOrderQuantity {
                order_id: "order0".into(),
                colour: colour.clone(),
                size: size.clone(),
                quantity: 1700 + i,
            }),
            "Admin",
            now,
        )
        .unwrap();
        let l = read_job(&path).unwrap();
        confirm_replayed(&path, &l).unwrap();
        open_job(&path, OpenMode::Serve).unwrap();
        let project = load(&path).unwrap();
        ConfirmedFixture {
            dir,
            path,
            project,
            now,
            colour,
            size,
        }
    }
    #[test]
    fn pending_replacement_refuses_appends_without_overwriting_staged_files() {
        let f = confirmed_fixture("pending-append");
        REPLACE_FAULT.lock().unwrap().insert(f.path.clone(), 12);
        assert!(snapshot(&f.path, &f.project).is_err());
        assert!(suffixed(&f.path, ".replace").exists());
        let wal = fs::read(wal_path(&f.path)).unwrap();
        let staged: Vec<_> = ["", ".confirmed", ".changes"]
            .into_iter()
            .map(|suffix| {
                let path = suffixed(&suffixed(&f.path, suffix), ".tmp");
                let bytes = fs::read(&path).unwrap();
                (path, bytes)
            })
            .collect();
        let error = run_with(
            &f.path,
            Command::SetOrderQuantity {
                order_id: "order0".into(),
                colour: f.colour,
                size: f.size,
                quantity: 2020,
            },
            f.project.revision,
            "Admin",
            f.now + 3,
            &RunOptions {
                request_id: "pending-refused".into(),
                client: "page-pending".into(),
                admin: true,
            },
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("incomplete file replacement"),
            "{error:#}"
        );
        assert_eq!(fs::read(wal_path(&f.path)).unwrap(), wal);
        for (path, bytes) in staged {
            assert_eq!(fs::read(path).unwrap(), bytes);
        }
        crate::server::forget_memory(&f.path, None);
        open_job(&f.path, OpenMode::Serve).unwrap();
        assert_eq!(
            serde_json::to_value(load(&f.path).unwrap()).unwrap(),
            serde_json::to_value(&f.project).unwrap()
        );
        for at in [f.now + 1, f.now + 2] {
            assert!(
                request_status(&f.path, &format!("test-{at}"), "Admin")
                    .unwrap()
                    .is_some()
            );
        }
        crate::server::forget_memory(&f.path, None);
        fs::remove_dir_all(f.dir).unwrap();
    }
    #[test]
    fn replacement_between_checks_is_not_shortened_by_append_rollback() {
        let f = confirmed_fixture("append-race");
        let st = wal_state(&f.path);
        let after = execute(Request {
            project: f.project.clone(),
            command: Command::SetOrderQuantity {
                order_id: "order0".into(),
                colour: f.colour,
                size: f.size,
                quantity: 2020,
            },
            user: "Admin".into(),
            now: f.now + 3,
        })
        .unwrap()
        .project;
        let keys = crate::audit::touched(&f.project, &after);
        let change = change_value(&f.project, &after, keys.iter()).unwrap();
        let written = Written {
            before: f.project.revision,
            after: after.revision,
            user: "Admin".into(),
            at: f.now + 3,
            keys,
            sync: BTreeSet::new(),
            client: "page-race".into(),
            request: "race-refused".into(),
            data: None,
            audit_len: after.audit.len(),
            whole: false,
            tail: tail(&after),
        };
        let mut replacement = fs::read(wal_path(&f.path)).unwrap();
        replacement.extend_from_slice(b"external replacement must remain untouched\n");
        fs::rename(wal_path(&f.path), f.dir.join("external-original.wal")).unwrap();
        fs::write(wal_path(&f.path), &replacement).unwrap();
        assert!(
            append(
                &f.path,
                &f.project,
                &after,
                &change,
                &written,
                Some(st.verified),
                st
            )
            .is_err()
        );
        assert!(
            fs::read_dir(&f.dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .any(
                    |e| e.file_name().to_string_lossy().contains("before-replace")
                        && fs::read(e.path()).is_ok_and(|b| b == replacement)
                )
        );
        crate::server::forget_memory(&f.path, None);
        open_job(&f.path, OpenMode::Serve).unwrap();
        assert_eq!(load(&f.path).unwrap().revision, f.project.revision);
        for at in [f.now + 1, f.now + 2] {
            assert!(
                request_status(&f.path, &format!("test-{at}"), "Admin")
                    .unwrap()
                    .is_some()
            );
        }
        crate::server::forget_memory(&f.path, None);
        fs::remove_dir_all(f.dir).unwrap();
    }
    #[test]
    fn failed_append_and_cutback_reports_unknown_outcome_and_resends_once() {
        for limit in [usize::MAX, 100] {
            let f = confirmed_fixture(&format!("uncertain-{limit}"));
            FAIL_WRITE
                .lock()
                .unwrap()
                .insert(wal_path(&f.path), (limit, 1));
            FAIL_ROLLBACK.lock().unwrap().insert(f.path.clone());
            let request = format!("uncertain-{limit}");
            let opts = RunOptions {
                request_id: request.clone(),
                client: "page-uncertain".into(),
                admin: true,
            };
            let command = || Command::SetOrderQuantity {
                order_id: "order0".into(),
                colour: f.colour.clone(),
                size: f.size.clone(),
                quantity: 2020,
            };
            let error = run_with(
                &f.path,
                command(),
                f.project.revision,
                "Admin",
                f.now + 3,
                &opts,
            )
            .unwrap_err();
            assert!(error.downcast_ref::<Storage>().is_some());
            assert!(!error.to_string().contains("Nothing was changed"));
            assert!(error.to_string().contains("may have reached disk"));
            crate::server::forget_memory(&f.path, None);
            open_job(&f.path, OpenMode::Serve).unwrap();
            let cold = load(&f.path).unwrap();
            assert_eq!(
                cold.revision,
                f.project.revision + u64::from(limit == usize::MAX)
            );
            let (_, reply) = run_with(
                &f.path,
                command(),
                f.project.revision,
                "Admin",
                f.now + 4,
                &opts,
            )
            .unwrap();
            assert_eq!(reply.repeat, limit == usize::MAX);
            assert_eq!(load(&f.path).unwrap().revision, f.project.revision + 1);
            crate::server::forget_memory(&f.path, None);
            fs::remove_dir_all(f.dir).unwrap();
        }
    }
    #[test]
    fn live_stamp_keeps_the_bytes_and_identity_validated_by_the_loader() {
        for mode in ["content", "replacement"] {
            let f = confirmed_fixture(&format!("loaded-{mode}"));
            let loaded = read_job(&f.path).unwrap();
            let wal = wal_path(&f.path);
            let mut bytes = fs::read(&wal).unwrap();
            if mode == "content" {
                bytes[0] = b'X';
            } else {
                fs::rename(&wal, f.dir.join("original.wal")).unwrap();
            }
            fs::write(&wal, bytes).unwrap();
            loaded_state(&f.path, &loaded);
            assert!(
                !trusted_wal(&f.path),
                "A later filesystem read must not replace the validated stamp"
            );
            let error = run_with(
                &f.path,
                Command::SetOrderQuantity {
                    order_id: "order0".into(),
                    colour: f.colour,
                    size: f.size,
                    quantity: 2020,
                },
                f.project.revision,
                "Admin",
                f.now + 3,
                &RunOptions {
                    request_id: "loaded-refused".into(),
                    client: "page-loaded".into(),
                    admin: true,
                },
            )
            .unwrap_err();
            assert!(error.to_string().contains("journal"));
            crate::server::forget_memory(&f.path, None);
            open_job(&f.path, OpenMode::Serve).unwrap();
            assert_eq!(load(&f.path).unwrap().revision, f.project.revision);
            for at in [f.now + 1, f.now + 2] {
                assert!(
                    request_status(&f.path, &format!("test-{at}"), "Admin")
                        .unwrap()
                        .is_some()
                );
            }
            crate::server::forget_memory(&f.path, None);
            fs::remove_dir_all(f.dir).unwrap();
        }
    }
    #[test]
    fn lost_ownership_blocks_idle_fold_cutback_and_recent_log_writes() {
        let f = confirmed_fixture("lost-owner");
        let wal = wal_path(&f.path);
        let original = fs::read(&wal).unwrap();
        let mut other = original.clone();
        other.extend_from_slice(b"another owner's data\n");
        fs::write(&wal, &other).unwrap();
        let files: Vec<_> = ["", ".wal", ".confirmed", ".changes"]
            .into_iter()
            .map(|s| {
                let p = suffixed(&f.path, s);
                let b = fs::read(&p).unwrap();
                (p, b)
            })
            .collect();
        LOST_LOCK.lock().unwrap().insert(f.path.clone());
        assert!(fold_now(&f.path).unwrap_err().to_string().contains("lock"));
        assert!(rollback_append(&f.path, Some(original.len() as u64)).is_err());
        save_log(&f.path, Some(b"must not overwrite the new owner".to_vec()));
        assert!(
            safe_replace(
                &f.path,
                replacement_files(&f.project, &[".wal"]).unwrap(),
                true
            )
            .is_err()
        );
        for (path, bytes) in files {
            assert_eq!(fs::read(path).unwrap(), bytes);
        }
        assert!(!suffixed(&f.path, ".replace").exists());
        LOST_LOCK.lock().unwrap().remove(&f.path);
        crate::server::forget_memory(&f.path, None);
        fs::remove_dir_all(f.dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn deleted_unix_lock_cannot_allow_the_old_owner_to_compact() {
        let f = confirmed_fixture("unix-owner");
        let before = fs::read(wal_path(&f.path)).unwrap();
        fs::remove_file(suffixed(&f.path, ".lock")).unwrap();
        let replacement = lock_job(&f.path).unwrap();
        assert!(fold_now(&f.path).is_err());
        assert_eq!(fs::read(wal_path(&f.path)).unwrap(), before);
        crate::server::forget_memory(&f.path, None);
        drop(replacement);
        fs::remove_dir_all(f.dir).unwrap();
    }
    #[test]
    fn final_checkpoint_flush_failure_is_uncertain_and_does_not_remove_the_saved_line() {
        let f = confirmed_fixture("final-flush");
        FAIL_APPEND_SYNC.lock().unwrap().insert(f.path.clone());
        let opts = RunOptions {
            request_id: "metadata-uncertain".into(),
            client: "page-metadata".into(),
            admin: true,
        };
        let command = || Command::SetOrderQuantity {
            order_id: "order0".into(),
            colour: f.colour.clone(),
            size: f.size.clone(),
            quantity: 2020,
        };
        let error = run_with(
            &f.path,
            command(),
            f.project.revision,
            "Admin",
            f.now + 3,
            &opts,
        )
        .unwrap_err();
        assert!(error.downcast_ref::<Storage>().is_some());
        assert!(error.to_string().contains("may have reached disk"));
        assert!(!error.to_string().contains("Nothing was changed"));
        crate::server::forget_memory(&f.path, None);
        open_job(&f.path, OpenMode::Serve).unwrap();
        assert_eq!(load(&f.path).unwrap().revision, f.project.revision + 1);
        let (_, reply) = run_with(
            &f.path,
            command(),
            f.project.revision,
            "Admin",
            f.now + 4,
            &opts,
        )
        .unwrap();
        assert!(reply.repeat);
        assert_eq!(load(&f.path).unwrap().revision, f.project.revision + 1);
        crate::server::forget_memory(&f.path, None);
        fs::remove_dir_all(f.dir).unwrap();
    }
    #[test]
    fn command_scope_checks_the_supplied_lock_before_replacing_or_recovering() {
        let f = confirmed_fixture("scoped-owner");
        let wrong = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(f.dir.join("other.lock"))
            .unwrap();
        let original = fs::read(&f.path).unwrap();
        let wal = fs::read(wal_path(&f.path)).unwrap();
        assert!(
            safe_replace_locked(
                &f.path,
                replacement_files(&f.project, &[".wal"]).unwrap(),
                true,
                Some(&wrong)
            )
            .is_err()
        );
        assert!(read_job_locked(&f.path, Some(&wrong)).is_err());
        let l = read_job(&f.path).unwrap();
        assert!(confirm_replayed_locked(&f.path, &l, Some(&wrong)).is_err());
        assert_eq!(fs::read(&f.path).unwrap(), original);
        assert_eq!(fs::read(wal_path(&f.path)).unwrap(), wal);
        assert!(!suffixed(&f.path, ".replace").exists());
        drop(wrong);
        crate::server::forget_memory(&f.path, None);
        fs::remove_dir_all(f.dir).unwrap();
    }
}
