use std::error::Error;
use std::ffi::{OsStr, OsString};
use std::fs;
#[cfg(feature = "icons")]
use std::io;
use std::path::Path;
use std::process::ExitCode;

#[cfg(feature = "icons")]
use image::ExtendedColorType;
#[cfg(feature = "icons")]
use image::codecs::ico::{IcoEncoder, IcoFrame};

#[cfg(feature = "icons")]
const ICNS_TYPES: &[(&[u8; 4], u32)] = &[
    (b"icp4", 16),
    (b"icp5", 32),
    (b"icp6", 64),
    (b"ic07", 128),
    (b"ic08", 256),
    (b"ic09", 512),
    (b"ic10", 1024),
    (b"ic11", 32),
    (b"ic12", 64),
    (b"ic13", 256),
    (b"ic14", 512),
];

#[cfg(feature = "icons")]
const ICO_SIZES: &[u32] = &[16, 32, 48, 64, 128, 256];

#[cfg(feature = "icons")]
const MACOS_ICON_SCALE: f32 = 0.824;

#[cfg(feature = "icons")]
const WINDOWS_ICON_RIM: &str = " stroke=\"url(#gRim)\" stroke-width=\"20\"";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[OsString]) -> Result<(), Box<dyn Error>> {
    match args {
        #[cfg(feature = "icons")]
        [command] if command.as_os_str() == OsStr::new("icons") => generate_icons(),
        [command] if command.as_os_str() == OsStr::new("desktop") => {
            print!("{}", reveal_metadata::desktop_entry());
            Ok(())
        }
        [command, version] if command.as_os_str() == OsStr::new("info-plist") => {
            print!("{}", reveal_metadata::info_plist(text(version, "version")?));
            Ok(())
        }
        [command, version, date] if command.as_os_str() == OsStr::new("metainfo") => {
            print!("{}", reveal_metadata::metainfo(text(version, "version")?, text(date, "date")?));
            Ok(())
        }
        [command, version, date] if command.as_os_str() == OsStr::new("write") => {
            write_assets(text(version, "version")?, text(date, "date")?)
        }
        [command, path] if command.as_os_str() == OsStr::new("windows-associations") => {
            write_windows_associations(Path::new(text(path, "path")?))
        }
        _ => Err(
            "usage: cargo xtask icons | desktop | info-plist <version> | metainfo <version> <date> | write <version> <date> | windows-associations <path>".into(),
        ),
    }
}

fn text<'a>(value: &'a OsStr, name: &str) -> Result<&'a str, Box<dyn Error>> {
    value.to_str().ok_or_else(|| format!("{name} is not valid UTF-8").into())
}

fn write_assets(version: &str, date: &str) -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().ok_or("workspace root not found")?;
    fs::write(root.join("flatpak/io.github.knst0.reveal.desktop"), reveal_metadata::desktop_entry())?;
    fs::write(root.join("flatpak/io.github.knst0.reveal.metainfo.xml"), reveal_metadata::metainfo(version, date))?;
    Ok(())
}

fn write_windows_associations(path: &Path) -> Result<(), Box<dyn Error>> {
    let mut out = String::new();
    let app_name = reveal_metadata::APP_NAME;
    let app_description = reveal_metadata::APP_DESCRIPTION;
    let exe = "\"{app}\\reveal.exe\"";
    let open_command = format!("{exe} \"%1\"");
    let icon = format!("{exe},0");

    registry_entry(&mut out, r"Software\Reveal\Capabilities", "ApplicationName", app_name, "uninsdeletekey");
    registry_entry(&mut out, r"Software\Reveal\Capabilities", "ApplicationDescription", app_description, "");
    registry_entry(&mut out, r"Software\RegisteredApplications", app_name, r"Software\Reveal\Capabilities", "uninsdeletevalue");

    for format in reveal_metadata::FORMATS {
        let prog_id = format!("Reveal.{}", format.extension);
        let extension = format!(".{}", format.extension);
        registry_entry(&mut out, &format!(r"Software\Classes\{prog_id}"), "", format.description, "uninsdeletekey");
        registry_entry(&mut out, &format!(r"Software\Classes\{prog_id}\DefaultIcon"), "", &icon, "");
        registry_entry(&mut out, &format!(r"Software\Classes\{prog_id}\shell\open\command"), "", &open_command, "");
        registry_entry(&mut out, &format!(r"Software\Classes\{extension}"), "Content Type", format.mime, "uninsdeletevalue");
        registry_entry(
            &mut out,
            &format!(r"Software\Classes\{extension}\OpenWithProgids"),
            &prog_id,
            "",
            "uninsdeletevalue uninsdeletekeyifempty",
        );
        registry_entry(&mut out, r"Software\Reveal\Capabilities\FileAssociations", &extension, &prog_id, "");
        registry_entry(
            &mut out,
            r"Software\Classes\Applications\reveal.exe\SupportedTypes",
            &extension,
            "",
            "uninsdeletevalue uninsdeletekeyifempty",
        );
    }

    registry_entry(&mut out, r"Software\Classes\Applications\reveal.exe", "FriendlyAppName", app_name, "uninsdeletevalue");
    fs::write(path, out)?;
    Ok(())
}

