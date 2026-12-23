//! A configured access policy must never silently become single-owner service.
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

fn list(home: &Path, agent: &str, token: &str) -> u16 {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;

    let mut conn = UnixStream::connect(home.join("botd-mem/memory.sock")).unwrap();
    conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        conn,
        "GET /v1/memories HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\
         Memory-Agent: {agent}\r\nAuthorization: Bearer {token}\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    conn.read_to_string(&mut response).unwrap();
    response.split_whitespace().nth(1).unwrap().parse().unwrap()
}

#[test]
fn a_scoped_grant_is_checked_again_after_replacement_and_restart() {
    use std::io::Write;

    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let policy = root.join("access.json");
    let replace = |grants: serde_json::Value| {
        let mut file = tempfile::NamedTempFile::new_in(root).unwrap();
        let data = serde_json::json!({"version": 1, "grants": grants});
        write!(file, "{data}").unwrap();
        file.persist(&policy).unwrap();
    };
    let agent = "bot-01938a6e-7c2b-7f3d-9e41-2a5b6c7d8e9f";
    let token = "ab".repeat(32);
    let grant = serde_json::json!([{
        "agent": agent,
        "token_sha256": "271a413bd339c5709fdceaec41f14f11e9fbfb5042d72d331c65f32b284cd09a",
        "expires": time::OffsetDateTime::now_utc().unix_timestamp() * 1000 + 60_000,
        "calls": ["list"]
    }]);
    replace(grant.clone());
    let server = serve(root, &policy);
    assert_eq!(list(root, agent, &token), 200);
    assert_eq!(list(root, "chief", &token), 403);
    assert_eq!(list(root, agent, &"cd".repeat(32)), 403);
    replace(serde_json::json!([]));
    assert_eq!(list(root, agent, &token), 403);
    drop(server);
    let _restarted = serve(root, &policy);
    assert_eq!(list(root, agent, &token), 403);
    replace(grant);
    assert_eq!(list(root, agent, &token), 200);
}
