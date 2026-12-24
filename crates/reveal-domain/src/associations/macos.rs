use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use objc2_core_foundation::CFString;
use objc2_core_services::LSRolesMask;
use objc2_foundation::NSString;
use objc2_uniform_type_identifiers::UTType;

use super::{ActionNeeded, Error, Outcome};
use crate::formats::{FORMATS, info_plist};

const FALLBACK_BUNDLE_ID: &str = crate::formats::APP_ID;
const BUNDLE_NAME: &str = "Reveal.app";

fn bundle_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let macos_dir = exe.parent()?;
    if macos_dir.file_name()? != "MacOS" {
        return None;
    }
    let contents = macos_dir.parent()?;
    if contents.file_name()? != "Contents" {
        return None;
    }
    let app = contents.parent()?;
    (app.extension()? == "app").then(|| app.to_path_buf())
}

fn prepare_bundle(app: &Path, exe: &Path) -> std::io::Result<()> {
    let contents = app.join("Contents");
    let macos = contents.join("MacOS");
    let resources = contents.join("Resources");
    std::fs::create_dir_all(&macos)?;
    std::fs::create_dir_all(&resources)?;
    let link = macos.join("reveal");
    if std::fs::symlink_metadata(&link).is_err() {
        std::os::unix::fs::symlink(exe, &link)?;
    }
    let plist = contents.join("Info.plist");
    let text = info_plist(env!("CARGO_PKG_VERSION"));
    if std::fs::read_to_string(&plist).ok().as_deref() != Some(text.as_str()) {
        std::fs::write(&plist, text)?;
    }
    Ok(())
}

fn app_bundle() -> Option<PathBuf> {
    if let Some(app) = bundle_root() {
        return Some(app);
    }
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?.join(BUNDLE_NAME);
    prepare_bundle(&app, &exe).ok()?;
    Some(app)
}

fn lsregister(app: &Path) -> Result<(), Error> {
    const TOOL: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
    let output = Command::new(TOOL).args(["-f", "-R", "-trusted"]).arg(app).output().map_err(Error::Io)?;
    if !output.status.success() {
        return Err(Error::Failed(String::from_utf8_lossy(&output.stderr).trim().to_owned()));
    }
    Ok(())
}

fn bundle_id(app: &Path) -> String {
    let plist = app.join("Contents/Info.plist");
    Command::new("plutil")
        .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
        .arg(&plist)
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| FALLBACK_BUNDLE_ID.to_owned())
}

fn open_settings() -> bool {
    Command::new("open")
        .arg("x-apple.systempreferences:com.apple.Desktop-System-Settings.extension")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[expect(deprecated, unsafe_code, reason = "LaunchServices FFI boundary for the synchronous handler setter")]
fn set_handler(content_type: &CFString, handler: &CFString) -> bool {
    // SAFETY: both CFStrings are live for the call and LaunchServices only reads them.
    (unsafe { objc2_core_services::LSSetDefaultRoleHandlerForContentType(content_type, LSRolesMask::All, handler) }) == 0
}

#[expect(deprecated, unsafe_code, reason = "LaunchServices FFI boundary for the synchronous handler query")]
fn is_current_handler(content_type: &CFString, bundle_id: &str) -> bool {
    // SAFETY: the CFString is live for the call and the returned handler is retained.
    let current = unsafe { objc2_core_services::LSCopyDefaultRoleHandlerForContentType(content_type, LSRolesMask::All) };
    current.is_some_and(|handler| handler.to_string() == bundle_id)
}

fn content_types() -> BTreeMap<String, usize> {
    let mut types = BTreeMap::new();
    for format in FORMATS {
        let Some(content_type) = UTType::typeWithFilenameExtension(&NSString::from_str(format.extension)) else {
            continue;
        };
        *types.entry(content_type.identifier().to_string()).or_insert(0) += 1;
    }
    types
}

fn set_defaults(bundle_id: &str) -> usize {
    let handler = CFString::from_str(bundle_id);
    let mut registered = 0;
    for (identifier, formats) in content_types() {
        let content_type = CFString::from_str(&identifier);
        if is_current_handler(&content_type, bundle_id) || set_handler(&content_type, &handler) {
            registered += formats;
        }
    }
    registered
}

pub fn register() -> Result<Outcome, Error> {
    let Some(app) = app_bundle() else {
        let opened = open_settings();
        return Ok(Outcome { registered: 0, action: Some(ActionNeeded::MacBundle { opened }) });
    };
    if let Err(error) = lsregister(&app) {
        let opened = open_settings();
        return Ok(Outcome { registered: 0, action: Some(ActionNeeded::MacLaunchServices { error: error.to_string(), opened }) });
    }
    let registered = set_defaults(&bundle_id(&app));
    if registered == FORMATS.len() {
        return Ok(Outcome { registered, action: None });
    }
    let opened = open_settings();
    Ok(Outcome { registered, action: Some(ActionNeeded::MacDefaults { opened }) })
}
