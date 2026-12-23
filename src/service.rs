//! `botd-mem service install|uninstall`: a systemd user unit on Linux and a
//! launchd agent on macOS that run `botd-mem serve`.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A user service by name: botd-mem's own, or botmemd's, which botd-mem
/// replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    BotdMem,
    Botmemd,
}

impl Unit {
    fn name(self) -> &'static str {
        match self {
            Self::BotdMem => "botd-mem",
            Self::Botmemd => "botmemd",
        }
    }

    fn label(self) -> String {
        format!("sh.botd.{}", self.name())
    }

    /// Where the service manager reads this unit.
    pub fn path(self, home: &Path) -> PathBuf {
        if cfg!(target_os = "macos") {
            home.join(format!("Library/LaunchAgents/{}.plist", self.label()))
        } else {
            let config = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(".config"));
            config.join(format!("systemd/user/{}.service", self.name()))
        }
    }
}

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set".to_owned())
}

/// Writes botd-mem's unit for `exe`, after removing botmemd's so the two
/// never serve the same memories, and prints how to start it.
pub fn install(exe: &Path) -> Result<(), String> {
    if std::env::var_os("BOTD_MEM_ACCESS_FILE").is_some() {
        return Err("The generated service cannot preserve BOTD_MEM_ACCESS_FILE. Configure a scoped service explicitly.".to_owned());
    }
    let home = home()?;
    if Unit::Botmemd.path(&home).exists() {
        uninstall(Unit::Botmemd)?;
    }
    let path = Unit::BotdMem.path(&home);
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned());
    let (text, start) = if cfg!(target_os = "macos") {
        launchd(&path, exe, &shell)
    } else {
        systemd(exe, &shell)
    };
    path.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, text))
        .map_err(|e| format!("writing {}: {e}", path.display()))?;
    println!("wrote {}", path.display());
    println!("start it with:\n  {start}");
    Ok(())
}

/// Stops the service, if the service manager runs it, and removes the
/// unit. With no unit installed there is nothing to do.
pub fn uninstall(unit: Unit) -> Result<(), String> {
    let home = home()?;
    let path = unit.path(&home);
    if !path.exists() {
        println!("{}'s service is not installed", unit.name());
        return Ok(());
    }
    // The service manager may be absent or not running, as in a container;
    // the unit is removed either way.
    if cfg!(target_os = "macos") {
        let uid = rustix::process::getuid().as_raw();
        let _ = Command::new("launchctl")
            .arg("bootout")
            .arg(format!("gui/{uid}"))
            .arg(&path)
            .status();
    } else {
        let _ = Command::new("systemctl")
            .args(["--user", "disable", "--now"])
            .arg(format!("{}.service", unit.name()))
            .status();
    }
    std::fs::remove_file(&path).map_err(|e| format!("removing {}: {e}", path.display()))?;
    if !cfg!(target_os = "macos") {
        let _ = Command::new("systemctl")
            .args(["--user", "daemon-reload"])
            .status();
    }
    println!("removed {}", path.display());
    Ok(())
}

/// The server runs through the user's login shell, so it has the PATH and
/// variables of a login, not of whatever ran the service manager.
fn login_command(exe: &Path) -> String {
    format!(r#"exec "{}" serve"#, exe.display())
}

fn systemd(exe: &Path, shell: &str) -> (String, String) {
    let text = format!(
        "[Unit]\n\
         Description=botd-mem memory server\n\
         \n\
         [Service]\n\
         ExecStart={shell} -l -c '{}'\n\
         Restart=on-failure\n\
         RestartSec=2\n\
         # 4: another one already runs, as one started by hand. Not a\n\
         # failure to restart from.\n\
         SuccessExitStatus=4\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        login_command(exe)
    );
    let start = "systemctl --user daemon-reload && systemctl --user enable --now botd-mem.service"
        .to_owned();
    (text, start)
}

fn launchd(path: &Path, exe: &Path, shell: &str) -> (String, String) {
    let escape = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let text = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
        <string>-l</string>
        <string>-c</string>
        <string>{}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
</dict>
</plist>
"#,
        Unit::BotdMem.label(),
        escape(shell),
        escape(&login_command(exe)),
    );
    let start = format!("launchctl bootstrap gui/$(id -u) {}", path.display());
    (text, start)
}
