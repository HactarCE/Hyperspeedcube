//! Headless UI screenshot harness.
//!
//! Run with:
//!
//! ```sh
//! cargo test -p hyperspeedcube ui_screenshot -- --ignored --nocapture
//! ```
//!
//! Environment variables:
//!
//! - `HSC_SCREENSHOT_OUT`: output PNG path (default `target/ui-screenshot.png`
//!   in the workspace root)
//! - `HSC_SCREENSHOT_SIZE`: `WIDTHxHEIGHT` in logical pixels (default
//!   `1280x800`)
//! - `HSC_SCREENSHOT_PPP`: pixels per point (default `1`)
//! - `HSC_SCREENSHOT_TAB`: utility tab to open in the sidebar, e.g. `Styles`
//!   (default: none)
//! - `HSC_SCREENSHOT_THEME`: `dark` or `light` (default `dark`)

use egui_kittest::Harness;

use crate::gui::{AppUi, UtilityTab};

#[test]
#[ignore = "writes a screenshot instead of asserting; run explicitly"]
fn ui_screenshot() {
    let out_path = std::env::var("HSC_SCREENSHOT_OUT").unwrap_or_else(|_| {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/ui-screenshot.png")
            .to_string_lossy()
            .into_owned()
    });
    let (width, height) = parse_size(
        &std::env::var("HSC_SCREENSHOT_SIZE").unwrap_or_else(|_| "1280x800".to_string()),
    );
    let pixels_per_point = std::env::var("HSC_SCREENSHOT_PPP")
        .ok()
        .map(|s| s.parse::<f32>().expect("invalid HSC_SCREENSHOT_PPP"))
        .unwrap_or(1.0);
    let tab = std::env::var("HSC_SCREENSHOT_TAB")
        .ok()
        .map(|name| parse_tab(&name));
    let theme = match std::env::var("HSC_SCREENSHOT_THEME").as_deref() {
        Ok("light") => egui::Theme::Light,
        Ok("dark") | Err(_) => egui::Theme::Dark,
        Ok(other) => panic!("invalid HSC_SCREENSHOT_THEME: {other:?}"),
    };

    let mut harness = Harness::builder()
        .with_size(egui::vec2(width as f32, height as f32))
        .with_pixels_per_point(pixels_per_point)
        .with_theme(theme)
        .with_context_setup(|ctx| {
            // Mirror eframe's default `system_font_fallback: true`.
            ctx.add_font_provider(std::sync::Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        })
        .wgpu_setup(crate::make_wgpu_configuration().wgpu_setup)
        .build_eframe(|cc| AppUi::new(cc));

    {
        let app_ui = harness.state_mut();
        // Skip the first-run EULA modal.
        app_ui.app.prefs.eula = true;
        // Do not touch user preferences files from the test.
        app_ui.app.prefs.needs_save = false;
        app_ui.app.prefs.needs_save_eventually = false;
        if let Some(tab) = tab {
            app_ui.toggle_sidebar_utility(tab);
        }
    }

    // Let layout, font/image loading, and the puzzle renderer settle.
    for _ in 0..10 {
        harness.state_mut().app.prefs.needs_save = false;
        harness.step();
    }

    let image = harness.render().expect("error rendering screenshot");
    if let Some(parent) = std::path::Path::new(&out_path).parent() {
        std::fs::create_dir_all(parent).expect("error creating output directory");
    }
    image.save(&out_path).expect("error saving screenshot");
    println!("wrote {} ({}x{})", out_path, image.width(), image.height());
}

fn parse_size(s: &str) -> (u32, u32) {
    let (w, h) = s
        .split_once('x')
        .or_else(|| s.split_once('X'))
        .unwrap_or_else(|| panic!("invalid HSC_SCREENSHOT_SIZE: {s:?}"));
    (
        w.parse().expect("invalid width in HSC_SCREENSHOT_SIZE"),
        h.parse().expect("invalid height in HSC_SCREENSHOT_SIZE"),
    )
}

fn parse_tab(name: &str) -> UtilityTab {
    serde_json::from_value(serde_json::Value::String(name.to_string()))
        .unwrap_or_else(|e| panic!("invalid HSC_SCREENSHOT_TAB {name:?}: {e}"))
}
