//! fix14b: `beta-marker serve` with a shared job file and per-user sign-in, as the app uses it
//! (C14-01, C14-18, C14-27, C14-61). Starts the real binary on a free loopback port.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

struct Server {
    child: Child,
    port: u16,
    dir: PathBuf,
    // Keep the pipe open while the child prints the remaining startup lines.
    _stdout: ChildStdout,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn temp_dir(name: &str) -> PathBuf {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!(
        "beta-fix14b-serve-{name}-{}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(d.join("web")).unwrap();
    std::fs::write(
        d.join("web/index.html"),
        "<!doctype html><title>BETA</title>",
    )
    .unwrap();
    d
}
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}
fn spawn(dir: &Path, users: Option<&Path>) -> (Child, u16) {
    let port = free_port();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_beta-marker"));
    cmd.args(["serve", "--port", &port.to_string(), "--web-dir"])
        .arg(dir.join("web"))
        .env("BETA_JOB_FILE", dir.join("factory.betajob"))
        .env_remove("BETA_TOKEN")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    match users {
        Some(u) => cmd.env("BETA_JOB_USERS", u),
        None => cmd.env_remove("BETA_JOB_USERS"),
    };
    (cmd.spawn().unwrap(), port)
}
fn start(name: &str, users_json: Option<&str>) -> (Server, String) {
    let dir = temp_dir(name);
    let users = dir.join("users.json");
    if let Some(text) = users_json {
        std::fs::write(&users, text).unwrap();
    }
    let (mut child, port) = spawn(&dir, Some(&users));
    // Read the start-up lines (the setup code is printed there).
    let mut out = String::new();
    let mut stdout = child.stdout.take().unwrap();
    let end = Instant::now() + Duration::from_secs(60);
    let mut buf = [0u8; 4096];
    while Instant::now() < end && !(out.contains("Users:") || out.contains("setup code")) {
        match stdout.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => out.push_str(&String::from_utf8_lossy(&buf[..n])),
        }
    }
    (
        Server {
            child,
            port,
            dir,
            _stdout: stdout,
        },
        out,
    )
}

/// One HTTP/1.1 request; returns (status, body).
fn http(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
        req.push_str(&format!("Host: 127.0.0.1:{port}\r\n"));
    }
    if !body.is_empty() {
        req.push_str("Content-Type: application/json\r\n");
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw).to_string();
    let status = text
        .split(' ')
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    (status, body)
}
fn json(body: &str) -> serde_json::Value {
    serde_json::from_str(body).unwrap_or_else(|e| panic!("{e}: {body}"))
}
fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

