//! Backups must preserve the same mind boundaries as the socket.
use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;
use std::process::{Command, Output};

fn run(home: &Path, command: &str, backup: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_botd-mem"))
        .env_clear()
        .env("HOME", home)
        .arg(command)
        .arg(backup)
        .output()
        .unwrap()
}

#[test]
fn backup_and_restore_refuse_linked_memories() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join(".local/share/botd-mem");
    let backup = home.path().join("backup");
    for (command, source, destination) in [("backup", &data, &backup), ("restore", &backup, &data)]
    {
        let mind = source.join("minds/scout");
        fs::create_dir_all(&mind).unwrap();
        let secret = home.path().join("private.md");
        fs::write(&secret, "private").unwrap();
        symlink(&secret, mind.join("link.md")).unwrap();
        let output = run(home.path(), command, &backup);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("link.md"));
        assert!(!destination.join("minds/scout/link.md").exists());
        fs::remove_file(mind.join("link.md")).unwrap();
    }
}

#[test]
fn restoring_never_overwrites_a_file_or_link_at_the_minds_root() {
    for linked in [true, false] {
        let home = tempfile::tempdir().unwrap();
        let backup = home.path().join("backup");
        fs::create_dir_all(backup.join("minds")).unwrap();
        fs::write(backup.join("minds/item"), "replacement").unwrap();
        let minds = home.path().join(".local/share/botd-mem/minds");
        fs::create_dir_all(&minds).unwrap();
        let item = minds.join("item");
        if linked {
            let secret = home.path().join("private");
            fs::write(&secret, "keep").unwrap();
            symlink(secret, &item).unwrap();
        } else {
            fs::write(&item, "keep").unwrap();
        }
        let output = run(home.path(), "restore", &backup);
        assert_eq!(fs::read_to_string(item).unwrap(), "keep");
        assert!(!output.status.success());
    }
}

#[test]
fn linked_priming_logs_are_never_copied() {
    for command in ["backup", "restore"] {
        for symbolic in [true, false] {
            let home = tempfile::tempdir().unwrap();
            let backup = home.path().join("backup");
            let state = home.path().join(".local/state/botd-mem");
            let (from, to) = if command == "restore" {
                fs::create_dir_all(backup.join("minds")).unwrap();
                (&backup, &state)
            } else {
                fs::create_dir_all(&state).unwrap();
                (&state, &backup)
            };
            let secret = home.path().join("private");
            fs::write(&secret, "private").unwrap();
            let log = from.join("primings.jsonl");
            if symbolic {
                symlink(secret, log).unwrap();
            } else {
                fs::hard_link(secret, log).unwrap();
            }
            let output = run(home.path(), command, &backup);
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr).contains("primings.jsonl"));
            assert!(!to.join("primings.jsonl").exists());
        }
    }
}

#[test]
fn restore_checks_existing_log_before_writing_memories() {
    let home = tempfile::tempdir().unwrap();
    let backup = home.path().join("backup");
    fs::create_dir_all(backup.join("minds/pip")).unwrap();
    fs::write(backup.join("minds/pip/a.md"), "memory").unwrap();
    fs::write(backup.join("primings.jsonl"), "replacement").unwrap();
    let state = home.path().join(".local/state/botd-mem");
    fs::create_dir_all(&state).unwrap();
    let secret = home.path().join("private");
    fs::write(&secret, "keep").unwrap();
    symlink(&secret, state.join("primings.jsonl")).unwrap();
    let output = run(home.path(), "restore", &backup);
    assert_eq!(fs::read_to_string(secret).unwrap(), "keep");
    assert!(!output.status.success());
    assert!(
        !home
            .path()
            .join(".local/share/botd-mem/minds/pip/a.md")
            .exists()
    );
}

#[test]
fn backup_round_trips_a_mind_and_log_into_an_empty_store() {
    let source = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let backup = source.path().join("backup");
    let memory = ".local/share/botd-mem/minds/person/a.md";
    let log = ".local/state/botd-mem/primings.jsonl";
    for (path, text) in [(memory, "memory"), (log, "{}\n")] {
        let file = source.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    fs::create_dir_all(target.path().join(memory).parent().unwrap()).unwrap();
    assert!(run(source.path(), "backup", &backup).status.success());
    assert!(run(target.path(), "restore", &backup).status.success());
    for file in [
        backup.join("minds/person/a.md"),
        backup.join("primings.jsonl"),
        target.path().join(memory),
        target.path().join(log),
    ] {
        assert_eq!(
            fs::metadata(file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert_eq!(
        fs::read_to_string(target.path().join(memory)).unwrap(),
        "memory"
    );
    assert_eq!(fs::read_to_string(target.path().join(log)).unwrap(), "{}\n");
}
