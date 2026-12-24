use std::fmt;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[derive(Debug)]
pub enum Error {
    Unsupported,
    NotBundled,
    NoApplicationsDirectory,
    Io(std::io::Error),
    Failed(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => write!(f, "setting defaults is not supported on this platform"),
            Self::NotBundled => write!(f, "Reveal.app is not in an Applications folder"),
            Self::NoApplicationsDirectory => write!(f, "could not locate the applications directory"),
            Self::Io(e) => write!(f, "{e}"),
            Self::Failed(message) => write!(f, "{message}"),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionNeeded {
    WindowsConfirm { opened: bool },
    MacBundle { opened: bool },
    MacLaunchServices { error: String, opened: bool },
    MacDefaults { opened: bool },
    LinuxClaimOpened { failed: usize },
    LinuxClaimSet { failed: usize },
    LinuxClaimManual { failed: usize },
}

#[derive(Debug)]
pub struct Outcome {
    pub registered: usize,
    pub action: Option<ActionNeeded>,
}

#[cfg(target_os = "windows")]
pub fn register() -> Result<Outcome, Error> {
    windows::register()
}

#[cfg(target_os = "macos")]
pub fn register() -> Result<Outcome, Error> {
    macos::register()
}

#[cfg(target_os = "linux")]
pub fn register() -> Result<Outcome, Error> {
    linux::register()
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub fn register() -> Result<Outcome, Error> {
    Err(Error::Unsupported)
}