fn registry_entry(out: &mut String, subkey: &str, value_name: &str, value_data: &str, flags: &str) {
    out.push_str(&format!(
        "Root: HKA; Subkey: {}; \\\n  ValueType: string; ValueName: {}; ValueData: {};",
        quoted(subkey),
        quoted(value_name),
        quoted(value_data),
    ));
    if flags.is_empty() {
        out.push_str(" Tasks: associate\n");
    } else {
        out.push_str(&format!(" Flags: {flags}; Tasks: associate\n"));
    }
}

fn quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

#[cfg(feature = "icons")]
fn generate_icons() -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().ok_or("xtask has no workspace root")?;
    let assets = root.join("assets/icons/app");
    let svg = fs::read_to_string(assets.join("reveal.svg"))?;
    let mac_tree = parse_icon(&svg)?;
    let windows_tree = parse_icon(&svg.replace(WINDOWS_ICON_RIM, ""))?;
    write_icns(&mac_tree, &assets.join("reveal.icns"))?;
    write_ico(&windows_tree, &assets.join("reveal.ico"))?;
    fs::write(assets.join("reveal.png"), render_png(&mac_tree, 512, MACOS_ICON_SCALE)?)?;
    Ok(())
}

#[cfg(feature = "icons")]
fn parse_icon(svg: &str) -> Result<usvg::Tree, Box<dyn Error>> {
    usvg::Tree::from_data(svg.as_bytes(), &usvg::Options::default(), &usvg::Resolvers::default())
        .map_err(|error| io::Error::other(error.to_string()).into())
}

#[cfg(feature = "icons")]
fn render_png(tree: &usvg::Tree, size: u32, scale: f32) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).ok_or_else(|| io::Error::other("invalid icon size"))?;
    let render_scale = size as f32 / tree.size().width() * scale;
    let offset = (size as f32 - tree.size().width() * render_scale) / 2.0;
    resvg::render(tree, usvg::Transform::from_row(render_scale, 0.0, 0.0, render_scale, offset, offset), &mut pixmap.as_mut());
    pixmap.encode_png().map_err(|error| io::Error::other(error.to_string()).into())
}

#[cfg(feature = "icons")]
fn write_icns(tree: &usvg::Tree, path: &Path) -> Result<(), Box<dyn Error>> {
    let mut body = Vec::new();
    for (kind, size) in ICNS_TYPES {
        let png = render_png(tree, *size, MACOS_ICON_SCALE)?;
        body.extend_from_slice(*kind);
        let length = u32::try_from(png.len() + 8).map_err(|error| io::Error::other(error.to_string()))?;
        body.extend_from_slice(&length.to_be_bytes());
        body.extend_from_slice(&png);
    }
    let mut icns = Vec::new();
    icns.extend_from_slice(b"icns");
    let length = u32::try_from(body.len() + 8).map_err(|error| io::Error::other(error.to_string()))?;
    icns.extend_from_slice(&length.to_be_bytes());
    icns.extend_from_slice(&body);
    fs::write(path, icns)?;
    Ok(())
}

#[cfg(feature = "icons")]
fn write_ico(tree: &usvg::Tree, path: &Path) -> Result<(), Box<dyn Error>> {
    let frames = ICO_SIZES
        .iter()
        .map(|size| {
            let png = render_png(tree, *size, 1.0)?;
            IcoFrame::with_encoded(png, *size, *size, ExtendedColorType::Rgba8).map_err(|error| io::Error::other(error.to_string()).into())
        })
        .collect::<Result<Vec<_>, Box<dyn Error>>>()?;
    let mut ico = Vec::new();
    IcoEncoder::new(&mut ico).encode_images(&frames).map_err(|error| io::Error::other(error.to_string()))?;
    fs::write(path, ico)?;
    Ok(())
}
