//! Shared by the desktop/web binary and the Android library.

mod ai;
mod app;
mod export;
mod icons;
mod keyboard;
mod math;
mod mesh;
mod platform;
mod render;
mod scene;
mod sculpt;
mod splash;
mod update;
#[cfg(test)]
mod tests;


/// The window title and storage id.
pub const APP_NAME: &str = "Blend-rust";

pub fn creator() -> eframe::AppCreator<'static> {
    Box::new(|cc| Ok(Box::new(app::App::new(cc))))
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(android: winit::platform::android::activity::AndroidApp) {
    platform::init(android.clone());
    let options = eframe::NativeOptions {
        persistence_path: android.internal_data_path().map(|d| d.join("projects.ron")),
        android_app: Some(android),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(APP_NAME, options, creator()) {
        eprintln!("Blend-rust failed to start: {e}");
    }
}
