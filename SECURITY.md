# Security reporting and deployment

**Report security problems privately.** Use GitHub's private reporting
("Report a vulnerability" on the repository's Security tab) or email
sohitqwer@gmail.com with "BETA security" in the subject. Do not open a public
issue for a security problem. Do not publish factory data, tokens or a working
exploit. This is a small volunteer project: we will reply as soon as we can,
but there is no guaranteed response time.

Include the BETA version/source commit, OS, affected command/route, impact,
steps to reproduce and a minimal synthetic input. Remove real credentials,
customer names and private geometry. Report dependency findings with the exact
resolved version and affected deployment. Maintainers should acknowledge the
report privately, assess scope, agree on disclosure and verify the fix.

## Version scope

1.0.0 is the current release. No independent security audit is complete.
A published release is not a long-term maintenance guarantee.
See the [factory acceptance checklist](marker/docs/FACTORY-ACCEPTANCE.md) for required acceptance.

The desktop uses native Tauri IPC. The CLI HTTP server defaults to loopback.
Network binding requires a shared bearer token or per-user sign-in
(`BETA_JOB_USERS`). A token is access control, not encryption. With
`BETA_JOB_FILE` set, the server keeps one shared job database (project file);
with `BETA_JOB_USERS` set, people sign in (a password that passes a plain rule
against common and simple passwords, salted PBKDF2-SHA256, or a per-user token)
with six roles (admin, pattern, marker, cutting, store, viewer), and every API
route except health, sign-in and setup needs a signed-in user; outside the job
database the shared token also works. The browser keeps the sign-in in an
HttpOnly, SameSite=Strict cookie. Wrong passwords are limited per computer, per
name and computer, and per name, so guessing stays slow and nobody can keep a
user out of the computers they normally use. Use Caddy/nginx for HTTPS and
restrict access to approved factory clients. See [self-hosting](marker/docs/SELF-HOSTING.md),
the [job API](marker/docs/JOB-API.md) and the [security review of 1.0](marker/docs/SECURITY-REVIEW-1.0.md)
(what is protected and what is not).

## HTTP transport finding and mitigation in 0.4.0

During release review, the former `tiny_http` 0.12 transport was found to drain
unread request bodies on cleanup. Its equal-length reader allocated from the
remaining declared Content-Length. An application-level rejection or upload
limit therefore did not fully bound cleanup allocation or slow-client time.
It also pre-buffered small bodies before application authentication. This was
a source-review finding; no attack against another service was performed.

0.4.0 removes `tiny_http` from the server and uses Hyper HTTP/1 with:

- Authentication before application body collection and route dispatch.
- A 50 MiB body cap, or 30 MiB for photos, including unknown-length/chunked data.
- A bounded header preflight returns 413 for a valid declared length above the
  route's upload cap, including `u64::MAX`. Invalid or unparseable lengths return
  400. Header count/size violations return 431. Conflicting length/framing
  headers are rejected. The preflight buffer is at most 16 KiB; it never sizes
  an allocation from the supplied length. Hyper then parses the same prefix.
- At most 64 headers and 16 KiB of request headers; ten seconds to finish headers
  (since 1.0: a connection that sends nothing is closed after 3 seconds, and the
  headers must arrive within 5 seconds of the first byte).
- A thirty-second total upload deadline and thirty-second response write-idle
  timeout. A running computation is not limited to thirty seconds.
- Eight simultaneous connections and eight request compute slots (0.4 to 0.9).
  Since 1.0: 4,096 connections, at most 256 from one computer; 256
  requests answered at once, at most 32 from one computer, the others wait their
  turn for up to 10 seconds and then get a plain 503. Eight compute slots stay. A
  compute slot remains held if its client disconnects. The HTTP blocking-worker
  pool has 16 threads (3 before 1.0); sign-ins wait in their own queue (4 at a
  time, 2 password hashes at a time) so they never hold up the other routes.
  Calculations can also use their own engine workers. This is not a global CPU
  quota.
- One request per connection, then close. Rejected bodies are dropped without
  unbounded draining. Excess connections close; busy compute capacity gets 503.

Wire regressions cover enormous declared lengths with no body, oversized chunked
uploads, incomplete headers, stalled bodies, header size/count, duplicate auth,
connection capacity and stalled response writes. Existing route tests cover
imports, nesting/planning contracts, pattern operations, digitizing and exports.
An independent review must still check the final merged build and reverse proxy.

## Remaining boundaries

The server does not provide TLS, cloud accounts or per-user quotas. Roles apply
to job-database changes only; any signed-in user (or the shared token) may use
the nesting, pattern, digitizing and export routes. One server process owns one shared project file; the file has
no cross-process lock. `POST /api/nest/cancel` stops the running search, but
other application work may outlive a disconnected client; bounded capacity
prevents unlimited queued workers but does not give a hard deadline to geometry
computations. A configured web root is public and must contain only the
intended app assets.

**A loopback server is reachable from web pages in your own browser.** Since 1.0
the server refuses the requests such a page can send:

- Without a token, the `Host` header must be `127.0.0.1`, `localhost` or `[::1]`
  (DNS rebinding); other names need `--allow-host`. With a token or users, an IP
  address and a local name (one word, or `.local`, `.lan`, `.home.arpa`,
  `.internal`, `.localdomain`) also work; a public name needs `--allow-host`. This
  applies to every API route, also sign-in, setup and the session check.
- A request with an `Origin` header must come from the server's own origin;
  `Origin: null` and a `Sec-Fetch-Site` of `cross-site` or `same-site` are refused.
- `POST` bodies must be `application/json`, `application/octet-stream` or
  `image/*`; `text/plain`, form and multipart bodies get HTTP 415, so a browser
  must ask the server first (CORS preflight), and CORS is off unless an exact
  origin is named with `--allow-origin`.
- `BETA_JOB_FILE` needs `--token`/`BETA_TOKEN` or `BETA_JOB_USERS`; without one
  the server does not start. Example and low-variety tokens are refused.

`node marker/deploy/checks/csrf-check.mjs http://127.0.0.1:7878 [token]` (run from
the repository root) checks a running server; it must print PASS. Details: [SELF-HOSTING.md](marker/docs/SELF-HOSTING.md#requests-from-other-web-sites).
Use a trusted factory network and backups. Review image/geometry parsers and
dependency advisories before exposing the service to untrusted users.

Build tools and offline fixture generators have a separate dependency/security
surface from the shipped app. A permissive-licence gate does not certify them
free of vulnerabilities. The release record reports the executed checks and
known advisories; the public launch checklist requires a disposition.
