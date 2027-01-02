//! The program's own window: the interface in the web view that comes with the
//! system (WebView2 on Windows, WebKit on macOS) instead of a browser tab.
//! Closing the window ends the program.

use crate::open_outside;
use std::path::Path;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::{Icon, WindowBuilder};
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

const ICON_SIZE: u32 = 64;

/// Show `url` in a window and run until it is closed. Returns only when the
/// window could not be made. The web view keeps its data (language choice,
/// last used folder) in the data folder, not next to the program.
pub fn run(url: &str, home: &Path) -> Result<(), String> {
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Workbench")
        .with_inner_size(LogicalSize::new(1440.0, 900.0))
        .with_min_inner_size(LogicalSize::new(900.0, 600.0))
        .with_window_icon(Icon::from_rgba(icon(), ICON_SIZE, ICON_SIZE).ok())
        .build(&event_loop)
        .map_err(|e| e.to_string())?;

    let origin = url.split('?').next().unwrap_or(url).to_string();
    let mut context = WebContext::new(Some(home.join("webview")));
    let _webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(url)
        .with_navigation_handler(move |target| stays_inside(&origin, &target))
        .with_new_window_req_handler(|target, _| {
            open_outside(&target);
            NewWindowResponse::Deny
        })
        .build(&window)
        .map_err(|e| e.to_string())?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            *control_flow = ControlFlow::Exit;
        }
    })
}

/// The window only ever shows Workbench itself; any other address (a link to
/// Azure DevOps, say) opens in the browser.
fn stays_inside(origin: &str, target: &str) -> bool {
    let inside = is_inside(origin, target);
    if !inside {
        open_outside(target);
    }
    inside
}

/// `origin` is our own address up to and including the slash after the port.
fn is_inside(origin: &str, target: &str) -> bool {
    target.starts_with(origin)
}

/// The window and taskbar icon, drawn here so the program stays a single file.
/// The same picture as `assets/workbench.svg`: a white speech bubble with two
/// lines of text over an amber bench, on a blue square. RGBA, `ICON_SIZE` pixels square.
fn icon() -> Vec<u8> {
    let mut pixels = Vec::with_capacity((ICON_SIZE * ICON_SIZE * 4) as usize);
    for y in 0..ICON_SIZE as i32 {
        for x in 0..ICON_SIZE as i32 {
            pixels.extend_from_slice(&icon_pixel(x, y));
        }
    }
    pixels
}

fn icon_pixel(x: i32, y: i32) -> [u8; 4] {
    const BLUE: [u8; 4] = [42, 82, 200, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    const AMBER: [u8; 4] = [240, 176, 74, 255];
    let within =
        |left: i32, top: i32, right: i32, bottom: i32| (left..right).contains(&x) && (top..bottom).contains(&y);
    let text = within(20, 16, 44, 20) || within(20, 24, 36, 28);
    let tail = within(20, 36, 28, 44) && (x - 20) + (y - 36) < 8;
    if within(8, 48, 56, 56) {
        AMBER
    } else if text {
        BLUE
    } else if within(12, 8, 52, 36) || tail {
        WHITE
    } else {
        BLUE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_pages_stay_in_the_window() {
        let origin = "http://127.0.0.1:4317/";
        assert!(is_inside(origin, "http://127.0.0.1:4317/?token=abc"));
        assert!(is_inside(origin, "http://127.0.0.1:4317/ui/app.js"));
        assert!(!is_inside(origin, "https://dev.azure.com/example/_workitems/edit/1"));
        assert!(!is_inside(origin, "http://127.0.0.1:43170/"));
    }

    #[test]
    fn the_icon_is_a_bubble_over_a_bench() {
        let pixels = icon();
        assert_eq!(pixels.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
        assert_eq!(icon_pixel(0, 0), [42, 82, 200, 255]);
        assert_eq!(icon_pixel(14, 10), [255, 255, 255, 255]);
        assert_eq!(icon_pixel(22, 17), [42, 82, 200, 255]);
        assert_eq!(icon_pixel(21, 40), [255, 255, 255, 255]);
        assert_eq!(icon_pixel(27, 43), [42, 82, 200, 255]);
        assert_eq!(icon_pixel(32, 52), [240, 176, 74, 255]);
    }
}
