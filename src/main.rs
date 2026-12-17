// No console window behind the app on Windows.
#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1100.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(blend_rust::APP_NAME, options, blend_rust::creator())
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::JsCast;
    wasm_bindgen_futures::spawn_local(async {
        let canvas = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("app"))
            .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            .expect("index.html needs <canvas id=\"app\">");
        eframe::WebRunner::new()
            .start(canvas, Default::default(), blend_rust::creator())
            .await
            .expect("failed to start (is WebGL available?)");
    });
}

#[cfg(target_os = "android")]
fn main() {}

#[cfg(target_os = "ios")]
fn main() -> eframe::Result {
    // Only the app's own folders are writable, and iOS never lets the event loop return.
    let documents = std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Documents"));
    let options = eframe::NativeOptions {
        persistence_path: documents.map(|d| d.join("projects.ron")),
        run_and_return: false,
        ..Default::default()
    };
    eframe::run_native(blend_rust::APP_NAME, options, blend_rust::creator())
}
