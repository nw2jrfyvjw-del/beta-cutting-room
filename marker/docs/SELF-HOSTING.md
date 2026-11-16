# Self-host BETA Cutting Room

The static browser edition also works without a Rust server. Use this guide
when you choose factory-server computation or need the board-photo digitizer.
Keep CLI and web assets from a matching package. Check the
[release notes](RELEASE-1.0.0.md) for the packages of this release.

BETA can run on a factory PC or server. It makes no outbound runtime requests.
An administrator controls access, HTTPS, backups and updates. The HTTP server
provides computation and static web assets. Without `BETA_JOB_FILE`, browser
work stays in each browser. With it, the server keeps one shared job database
for every client (see [Shared job database and roles](#shared-job-database-and-roles)).

## One PC

Extract the portable package and run `start-server.cmd`. Open
`http://127.0.0.1:7878`. The default bind address is `127.0.0.1`. With no token
configured, programs on this PC can call its API, but web sites cannot (see
[Requests from other web sites](#requests-from-other-web-sites)). Stop it with
Ctrl+C.
From the source code (the same steps as the website's Install page), in
the repository root with bash:

```sh
npm install
export CARGO_TARGET_DIR="$PWD/target"
npm run build:static -w @beta/marker-web
npm run build -w @beta/marker-web
cd marker
cargo run --release -p beta-marker-cli -- serve --port 7878
```

`npm run build -w @beta/marker-web` makes the web app the server shows
(`marker/apps/web/dist`); `cargo run` builds and starts `beta-marker`, so it
does not need to be on your PATH.

## API authentication

`--bind` accepts an IPv4 or IPv6 address, not a hostname. A non-loopback address
requires `--token` or `BETA_TOKEN`, or per-user sign-in (`BETA_JOB_USERS`, see
[Shared job database and roles](#shared-job-database-and-roles)); startup fails
without one. A configured token
protects every `/api` and `/api/*` request, including health, status and unknown
API routes. Static web assets are public. Tokens in URLs or query strings are
not accepted. A CLI token overrides the environment value.

Use a cryptographically random token with at least 32 visible ASCII characters
and no spaces. For example, on Linux:

```sh
export BETA_TOKEN="$(openssl rand -hex 32)"
beta-marker serve --bind 127.0.0.1 --web-dir ./web
```

Keep the value in a protected environment file for a service. Do not commit it.
Avoid `--token` in shared shell history or process listings. A blank, short or
malformed configured token is an error even on loopback. Rotate it by changing
the environment file and restarting; clients must enter the replacement.
This shared token protects every API route. For a name and password for each
person, with roles and an audit log, see [Shared job database and roles](#shared-job-database-and-roles).

An API client sends the header on **every** request:

```sh
curl --fail --header "Authorization: Bearer $BETA_TOKEN" \
  http://127.0.0.1:7878/api/health
```

## Requests from other web sites

Since 1.0 the server refuses every `/api` request that a web page on another
site (or on another port of the same PC) could send, with or without a token:

- **Host:** without a token, the `Host` header must be `127.0.0.1`, `localhost`
  or `[::1]` (any port). This stops DNS rebinding. Add other names with
  `--allow-host cutroom.example.com` (repeat the option for more names). With a
  token or users, the server also answers for an IP address (`192.168.1.20`) and
  for a local name (one word such as `cutroom-pc`, or a name ending in `.local`,
  `.lan`, `.home.arpa`, `.internal` or `.localdomain`). A public name, such as the
  name of a reverse proxy, needs `--allow-host`. Since 1.0 this check runs on
  every API route, also sign-in, setup and the session check.
- **Origin:** a request with an `Origin` header must come from the same origin as
  the `Host` (scheme, name and port; with a token only the name). `Origin: null`
  is refused. A browser `Sec-Fetch-Site` of `cross-site` or `same-site` is refused.
- **Body type:** `POST` requests must send `Content-Type: application/json`, or
  `application/octet-stream` / `image/*` for files. `text/plain`, form and
  multipart bodies are refused with HTTP 415, because browsers send those to other
  sites without asking the server first.
- **CORS:** off. Only origins named with `--allow-origin https://factory.example`
  get CORS headers and preflight answers (exact origins, no wildcards).
- **Shared job file:** `BETA_JOB_FILE` now needs `--token`/`BETA_TOKEN` or
  `BETA_JOB_USERS`; without one the server does not start.
- **Tokens:** example and low-variety tokens (for example
  `replace-with-...`, `changeme...`, or fewer than 8 different characters) are
  refused. Make one with `openssl rand -hex 32`.

Scripts that used `curl -d` (form body) must add
`--header "Content-Type: application/json"`. The web app, the desktop app and
command-line tools already send the right type. To check a running server, run
`node marker/deploy/checks/csrf-check.mjs http://127.0.0.1:7878 [token]` from the
repository root; it must print PASS.

Missing or incorrect tokens receive HTTP 401 with `WWW-Authenticate: Bearer`.
The application checks the request rules and authentication before its body read
and route dispatch. There is no token query parameter for browser embedding.
Use the web app and API through the same origin. The browser opens **Server
access token** when the API returns 401. Enter the administrator's token and
choose **Save and connect**. A wrong token opens the dialog again. The top-bar
**Server token** control lets you replace or forget it. It is stored only in
that tab's session storage, never in a URL or localStorage. Use **Forget token**
when leaving a shared PC.

## Factory network and HTTPS

The server itself has **no TLS**. A bearer token sent over plain HTTP can be
read by others on the network. Prefer a loopback backend behind Caddy or nginx
for HTTPS. Configure `BETA_TOKEN` even when the proxy connects over loopback.
Restrict network access to approved factory clients with a firewall or VPN.
Never expose the backend port directly to the Internet.

If a separate host must connect directly to the backend, use a specific private
IP with `--bind`, set the token, and secure that network hop. Binding to
`0.0.0.0` or `::` listens on all interfaces and prints a warning. A wildcard
address is a listening address, not the browser URL.

Examples are in [`deploy/`](../deploy/README.md). Replace the example hostname
and certificate paths. Forward the client's `Authorization` header unchanged.
If a proxy inserts a backend token instead, it **must authenticate every client
first**; otherwise it removes the protection. Never log authorization headers
or request bodies. Caddy certificate issuance is an administrator-managed
network operation, outside the offline app.

## Shared job database and roles

By default the server is stateless: each browser keeps its own job database.
To share one job database between the PCs of a factory, start the server with
`BETA_JOB_FILE` (a `.betajob` file) and `BETA_JOB_USERS` (a users file, kept
outside the repository and readable only by the service account):

```sh
BETA_JOB_FILE=/srv/beta/factory.betajob BETA_JOB_USERS=/srv/beta/users.json \
  beta-marker serve --bind 0.0.0.0 --web-dir ./web
```

Put HTTPS in front with Caddy or nginx (see [Factory network and HTTPS](#factory-network-and-https)).

- **First start.** If the users file does not exist yet, or is empty, the
  server prints a one-time setup code. Open the app, type the code and make
  the first admin.
- **People and roles.** The admin adds people in the app (status bar › your
  name › Users) with a role: Admin, Pattern, Marker, Cutting, Store or Viewer.
  Buttons and menu entries a role may not use are greyed out with the reason,
  and the server refuses them too. Viewer can only read; only Admin can delete.
- **Sign-in.** A name and a password, or a per-user token for scripts and ERP
  links. The password rule: at least 8 characters; not only digits; not one
  character repeated; not a run such as `abcdefgh` or `qwertyui`; not a common
  password such as `password123` or `india@123`; not the user name. With "Stay
  signed in on this computer" a sign-in lasts 7 days, otherwise 12 hours. The
  browser keeps it in an HttpOnly cookie that page scripts cannot read. Everyone
  can change their own password (status bar › your name › Change my password);
  that ends their sign-ins on other computers. An admin's new password, a stopped
  or removed user, and a hand edit of a password or token in the users file end
  that person's sign-ins at once.
- **Wrong passwords.** Five wrong passwords for one name pause that name on that
  computer for one minute; after the minute the count starts again. One computer
  with 20 wrong sign-ins in 10 minutes (any names) waits until the oldest is 10
  minutes old, except for people who signed in on that computer before: they can
  still sign in there (with up to 10 wrong passwords of their own in 10 minutes).
  30 wrong passwords for one name from all computers in 15 minutes let that name
  sign in only on computers where it signed in before, for 15 minutes. So
  guessing stays slow, and nobody can keep a user (also the only admin) out of
  the computers they normally use. An admin can end every pause at once: status
  bar › your name › Users › Clear sign-in pauses (it is in the audit log).
- **No admin can sign in.** If every admin was stopped or removed by hand, the
  server prints a recovery code at start (and when it sees the change). Enter it
  in the app with a name and a new password: that user becomes an admin.
- **Working together.** Every change is saved on the server at once. Other
  people's changes appear after a few seconds (the app asks the server every
  3 seconds and then loads only what changed). A change to a record, or to a
  record it names (a lay names its rolls), that someone else changed first is
  refused with their name, and the latest data is loaded. Two people can type in
  different cells of the same order grid; the same cell is refused. A refusal
  never names yourself as someone else: a change you made on another screen is
  "You changed …". Other people's changes that come back with the answer to your
  own change are drawn at once, like those that arrive by polling.
- **A copy that does not match.** Each change the server sends carries a check:
  the revision, a hash of that version and a hash of the changed records. After
  applying it, the page compares its own copy. A page whose copy does not match,
  or whose server went back to an older revision (a restored backup), loads the
  whole job database again by itself and notes it in the browser console.
  A page that sees an older revision or a different history also shows a warning:
  changes previously shown as saved may be missing. Check the latest work with
  the admin before continuing.
- **A lost answer.** Every change carries a request id. When the answer is lost
  (a Wi-Fi drop), the app sends the same request again and the server answers it
  without saving it twice; the status bar says "Checking…" meanwhile. When the
  server cannot be reached, the app says it does not know yet whether the change
  was saved, refuses new changes, and when the connection is back it says
  whether it was saved and shows the latest data.
- **Audit log.** Every change is recorded with the signed-in user, the server
  time and the old and new values, up to 200 changed fields per entry (status bar
  › your name › Audit log; filter and CSV). Only admins receive the audit log;
  the other roles' copy of the job database has none. User changes show
  the old and new role or state; passwords are never shown. A name typed into a form, for example who decided a
  flaw or a cancelled lay, is kept as "On behalf of …"; the person recorded is
  the signed-in user.
- **No connection.** The status bar says "No connection" and changes are
  refused until the server answers again. Nothing is kept to send later.
- **Calculations** (nesting, plans) still run in each browser.

### How many people, how big a job database (measured)

These release-build measurements were repeated on 15 November 2026 on one
Windows PC. The server and 30 simulated HTTP clients shared that PC. Each load
run lasted five minutes. Normal means one write request per person per minute;
six times means one every 10 seconds. Each client polls every three seconds.
These are local HTTP reply times, not full browser interaction times.

The table compares the baseline with the current safety fixes. It reports the
median of three paired runs, with the minimum and maximum in parentheses.
p50 is the median reply time; p95 is the time 95% of replies beat. Both versions
used the same fixtures and workload seeds. Their run order alternated.

| Case | Baseline p50 / p95, ms | Recorded candidate p50 / p95, ms | 15% gate |
|---|---|---|---|
| Single save, 200 orders quantity | 77 (76â€“79) / 91 (85â€“93) | 73 (72â€“73) / 91 (85â€“97) | Pass |
| Single save, 200 orders flaw | 78 (77â€“79) / 91 (85â€“98) | 72 (71â€“73) / 76 (75â€“84) | Pass |
| Sample, six times | 20 (14â€“21) / 30 (28â€“32) | 21 (15â€“21) / 33 (30â€“34) | Pass |
| 30 orders, normal | 29 (28â€“30) / 55 (54â€“56) | 30 (29â€“30) / 61 (59â€“62) | Pass |
| 30 orders, six times | 29 (28â€“29) / 45 (43â€“49) | 29 (26â€“29) / 42 (37â€“44) | Pass |
| 200 orders, normal | 94 (90â€“104) / 312 (235â€“319) | 97 (95â€“103) / 323 (247â€“346) | Pass |
| 200 orders, six times | 87 (85â€“90) / 206 (189â€“208) | 90 (88â€“93) / 224 (200â€“264) | Pass |

The release limit is at most a 15% increase in both median p50 and median p95.
Pairs with a compiler active at either endpoint were retained as excluded evidence;
the first three eligible pairs were used, without selecting by latency. CPU use
before eligible runs ranged from 1.2% to 17.8%; average CPU use during each
run ranged from 7.1% to 31.1%. Other applications were not stopped.
No unexpected request failed in the selected load runs. Conflicts and cutting-room
rule refusals are expected workload outcomes; timings cover successful replies.

The single-save test used the complete 200-order fixture (53,802 records,
31.6 MB). Each run made 12 real quantity changes and 12 distinct flaw additions.
Every command advanced revision once; a cold restart verified all 24 writes.

**The historical performance release check passed for this measured workload.** Both percentiles
are within 15% of baseline in every case. This is evidence for this PC and these
fixtures, not a timing guarantee for every server or factory network.

The tested capacity is 30 simulated people and up to 200 orders with their rolls,
lays and bundles, about 30 MB. Test the actual server and factory network before
choosing its capacity. Archive finished work before the database grows far beyond
that size. The hard file limit is 50 MB.

### The job file on disk

One server process owns the job file. At start it locks the file
(`<job file>.lock`): a second server on the same file stops with "Another BETA
server or BETA command is using the job file". Keep the job file on a local disk
of the server, not on a network share.

Each change is first added to the change journal beside the job file (`.wal`).
The line is on disk before the change is confirmed, and it holds a checksum and
the change's request id. The server writes the whole job file in one step (a
temporary file, then a rename) after 400 changes, after a minute with changes,
and when the job database is replaced. At start the server reads the journal and
prints what it found:

- **The journal continues the job file:** its changes are applied. A page that
  lost the answer to a change in the crash is told after the restart whether it
  was saved, and a resend is not saved twice.
- **A part-written last line** (the server stopped while it saved a change, so
  that change was never confirmed): it is cut off.
- **The journal is already in the job file** (the server stopped while it wrote
  the job file whole): it is removed.
- **A line that cannot be read, with lines after it, or a journal of another
  version of the job file** (for example a job file and a journal copied at
  different times): the server does not start, and it says what is missing.
  Put back a backup (see [Backup and restore](#backup-and-restore)), or run
  `beta-marker jobdb repair <job file>` to start with what can be read. The
  journal is then kept as `<job file>.before-replace-<time>.wal`,
  the audit log gets a "journal repair" entry, and admins see the note in the
  app for a week.

`beta-marker jobdb check <job file>` uses the same job, journal, users-file
(`BETA_JOB_USERS`) and lock-access checks as startup. It briefly acquires the lock,
so it also refuses while the service is running. It does not change job records. An interrupted compaction is finished before checking. When readable journal lines
go beyond the last confirmation (the server stopped before answering), startup
and check record that recovery point before reporting the changes as saved.
This updates the confirmation sidecar, not the job records.

**A full disk:** a change that cannot be written to the journal is refused as not
saved (HTTP 507, "its disk is full"), and the journal is cut back to its last good
line. If that cutback or the final directory flush fails, the server reports an unknown
save outcome:
a complete unanswered change may have reached disk. Reload and check the latest
data before entering it again. An API resend must keep its original request id;
recovery can then answer it without applying it twice. When the whole job file cannot be written, the journal keeps every change
and the server tries again a minute later.

The `.confirmed` file records the last durable confirmation: the snapshot revision,
journal identity, number of changes, length and checksum chain. It is replaced
atomically after a journal flush and at compaction. A missing, empty, shortened or
damaged journal cannot silently drop confirmed work: startup and `jobdb check`
refuse and name how many confirmed changes are missing. `jobdb repair` keeps the
readable prefix and reports the exact missing count. Keep the sidecar beside the
job file. Use the backup commands below to move data safely.

**Older server journals without a confirmation file:** stop the old server and
keep a copy of all its data files together before upgrading. The new server
refuses to treat that history as verified. Run `beta-marker jobdb check <job file>`,
then use `beta-marker jobdb repair <job file>` only after reviewing that refusal.
Repair can recover readable old changes, but warns that their original
confirmation cannot be verified. Compare the recovered work with your saved
copy or backup, run check again, and reload connected pages after starting.
Do not remove a current confirmation file to force this migration path.

The `.changes` file is the recent change log (it lets pages load only changes after
a restart); the journal holds the same request ids, so it may be lost without harm.
The users file has `.sessions` (sign-ins) and `.signins` (computers each name
signed in from) beside it. With
`BETA_JOB_USERS`, every API route needs a signed-in user or a per-user token,
except `/api/health` and the sign-in and setup routes (outside the job database
the shared `BETA_TOKEN` also works, if you set one). So the server may listen
on the factory network without a shared token. The users file format and the
routes are in [JOB-API.md](JOB-API.md) and
[JOB-DATABASE.md](JOB-DATABASE.md#server-and-erp).

**`BETA_JOB_FILE` needs `BETA_JOB_USERS` (or `BETA_TOKEN`), also on loopback.**
Without one the server does not start. With only the shared token there are no
people and no roles: everyone with the token can change everything, and names
typed into forms are recorded as typed. Web pages open in the same PC's browser
can send requests to a loopback server; the server refuses the cross-site ones
(see [Requests from other web sites](#requests-from-other-web-sites)).

### Backup and restore

Each of these makes one consistent copy while people work: one whole job file of
one revision, with every confirmed change of the journal in it.

- **In the app** (admins): status bar › your name › Download a backup.
- **On the server:**
  `beta-marker jobdb backup /srv/beta/factory.betajob /backup/factory-2026-11-13.betajob`.
  It reads the job file and its journal until the two belong together (also while
  the server writes them), reads the backup back, and prints its revision and
  SHA-256. Without a file name it writes `<job name>-<date>-<time>-revision-<n>.betajob`
  beside the job file. Run it from a nightly cron job or systemd timer, and copy
  the file to another computer.
- **From a script:** `GET /api/jobdb/backup` with an admin's API token (see
  [JOB-API.md](JOB-API.md)); the headers `X-Beta-Revision` and `X-Beta-Sha256`
  name the copy.

Do not copy the job file and its `.wal` file by hand while the server runs: the
server may write the job file whole between the two copies. A pair copied that way
is refused at start (it does not lose changes in silence), but it is no backup.
Back up the users file (`BETA_JOB_USERS`) too: it is not in the job file.

**To restore:** stop the service, run
`beta-marker jobdb restore <backup file> /srv/beta/factory.betajob`, then start the
service. The command refuses while a server uses the job file, and it keeps the
files it replaces as `<job file>.before-replace-<time>` (and `.wal`, `.changes`, `.confirmed`).
Pages that are still open see that the server went back to an older revision and
load the restored data by themselves.

### Crash-recovery tests and power-loss limits

We ran a soak test on one Windows PC: 30 people for 2 hours on a job database of
30 orders (4.8 MB at the start, 9.2 MB at the end), each person on their own network
address and working as the app does (it asks for changes every 3 seconds, makes a
change every 8 to 20 seconds and sends a change again when its answer is lost).
Eighteen typed order quantities; twelve added four-point flaws to rolls. The server
process was killed hard 46 times: 12 times while it wrote the whole job file, 11
times right after a change was sent, 23 times at any moment. After 9 of the kills
part of a journal line was added, as a crash during a write leaves it. Each time the
server was started again 0.5 to 4 seconds later.

| Changes sent | Saved and confirmed | Refused (someone changed the same thing first) | Resent after a kill, answered "already saved" | Lost | Saved twice |
|---:|---:|---:|---:|---:|---:|
| 16,382 | 16,175 | 207 | 3 | 0 | 0 |

Then the server was killed once more and the job database was compared with a
replay of the confirmed changes only, made outside the server: the revision had
gone up by exactly 16,175; each of the 150 order cells held its last confirmed
value; each of the 5,558 confirmed flaws was there once, and none of the refused
changes; every other record was unchanged; a cold start from the files gave the same
job database as the running server. The pages checked 83,549 changes against the
server's hash and found no difference. Starting after a kill, including reading the
journal, took 0.37 s (median; at most 1.2 s). (The PC ran builds and browser tests at
the same time, so the times of single changes in this run are not a speed
measurement; see "How many people, how big a job database" above for that.)

A long journal: after a kill the server reads at most 400 changes (it writes the
job file whole after 400 changes or a minute). On the 30-order job database a
start read 400 changes (0.7 MB of journal) in 0.25 s and 2,000 changes in 0.55 s.
A journal of 10,000 changes (119 MB; possible only when the job file could not be
written whole for a long time, for example on a full disk) took 9 s; the server
then writes the job file whole at once, so the next start took 0.26 s. (Also
measured with other work on the same PC.)

## Linux user service

Copy the binary to `~/.local/share/beta-cutting-room/beta-marker`, and the built
web directory to `~/.local/share/beta-cutting-room/web`. Keep both on the same
release. Create `~/.config/beta-cutting-room/server.env` containing:

```text
BETA_TOKEN=
```

Put the output of `openssl rand -hex 32` after `BETA_TOKEN=`. The server refuses
an empty, short or example token. Never copy a token from a document.

```sh
chmod 600 ~/.config/beta-cutting-room/server.env
mkdir -p ~/.config/systemd/user
cp deploy/beta-cutting-room.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now beta-cutting-room
systemctl --user status beta-cutting-room
journalctl --user -u beta-cutting-room
```

This is a **user** unit. A site administrator may need to enable user lingering
for operation after logout. Review resource limits for the machine. Stop with
`systemctl --user stop beta-cutting-room`. Do not install the example unchanged
on a shared server. Release verification only starts a temporary loopback process.

## Limits and operations

- Requests are limited to 50 MiB; photo uploads to 30 MiB. Streaming bodies are
  checked too. The examples also cap proxy uploads at 60 MB; the application's
  smaller route-specific limit still applies.
- One nesting or planning job runs at a time. Another gets HTTP 409.
- A search budget excludes import, construction and final validation. Setup can
  take longer than the requested search. Native desktop cancel terminates its
  worker; on the server, `POST /api/nest/cancel` stops the running search.
- Tokens are access control, not quotas or a complete hostile-Internet security
  boundary. A security review remains required.
- Connections: up to 4,096 open connections, at most 256 from one
  computer (IP address). 256 requests are read and answered at the same time, at
  most 32 from one computer; the others wait their turn for up to 10 seconds and
  then get "The server is busy" (503). A connection that sends nothing is closed
  after 3 seconds and holds no place; the headers must arrive within 5 seconds of
  the first byte. So idle or slow connections from one PC cannot lock the others
  out. Behind a reverse proxy on the same PC, start serve with `--trust-proxy`
  so that these per-computer limits and the sign-in limits use the address the
  proxy forwards (`X-Forwarded-For`), not the proxy's own.
- At most 64 headers and 16 KiB of request headers. Body collection has a
  thirty-second total deadline; chunked bodies have the same size limit.
  Oversized declared lengths are rejected before body collection. A stalled
  response write is stopped after thirty seconds without progress.
- A valid Content-Length above the cap gets HTTP 413, including an extremely
  large numeric value. Invalid or unparseable lengths get 400. Header size/count
  violations get 431. The bounded preflight uses at most 16 KiB, including any
  incidental bytes read with the headers; allocation never follows Content-Length.
- Connections close after one request. Rejected bodies are dropped without being
  read into memory. At most eight request compute slots exist (nesting, plans,
  imports, exports), including disconnected clients whose computation is still
  running; occupied compute capacity returns HTTP 503. App files, the health check
  and the job database routes never use a compute slot. Answers are compressed
  (gzip) when the browser accepts it; app files under `assets/` may be kept by the
  browser. These transport bounds do not impose a deadline on a running nesting
  computation.
- Keep the web root limited to the supplied static assets. Do not point it at a
  home folder, project archive or dataset directory. Static files are public.
- Back up saved projects and browser exports. Server files alone do not contain
  all drafts. Export drafts before clearing browser data or changing origin.

To update, stop the service, back up data, replace the executable and full web
directory together, check hashes, then restart and test health, import, nesting,
validation and export. Keep the previous pair for rollback.

The transport change and remaining review gates are recorded in
[SECURITY.md](../SECURITY.md). A bounded transport is not a completed external
security review. Prefer HTTPS, a firewall and approved factory clients.

### Interrupted file replacement

Compaction, backup, restore and repair use the same replacement routine. It writes,
flushes and reads back all staged files beside the destination before publishing
`<job file>.replace`. Original files stay live until that recovery marker is durable. Compaction and repair stage the recent request log too, so a failed log write cannot erase the identities of confirmed requests when the WAL is removed.
Restore, repair and damaged-journal recovery copy originals to `before-replace` archives. Normal compaction removes its old journal after the complete snapshot is installed. Recovery
checks each staged or installed file against the SHA-256 recorded in the marker.
Keep these archives until the replacement has been checked and a backup exists.

An interrupted restore stops both startup and `jobdb check`. Stop the service and
run `beta-marker jobdb repair <job file>` to finish the recorded replacement, then
run `beta-marker jobdb check <job file>`. Repeating recovery is safe. Interrupted
compaction, backup and repair replacements finish forward when reopened.

A damaged or missing confirmation sidecar stops startup when the journal contains
later changes. Repair keeps the bad sidecar in the archives, saves the readable
checksum-valid changes, warns that their original confirmation could not be
verified, and creates a new confirmation. A UTF-8 BOM is accepted.

Before appending, the server checks lock identity plus journal identity and length,
then compares every old journal byte with its trusted memory copy. The running
SHA-256 consumes only the new bytes. The memory copy grows with the journal and
is cleared when the journal is folded into the job file. If the checks fail, it refuses that
request, preserves the suspect journal and writes its last trusted memory state
through the replacement routine. Admins receive a plain notice. Check the disk and
latest changes before retrying. Windows holds the lock without delete sharing.

## Correct a cut record

In Orders, Lays, right-click the lay. Admin can choose **Correct actual plies…** to correct its count, or **Correct cut lay…** to return a mistaken cut record to spread. Enter who and why. Issued bundles, damage and recuts must be resolved first. Measured cloth use stays recorded. Print new tickets and stickers after changing actual plies.


### First visit during a connection failure

On a page delivered by a BETA server, a first-visit network or server error makes the app wait and retry. **Use this browser only** explicitly chooses a separate local factory. Sign in after the connection returns; the server keeps the shared work.

### Damaged recovery metadata

Stop the service before making a recovery choice. A damaged `.replace` record
cannot prove which replacement was intended. `jobdb repair` lists candidates.
Run `beta-marker jobdb repair <job file> --keep-current` to retain the current
job and recover its readable journal. Run `--use-staged` instead only when you
intend to select the whole job in `<job file>.tmp`; this explicitly discards the
live journal from the selected state. Both choices first preserve candidate
files in `<job file>.recovery-choice-<time>` with their original file names. Directories are moved whole into that archive.
Original candidate bytes remain available for independent recovery. If the chosen
whole job is unreadable, restore a checked backup to a new job filename. Never
remove candidate files merely to make startup pass. Permissions or disk failures
must be corrected before retrying the same command.

The standalone write-latency checker applies a **per-run sentinel** of
108.1 ms p50 and 358.8 ms p95 (published 94/312 ms baseline times 1.15).
It catches gross regressions in one normal-rate 200-order run. It does not
establish release acceptance: that requires paired baseline/candidate runs and
at most a 15% increase in both medians, under the selection rules above.

Current runtime evidence covers Windows local disks. Linux lock/identity behavior,
network shares, physical power loss and controller-cache loss have not been
verified. Windows directory sync is a no-op; process kills do not certify physical
power-loss durability. The R9 busy-machine run did not reproduce the published
latency; the table describes historical paired measurements, not every run.

For paired acceptance, pass two JSON arrays of summaries in matching run order:
`node marker/deploy/write-latency-gate.mjs --paired baseline.json candidate.json`.
Keep at least three complete pairs, the fixture identity logs and the declared
contention/exclusion record. This calculation does not verify experimental setup.

Replacement metadata is the single `.replace` JSON manifest. Staged replacements
are flat `.tmp` files, not a separate staging directory. A checked CLI backup is
a whole job file; it has no separate backup manifest. An unexpected directory at
any candidate path is preserved whole by the explicit recovery choice.

The operating-system lock file stays in place while held. Its nonempty text is
kept unchanged; lock text is informational, not proof of ownership. A directory
at the lock path is moved aside only by an explicit recovery choice.

Installed Linux services, reverse-proxy TLS, firewall rules, clock changes and
sleep/resume were not exercised in this Windows review. Injected write failures
and permission denials do not certify real media exhaustion or every filesystem.

Older format-1 journals have no confirmation sidecar. If startup reports that
this file is missing, stop the old service and run `beta-marker jobdb repair
<job file>`. Repair keeps readable changes and reports that their original
confirmation cannot be verified. Check the recovered values against a backup
before returning the service to use. This is an explicit administrative upgrade
step, not an automatic certification of the old journal's confirmations.
