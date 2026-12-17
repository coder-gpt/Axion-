//! Saving exported files: a browser download on the web, a folder on
//! desktop, and Downloads/Axion on Android.

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub fn save_files(files: &[(String, Vec<u8>)]) -> Result<String, String> {
    // On iOS this is the folder the Files app shows for Axion.
    let base = if cfg!(target_os = "ios") {
        std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Documents")).ok_or("no home folder")?
    } else {
        std::env::current_dir().map_err(|e| e.to_string())?
    };
    let dir = base.join("exports");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (name, data) in files {
        std::fs::write(dir.join(name), data).map_err(|e| e.to_string())?;
    }
    if cfg!(target_os = "ios") {
        Ok("Saved. Open Files, then On My iPhone > Axion > exports.".into())
    } else {
        Ok(format!("Saved to {}", dir.display()))
    }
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

#[cfg(target_os = "android")]
mod android {
    use super::ANDROID;
    use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue};
    use jni::JNIEnv;

    type Result<T> = std::result::Result<T, String>;

    /// Runs `work` with a JNI environment and the activity, turning Java exceptions into text.
    fn with_java<T>(
        what: &str,
        work: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<Option<T>>,
    ) -> Result<T> {
        let app = ANDROID.get().ok_or("app not ready")?;
        // SAFETY: both pointers come from the running activity, which outlives this call.
        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }.map_err(|e| e.to_string())?;
        let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        let result = env.with_local_frame(64, |env| work(env, &activity));
        match result {
            Ok(Some(value)) => Ok(value),
            other => {
                // A pending Java exception would break every later call.
                let _ = env.exception_clear();
                Err(match other {
                    Err(e) => format!("could not {what}: {e}"),
                    _ => format!("could not {what}"),
                })
            }
        }
    }

    /// Creates a file in Downloads/Axion. MediaStore needs no storage permission.
    fn create_download<'a>(
        env: &mut JNIEnv<'a>,
        activity: &JObject,
        name: &str,
        mime: &str,
    ) -> jni::errors::Result<Option<(JObject<'a>, JObject<'a>)>> {
        let resolver = env
            .call_method(activity, "getContentResolver", "()Landroid/content/ContentResolver;", &[])?
            .l()?;
        let values = env.new_object("android/content/ContentValues", "()V", &[])?;
        for (key, value) in [
            ("_display_name", name),
            ("mime_type", mime),
            ("relative_path", "Download/Axion"),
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
            return Ok(None);
        }
        let stream = env
            .call_method(&resolver, "openOutputStream", "(Landroid/net/Uri;)Ljava/io/OutputStream;", &[JValue::Object(&uri)])?
            .l()?;
        Ok((!stream.is_null()).then_some((uri, stream)))
    }

    pub fn save_files(files: &[(String, Vec<u8>)]) -> Result<String> {
        for (name, data) in files {
            with_java(&format!("save {name}"), |env, activity| {
                let Some((_, stream)) = create_download(env, activity, name, "application/octet-stream")? else {
                    return Ok(None);
                };
                let bytes = env.byte_array_from_slice(data)?;
                env.call_method(&stream, "write", "([B)V", &[JValue::Object(&bytes)])?;
                env.call_method(&stream, "close", "()V", &[])?;
                Ok(Some(()))
            })?;
        }
        Ok("Saved to Downloads/Axion".into())
    }

    /// Opens an HTTPS connection and returns its body stream, or None unless the reply is 200.
    fn open<'a>(env: &mut JNIEnv<'a>, url: &str) -> jni::errors::Result<Option<JObject<'a>>> {
        let url = env.new_string(url)?;
        let url = env.new_object("java/net/URL", "(Ljava/lang/String;)V", &[JValue::Object(&url)])?;
        let connection = env.call_method(&url, "openConnection", "()Ljava/net/URLConnection;", &[])?.l()?;
        for setter in ["setConnectTimeout", "setReadTimeout"] {
            env.call_method(&connection, setter, "(I)V", &[JValue::Int(15_000)])?;
        }
        if env.call_method(&connection, "getResponseCode", "()I", &[])?.i()? != 200 {
            return Ok(None);
        }
        let stream = env.call_method(&connection, "getInputStream", "()Ljava/io/InputStream;", &[])?.l()?;
        Ok(Some(stream))
    }

    /// Feeds the stream to `sink` in chunks, using one Java buffer for the whole transfer.
    fn drain(
        env: &mut JNIEnv,
        input: &JObject,
        mut sink: impl FnMut(&mut JNIEnv, &JByteArray, i32) -> jni::errors::Result<()>,
    ) -> jni::errors::Result<()> {
        let buffer = env.new_byte_array(64 * 1024)?;
        loop {
            let n = env.call_method(input, "read", "([B)I", &[JValue::Object(&buffer)])?.i()?;
            if n < 0 {
                break;
            }
            sink(env, &buffer, n)?;
        }
        env.call_method(input, "close", "()V", &[])?;
        Ok(())
    }

    pub fn fetch_text(url: &str) -> Result<String> {
        with_java("check for updates", |env, _| {
            let Some(input) = open(env, url)? else { return Ok(None) };
            let mut body = Vec::new();
            drain(env, &input, |env, buffer, n| {
                // A version file is tiny; ignore anything past that.
                if body.len() < 65_536 {
                    let mut chunk = vec![0i8; n as usize];
                    env.get_byte_array_region(buffer, 0, &mut chunk)?;
                    body.extend(chunk.into_iter().map(|b| b as u8));
                }
                Ok(())
            })?;
            Ok(Some(String::from_utf8_lossy(&body).into_owned()))
        })
    }

    /// The compiled android-java/Keyboard.java.
    const DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/classes.dex"));

    static KEYBOARD: std::sync::OnceLock<GlobalRef> = std::sync::OnceLock::new();

    /// Loads the dialog class from the embedded dex the first time it is needed.
    fn keyboard_class(env: &mut JNIEnv, activity: &JObject) -> jni::errors::Result<JClass<'static>> {
        if KEYBOARD.get().is_none() {
            let bytes = env.byte_array_from_slice(DEX)?;
            let buffer = env
                .call_static_method("java/nio/ByteBuffer", "wrap", "([B)Ljava/nio/ByteBuffer;", &[JValue::Object(&bytes)])?
                .l()?;
            let parent = env.call_method(activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
            let loader = env.new_object(
                "dalvik/system/InMemoryDexClassLoader",
                "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V",
                &[JValue::Object(&buffer), JValue::Object(&parent)],
            )?;
            let name = env.new_string("com.codergpt.blendrust.Keyboard")?;
            let class = env
                .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
                .l()?;
            let _ = KEYBOARD.set(env.new_global_ref(class)?);
        }
        let global = KEYBOARD.get().expect("just set");
        // SAFETY: the global reference is a class and is never released.
        Ok(unsafe { JClass::from_raw(global.as_obj().as_raw()) })
    }

    pub fn show_keyboard(title: &str, initial: &str) -> Result<()> {
        with_java("open the keyboard", |env, activity| {
            let class = keyboard_class(env, activity)?;
            let title = env.new_string(title)?;
            let initial = env.new_string(initial)?;
            env.call_static_method(
                class,
                "show",
                "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;)V",
                &[JValue::Object(activity), JValue::Object(&title), JValue::Object(&initial)],
            )?;
            Ok(Some(()))
        })
    }

    /// None while the box is open; Some(None) if it was cancelled.
    pub fn poll_keyboard() -> Result<Option<Option<String>>> {
        with_java("read the keyboard", |env, activity| {
            let class = keyboard_class(env, activity)?;
            let reply = env.call_static_method(class, "poll", "()Ljava/lang/String;", &[])?.l()?;
            if reply.is_null() {
                return Ok(Some(None));
            }
            let text: String = env.get_string(&JString::from(reply))?.into();
            Ok(Some(Some(text.strip_prefix('+').map(str::to_owned))))
        })
    }

    pub fn post_json(url: &str, body: &str) -> Result<String> {
        with_java("reach the AI server", |env, _| {
            let url = env.new_string(url)?;
            let url = env.new_object("java/net/URL", "(Ljava/lang/String;)V", &[JValue::Object(&url)])?;
            let connection = env.call_method(&url, "openConnection", "()Ljava/net/URLConnection;", &[])?.l()?;
            for setter in ["setConnectTimeout", "setReadTimeout"] {
                env.call_method(&connection, setter, "(I)V", &[JValue::Int(15_000)])?;
            }
            let method = env.new_string("POST")?;
            env.call_method(&connection, "setRequestMethod", "(Ljava/lang/String;)V", &[JValue::Object(&method)])?;
            env.call_method(&connection, "setDoOutput", "(Z)V", &[JValue::Bool(1)])?;
            let key = env.new_string("Content-Type")?;
            let value = env.new_string("application/json")?;
            env.call_method(
                &connection,
                "setRequestProperty",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                &[JValue::Object(&key), JValue::Object(&value)],
            )?;
            let output = env.call_method(&connection, "getOutputStream", "()Ljava/io/OutputStream;", &[])?.l()?;
            let bytes = env.byte_array_from_slice(body.as_bytes())?;
            env.call_method(&output, "write", "([B)V", &[JValue::Object(&bytes)])?;
            env.call_method(&output, "close", "()V", &[])?;
            if env.call_method(&connection, "getResponseCode", "()I", &[])?.i()? != 200 {
                return Ok(None);
            }
            let input = env.call_method(&connection, "getInputStream", "()Ljava/io/InputStream;", &[])?.l()?;
            let mut reply = Vec::new();
            drain(env, &input, |env, buffer, n| {
                if reply.len() < 1_000_000 {
                    let mut chunk = vec![0i8; n as usize];
                    env.get_byte_array_region(buffer, 0, &mut chunk)?;
                    reply.extend(chunk.into_iter().map(|b| b as u8));
                }
                Ok(())
            })?;
            Ok(Some(String::from_utf8_lossy(&reply).into_owned()))
        })
    }

    pub fn copy_to_clipboard(text: &str) -> Result<()> {
        with_java("copy", |env, activity| {
            let service = env.new_string("clipboard")?;
            let manager = env
                .call_method(activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&service)])?
                .l()?;
            let label = env.new_string("Axion")?;
            let text = env.new_string(text)?;
            let clip = env
                .call_static_method(
                    "android/content/ClipData",
                    "newPlainText",
                    "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;",
                    &[JValue::Object(&label), JValue::Object(&text)],
                )?
                .l()?;
            env.call_method(&manager, "setPrimaryClip", "(Landroid/content/ClipData;)V", &[JValue::Object(&clip)])?;
            Ok(Some(()))
        })
    }

    pub fn open_url(url: &str) -> Result<()> {
        with_java("open the link", |env, activity| {
            let url = env.new_string(url)?;
            let uri = env
                .call_static_method("android/net/Uri", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[JValue::Object(&url)])?
                .l()?;
            let action = env.new_string("android.intent.action.VIEW")?;
            let intent = env.new_object(
                "android/content/Intent",
                "(Ljava/lang/String;Landroid/net/Uri;)V",
                &[JValue::Object(&action), JValue::Object(&uri)],
            )?;
            env.call_method(activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
            Ok(Some(()))
        })
    }

    /// Downloads the APK to Downloads and opens Android's install prompt on it.
    pub fn download_and_install(url: &str, name: &str) -> Result<()> {
        const APK: &str = "application/vnd.android.package-archive";
        with_java("download the update", |env, activity| {
            let Some(input) = open(env, url)? else { return Ok(None) };
            let Some((uri, output)) = create_download(env, activity, name, APK)? else { return Ok(None) };
            drain(env, &input, |env, buffer, n| {
                env.call_method(&output, "write", "([BII)V", &[JValue::Object(buffer), JValue::Int(0), JValue::Int(n)])?;
                Ok(())
            })?;
            env.call_method(&output, "close", "()V", &[])?;

            let action: JString = env.new_string("android.intent.action.VIEW")?;
            let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[JValue::Object(&action)])?;
            let mime = env.new_string(APK)?;
            env.call_method(
                &intent,
                "setDataAndType",
                "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;",
                &[JValue::Object(&uri), JValue::Object(&mime)],
            )?;
            // FLAG_GRANT_READ_URI_PERMISSION | FLAG_ACTIVITY_NEW_TASK
            env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[JValue::Int(0x1000_0001)])?;
            env.call_method(activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
            Ok(Some(()))
        })
    }
}

