//! Saving exported files: a browser download on the web, a folder on
//! desktop, and Downloads/Blend-rust on Android.

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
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

#[cfg(target_os = "android")]
static ANDROID: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> =
    std::sync::OnceLock::new();

#[cfg(target_os = "android")]
pub fn init(app: winit::platform::android::activity::AndroidApp) {
    let _ = ANDROID.set(app);
}

/// Writes through Android's MediaStore, which needs no storage permission.
#[cfg(target_os = "android")]
pub fn save_files(files: &[(String, Vec<u8>)]) -> Result<String, String> {
    use jni::objects::{JObject, JValue};

    let app = ANDROID.get().ok_or("app not ready")?;
    // SAFETY: both pointers come from the running activity and outlive this call.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };

    for (name, data) in files {
        let result = env.with_local_frame(32, |env| -> jni::errors::Result<bool> {
            let resolver = env
                .call_method(&activity, "getContentResolver", "()Landroid/content/ContentResolver;", &[])?
                .l()?;
            let values = env.new_object("android/content/ContentValues", "()V", &[])?;
            for (key, value) in [
                ("_display_name", name.as_str()),
                ("mime_type", "application/octet-stream"),
                ("relative_path", "Download/Blend-rust"),
            ] {
                let key = env.new_string(key)?;
                let value = env.new_string(value)?;
                env.call_method(
                    &values,
                    "put",
                    "(Ljava/lang/String;Ljava/lang/String;)V",
                    &[JValue::Object(&key), JValue::Object(&value)],
                )?;
            }
            let downloads = env
                .get_static_field("android/provider/MediaStore$Downloads", "EXTERNAL_CONTENT_URI", "Landroid/net/Uri;")?
                .l()?;
            let uri = env
                .call_method(
                    &resolver,
                    "insert",
                    "(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;",
                    &[JValue::Object(&downloads), JValue::Object(&values)],
                )?
                .l()?;
            if uri.is_null() {
                return Ok(false);
            }
            let stream = env
                .call_method(&resolver, "openOutputStream", "(Landroid/net/Uri;)Ljava/io/OutputStream;", &[JValue::Object(&uri)])?
                .l()?;
            if stream.is_null() {
                return Ok(false);
            }
            let bytes = env.byte_array_from_slice(data)?;
            env.call_method(&stream, "write", "([B)V", &[JValue::Object(&bytes)])?;
            env.call_method(&stream, "close", "()V", &[])?;
            Ok(true)
        });
        match result {
            Ok(true) => {}
            other => {
                // A pending Java exception would break every later call.
                let _ = env.exception_clear();
                return Err(match other {
                    Err(e) => format!("could not save {name}: {e}"),
                    _ => format!("Android refused to create {name}"),
                });
            }
        }
    }
    Ok("Saved to Downloads/Blend-rust".into())
}
