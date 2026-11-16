# Security review of the shared server (1.0)

This is our own review of `beta-marker serve` with a shared job database
(`BETA_JOB_FILE` and `BETA_JOB_USERS`), done as an attacker on the factory
network would work. It is not an independent audit. It says what is protected,
what is not, and what an administrator must add. Report problems as described in
[SECURITY.md](../SECURITY.md).

Every attack below was run by a script of our test suite against the release
build of 1.0.0 on one Windows PC (each script starts its own server with a new
job file and users file). The scripts act as many computers by using other
loopback addresses (127.0.0.x), so the per-computer limits work as on a factory
network. The Rust tests named at the end are in the public source.

## Summary

| Area | State in 1.0.0 |
|---|---|
| Encryption (TLS) | **Not in the server.** Put Caddy or nginx in front for HTTPS (see below). Without it, passwords and the sign-in cookie cross the network readable. |
| Many people at once | 4,096 connections, 256 per computer; idle connections closed after 3 s; one computer cannot lock others out. |
| Guessing passwords | Common and simple passwords refused; wrong passwords limited per computer, per name and computer, and per name; password hashes (PBKDF2-SHA256, 600,000 rounds) checked outside every lock, two at a time. |
| Locking someone out | A pause applies to one name on one computer and ends after a minute; nobody can keep a user out of the computers they use. |
| Pages on other web sites | Host check on every route (also sign-in), Origin and `Sec-Fetch-Site` checks, JSON-only bodies, no CORS, SameSite=Strict cookie, app header for changes. |
| Stolen sign-in | HttpOnly cookie (page scripts cannot read it); 12 hours, or 7 days when "stay signed in"; ends on password change, sign-out, stop or removal. |
| Roles | Every change is checked in Rust on the server; Viewer changes nothing and receives no audit log. |
| Lost answers | A request id makes a resend safe (saved once). |
| The server's own files | Not encrypted. Anyone who can read the server's disk can read the job file and change the users file. |

## Attacks we tried

Results on this build (12 November 2026). "Refused" means the attack did not work.

| What we tried | Result |
|---|---|
| Open 200 TCP connections from one PC and send nothing (the earlier 1.0 candidate locked everyone out with 8) | Every request of a signed-in admin on another PC answered (median 3 ms); the server closed all 200 after 3.0 to 3.1 s. |
| 400 idle connections from one PC | 144 over that PC's limit of 256 refused at once with a plain 503; other PCs unaffected. |
| 60 "slow" connections that send one header byte every 0.4 s | All closed after 5.4 s; other people unaffected. |
| 400 requests at the same moment from one PC | 256 answered in turn, 144 told "too many connections from this computer" (503); none reset. |
| Sign-in flood: 8 PCs sending sign-ins with made-up names as fast as possible for 20 s (17,600 requests) | After 20 wrong sign-ins each PC got 429 at once (no password check, no CPU); the signed-in admin's requests stayed at 2 to 21 ms; the admin could still sign in. |
| Guess the admin's password from one PC | Five wrong passwords pause the name on that PC only (429); the admin signs in on their own PC and on another PC at the same time; after the minute, one more wrong password does not pause the name again. |
| Guess from many PCs (30 addresses) | The name then signs in only on PCs where it signed in before; the admin's own PC still works. |
| Fake the `X-Forwarded-For` header to reset the per-PC limit | Ignored (believed only from a reverse proxy on the same PC with `--trust-proxy`); the PC got 429 after 20 wrong sign-ins. |
| Find out whether a user name exists from the sign-in time | A wrong password for a known name and an unknown name take the same work (one 600,000-round hash each). |
| Weak passwords for new users and own password change (`12345678`, `password`, `aaaaaaaa`, `Password1`, `qwerty123`, the name with digits) | All refused with the plain rule. |
| DNS rebinding: requests with `Host: attacker.example` to session, sign-in, setup, revision, health | All refused (403). An IP address or a one-word PC name as the Host works. |
| Cross-site sign-in with a `text/plain` body (CSRF) | Refused before the body is read (403). |
| A change sent with the sign-in cookie but without the app's header | Refused (403). The cookie is HttpOnly, SameSite=Strict, Path=/api/. |
| Read the sign-in token from the page (a script injected into the app) | Not possible: no token in localStorage, sessionStorage or `document.cookie`. |
| No account: project, revision, changes, users, ERP routes, request status, commands | All need a sign-in (401). A token in the query string is ignored. |
| Run first-run setup again after setup | Refused. |
| Viewer: read the audit log through the project, the changes poll or the ERP route | No audit log in any of them. |
| Viewer: list or add users, change an order, replace the job database, write through the ERP route | All refused (403) with the reason. |
| Read or replay another user's request id | The answer belongs to its user: unknown to others; a replay is checked against the replaying user's role. |
| A 20 KB header; a body declared as 99 GB | Refused before reading (431, 413/400). |
| Static path traversal (`..%2f`, `%2e%2e`, backslashes) | Nothing outside the web folder (404). |
| Look for passwords or session tokens in the server window | None printed. |
| Two admins change the same user at the same moment | The second is refused (409) and sees the first change; both are in the audit log with old and new values. |
| A broken hand edit of the users file (a plain-text password) | Refused; the last good list stays; the problem is shown on the admin's Users screen. |
| Stop every admin by hand and restart | The server prints a recovery code; with it, a name becomes an admin again. |
| A sign-in made while the server's clock was a year ahead | Ends once the clock is right (Rust test). |
| Restart the server in the middle of the day | Sign-ins survive; pages still get changes, not the whole project. |
| 30 browsers open the app in the same second, then sign in together | All showed the sign-in in 3.8 s or less and were signed in within 3.4 s; 0 failed requests. |
| Cut the answer to a change (a Wi-Fi drop) | The app sends the same request again; saved once; the screen shows the saved value within 5 s, under "Saved". |
| Cut the network for 10 s while a change is sent | The app says it does not know yet and refuses new changes; when the network is back it says whether the change reached the server and shows the latest data. |

