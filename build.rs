//! For Android only: compiles android-java/ into a dex file that is embedded in the library.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=android-java");
    for name in ["ANDROID_HOME", "ANDROID_JAR", "DEXER"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let classes = out.join("classes");
    let _ = std::fs::remove_dir_all(&classes);
    std::fs::create_dir_all(&classes).unwrap();

    let sdk = std::env::var("ANDROID_HOME").ok().map(PathBuf::from);
    let android_jar = std::env::var("ANDROID_JAR")
        .map(PathBuf::from)
        .ok()
        .or_else(|| newest(sdk.as_deref()?.join("platforms"), "android.jar"))
        .expect("set ANDROID_HOME (or ANDROID_JAR) to build for Android");
    run(Command::new("javac")
        .args(["-source", "8", "-target", "8", "-Xlint:-options", "-classpath"])
        .arg(&android_jar)
        .arg("-d")
        .arg(&classes)
        .arg("android-java/Keyboard.java"));

    let compiled: Vec<PathBuf> = std::fs::read_dir(classes.join("com/codergpt/blendrust"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    match std::env::var("DEXER") {
        // The older `dx` tool, where d8 isn't available.
        Ok(dx) => run(Command::new(dx)
            .args(["--dex", "--min-sdk-version=26"])
            .arg(format!("--output={}", out.join("classes.dex").display()))
            .arg(&classes)),
        Err(_) => {
            let d8 = sdk
                .and_then(|s| newest(s.join("build-tools"), "d8"))
                .expect("no d8 found under ANDROID_HOME/build-tools");
            run(Command::new(d8).args(["--min-api", "29", "--output"]).arg(&out).args(&compiled))
        }
    }
}

/// `file` from the highest-numbered folder under `dir` that has one.
fn newest(dir: PathBuf, file: &str) -> Option<PathBuf> {
    let version = |p: &Path| -> Vec<u32> {
        let name = p.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
        name.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect()
    };
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| Some(entry.ok()?.path().join(file)))
        .filter(|path| path.exists())
        .max_by_key(|path| version(path))
}

fn run(command: &mut Command) {
    let status = command.status().unwrap_or_else(|e| panic!("could not start {command:?}: {e}"));
    assert!(status.success(), "{command:?} failed");
}
