# Blend-rust

A small 3D modeling and sculpting app written in Rust. It runs on Android, desktop and in a browser.

- **Projects** on the start screen: create, open, duplicate, delete. They save automatically.
- **Shapes:** Block, Ball, Cylinder, Wedge.
- **Tools:** Select, Move, Rotate, Resize (free or per axis, with snapping) and Sculpt
  (Draw, Carve, Inflate, Smooth, Grab, mirror X). Undo and redo.
- **Export:** `.rbxmx`, `.obj`, `.stl`, `.glb`, project backup.

## Run

Android (10 or newer): install `blend-rust.apk` from the Pages site. Exports go to
`Downloads/Blend-rust`.

Desktop: `cargo run --release` (exports go to `exports/`).

Browser: `./build-web.sh --serve`, then open port 8080. This works in a GitHub Codespace.

## Releasing

1. Create a signing key (once), for example in Termux, and keep a private backup of it:

       pkg install openjdk-17
       keytool -genkeypair -keystore blend-rust.keystore -alias androiddebugkey \
         -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Blend-rust"
       base64 -w0 blend-rust.keystore > keystore.txt

   In the repo under **Settings > Secrets and variables > Actions**, add
   `ANDROID_KEYSTORE_BASE64` (the contents of `keystore.txt`) and
   `ANDROID_KEYSTORE_PASSWORD` (the password you chose). Then delete `keystore.txt`.

2. Run the **Release** workflow. It publishes the web app, `blend-rust.apk` and `api/version`.
   Installed apps check `api/version` on start and offer to install a newer build.
3. Once, after the first run: **Settings > Pages > Deploy from a branch**, then `gh-pages` / `(root)`.

Without the two secrets, or with *publish* unticked, the workflow only test-builds.

## Icon

`tools/make_icons.py` builds it from `assets/ferris-source.png`. Ferris is by Karen Rustad Tölva
(public domain).

## Controls

Drag an object to use the current tool. Drag empty space to orbit. Pinch or scroll to zoom,
drag with two fingers to pan.

## Getting models into Roblox

- **Unsculpted shapes:** export `.rbxmx`, then in Studio right-click Workspace and choose
  *Insert from File*. They arrive as real parts.
- **Sculpted shapes:** a model file can't hold mesh data, so export `.obj` and bring it in with
  Studio's **3D Importer**. Check the colors after importing.

One unit is one stud.

## Where projects are kept

On the web they live in that browser's storage, so clearing site data removes them.
Use *Export → Project backup* for a copy (there is no restore button yet).