## What is protected

- **Connections.** Up to 4,096 open connections, at most 256 from one computer.
  256 requests are read and answered at once, at most 32 from one computer; the
  others wait their turn (up to 10 s) and then get a plain "the server is busy"
  (503). A connection that sends nothing is closed after 3 s and holds no place;
  the request headers must arrive within 5 s of the first byte; a body within
  30 s; at most 64 headers and 16 KiB of headers; bodies up to 50 MB (photos
  30 MB), refused before they are read.
- **Sign-in.** Passwords are stored as salted PBKDF2-SHA256 hashes (600,000
  rounds), never in plain text, and never shown or logged. Sign-ins wait in their
  own queue (4 at a time, 2 hashes at a time), so a flood of sign-ins cannot stop
  the people who are already working. A wrong password for a known name and an
  unknown name take the same time, so names cannot be probed.
- **Password rule.** At least 8 characters; not only digits; not one character
  repeated; not a run such as `abcdefgh` or `qwertyui`; not a common password
  (`password123`, `india@123`, `qwerty123` …, also with look-alike signs such as
  `p@ssw0rd`); not the user name, also with digits added.
- **Wrong passwords.** Five for one name on one computer pause that name on that
  computer for a minute; then the count starts again (one more wrong password does
  not lock it again). 20 wrong sign-ins from one computer in 10 minutes (any
  names) make that computer wait. 30 wrong passwords for one name from all
  computers in 15 minutes let that name sign in only on computers where it signed
  in before (for 60 days), so a distributed guess is slowed and the real person
  still gets in. The limits count the computer's address on the network; an
  `X-Forwarded-For` header is believed only from a reverse proxy on the same
  computer started with `--trust-proxy`.
- **Sessions.** A random 256-bit token; the server stores only its SHA-256. In
  the browser it is an HttpOnly, SameSite=Strict cookie with Path=/api/ (Secure
  behind an HTTPS proxy with `--trust-proxy`); the app keeps no token in browser
  storage. 12 hours, or 7 days with "Stay signed in on this computer". Ends at
  sign-out, when the person changes their own password (their other sign-ins),
  when an admin sets a new password, stops or removes the user, and when a hand
  edit of the users file changes their password or token. A session made while
  the server's clock was more than a day ahead ends when the clock is put right.
  Tokens, setup and recovery codes are compared in constant time.
- **Other web sites.** On every API route, also sign-in, setup and the session
  check: the `Host` must be a loopback name, an IP address, a local name (one
  word, or `.local`, `.lan`, `.home.arpa`, `.internal`, `.localdomain`) or a name
  given with `--allow-host` (this stops DNS rebinding); an `Origin` must be the
  server's own; `Sec-Fetch-Site: cross-site` is refused; POST bodies must be JSON
  (or files), so a browser must ask first and CORS is off. A change sent with the
  cookie also needs the `X-Beta-Request` header, which another site cannot add
  without asking.
- **Roles and data.** The server checks every change against the role table in
  Rust and records the signed-in person and the server's time, never a name or
  date the browser sends. Only admins receive the audit log; it holds the old and
  new values of every change (passwords never). A request id belongs to its user:
  another user can neither read its answer nor replay it.
