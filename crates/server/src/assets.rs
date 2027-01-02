//! The UI files, compiled into the binary so the app is a single file to copy.
//!
//! While working on the UI, set WORKBENCH_UI_DIR to the `ui` folder: files are
//! then read from disk on every request, so a browser reload shows the change.

use std::borrow::Cow;

struct Asset {
    path: &'static str,
    file: &'static str,
    content_type: &'static str,
    embedded: &'static str,
}

macro_rules! asset {
    ($path:literal, $file:literal, $content_type:expr) => {
        Asset {
            path: $path,
            file: $file,
            content_type: $content_type,
            embedded: include_str!(concat!("../../../ui/", $file)),
        }
    };
}

const JS: &str = "text/javascript; charset=utf-8";

// A new UI file must be listed here to be served.
const ASSETS: &[Asset] = &[
    asset!("/", "index.html", "text/html; charset=utf-8"),
    asset!("/ui/styles.css", "styles.css", "text/css; charset=utf-8"),
    asset!("/ui/icon.svg", "icon.svg", "image/svg+xml"),
    asset!("/ui/app.js", "app.js", JS),
    asset!("/ui/api.js", "api.js", JS),
    asset!("/ui/chatview.js", "chatview.js", JS),
    asset!("/ui/dom.js", "dom.js", JS),
    asset!("/ui/i18n.js", "i18n.js", JS),
    asset!("/ui/icons.js", "icons.js", JS),
    asset!("/ui/itemview.js", "itemview.js", JS),
    asset!("/ui/markdown.js", "markdown.js", JS),
    asset!("/ui/newchat.js", "newchat.js", JS),
    asset!("/ui/overlay.js", "overlay.js", JS),
    asset!("/ui/palette.js", "palette.js", JS),
    asset!("/ui/pickers.js", "pickers.js", JS),
    asset!("/ui/requests.js", "requests.js", JS),
    asset!("/ui/settings.js", "settings.js", JS),
    asset!("/ui/sidebar.js", "sidebar.js", JS),
    asset!("/ui/state.js", "state.js", JS),
    asset!("/ui/transcript.js", "transcript.js", JS),
];

/// The content type and body for a URL path, if it is one of the UI files.
pub fn find(path: &str) -> Option<(&'static str, Cow<'static, str>)> {
    let asset = ASSETS.iter().find(|a| a.path == path)?;
    let from_disk = std::env::var_os("WORKBENCH_UI_DIR")
        .and_then(|dir| std::fs::read_to_string(std::path::Path::new(&dir).join(asset.file)).ok());
    Some((asset.content_type, from_disk.map(Cow::Owned).unwrap_or(Cow::Borrowed(asset.embedded))))
}
