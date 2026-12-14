mod app;
mod export;
mod math;
mod mesh;
mod platform;
mod render;
mod scene;
mod sculpt;
#[cfg(test)]
mod tests;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1100.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native("Blend-rust", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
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
            .start(canvas, Default::default(), Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
            .await
            .expect("failed to start (is WebGL available?)");
    });
}
