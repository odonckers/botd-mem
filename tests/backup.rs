//! Backups must preserve the same mind boundaries as the socket.
use std::fs;
use std::os::unix::fs::symlink;
use std::process::Command;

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
        let output = Command::new(env!("CARGO_BIN_EXE_botd-mem"))
            .env_clear()
            .env("HOME", home.path())
            .arg(command)
            .arg(&backup)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("link.md"));
        assert!(!destination.join("minds/scout/link.md").exists());
        fs::remove_file(mind.join("link.md")).unwrap();
    }
}
