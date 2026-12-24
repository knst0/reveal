use std::path::PathBuf;
use std::process::{Command, Stdio};

use super::{ActionNeeded, Error, Outcome};
use crate::formats::FORMATS;

const APP_NAME: &str = crate::formats::APP_NAME;
const APP_DESCRIPTION: &str = crate::formats::APP_DESCRIPTION;
const PROG_PREFIX: &str = "Reveal";
const CAPABILITIES: &str = r"Software\Reveal\Capabilities";

fn reg_add(path: &str, name: Option<&str>, value: &str) -> Result<(), Error> {
    let mut command = Command::new("reg");
    command.args(["add", &format!(r"HKCU\{path}")]);
    match name {
        Some(name) => {
            command.args(["/v", name]);
        }
        None => {
            command.arg("/ve");
        }
    }
    command.args(["/t", "REG_SZ", "/d", value, "/f"]);
    let output = command.output().map_err(Error::Io)?;
    if output.status.success() { Ok(()) } else { Err(Error::Failed(String::from_utf8_lossy(&output.stderr).trim().to_owned())) }
}

fn exe() -> Result<PathBuf, Error> {
    std::env::current_exe().map_err(Error::Io)
}

fn open_settings() -> bool {
    Command::new("explorer.exe").arg("ms-settings:defaultapps").stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
}

pub fn register() -> Result<Outcome, Error> {
    let exe = exe()?.to_string_lossy().to_string();
    let open_command = format!("\"{exe}\" \"%1\"");
    let icon = format!("\"{exe}\",0");
    reg_add(CAPABILITIES, Some("ApplicationName"), APP_NAME)?;
    reg_add(CAPABILITIES, Some("ApplicationDescription"), APP_DESCRIPTION)?;
    let mut registered = 0;
    for format in FORMATS {
        let prog_id = format!("{PROG_PREFIX}.{}", format.extension);
        reg_add(&format!(r"Software\Classes\{prog_id}"), None, format.description)?;
        reg_add(&format!(r"Software\Classes\{prog_id}\DefaultIcon"), None, &icon)?;
        reg_add(&format!(r"Software\Classes\{prog_id}\shell\open\command"), None, &open_command)?;
        reg_add(&format!(r"Software\Classes\.{}", format.extension), Some("Content Type"), format.mime)?;
        reg_add(&format!(r"Software\Classes\.{}\OpenWithProgids", format.extension), Some(&prog_id), "")?;
        reg_add(&format!(r"{CAPABILITIES}\FileAssociations"), Some(&format!(".{}", format.extension)), &prog_id)?;
        reg_add(r"Software\Classes\Applications\reveal.exe\SupportedTypes", Some(&format!(".{}", format.extension)), "")?;
        registered += 1;
    }
    reg_add(r"Software\Classes\Applications\reveal.exe\shell\open\command", None, &open_command)?;
    reg_add(r"Software\Classes\Applications\reveal.exe", Some("FriendlyAppName"), APP_NAME)?;
    reg_add(r"Software\RegisteredApplications", Some(APP_NAME), CAPABILITIES)?;
    let opened = open_settings();
    Ok(Outcome { registered, action: Some(ActionNeeded::WindowsConfirm { opened }) })
}
