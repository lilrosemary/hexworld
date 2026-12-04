# Hexworld

Hexagon 3D grid for building levels in Godot (4.5+): a `Hexworld` node
drawing its tiles in one multimesh with textured materials, an editor
plugin painting tiles (bottom panel "Hexworld" while a `Hexworld` is
selected) and `HexworldNode`, a base for nodes standing on a tile.

Written in Rust with [gdext](https://github.com/godot-rust/gdext). The
crate is in `rust/` (ignored by Godot through `rust/.gdignore`),
`hexworld.gdextension` tells Godot where the built library is.

## Use in a project

1. Add this repository as a git submodule at `res://addons/hexworld/`
   (`git -c protocol.file.allow=always submodule add <url> <godot project>/addons/hexworld`;
   the option is needed only for a local path url), or copy it there.
2. Build the library: `cargo build` in `rust/` (the editor and debug
   exports load the debug build), `cargo build --release` for release
   exports. Other platforms need their Rust target (paths in
   `hexworld.gdextension`). Android: `build_android.sh` builds both
   (arm64-v8a, Android 24+), after a one-time
   `rustup target add aarch64-linux-android`, `cargo install cargo-ndk`
   and with `ANDROID_NDK_HOME` set; rebuild before exporting whenever the
   Rust code changed.
3. Open the project. The extension and its editor plugin load by
   themselves (nothing to enable), the plugin registers the project
   settings:

| Setting | Meaning |
|---|---|
| `hexworld/tile/radius`, `hexworld/tile/height` | tile size in world units |
| `hexworld/materials/directory` | directory of materials, each a directory with `albedo`, `side_albedo`, `top_albedo` and optional `normal`, `side_normal` images |
| `hexworld/editor/collision_layer` | physics layers of the tile colliders the editor picks tiles with |

Textures repeat once per world unit on tile tops and sides (texels per
unit = texture size); `Hexworld.uv_scale` multiplies that, e.g. to match
the texel size to sprites drawn at a given number of pixels per unit.

`kra_to_material.py art/NAME.kra` exports a Krita file into material
`NAME` of the materials directory.

The editor reloads the library when it changes (`reloadable`), so
`cargo build` while the editor runs is enough.
