//! Multidimensional twisty puzzle simulator.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(unused)] // TODO: remove

use std::sync::LazyLock;

#[macro_use]
extern crate hcegui;

#[macro_use]
mod debug;
mod app;
mod cli;
mod commands;
mod gui;
mod leaderboards;
mod locales;
mod locales_impl;
mod migration_check;
mod update_check;
mod util;

#[cfg(test)]
mod ui_screenshot;

pub use gui::about_text;

/// Strings for the current locale.
///
/// This can be made customizable in the future using the crate `atomic`.
const L: locales::Lang = locales::en::LANG;

const GITHUB_REPO_OWNER: &str = "HactarCE";
const GITHUB_REPO_NAME: &str = "Hyperspeedcube";
const TITLE: &str = "Hyperspeedcube";
const APP_ID: &str = "Hyperspeedcube";
const ICON_32_PNG_DATA: &[u8] = include_bytes!("../resources/icon/hyperspeedcube_512x512.png");

static PROGRAM: LazyLock<hsc_log::Program> = LazyLock::new(|| hsc_log::Program {
    name: Some(TITLE.to_string()),
    version: Some(env!("CARGO_PKG_VERSION").to_string()),
});
static CLIPBOARD: LazyLock<Result<parking_lot::Mutex<arboard::Clipboard>, arboard::Error>> =
    LazyLock::new(|| arboard::Clipboard::new().map(parking_lot::Mutex::new));
static IS_PRERELEASE: LazyLock<bool> = LazyLock::new(|| env!("CARGO_PKG_VERSION").contains('-'));

/// Number of points that the mouse must be dragged to twist the puzzle.
///
/// TODO: move this to preferences
const TWIST_DRAG_THRESHOLD: f32 = 5.0;

/// Name of the default piece style.
pub const DEFAULT_STYLE_NAME: &str = "Basic";

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eyre::Result<()> {
    use clap::Parser;

    // Initialize logging.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let args = cli::Args::parse();

    if let Some(subcommand) = args.subcommand {
        color_eyre::install().expect("error initializing panic handler");
        cli::exec(subcommand)?;
        return Ok(());
    }

    #[cfg(target_os = "windows")]
    if let Ok(exe_path) = std::env::current_exe()
        && let exe_path_str = exe_path.to_string_lossy()
        && exe_path_str.contains(r"\AppData\Local\Temp\")
        && rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title(L.error_dialog.running_in_a_zip.title)
            .set_description(L.error_dialog.running_in_a_zip.desc)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            != rfd::MessageDialogResult::Yes
    {
        return Ok(());
    }

    #[cfg(debug_assertions)]
    color_eyre::install().expect("error initializing panic handler");
    #[cfg(not(debug_assertions))]
    std::panic::set_hook(Box::new(|panic_info| {
        let title = format!("{TITLE} crashed");
        let backtrace = std::backtrace::Backtrace::force_capture();
        let contents = format!("{title}\n\n{panic_info}\n\n{backtrace}");
        // IIFE to mimic try_block
        let fs_result = (|| {
            let dir = hsc_paths::crash_report_dir()?;
            std::fs::create_dir_all(dir)?;
            let filename =
                dir.join(format!("crash_{}.log", hyperpuzzle::Timestamp::now()).replace(':', "_"));
            std::fs::write(&filename, &contents)?;
            eyre::Ok(filename)
        })();
        let msg = match fs_result {
            Ok(filename) => format!("Crash report saved to {}", filename.to_string_lossy()),
            Err(e) => format!("Error saving crash report to file: {e}\n\n{contents}"),
        };
        let description = "Please send this file to the developer along with \
                           a description of what you did to cause the crash";
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(title)
            .set_description(format!("{msg}\n\n{description}"))
            .set_buttons(rfd::MessageButtons::Ok)
            .show();
    }));

    #[cfg(feature = "deadlock_detection")]
    init_deadlock_detection();

    Ok(pollster::block_on(run())?)
}

#[cfg(target_arch = "wasm32")]
fn main() -> eframe::Result<()> {
    // Initialize logging.
    wasm_logger::init(wasm_logger::Config::new(log::Level::Warn));

    // Log panics using `console.error`.
    console_error_panic_hook::set_once();

    // Redirect tracing to console.log and friends:
    tracing_wasm::set_as_global_default();

    wasm_bindgen_futures::spawn_local(run());
}

async fn run() -> eframe::Result<()> {
    let icon_data = eframe::icon_data::from_png_bytes(ICON_32_PNG_DATA)
        .expect("error loading application icon");

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(crate::TITLE)
            .with_app_id(crate::APP_ID)
            .with_icon(icon_data)
            .with_maximized(true)
            .with_min_inner_size([400.0, 300.0]),
        wgpu_options: make_wgpu_configuration(),
        ..Default::default()
    };

    eframe::run_native(
        TITLE,
        native_options,
        Box::new(|cc| Ok(Box::new(gui::AppUi::new(cc)))),
    )
}

