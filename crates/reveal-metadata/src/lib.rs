#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatInfo {
    pub extension: &'static str,
    pub mime: &'static str,
    pub description: &'static str,
}

pub const APP_NAME: &str = "Reveal";
pub const APP_DESCRIPTION: &str = "A fast image viewer";
pub const APP_ID: &str = "io.github.knst0.reveal";
pub const REPO_OWNER: &str = "knst0";
pub const REPO_NAME: &str = "reveal";
pub const REPO_URL: &str = "https://github.com/knst0/reveal";
pub const HOMEBREW_TAP: &str = "knst0/homebrew-reveal";

pub const FORMATS: &[FormatInfo] = &[
    FormatInfo { extension: "png", mime: "image/png", description: "PNG image" },
    FormatInfo { extension: "jpg", mime: "image/jpeg", description: "JPEG image" },
    FormatInfo { extension: "jpeg", mime: "image/jpeg", description: "JPEG image" },
    FormatInfo { extension: "gif", mime: "image/gif", description: "GIF image" },
    FormatInfo { extension: "webp", mime: "image/webp", description: "WebP image" },
    FormatInfo { extension: "bmp", mime: "image/bmp", description: "Bitmap image" },
    FormatInfo { extension: "tif", mime: "image/tiff", description: "TIFF image" },
    FormatInfo { extension: "tiff", mime: "image/tiff", description: "TIFF image" },
    FormatInfo { extension: "ico", mime: "image/x-icon", description: "Icon" },
    FormatInfo { extension: "tga", mime: "image/x-tga", description: "TGA image" },
    FormatInfo { extension: "pnm", mime: "image/x-portable-anymap", description: "PNM image" },
    FormatInfo { extension: "pbm", mime: "image/x-portable-bitmap", description: "PBM image" },
    FormatInfo { extension: "pgm", mime: "image/x-portable-graymap", description: "PGM image" },
    FormatInfo { extension: "ppm", mime: "image/x-portable-pixmap", description: "PPM image" },
    FormatInfo { extension: "pam", mime: "image/x-portable-arbitrarymap", description: "PAM image" },
    FormatInfo { extension: "ff", mime: "image/x-farbfeld", description: "farbfeld image" },
    FormatInfo { extension: "qoi", mime: "image/qoi", description: "QOI image" },
    FormatInfo { extension: "exr", mime: "image/x-exr", description: "OpenEXR image" },
    FormatInfo { extension: "hdr", mime: "image/vnd.radiance", description: "Radiance HDR" },
    FormatInfo { extension: "avif", mime: "image/avif", description: "AVIF image" },
    FormatInfo { extension: "avifs", mime: "image/avif-sequence", description: "AVIF sequence" },
    FormatInfo { extension: "svg", mime: "image/svg+xml", description: "SVG image" },
    FormatInfo { extension: "svgz", mime: "image/svg+xml-compressed", description: "SVG image" },
    FormatInfo { extension: "jxl", mime: "image/jxl", description: "JPEG XL image" },
    FormatInfo { extension: "psd", mime: "image/vnd.adobe.photoshop", description: "Photoshop document" },
    FormatInfo { extension: "psb", mime: "image/vnd.adobe.photoshop", description: "Photoshop large document" },
    FormatInfo { extension: "psdt", mime: "image/vnd.adobe.photoshop", description: "Photoshop template" },
    FormatInfo { extension: "cr2", mime: "image/x-canon-cr2", description: "Canon raw image" },
    FormatInfo { extension: "cr3", mime: "image/x-canon-cr3", description: "Canon raw image" },
    FormatInfo { extension: "crw", mime: "image/x-canon-crw", description: "Canon raw image" },
    FormatInfo { extension: "nef", mime: "image/x-nikon-nef", description: "Nikon raw image" },
    FormatInfo { extension: "nrw", mime: "image/x-nikon-nrw", description: "Nikon raw image" },
    FormatInfo { extension: "arw", mime: "image/x-sony-arw", description: "Sony raw image" },
    FormatInfo { extension: "srf", mime: "image/x-sony-srf", description: "Sony raw image" },
    FormatInfo { extension: "sr2", mime: "image/x-sony-sr2", description: "Sony raw image" },
    FormatInfo { extension: "orf", mime: "image/x-olympus-orf", description: "Olympus raw image" },
    FormatInfo { extension: "rw2", mime: "image/x-panasonic-rw2", description: "Panasonic raw image" },
    FormatInfo { extension: "raf", mime: "image/x-fuji-raf", description: "Fujifilm raw image" },
    FormatInfo { extension: "dng", mime: "image/x-adobe-dng", description: "Adobe DNG image" },
    FormatInfo { extension: "pef", mime: "image/x-pentax-pef", description: "Pentax raw image" },
    FormatInfo { extension: "erf", mime: "image/x-epson-erf", description: "Epson raw image" },
    FormatInfo { extension: "kdc", mime: "image/x-kodak-kdc", description: "Kodak raw image" },
    FormatInfo { extension: "dcr", mime: "image/x-kodak-dcr", description: "Kodak raw image" },
    FormatInfo { extension: "mrw", mime: "image/x-minolta-mrw", description: "Minolta raw image" },
    FormatInfo { extension: "3fr", mime: "image/x-hasselblad-3fr", description: "Hasselblad raw image" },
    FormatInfo { extension: "iiq", mime: "image/x-phaseone-iiq", description: "Phase One raw image" },
    FormatInfo { extension: "mos", mime: "image/x-leaf-mos", description: "Leaf raw image" },
    FormatInfo { extension: "srw", mime: "image/x-samsung-srw", description: "Samsung raw image" },
    FormatInfo { extension: "x3f", mime: "image/x-sigma-x3f", description: "Sigma raw image" },
];

