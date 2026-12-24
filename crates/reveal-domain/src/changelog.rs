pub struct ChangeSection {
    pub title: &'static str,
    pub items: &'static [&'static str],
}

pub struct Release {
    pub version: &'static str,
    pub date: &'static str,
    pub sections: &'static [ChangeSection],
}

const fn section(title: &'static str, items: &'static [&'static str]) -> ChangeSection {
    ChangeSection { title, items }
}

pub const RELEASES: &[Release] = &[
    Release {
        version: "0.7.0",
        date: "2026-12-23",
        sections: &[
            section(
                "Added",
                &[
                    "Rewritten on GPUI with a domain-driven image pipeline, roomier spacing and rounder corners.",
                    "Bento image browser with a masonry overview of every image in the folder, animated zoom transitions, skeleton cards and keyboard navigation.",
                    "Magnifying glass that adapts to the current zoom, and a color picker with recent color swatches.",
                    "Compare view with tiles, slider, flip and alignment controls.",
                    "Configurable context menu components with drag reordering in Settings.",
                    "In-app changelog and direct update flow without leaving Reveal.",
                    "Native file association setup for Windows, macOS and Linux.",
                ],
            ),
            section(
                "Changed",
                &[
                    "Image decoding and resizing are powered by Ukiyo.",
                    "Settings moved into a dedicated window with keyboard, menu, changelog and about tabs.",
                    "Context menu and toolbar controls are square and scale with the interface.",
                ],
            ),
            section(
                "Fixed",
                &[
                    "Image decoding and display preparation run off the UI thread with bounded worker pools.",
                    "Cached images stay visible while resizing and stale results are discarded.",
                    "Single-image folders wrap correctly and broken files no longer clear the viewer.",
                    "Thumbnail preparation no longer blocks the render loop.",
                    "Opening files, scanning folders and setting file associations run in the background.",
                ],
            ),
        ],
    },
    Release {
        version: "0.6.0",
        date: "2026-11-11",
        sections: &[
            section(
                "Added",
                &[
                    "Compare view with two independent panes, side-by-side tiles or a movable slider.",
                    "Read interface colors from palette.json and reload them live.",
                    "Top bar setting with automatic hiding under tiling window managers.",
                ],
            ),
            section(
                "Fixed",
                &[
                    "Right-click menus stay inside the window.",
                    "Zooming keeps the point under the cursor fixed, including near image edges.",
                ],
            ),
        ],
    },
    Release {
        version: "0.5.0",
        date: "2026-10-16",
        sections: &[
            section(
                "Added",
                &[
                    "About tab with project, license and location information.",
                    "Custom window header with integrated toolbar on every platform.",
                    "Live reload when the opened image changes on disk.",
                    "Settings in their own window and an interface scale setting.",
                    "Icon-only toolbar and status bar with zoom controls next to the zoom percentage.",
                ],
            ),
            section(
                "Fixed",
                &[
                    "Release previous image textures to prevent memory growth.",
                    "Reduce cache bookkeeping overhead and per-file allocations.",
                    "Stabilize panning and cursor-anchored zooming.",
                    "Defer full-resolution nearest-neighbor buffers until magnification.",
                    "Fix webtoon strips exceeding GPU texture limits.",
                ],
            ),
        ],
    },
    Release { version: "0.4.2", date: "2026-09-07", sections: &[section("Fixed", &["Fix interface text rendering on macOS."])] },
    Release {
        version: "0.4.1",
        date: "2026-09-07",
        sections: &[section(
            "Fixed",
            &[
                "Fix AVIF decoding, rotation and concurrency issues.",
                "Register every decodable format and support Flatpak host associations.",
                "Open images handed over by the desktop environment.",
                "Improve SVG text and font handling on macOS.",
                "Harden release verification and packaging.",
                "Fix image scaling, clipboard, presentation and Windows installer defects.",
            ],
        )],
    },
    Release {
        version: "0.4.0",
        date: "2026-09-07",
        sections: &[section("Added", &["Native installers and packages: Windows setup, macOS app and DMG, Homebrew cask and Flatpak."])],
    },
    Release {
        version: "0.3.2",
        date: "2026-09-07",
        sections: &[section("Fixed", &["Magnify from original pixels instead of the downscaled display copy."])],
    },
    Release { version: "0.3.1", date: "2026-09-06", sections: &[section("Fixed", &["Update the GPUI dependency and migrated APIs."])] },
    Release {
        version: "0.3.0",
        date: "2026-09-05",
        sections: &[
            section("Added", &["AVIF still, animation and grid decoding.", "Open Image, Open Folder and Paste Image actions."]),
            section(
                "Fixed",
                &[
                    "Limit animation memory and turn corrupt decoder panics into status errors.",
                    "Decode images in worker threads and cancel stale requests.",
                    "Prepare displays at the screen's physical resolution and keep zoom anchored.",
                    "Restore window geometry and support start fullscreen.",
                    "Improve SVG rendering and font resolution.",
                    "Make wheel zoom exponential and report true image size.",
                ],
            ),
        ],
    },
    Release {
        version: "0.2.1",
        date: "2026-09-04",
        sections: &[section(
            "Fixed",
            &["Fix update checks and automatic installation.", "Show the application name as Reveal on Windows."],
        )],
    },
    Release {
        version: "0.2.0",
        date: "2026-09-04",
        sections: &[
            section("Added", &["Set defaults button to register Reveal for every supported image format."]),
            section("Fixed", &["Release the left-button drag state when the pointer leaves the window."]),
        ],
    },
    Release { version: "0.1.0", date: "2026-09-04", sections: &[section("Added", &["Initial release of Reveal, a fast image viewer."])] },
];
