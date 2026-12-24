use std::process::{Command, Stdio};

use super::{ActionNeeded, Error, Outcome};
use crate::formats::mime_list;

const DESKTOP_FILE: &str = "reveal.desktop";

fn applications_dir() -> Option<std::path::PathBuf> {
    let base = match std::env::var_os("XDG_DATA_HOME") {
        Some(dir) if !dir.is_empty() => std::path::PathBuf::from(dir),
        _ => std::path::PathBuf::from(std::env::var_os("HOME")?).join(".local/share"),
    };
    Some(base.join("applications"))
}

fn install_desktop_entry(mimes: &[&str]) -> Result<(), Error> {
    let dir = applications_dir().ok_or(Error::NoApplicationsDirectory)?;
    std::fs::create_dir_all(&dir)?;

    let exe = std::env::current_exe()?;
    let entry = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={}\n\
         Exec=\"{}\" %f\n\
         Icon=reveal\n\
         Terminal=false\n\
         Categories=Graphics;Viewer;\n\
         MimeType={};\n",
        crate::formats::APP_NAME,
        exe.display(),
        mimes.join(";"),
    );
    std::fs::write(dir.join(DESKTOP_FILE), entry)?;

    match Command::new("update-desktop-database").arg(&dir).status() {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(Error::Io(e)),
    }
    Ok(())
}

fn spawn_settings(flatpak: bool) -> bool {
    const COMMANDS: &[(&str, &[&str])] = &[
        ("gnome-control-center", &["default-apps"]),
        ("systemsettings", &["kcm_componentchooser"]),
        ("systemsettings5", &["kcm_componentchooser"]),
        ("cinnamon-settings", &["default"]),
        ("xfce4-mime-settings", &[]),
        ("lxqt-config-file-associations", &[]),
        ("mate-default-applications-properties", &[]),
    ];
    for (program, args) in COMMANDS {
        let mut command = if flatpak {
            let mut command = Command::new("flatpak-spawn");
            command.args(["--host", program]);
            command
        } else {
            Command::new(program)
        };
        let spawned = command.args(*args).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok();
        if spawned {
            return true;
        }
    }
    false
}

fn set_default(flatpak: bool, desktop: &str, mime: &str) -> Result<bool, Error> {
    if flatpak {
        let status = Command::new("flatpak-spawn")
            .args(["--host", "xdg-mime", "default", desktop, mime])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        return match status {
            Ok(status) => Ok(status.success()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(Error::Io(e)),
        };
    }
    let status = Command::new("xdg-mime").args(["default", desktop, mime]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    match status {
        Ok(status) if status.success() => return Ok(true),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(Error::Io(e)),
    }
    let status = Command::new("gio").args(["mime", mime, desktop]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    match status {
        Ok(status) => Ok(status.success()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(Error::Io(e)),
    }
}

fn register_flatpak(mimes: &[&str]) -> Result<Outcome, Error> {
    let mut registered = 0;
    for mime in mimes {
        if set_default(true, &format!("{}.desktop", crate::formats::APP_ID), mime)? {
            registered += 1;
        }
    }
    let failed = mimes.len() - registered;
    if failed == 0 {
        return Ok(Outcome { registered, action: None });
    }
    let action = if spawn_settings(true) { ActionNeeded::LinuxClaimOpened { failed } } else { ActionNeeded::LinuxClaimSet { failed } };
    Ok(Outcome { registered, action: Some(action) })
}

fn in_flatpak() -> bool {
    std::env::var_os("FLATPAK_ID").is_some() || std::path::Path::new("/.flatpak-info").exists()
}

pub fn register() -> Result<Outcome, Error> {
    let mimes = mime_list();
    if in_flatpak() {
        return register_flatpak(&mimes);
    }
    install_desktop_entry(&mimes)?;
    let mut registered = 0;
    for mime in &mimes {
        if set_default(false, DESKTOP_FILE, mime)? {
            registered += 1;
        }
    }
    let failed = mimes.len() - registered;
    if failed == 0 {
        return Ok(Outcome { registered, action: None });
    }
    let action = if spawn_settings(false) { ActionNeeded::LinuxClaimOpened { failed } } else { ActionNeeded::LinuxClaimManual { failed } };
    Ok(Outcome { registered, action: Some(action) })
}
