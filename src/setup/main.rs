//! "Lumen Presenter Setup.exe" — installs the app for the current user.
//!
//! Built by `make-installer.ps1`, which first builds the app and then sets
//! `LUMEN_PAYLOAD` to its path so the finished program is carried inside
//! this one file.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[path = "../install.rs"]
mod install;

#[cfg(windows)]
static PROGRAM: &[u8] = include_bytes!(env!("LUMEN_PAYLOAD"));

#[cfg(windows)]
fn main() {
    use install::APP_NAME;
    use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
    let version = env!("CARGO_PKG_VERSION");
    let title = format!("{APP_NAME} {version} Setup");
    let dir = install::install_dir();
    let go = MessageDialog::new()
        .set_title(&title)
        .set_description(&format!(
            "Install {APP_NAME} on this computer?\n\nIt will be placed in:\n{}\n\nShortcuts are added to the Start menu and the desktop. No administrator rights are needed.",
            dir.display()
        ))
        .set_level(MessageLevel::Info)
        .set_buttons(MessageButtons::OkCancel)
        .show();
    if go != MessageDialogResult::Ok {
        return;
    }
    match install::install(PROGRAM, version, true) {
        Ok(exe) => {
            let start = MessageDialog::new()
                .set_title(&title)
                .set_description(&format!(
                    "{APP_NAME} is installed.\n\nTo remove it later, use Windows Settings › Apps › Installed apps.\n\nStart {APP_NAME} now?"
                ))
                .set_level(MessageLevel::Info)
                .set_buttons(MessageButtons::YesNo)
                .show();
            if start == MessageDialogResult::Yes {
                let _ = std::process::Command::new(&exe).current_dir(exe.parent().unwrap_or(&dir)).spawn();
            }
        }
        Err(e) => {
            MessageDialog::new().set_title(&title).set_description(&format!("Setup could not finish:\n\n{e}")).set_level(MessageLevel::Error).set_buttons(MessageButtons::Ok).show();
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This setup program is for Windows. On other systems, build the app with `cargo build --release`.");
}
