//! Statement passwords, kept in the macOS login keychain under the service `newo`.
//!
//! Goes through Apple's `security` tool rather than the keychain API: an item the API saves is
//! tied to the binary that saved it, so the CLI, the desktop app and every rebuild would each ask
//! for access. The password reaches `security` on stdin, never on a command line.

use std::io::Write;
use std::process::{Command, Stdio};

const SERVICE: &str = "newo";
const SECURITY: &str = "/usr/bin/security";

/// The password saved under `account`, if there is one.
pub(crate) fn find(account: &str) -> Option<String> {
    let out = Command::new(SECURITY)
        .args(["find-generic-password", "-s", SERVICE, "-a", account, "-w"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let password = String::from_utf8(out.stdout).ok()?;
    let password = password.strip_suffix('\n').unwrap_or(&password);
    (out.status.success() && !password.is_empty()).then(|| password.to_owned())
}

/// Saves `password` under `account`, replacing what was there. `label` is what Keychain Access shows.
pub(crate) fn save(account: &str, label: &str, password: &str) -> Result<(), String> {
    if password.contains('\n') {
        return Err("a password with a line break can't be kept in the keychain".into());
    }
    let mut cmd = Command::new(SECURITY);
    // `-w` last and bare: `security` asks for the password, twice, on stdin.
    cmd.args(["add-generic-password", "-U", "-s", SERVICE, "-a", account, "-l", label, "-w"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    detach_from_terminal(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("couldn't run {SECURITY}: {e}"))?;
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let written = stdin.write_all(format!("{password}\n{password}\n").as_bytes());
    drop(stdin);
    let status = child.wait().map_err(|e| e.to_string())?;
    written.map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("the keychain refused it ({status})")) }
}

/// With a terminal, `security` reads the password from it instead of stdin and would wait for
/// someone to type. In its own session it has no terminal, so it reads stdin.
fn detach_from_terminal(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: setsid is async-signal-safe, and nothing else runs between fork and exec.
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
}
