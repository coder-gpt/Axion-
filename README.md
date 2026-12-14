# Blend-rust

A small 3D modeling and sculpting app written in Rust. It runs on Android, desktop and in a browser.

- **Projects** on the start screen: create, open, duplicate, delete. They save automatically.
- **Shapes:** Block, Ball, Cylinder, Wedge.
- **Tools:** Select, Move, Rotate, Resize (free or per axis, with snapping) and Sculpt
  (Draw, Carve, Inflate, Smooth, Grab, mirror X). Undo and redo.
- **Export:** `.rbxmx`, `.obj`, `.stl`, `.glb`, project backup.

## Run

Android (10 or newer): run the **Android** workflow from the Actions tab, then download
`blend-rust-apk` from that run, unzip it and install the APK. Exports go to `Downloads/Blend-rust`.
The signing key is cached by GitHub and dropped after a week without builds. If an update then
refuses to install, you have to uninstall first, which deletes the projects stored in the app.

Desktop: `cargo run --release` (exports go to `exports/`).

Browser: `./build-web.sh --serve`, then open port 8080. This works in a GitHub Codespace.

To host it, set **Settings → Pages → Source** to *GitHub Actions*, then run the **Web** workflow
from the Actions tab.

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