#[cfg(target_os = "android")]
pub use android::{copy_to_clipboard, download_and_install, fetch_text, open_url, poll_keyboard, post_json, save_files, show_keyboard};

/// Desktop and iOS. Android uses its own Java networking above.
#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
pub fn post_json(url: &str, body: &str) -> Result<String, String> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .build()
        .into();
    let mut reply = agent
        .post(url)
        .header("content-type", "application/json")
        .send(body)
        .map_err(|e| e.to_string())?;
    reply.body_mut().read_to_string().map_err(|e| e.to_string())
}

/// The browser build isn't published, so it has no AI control.
#[cfg(target_arch = "wasm32")]
pub fn post_json(_: &str, _: &str) -> Result<String, String> {
    Err("not available in the browser".into())
}

pub fn copy_text(ctx: &eframe::egui::Context, text: &str) {
    // egui's own clipboard does nothing on phones.
    #[cfg(target_os = "android")]
    let _ = (ctx, copy_to_clipboard(text));
    #[cfg(target_os = "ios")]
    {
        let _ = ctx;
        let text = objc2_foundation::NSString::from_str(text);
        // SAFETY: called from the UI thread with a live string.
        unsafe { objc2_ui_kit::UIPasteboard::generalPasteboard().setString(Some(&text)) };
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    ctx.copy_text(text.to_owned());
}

/// Opens a web page in the phone's or computer's browser.
pub fn open_link(ctx: &eframe::egui::Context, url: &str) {
    #[cfg(target_os = "android")]
    if open_url(url).is_err() {
        ctx.copy_text(url.to_owned());
    }
    #[cfg(not(target_os = "android"))]
    ctx.open_url(eframe::egui::OpenUrl::new_tab(url));
}