- **Setup and recovery.** The one-time setup code (12 characters from 31 letters
  and digits) is shown only in the server window and works only until a user
  exists. If no admin can sign in, the server prints a recovery code in its
  window; only someone who sees that window can use it.
- **Files.** Static files are served only from the web folder (no `..`, no
  encoded or Windows paths). Each confirmed change is written and synced to the
  `.wal` journal before its answer. The reported process-kill probes retained all
  confirmed changes. Physical power cuts, controller caches and arbitrary storage
  failures remain unverified.

## What is not protected

- **No TLS in the server.** On plain HTTP anyone on the same network can read
  passwords and the sign-in cookie while they travel, and use the cookie. Use
  HTTPS through a reverse proxy (below) on any network you do not fully control.
- **The server computer.** Anyone who can read the server's disk can read the job
  file, copy the session file (hashes only) and edit the users file (for example
  add an admin token). Keep the files readable only by the service account and
  back them up.
- **Many computers together.** The limits are per computer. An attacker who
  controls many addresses on the factory network (16 or more) can still fill the
  4,096 connections, and anyone on the network can flood it below the HTTP level.
  This is a network problem: use a firewall or VLAN so that only factory
  computers reach the server.
- **Signed-in people.** There are no quotas for signed-in users: a signed-in
  person can start the one nesting or planning job at a time, or send many
  changes. Roles limit *what* they change, not how much.
- **Passwords people choose.** The rule refuses the common ones; it cannot stop
  a person from using the same password elsewhere.
- **No second factor, no single sign-on.**
- **Audit log on disk.** The audit log is part of the job file; an admin with
  access to the server's disk could change it.

## Add HTTPS

1. Keep the server on loopback and start it behind the proxy:

   ```sh
   BETA_JOB_FILE=/srv/beta/factory.betajob BETA_JOB_USERS=/srv/beta/users.json \
     beta-marker serve --bind 127.0.0.1 --port 7878 --web-dir ./web \
     --trust-proxy --allow-host cutroom.factory.example
   ```

2. Caddy (it gets and renews the certificate itself; for a name only your
   network knows, use `tls internal` and install Caddy's root certificate on the
   factory PCs):

   ```text
   cutroom.factory.example {
       reverse_proxy 127.0.0.1:7878
   }
   ```

   nginx: see [`deploy/`](../deploy/README.md); it must pass `Host`,
   `X-Forwarded-For` (`$proxy_add_x_forwarded_for`) and
   `X-Forwarded-Proto` (`$scheme`).

3. `--trust-proxy` makes the server believe the last `X-Forwarded-For` address
   (for the per-computer limits) and `X-Forwarded-Proto: https` (the cookie gets
   `Secure`) only on connections from the same computer. Do not use it when the
   server listens on the network directly.

4. Close the backend port to other computers with the firewall.

## Checked in code

- `crates/beta-marker-cli/src/cmd/serve.rs`: connection gate, timeouts, Host and
  Origin policy, cookie and forwarded address, gzip, sign-in queue (tests
  `c15_02_*`, `c15_04_*`, `c15_09_*`, `configured_hosts_and_origins_are_exact`).
- `crates/beta-marker-jobdb/src/server.rs`: users, password rule, sign-in limits,
  sessions, change log, request ids, conflicts (tests in `tests_fix15b.rs`).
- `crates/beta-marker-api/src/lib.rs` `jobdb_app_request`: the app routes.
- `apps/web/src/server/`: the browser side (no tokens in storage, resend with
  the same request id).

### File replacement and live storage checks

The shared server checks the held lock identity before confirming a change.
Windows denies lock-file deletion and renaming while the handle is held. Journal
appends check file identity and length, and compare every previously validated
byte with the trusted memory copy. Only new bytes extend the running SHA-256;
a mismatch refuses the request, preserves the suspect file and safely writes the
trusted memory state. This protects against accidental local file changes. It does
not prevent an administrator from changing files or stopping the service.

Compaction, backup, restore and repair stage and verify replacement files before
publishing a recovery marker. Recovery verifies SHA-256 payloads and finishes
forward. Startup and check refuse an incomplete restore until `jobdb repair`
finishes it. Bad confirmation sidecars can be repaired with an explicit warning
about confirmation that could not be verified. Restore, repair and damaged-journal
recovery retain originals in archives. Normal compaction removes its old WAL after
installing the complete snapshot. The recent request log is staged in the same
transaction before the WAL can be removed, so its request identities survive.

Recovery tests cover Windows local disks, process kills and injected file damage. Linux lock/identity behavior, physical power cuts, controller-cache loss and network shares remain unverified. Windows directory sync is a no-op. A source checker is not runtime certification.
