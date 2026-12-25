# Hexworld

Hexagon 3D grid for building levels in Godot (4.8+): a `Hexworld` node
drawing its tiles in one multimesh with textured materials, an editor
plugin painting tiles (bottom panel "Hexworld" while a `Hexworld` is
selected), `HexworldArea`, a set of tiles painted the same way, and
`HexworldNode`, a base for nodes standing on a tile.

Written in Rust with [gdext](https://github.com/godot-rust/gdext). The
crate is in `rust/` (ignored by Godot through `rust/.gdignore`),
`rust/hexworld.gdextension` (copied into the project) tells Godot where the
built library is.

## Use in a project

1. Add this repository as a git submodule at `res://addons/hexworld/`
   (`git -c protocol.file.allow=always submodule add <url> <godot project>/addons/hexworld`;
   the option is needed only for a local path url), or copy it there.
2. Build the library: `cargo build` in `rust/` (the editor and debug
   exports load the debug build), `cargo build --release` for release
   exports. Other platforms need their Rust target (paths in
   `rust/hexworld.gdextension`). Copy `rust/hexworld.gdextension` into the project
   (e.g. to `res://`): it isn't in the addon's Godot files so that a game
   can link the crate instead (below). Android: `build_android.sh` builds both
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
| `hexworld/materials/directory` | directory of materials, each a directory with `albedo`, `side_albedo`, `top_albedo` and optional `normal`, `side_normal` images; a path segment may be `*` to use several (`res://packages/*/tiles`) |
| `hexworld/transition/style` | how transition tiles mix their two materials: `Smooth` (default) blob noise, `Pixel` dithered on the grid of the top texture's pixels, each pixel one material |
| `hexworld/transition/pixel_noise` | with `Pixel`: share of each pixel's own noise (0 = the blobs drawn in whole pixels, 1 = scattered pixels), default 0.5 |
| `hexworld/editor/collision_layer` | physics layers of the tile colliders the editor picks tiles with |

Textures repeat once per world unit on tile tops and sides (texels per
unit = texture size); `Hexworld.uv_scale` multiplies that, e.g. to match
the texel size to sprites drawn at a given number of pixels per unit.
`Hexworld.side_brightness` (default 0.6) darkens the sides against the
tops; raise it for light walls.

`kra_to_material.py art/NAME.kra` exports a Krita file into material
`NAME` of the materials directory.

The editor reloads the library when it changes (`reloadable`), so
`cargo build` while the editor runs is enough.

### Linked into a game's own extension

A game with a Rust crate of its own can link this one instead of step 2:
one build, one library, no `hexworld.gdextension` in the project.

- `Cargo.toml`: `hexworld = { path = "<addon>/rust" }`, with the same `godot`
  version and `api-*` feature as this crate's.
- `.cargo/config.toml`: `[env]` `GDRUST_MAIN_EXTENSION = "<the game's
  ExtensionLibrary struct>"`, so only that one's entry point is built in.
- The game's `on_stage_init` / `on_stage_deinit` call
  `hexworld::HexworldExtension`'s (this also makes sure the crate is linked).
- The `[icons]` of `rust/hexworld.gdextension` go into the game's file.

## Sloped walls

The editor's Slope tool turns a sharp step (a cave's wall: 0, 0, 10, 10,
10) into an uneven slope (0, 1, 6, 7, 10): brush along the step. Only
tiles within the brush change, the ones far from the step stay.

- **Width**: tiles the slope spans, half of them on each side of the step.
- **Variation**: how far (tiles) the slope moves back and forth along the
  wall. **Roughness**: how much single tiles differ (up to 0.5 the wall
  only rises towards its top). Both 0: the same profile everywhere.
- **Seed**: another one makes a different wall.
- **Profile**: the curve from the foot of the wall to its top.

Brushing over a wall again reshapes its original step, so settings can be
tried without undoing (until the editor is closed or the tiles change
otherwise). The settings are kept per project on this computer. Tiles keep
their material: raised floor tiles may need painting.

## Areas

`HexworldArea` is a set of tiles (a cave, a region with its own light):
select the node, bottom panel "Hexworld area", tool Paint (Ctrl or Erase
removes). `contains_point(position)` / `has_tile(coordinate)` ask it. Tiles
are columns, their height doesn't matter, nor does the node's position.

Scripts `extends HexworldArea`. Rust classes of a game can't: they store a
string property `area_tiles` themselves (any node with one is painted the
same way) and read it with the crate's `AreaTiles`.

## See-through

`Hexworld.see_through_*` dithers away tiles higher than
`see_through_origin` within a screen circle around it, e.g. walls in front
of the player (set the origin every frame). Only tiles in front of the
circle's center fade: beyond the vertical plane through the center facing
the camera they fade back in over `see_through_behind` (m; negative =
fade tiles behind too), so a wall behind the player stays solid. Tiles
lower than `see_through_min_height` stay solid unless they hide the space
above the origin (a low camera looking over a step at the player's legs).
The
circle math is the same as pixel_sprites' see-through, so a project can
drive both with the same settings.

## Compatibility renderer

Works (checked 2026-11-30): same output as Forward+, including
transitions, toon shading, the stencil write and the see-through; the
textures are RGBA8 `Texture2DArray`s and the height map R32F read with
`texelFetch`, which WebGL 2 supports. Compatibility has no default
ambient light: without a `WorldEnvironment` with ambient light shadowed
tile faces are black.

Known issue: the first `--import` of a project with a fresh `.godot/`
may abort (SIGABRT) at exit; later runs are fine.