impl eframe::App for gui::AppUi {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui_extras::install_image_loaders(ui); // ok to call every frame

        // Build all the UI.
        self.build(ui);
    }

    fn on_exit(&mut self) {
        let prefs = &mut self.app.prefs;
        if prefs.needs_save || prefs.needs_save_eventually {
            prefs.save(crate::PROGRAM.version.as_deref());
        }
        prefs.block_on_final_save();
    }
}

fn open_dir(dir: &std::path::Path) {
    if let Err(e) = std::fs::create_dir_all(dir) {
        log::error!("Error creating directory {dir:?}: {e}");
    }
    if let Err(e) = open_with::open(dir.to_path_buf()) {
        log::error!("Error opening directory {dir:?}: {e}");
    }
}

/// Create a background thread that checks for deadlocks every 10 seconds.
#[cfg(feature = "deadlock_detection")]
fn init_deadlock_detection() {
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(10));
            let deadlocks = parking_lot::deadlock::check_deadlock();
            if deadlocks.is_empty() {
                continue;
            }

            log::error!("{} deadlock(s) detected", deadlocks.len());
            for (i, threads) in deadlocks.iter().enumerate() {
                log::error!("Deadlock #{}", i);
                for t in threads {
                    log::error!("Thread Id {:#?}", t.thread_id());
                    log::error!("{:#?}", t.backtrace());
                }
            }
        }
    });
}

/// Displays an error dialog.
///
/// Use this only for unlikely errors where the user should be notified that an
/// action failed, but the application can continue running.
fn error_dialog(title: impl ToString, message: impl ToString) {
    let mut dialog = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title.to_string());
    let message = message.to_string();
    if !message.is_empty() {
        dialog = dialog.set_description(message.to_string());
    }
    dialog.show();
}

/// Shows a dialog asking the user to confirm discarding unsaved changes, and
/// returns `true` if they do confirm. The dialog is only shown if
/// `needs_confirm_discard` is `true`; if it is `false`, then `true` is returned
/// unconditionally.
fn confirm_discard(needs_confirm_discard: bool, description: &str) -> bool {
    !needs_confirm_discard
        || rfd::MessageDialog::new()
            .set_title(L.confirm_discard.title)
            .set_description(description)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes
}

fn make_wgpu_configuration() -> eframe::egui_wgpu::WgpuConfiguration {
    let mut wgpu_setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();

    let old_device_descriptor_fn = std::sync::Arc::clone(&wgpu_setup.device_descriptor);

    // Request WGPU features.
    wgpu_setup.device_descriptor = std::sync::Arc::new(move |adapter| {
        let mut device_descriptor = old_device_descriptor_fn(adapter);
        device_descriptor.required_features |= wgpu::Features::CLEAR_TEXTURE;

        // Mimic `egui_wgpu::WgpuConfiguration::default()` using default WebGL2
        // limits. This ensures that errors are caught during native
        // development, not at runtime on a system with only OpenGL or WebGL.
        // This way we only request the functionality that we need.
        let mut new_limits = wgpu::Limits::downlevel_webgl2_defaults();
        new_limits.max_texture_dimension_2d =
            device_descriptor.required_limits.max_texture_dimension_2d;

        // Increase limits as needed for puzzle rendering.
        new_limits.max_storage_buffers_per_shader_stage = 13; // default is 8
        new_limits.max_compute_invocations_per_workgroup = 64; // same as default
        new_limits.max_compute_workgroup_size_x = 64; // same as default
        new_limits.max_compute_workgroup_size_y = 1; // default is 256
        new_limits.max_compute_workgroup_size_z = 1; // default is 64
        new_limits.max_storage_buffer_binding_size = 128 << 20; // 128 MiB, same as default
        new_limits.max_compute_workgroups_per_dimension = 65535; // default is 65535

        device_descriptor.required_limits = new_limits;

        device_descriptor
    });

    eframe::egui_wgpu::WgpuConfiguration {
        wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(wgpu_setup),
        ..Default::default()
    }
}
