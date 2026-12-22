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
