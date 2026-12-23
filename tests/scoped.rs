//! A configured access policy must never silently become single-owner service.
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn refused(home: &Path, policy: &Path, args: &[&str]) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_botd-mem"))
        .env_clear()
        .env("HOME", home)
        .env("XDG_RUNTIME_DIR", home)
        .env("BOTD_MEM_ACCESS_FILE", policy)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().unwrap().is_none() {
        if home.join("botd-mem/memory.sock").exists() || Instant::now() >= deadline {
            let _ = child.kill();
            child.wait().unwrap();
            panic!("policy did not prevent startup");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(!home.join("botd-mem/memory.sock").exists());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("private-marker"));
}

#[test]
fn rejected_policy_cannot_bind_or_migrate_legacy_memories() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let old = root.join(".local/share/botd/memory/minds/scout");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("private.md"), "private-marker").unwrap();
    for path in [
        root.join("missing-private-marker"),
        Path::new("").to_owned(),
    ] {
        refused(root, &path, &["serve"]);
        assert!(old.join("private.md").exists());
        assert!(!root.join(".local/share/botd-mem/minds").exists());
        assert!(!root.join(".cache/botd-mem/index.db").exists());
    }
}

#[test]
fn service_install_cannot_drop_the_policy() {
    let home = tempfile::tempdir().unwrap();
    refused(
        home.path(),
        &home.path().join("private-marker"),
        &["service", "install"],
    );
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

struct Service(std::process::Child);

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn serve(home: &Path, policy: &Path) -> Service {
    let mut service = Service(
        Command::new(env!("CARGO_BIN_EXE_botd-mem"))
            .env_clear()
            .env("HOME", home)
            .env("XDG_RUNTIME_DIR", home)
            .env("BOTD_MEM_ACCESS_FILE", policy)
            .arg("serve")
            .stdin(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while std::os::unix::net::UnixStream::connect(home.join("botd-mem/memory.sock")).is_err() {
        assert!(service.0.try_wait().unwrap().is_none(), "service exited");
        assert!(Instant::now() < deadline, "socket did not appear");
        std::thread::sleep(Duration::from_millis(10));
    }
    service
}

fn request(
    home: &Path,
    agent: &str,
    token: &str,
    method: &str,
    path: &str,
    body: &Value,
) -> (u16, Value) {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;

    let mut conn = UnixStream::connect(home.join("botd-mem/memory.sock")).unwrap();
    conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    write!(
        conn,
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\
         Memory-Agent: {agent}\r\nAuthorization: Bearer {token}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut response = String::new();
    conn.read_to_string(&mut response).unwrap();
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
    let answer = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(body).unwrap()
    };
    (status, answer)
}

fn list(home: &Path, agent: &str, token: &str) -> u16 {
    request(home, agent, token, "GET", "/v1/memories", &Value::Null).0
}

fn replace_policy(policy: &Path, grants: &Value) {
    use std::io::Write;
    let mut file = tempfile::NamedTempFile::new_in(policy.parent().unwrap()).unwrap();
    let data = json!({"version": 1, "grants": grants});
    write!(file, "{data}").unwrap();
    file.persist(policy).unwrap();
}

const SCOUT: &str = "bot-01938a6e-7c2b-7f3d-9e41-2a5b6c7d8e9f";
// SHA-256 of the two disposable tokens ("ab" and "cd" repeated 32 times).
const OTHER_DIGEST: &str = "3985dac9133f8144ae1ab001dd0a29dffdddb1bf14a5f95aa24c8eed2e5bde2c";
const SCOUT_DIGEST: &str = "271a413bd339c5709fdceaec41f14f11e9fbfb5042d72d331c65f32b284cd09a";

#[test]
fn a_scoped_grant_is_checked_again_after_replacement_and_restart() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let policy = root.join("access.json");
    let agent = SCOUT;
    let token = "ab".repeat(32);
    let grant = json!([{
        "agent": agent,
        "token_sha256": SCOUT_DIGEST,
        "expires": time::OffsetDateTime::now_utc().unix_timestamp() * 1000 + 60_000,
        "calls": ["list"]
    }]);
    replace_policy(&policy, &grant);
    let server = serve(root, &policy);
    assert_eq!(list(root, agent, &token), 200);
    assert_eq!(list(root, "chief", &token), 403);
    assert_eq!(list(root, agent, &"cd".repeat(32)), 403);
    replace_policy(&policy, &json!([]));
    assert_eq!(list(root, agent, &token), 403);
    drop(server);
    let _restarted = serve(root, &policy);
    assert_eq!(list(root, agent, &token), 403);
    replace_policy(&policy, &grant);
    assert_eq!(list(root, agent, &token), 200);
}

#[test]
fn correction_revocation_and_forgetting_survive_restarts_without_crossing_minds() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let policy = root.join("access.json");
    let other = "bot-01938a6e-7c2b-7f3d-9e41-2a5b6c7d8e90";
    let expires = time::OffsetDateTime::now_utc().unix_timestamp() * 1000 + 60_000;
    let grant = |calls: &[&str]| {
        replace_policy(
            &policy,
            &json!([
                {"agent": SCOUT, "token_sha256": SCOUT_DIGEST, "expires": expires, "calls": calls},
                {"agent": other, "token_sha256": OTHER_DIGEST, "expires": expires,
                 "calls": ["read", "prime_with_person"]}
            ]),
        );
    };
    let token = "ab".repeat(32);
    let scout = |method, path, body: Value| request(root, SCOUT, &token, method, path, &body);
    let query = || json!({"event":{"text":"orchard"}});
    let prime = || scout("POST", "/v1/prime", query());

    grant(&["remember", "edit", "prime_with_person"]);
    let first = serve(root, &policy);
    let (status, saved) = scout(
        "POST",
        "/v1/memories",
        json!({"kind":"fact","content":"The orchard gate sticks."}),
    );
    assert_eq!(status, 201);
    let id = saved["id"].as_str().unwrap();
    let path = format!("/v1/memories/{id}");
    assert_eq!(
        prime().1["cued"]["items"][0]["content"],
        "The orchard gate sticks."
    );
    let corrected = "The orchard gate was oiled.";
    let (status, edit) = scout("PATCH", &path, json!({"content":corrected}));
    assert_eq!(status, 200);
    assert_eq!(edit["id"], id);
    assert_eq!(edit["mind"], SCOUT);
    assert_eq!(scout("DELETE", &path, Value::Null).0, 403);

    // The second bot can read and prime its own mind. Knowing the id grants nothing.
    let other_token = "cd".repeat(32);
    assert_eq!(
        request(root, other, &other_token, "GET", &path, &Value::Null).0,
        404
    );
    let (status, other_view) = request(root, other, &other_token, "POST", "/v1/prime", &query());
    assert_eq!(status, 200);
    assert_eq!(other_view["cued"]["items"], json!([]));
    assert!(!other_view.to_string().contains("orchard gate"));

    // Withdrawing priming leaves the independent read grant in force.
    grant(&["read", "forget"]);
    assert_eq!(prime().0, 403);
    drop(first);
    let second = serve(root, &policy);
    assert_eq!(prime().0, 403);
    let (status, record) = scout("GET", &path, Value::Null);
    assert_eq!(status, 200);
    assert_eq!(record["content"], corrected);
    grant(&["read", "forget", "prime_with_person"]);
    let (status, view) = prime();
    assert_eq!(status, 200);
    assert_eq!(view["cued"]["items"][0]["content"], corrected);

    assert_eq!(scout("DELETE", &path, Value::Null).0, 204);
    drop(second);
    let _third = serve(root, &policy);
    assert_eq!(scout("GET", &path, Value::Null).0, 404);
    let (status, view) = prime();
    assert_eq!(status, 200);
    assert_eq!(view["cued"]["items"], json!([]));
    assert!(!view.to_string().contains("orchard gate"));
}