#[test]
fn c14_18_a_bad_users_file_stops_the_server_with_the_entry_named() {
    let dir = temp_dir("bad");
    let users = dir.join("users.json");
    std::fs::write(&users, r#"{"users":[{"name":"Asha","role":"admin","token":"3f9a6c1d8e2b7f4a0c5d9e1b6a2f8c3d7e0b4a9f1c6d2e8b5a3f7c0d4e9b1a6f"},{"name":"New Tailor","role":"cutting","token":"short-token-123"}]}"#).unwrap();
    let (child, _port) = spawn(&dir, Some(&users));
    let out = child.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(
        err.contains("New Tailor") && err.contains("did not start"),
        "{err}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn c14_01_setup_sign_in_roles_conflicts_and_the_host_guard() {
    let (server, out) = start("flow", None);
    let port = server.port;
    let code = out
        .split("setup code to make the first admin: ")
        .nth(1)
        .map(|s| s.split_whitespace().next().unwrap().to_string())
        .unwrap_or_else(|| panic!("no setup code in: {out}"));
    // Before setup: the session says setup is needed; data routes need a sign-in.
    let (s, b) = http(port, "GET", "/api/jobdb/session", &[], "");
    assert_eq!(s, 200, "{b}");
    let v = json(&b);
    assert_eq!(
        (v["shared"].as_bool(), v["setup"].as_bool()),
        (Some(true), Some(true))
    );
    assert_eq!(http(port, "GET", "/api/jobdb/project", &[], "").0, 401);
    // C14-27, C15-09: no API route answers a public Host name that was not configured (DNS
    // rebinding), also not sign-in, setup and the session check: the Host check runs first.
    for (method, path) in [
        ("POST", "/api/pattern/catalog"),
        ("POST", "/api/validate"),
        ("GET", "/api/jobdb/orders"),
        ("GET", "/api/jobdb/session"),
        ("POST", "/api/jobdb/sign-in"),
        ("POST", "/api/jobdb/setup"),
    ] {
        let (s, _) = http(
            port,
            method,
            path,
            &[("Host", "attacker.example")],
            if method == "POST" { "{}" } else { "" },
        );
        assert_eq!(s, 403, "{method} {path}");
    }
    // First-run setup makes the admin.
    let (s, b) = http(
        port,
        "POST",
        "/api/jobdb/setup",
        &[],
        &format!(r#"{{"code":"{code}","name":"Asha","password":"steel scissors"}}"#),
    );
    assert_eq!(s, 200, "{b}");
    let admin = json(&b)["token"].as_str().unwrap().to_string();
    let a = bearer(&admin);
    // The admin opens the sample factory and adds a viewer and a cutting user.
    let (s, b) = http(
        port,
        "POST",
        "/api/jobdb/command",
        &[("Authorization", &a)],
        r#"{"command":{"op":"open_sample"},"base_revision":1}"#,
    );
    assert_eq!(s, 200, "{b}");
    let base = json(&b)["revision"].as_u64().unwrap();
    for (name, role) in [("Vimal", "viewer"), ("Kiran", "cutting")] {
        let (s, b) = http(
            port,
            "POST",
            "/api/jobdb/users",
            &[("Authorization", &a)],
            &format!(
                r#"{{"action":"add","name":"{name}","role":"{role}","password":"{name} password 1"}}"#
            ),
        );
        assert_eq!(s, 200, "{b}");
    }
    let sign = |name: &str| {
        let (s, b) = http(
            port,
            "POST",
            "/api/jobdb/sign-in",
            &[],
            &format!(r#"{{"name":"{name}","password":"{name} password 1"}}"#),
        );
        assert_eq!(s, 200, "{b}");
        let v = json(&b);
        (bearer(v["token"].as_str().unwrap()), v)
    };
    let (viewer, vs) = sign("Vimal");
    assert_eq!(vs["user"]["role_label"], "Viewer");
    assert_eq!(vs["permissions"]["set_order_quantity"]["allowed"], false);
    let (cutting, _) = sign("Kiran");
    // The session says who is signed in.
    let (_, b) = http(
        port,
        "GET",
        "/api/jobdb/session",
        &[("Authorization", &viewer)],
        "",
    );
    assert_eq!(json(&b)["user"]["name"], "Vimal");
    // A viewer's change is refused by the server, with the reason.
    let (_, b) = http(
        port,
        "GET",
        "/api/jobdb/project",
        &[("Authorization", &viewer)],
        "",
    );
    let project = json(&b);
    let rev = project["revision"].as_u64().unwrap();
    assert!(rev > base);
    let q = &project["records"]["order0"]["data"]["quantities"][0];
    let cell = |n: u64, base: u64| {
        format!(
            r#"{{"command":{{"op":"set_order_quantity","order_id":"order0","colour":{},"size":{},"quantity":{n}}},"base_revision":{base}}}"#,
            q["colour"], q["size"]
        )
    };
    let (s, b) = http(
        port,
        "POST",
        "/api/jobdb/command",
        &[("Authorization", &viewer)],
        &cell(150, rev),
    );
    assert_eq!(s, 403, "{b}");
    assert!(json(&b)["error"].as_str().unwrap().contains("Viewer"));
    let (s, _) = http(
        port,
        "POST",
        "/api/jobdb/command",
        &[("Authorization", &cutting)],
        &cell(150, rev),
    );
    assert_eq!(s, 403);
    // The admin's change is saved and named in the audit; a stale second edit of the same order is a 409.
    let (s, b) = http(
        port,
        "POST",
        "/api/jobdb/command",
        &[("Authorization", &a)],
        &cell(150, rev),
    );
    assert_eq!(s, 200, "{b}");
    let after = json(&b);
    // C15-04: the answer carries what changed (the order), not the whole project.
    assert!(after["project"].is_null(), "{b}");
    assert!(after["delta"]["records"]["order0"].is_object(), "{b}");
    assert!(b.len() < 20_000, "{} bytes", b.len());
    let (s, b) = http(
        port,
        "POST",
        "/api/jobdb/command",
        &[("Authorization", &a)],
        &cell(151, rev),
    );
    assert_eq!(s, 409, "{b}");
    // C15-03: the same person is never named as someone else; "you" changed it on another screen.
    assert!(
        json(&b)["error"]
            .as_str()
            .unwrap()
            .contains("You changed order")
    );
    // Polling sees the new revision; the project route says "unchanged" for a known revision.
    let (_, b) = http(
        port,
        "GET",
        "/api/jobdb/revision",
        &[("Authorization", &viewer)],
        "",
    );
    let now = json(&b)["revision"].as_u64().unwrap();
    assert_eq!(now, after["revision"].as_u64().unwrap());
    let (_, b) = http(
        port,
        "GET",
        &format!("/api/jobdb/project?known={now}"),
        &[("Authorization", &viewer)],
        "",
    );
    assert_eq!(json(&b)["unchanged"], true);
    let (_, b) = http(
        port,
        "GET",
        "/api/jobdb/project",
        &[("Authorization", &viewer)],
        "",
    );
    // C15-13: only admins read the audit log; a viewer's copy of the project has none.
    assert_eq!(json(&b)["audit"].as_array().map(Vec::len), Some(0), "{b}");
    let (_, b) = http(
        port,
        "GET",
        "/api/jobdb/project",
        &[("Authorization", &a)],
        "",
    );
    let p = json(&b);
    let last = p["audit"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["user"], "Asha");
    assert!(
        last["changes"][0]["field"]
            .as_str()
            .unwrap()
            .contains("quantity"),
        "{last}"
    );
    // A signed-in user may use the other API routes; the health check stays open.
    let (s, b) = http(
        port,
        "POST",
        "/api/pattern/catalog",
        &[("Authorization", &viewer)],
        "{}",
    );
    assert_eq!(s, 200, "{b}");
    assert_eq!(http(port, "GET", "/api/health", &[], "").0, 200);
    // Signing out ends the session.
    assert_eq!(
        http(
            port,
            "POST",
            "/api/jobdb/sign-out",
            &[("Authorization", &viewer)],
            "{}"
        )
        .0,
        200
    );
    assert_eq!(
        http(
            port,
            "GET",
            "/api/jobdb/revision",
            &[("Authorization", &viewer)],
            ""
        )
        .0,
        401
    );
}
