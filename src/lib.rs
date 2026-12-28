//! Shared by the desktop/web binary and the Android library.

mod account;
mod ai;
mod i18n;
mod animate;
mod app;
mod export;
mod icons;
mod keyboard;
mod math;
mod mesh;
mod fluid;
mod live;
mod meshedit;
mod modifiers;
mod particles;
mod raytrace;
mod texture;
mod physics;
mod platform;
mod render;
mod rig;
mod sound;
mod scene;
mod extensions;
mod film;
mod geonodes;
mod lipsync;
mod pencil;
mod settings;
mod shader;
mod sculpt;
mod splash;
mod theme;
mod update;
#[cfg(test)]
mod tests;


/// The window title and storage id.
pub const APP_NAME: &str = "Axion";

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
        eprintln!("Axion failed to start: {e}");
    }
}
