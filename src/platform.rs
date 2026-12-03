//! The few things that differ between Windows, macOS and Linux outside the overlay
//! window itself: paths, autostart, launching detached processes, screen names.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const EXE_NAME: &str = if cfg!(windows) { "crabwatch.exe" } else { "crabwatch" };

pub fn home() -> PathBuf {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// Run `cmd` through the platform shell (used to chain the user's own status line).
pub fn shell(cmd: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = Command::new("cmd");
        c.arg("/C").raw_arg(cmd).creation_flags(CREATE_NO_WINDOW);
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new("sh");
        c.arg("-c").arg(cmd);
        c
    }
}

/// Start `exe` so it outlives the agent / hook process that launched it.
pub fn spawn_detached(exe: &Path) {
    let mut c = Command::new(exe);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        // Leave the agent's job object if allowed.
        c.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB);
        if c.spawn().is_ok() {
            return;
        }
        c.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
        let _ = c.spawn();
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0); // own process group: not killed with the hook's group
        let _ = c.spawn();
    }
}

/// Names for the screen picker.
pub fn monitor_labels() -> Vec<String> {
    #[cfg(windows)]
    {
        crate::win::monitors().iter().enumerate().map(|(i, m)| m.label(i)).collect()
    }
    #[cfg(not(windows))]
    {
        vec!["Main screen".to_string()]
    }
}

/// Start (or stop starting) Crabwatch when the user logs in.
pub fn set_autostart(enable: bool, exe: &Path) {
    #[cfg(windows)]
    crate::win::set_autostart(enable, exe);

    #[cfg(target_os = "macos")]
    {
        let p = home().join("Library/LaunchAgents/com.crabwatch.overlay.plist");
        if enable {
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\"><dict>\n\
                 <key>Label</key><string>com.crabwatch.overlay</string>\n\
                 <key>ProgramArguments</key><array><string>{}</string></array>\n\
                 <key>RunAtLoad</key><true/>\n\
                 </dict></plist>\n",
                exe.display()
            );
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(&p, plist);
        } else {
            let _ = std::fs::remove_file(&p);
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config"));
        let p = base.join("autostart/crabwatch.desktop");
        if enable {
            let entry = format!(
                "[Desktop Entry]\nType=Application\nName=Crabwatch\nComment=AI coding agent status overlay\n\
                 Exec=\"{}\"\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n",
                exe.display()
            );
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(&p, entry);
        } else {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// Tell a running overlay to do something (`show`, `quit`).
pub fn send_cmd(cmd: &str) {
    if let Ok(s) = std::net::UdpSocket::bind("127.0.0.1:0") {
        let _ = s.send_to(format!("{{\"cmd\":\"{cmd}\"}}").as_bytes(), ("127.0.0.1", crate::config::UDP_PORT));
    }
}
