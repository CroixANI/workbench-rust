//! The program's own window: the interface in the web view that comes with the
//! system (WebView2 on Windows, WebKit on macOS) instead of a browser tab.
//! Closing the window ends the program.

use crate::open_browser;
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
            open_browser(&target);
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
        open_browser(target);
    }
    inside
}

/// `origin` is our own address up to and including the slash after the port.
fn is_inside(origin: &str, target: &str) -> bool {
    target.starts_with(origin)
}

/// The window and taskbar icon, drawn here so the program stays a single file:
/// a white workbench on a blue rounded square. RGBA, `ICON_SIZE` pixels square.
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
    const RADIUS: i32 = 14;
    let last = ICON_SIZE as i32 - 1;
    let corner_x = x.clamp(RADIUS, last - RADIUS);
    let corner_y = y.clamp(RADIUS, last - RADIUS);
    let outside = (x - corner_x).pow(2) + (y - corner_y).pow(2) > RADIUS * RADIUS;
    let top = (12..52).contains(&x) && (20..29).contains(&y);
    let legs = ((17..24).contains(&x) || (40..47).contains(&x)) && (29..48).contains(&y);
    if outside {
        [0, 0, 0, 0]
    } else if top || legs {
        [255, 255, 255, 255]
    } else {
        [47, 95, 208, 255]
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
    fn the_icon_is_square_with_transparent_corners() {
        let pixels = icon();
        assert_eq!(pixels.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
        assert_eq!(icon_pixel(0, 0), [0, 0, 0, 0]);
        assert_eq!(icon_pixel(32, 24), [255, 255, 255, 255]);
        assert_eq!(icon_pixel(32, 56), [47, 95, 208, 255]);
    }
}