pub fn mime_list() -> Vec<&'static str> {
    let mut mimes: Vec<&'static str> = FORMATS.iter().map(|f| f.mime).collect();
    mimes.sort_unstable();
    mimes.dedup();
    mimes
}

pub fn uti(mime: &str, extension: &str) -> String {
    match mime {
        "image/png" => "public.png".to_owned(),
        "image/jpeg" => "public.jpeg".to_owned(),
        "image/gif" => "com.compuserve.gif".to_owned(),
        "image/webp" => "org.webmproject.webp".to_owned(),
        "image/bmp" => "com.microsoft.bmp".to_owned(),
        "image/tiff" => "public.tiff".to_owned(),
        "image/x-icon" => "com.microsoft.ico".to_owned(),
        "image/x-tga" => "com.truevision.tga-image".to_owned(),
        "image/vnd.radiance" => "public.radiance".to_owned(),
        "image/avif" => "public.avif".to_owned(),
        "image/avif-sequence" => "public.avif".to_owned(),
        "image/svg+xml" => "public.svg-image".to_owned(),
        "image/jxl" => "public.jpeg-xl".to_owned(),
        "image/vnd.adobe.photoshop" => "com.adobe.photoshop-image".to_owned(),
        _ => format!("{APP_ID}.{extension}"),
    }
}

pub fn info_plist(version: &str) -> String {
    let mut doc_types = String::new();
    for format in FORMATS {
        doc_types.push_str(&format!(
            "\t\t<dict>\n\
             \t\t\t<key>CFBundleTypeName</key>\n\t\t\t<string>{}</string>\n\
             \t\t\t<key>CFBundleTypeRole</key>\n\t\t\t<string>Viewer</string>\n\
             \t\t\t<key>LSHandlerRank</key>\n\t\t\t<string>Alternate</string>\n\
             \t\t\t<key>CFBundleTypeExtensions</key>\n\t\t\t<array>\n\t\t\t\t<string>{}</string>\n\t\t\t</array>\n\
             \t\t\t<key>LSItemContentTypes</key>\n\t\t\t<array>\n\t\t\t\t<string>{}</string>\n\t\t\t</array>\n\
             \t\t\t<key>CFBundleTypeIconFile</key>\n\t\t\t<string>reveal.icns</string>\n\
             \t\t</dict>\n",
            format.description,
            format.extension,
            uti(format.mime, format.extension),
        ));
    }

    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>CFBundleName</key>\n\t<string>{APP_NAME}</string>\n\
         \t<key>CFBundleDisplayName</key>\n\t<string>{APP_NAME}</string>\n\
         \t<key>CFBundleIdentifier</key>\n\t<string>{APP_ID}</string>\n\
         \t<key>CFBundleExecutable</key>\n\t<string>reveal</string>\n\
         \t<key>CFBundleIconFile</key>\n\t<string>reveal.icns</string>\n\
         \t<key>CFBundlePackageType</key>\n\t<string>APPL</string>\n\
         \t<key>CFBundleShortVersionString</key>\n\t<string>{version}</string>\n\
         \t<key>CFBundleVersion</key>\n\t<string>{version}</string>\n\
         \t<key>LSMinimumSystemVersion</key>\n\t<string>11.0</string>\n\
         \t<key>NSHighResolutionCapable</key>\n\t<true/>\n\
         \t<key>CFBundleDocumentTypes</key>\n\t<array>\n{doc_types}\t</array>\n\
         </dict>\n</plist>\n"
    )
}

pub fn desktop_entry() -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={APP_NAME}\n\
         GenericName=Image Viewer\n\
         Comment={APP_DESCRIPTION}\n\
         Exec=reveal %f\n\
         Icon={APP_ID}\n\
         Terminal=false\n\
         Categories=Graphics;Viewer;2DGraphics;RasterGraphics;\n\
         MimeType={};\n",
        mime_list().join(";"),
    )
}

pub fn metainfo(version: &str, date: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <component type=\"desktop-application\">\n\
         \x20 <id>{APP_ID}</id>\n\
         \x20 <metadata_license>CC0-1.0</metadata_license>\n\
         \x20 <project_license>MIT</project_license>\n\
         \x20 <name>{APP_NAME}</name>\n\
         \x20 <summary>{APP_DESCRIPTION}</summary>\n\
         \x20 <description>\n\
         \x20   <p>\n\
         \x20     Reveal is a fast, keyboard-driven image viewer. It opens common raster\n\
         \x20     formats along with SVG, AVIF, JPEG XL and camera raw files, and is built\n\
         \x20     to stay responsive on large images and long directories.\n\
         \x20   </p>\n\
         \x20 </description>\n\
         \x20 <launchable type=\"desktop-id\">{APP_ID}.desktop</launchable>\n\
         \x20 <url type=\"homepage\">{REPO_URL}</url>\n\
         \x20 <url type=\"bugtracker\">{REPO_URL}/issues</url>\n\
         \x20 <developer id=\"{REPO_OWNER}\">\n\
         \x20   <name>{REPO_OWNER}</name>\n\
         \x20 </developer>\n\
         \x20 <content_rating type=\"oars-1.1\"/>\n\
         \x20 <releases>\n\
         \x20   <release version=\"{version}\" date=\"{date}\"/>\n\
         \x20 </releases>\n\
         </component>\n"
    )
}
