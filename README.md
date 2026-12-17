# Axion™

A 3D modeling, sculpting and animation app written in Rust. It runs on Android and iOS, and on desktop for development.

- **Projects** on the start screen: create, open, duplicate, delete. They save automatically.
- **Shapes:** Block, Ball, Cylinder, Wedge.
- **Tools:** Select, Move, Rotate, Resize (free or per axis, with snapping) and Sculpt
  (Draw, Carve, Inflate, Smooth, Grab, mirror X). Undo and redo.
- **Animation:** Animate mode with a timeline and keyframes. Export to Roblox as a model with a script that plays it.
- **Physics and components:** per-object Anchored, Collides, Material, bounce and friction, a Sim preview, and lights, sounds, effects and scripts that export to Roblox.
- **AI control:** an MCP client such as Claude can add and edit shapes (the **AI** button).
  The relay server is in [`mcp/`](mcp/).
- **Export:** `.rbxmx`, `.obj`, `.stl`, `.glb`, project backup.

## Run

Downloads and documentation are on the [site](https://coder-gpt.github.io/Axion-/), built
from `site/`.

Desktop: `cargo run --release` (exports go to `exports/`).

Browser: `./build-web.sh --serve`, then open port 8080. This works in a GitHub Codespace.

## Releasing

1. Create a signing key (once), for example in Termux, and keep a private backup of it:

       pkg install openjdk-17
       keytool -genkeypair -keystore blend-rust.keystore -alias androiddebugkey \
         -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Axion"
       base64 -w0 blend-rust.keystore > keystore.txt

   In the repo under **Settings > Secrets and variables > Actions**, add
   `ANDROID_KEYSTORE_BASE64` (the contents of `keystore.txt`) and
   `ANDROID_KEYSTORE_PASSWORD` (the password you chose). Then delete `keystore.txt`.

2. Run **Android release**. It publishes the site, `blend-rust.apk` and `api/version`.
   Installed apps check `api/version` on start and offer to install a newer build.
3. Once, after the first run: **Settings > Pages > Deploy from a branch**, then `gh-pages` / `(root)`.

**Windows release** (`windows.yml`) builds `axion.exe` on a Windows runner and publishes it with `api/windows-version`; it needs no secrets.

**iOS release** publishes an unsigned `blend-rust.ipa` and `api/ios-version`; it needs no secrets.

Each release is one patch above the published version. With *publish* unticked (or, on Android,
without the two secrets) a workflow only test-builds.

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
