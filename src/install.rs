//! Installing on / removing from a Windows computer (per user, no admin rights):
//! the program goes to `%LOCALAPPDATA%\Programs\Lumen Presenter`, with Start menu
//! and desktop shortcuts and an entry in Windows' "Installed apps" list.
//!
//! Shared by the setup program (`src/setup/main.rs`) and the app's
//! `--uninstall` option. Only uses the standard library and `rfd`.

#![allow(dead_code)]

use std::path::PathBuf;
use std::process::Command;

pub const APP_NAME: &str = "Lumen Presenter";
pub const EXE_NAME: &str = "Lumen Presenter.exe";
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\LumenPresenter";

fn env_dir(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).map(PathBuf::from)
}

/// Where the program is installed.
pub fn install_dir() -> PathBuf {
    env_dir("LOCALAPPDATA").unwrap_or_else(std::env::temp_dir).join("Programs").join(APP_NAME)
}

fn start_menu_link() -> Option<PathBuf> {
    Some(env_dir("APPDATA")?.join(r"Microsoft\Windows\Start Menu\Programs").join(format!("{APP_NAME}.lnk")))
}

fn desktop_link() -> Option<PathBuf> {
    Some(env_dir("USERPROFILE")?.join("Desktop").join(format!("{APP_NAME}.lnk")))
}

/// Run a helper program without flashing a console window.
fn quiet(cmd: &mut Command) -> std::io::Result<std::process::ExitStatus> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.status()
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn make_link(link: &PathBuf, target: &PathBuf) -> bool {
    let dir = target.parent().map(|p| p.display().to_string()).unwrap_or_default();
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut({});$s.TargetPath={};$s.WorkingDirectory={};$s.IconLocation={};$s.Description='Live presentation software';$s.Save()",
        ps_quote(&link.display().to_string()),
        ps_quote(&target.display().to_string()),
        ps_quote(&dir),
        ps_quote(&format!("{},0", target.display())),
    );
    quiet(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])).is_ok_and(|s| s.success())
}

fn reg_set(name: &str, kind: &str, value: &str) {
    let _ = quiet(Command::new("reg").args(["add", UNINSTALL_KEY, "/v", name, "/t", kind, "/d", value, "/f"]));
}

/// Copy the program in, add shortcuts and the "Installed apps" entry.
/// Returns the installed program's path.
pub fn install(program: &[u8], version: &str, desktop: bool) -> Result<PathBuf, String> {
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let exe = dir.join(EXE_NAME);
    std::fs::write(&exe, program).map_err(|e| {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            format!("{APP_NAME} is open. Close it and run the setup again.")
        } else {
            format!("Could not write {}: {e}", exe.display())
        }
    })?;
    if let Some(l) = start_menu_link() {
        make_link(&l, &exe);
    }
    if desktop {
        if let Some(l) = desktop_link() {
            make_link(&l, &exe);
        }
    }
    reg_set("DisplayName", "REG_SZ", APP_NAME);
    reg_set("DisplayVersion", "REG_SZ", version);
    reg_set("Publisher", "REG_SZ", APP_NAME);
    reg_set("DisplayIcon", "REG_SZ", &exe.display().to_string());
    reg_set("InstallLocation", "REG_SZ", &dir.display().to_string());
    reg_set("UninstallString", "REG_SZ", &format!("\"{}\" --uninstall", exe.display()));
    reg_set("NoModify", "REG_DWORD", "1");
    reg_set("NoRepair", "REG_DWORD", "1");
    reg_set("EstimatedSize", "REG_DWORD", &(program.len() / 1024).to_string());
    Ok(exe)
}

/// `Lumen Presenter.exe --uninstall` (started from Windows' "Installed apps").
pub fn uninstall(data_dir: Option<PathBuf>) {
    use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
    let sure = MessageDialog::new()
        .set_title(&format!("Uninstall {APP_NAME}"))
        .set_description(&format!("Remove {APP_NAME} from this computer?"))
        .set_level(MessageLevel::Info)
        .set_buttons(MessageButtons::YesNo)
        .show();
    if sure != MessageDialogResult::Yes {
        return;
    }
    let mut remove_data = false;
    if let Some(d) = data_dir.as_ref().filter(|d| d.exists()) {
        let answer = MessageDialog::new()
            .set_title(&format!("Uninstall {APP_NAME}"))
            .set_description(&format!(
                "Also delete your library (songs, playlists, Bibles and settings)?\n\nChoose No to keep it in {} for a later install.",
                d.display()
            ))
            .set_level(MessageLevel::Warning)
            .set_buttons(MessageButtons::YesNo)
            .show();
        remove_data = answer == MessageDialogResult::Yes;
    }
    for l in [start_menu_link(), desktop_link()].into_iter().flatten() {
        let _ = std::fs::remove_file(l);
    }
    let _ = quiet(Command::new("reg").args(["delete", UNINSTALL_KEY, "/f"]));
    let mut targets = vec![install_dir()];
    if remove_data {
        targets.extend(data_dir);
    }
    // The running program cannot delete itself: a helper waits until it has exited.
    let dirs = targets.iter().map(|d| format!("rmdir /s /q \"{}\"", d.display())).collect::<Vec<_>>().join(" & ");
    let mut cmd = Command::new("cmd");
    cmd.args(["/c", &format!("ping 127.0.0.1 -n 3 > nul & {dirs}")]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000 | 0x0000_0008); // no window, detached
    }
    let _ = cmd.spawn();
    MessageDialog::new().set_title(&format!("Uninstall {APP_NAME}")).set_description(&format!("{APP_NAME} has been removed.")).set_buttons(MessageButtons::Ok).show();
}
