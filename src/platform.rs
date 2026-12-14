//! Saving exported files: a browser download on the web, a folder on desktop.

#[cfg(not(target_arch = "wasm32"))]
pub fn save_files(files: &[(String, Vec<u8>)]) -> Result<String, String> {
    let dir = std::env::current_dir().map_err(|e| e.to_string())?.join("exports");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (name, data) in files {
        std::fs::write(dir.join(name), data).map_err(|e| e.to_string())?;
    }
    Ok(format!("Saved to {}", dir.display()))
}

#[cfg(target_arch = "wasm32")]
pub fn save_files(files: &[(String, Vec<u8>)]) -> Result<String, String> {
    use wasm_bindgen::JsCast;
    let fail = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or("no browser document")?;
    for (name, data) in files {
        let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(data.as_slice()));
        let blob = web_sys::Blob::new_with_u8_array_sequence(&parts).map_err(fail)?;
        let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(fail)?;
        let link: web_sys::HtmlAnchorElement = document
            .create_element("a")
            .map_err(fail)?
            .dyn_into()
            .map_err(|_| "no link element")?;
        link.set_href(&url);
        link.set_download(name);
        link.click();
    }
    Ok("Downloaded".into())
}
