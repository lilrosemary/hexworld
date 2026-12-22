# hexworld

A Godot addon (Rust GDExtension, [gdext](https://github.com/godot-rust/gdext))
for levels built of hexagonal tiles. Usage and settings are in `README.md`;
this file is for working on the addon itself.

## Where it's used

This repository (`~/projects/hexworld`, local only, no remote yet) is the
original. Projects include it as a git submodule at `addons/hexworld/`:

- `~/projects/veilways` (`game/addons/hexworld`, Mobile renderer, Android).
  Its gdUnit tests of the addon are in `game/test/addons/hexworld/`, the
  `godot-editor` skill's `scenarios/hexworld.gd` tests every editor tool.
- `~/projects/trap` (`game/godot/addons/hexworld`, Compatibility renderer,
  browser). `rust/src/hexgrid.rs` there duplicates the axial math of
  `tile.rs`, keep them in sync.

A change usually starts in one of the projects' submodule checkouts:

1. Change and commit inside the submodule (`game/addons/hexworld`, it's
   on a detached HEAD), then `git push origin HEAD:master`. The origin is
   this repository, it accepts pushes into its checked-out branch
   (`receive.denyCurrentBranch updateInstead`) while its working tree is
   clean.
2. Commit the new submodule commit in the project
   (`git add game/addons/hexworld`).
3. Update the other project's submodule
   (`git -C <addon dir> pull origin master`, then commit it there) and check
   it still builds and runs, or tell the user it's behind.

Git refuses to clone or fetch a submodule from a local path by itself:
pass `-c protocol.file.allow=always` to `git submodule update` and
`git clone --recurse-submodules` (the projects' scripts do).

## Rules

- **No instance uniforms** (`instance uniform`, `set_instance_shader_parameter`)
  for anything there can be more than a few of: the web export's engine
  shaders declare `MAX_GLOBAL_SHADER_UNIFORMS 256`, every instance using
  them takes 16 values, so only the first 16 such instances of the whole
  scene (all addons and the game together) get their values, the others
  read zeros, silently (Godot still reports 4096 slots and no error;
  natively 256 instances work). Use material parameters instead (a
  material per object where needed). Found 2026-12-08: the trap forest
  rendered its tiles black in browsers.
- Standalone: no code or files of any project, everything project
  specific is a `hexworld/...` project setting registered by the plugin
  (tile size, materials directory, `hexworld/editor/collision_layer` =
  physics layers of the tile colliders the editor picks tiles with).
- After Rust changes run `cargo clippy` and `cargo fmt` in `rust/`.
- Android libraries (`rust/target/aarch64-linux-android/`) are built by
  `build_android.sh`, rebuild before exporting whenever the Rust code
  changed.
- Commit messages: imperative subject, wrapped at 72 characters, a few
  blunt bullet points instead of paragraphs.

## Structure

Classes are registered in Godot like built-in ones (`///` docs show in
the editor help): `Hexworld` (`hexworld.rs`), `HexworldTile` (`tile.rs`),
`HexworldMaterial` (`material.rs`), `HexworldNode` (`node.rs`),
`HexworldArea` (`area.rs`) and the editor: `HexworldPlugin` (`plugin.rs`, an `EditorPlugin` gdext registers
by itself, no `plugin.cfg`) with its bottom panel `HexworldEditor`
(`editor_panel.rs`, root type of `hexworld_editor.tscn`), and the same for
areas: `HexworldAreaPlugin` (`area_plugin.rs`), `HexworldAreaEditor`
(`area_panel.rs`, `hexworld_area_editor.tscn`). Only the shaders,
`tile_material.tres` and the panel scenes are Godot files.
`rust/hexworld.gdextension` (copied into projects using the addon's own
library: veilways; trap links the crate into its own, see the README) is
`reloadable`, so the editor picks up a rebuilt
library.

- Godot can't see Rust statics or non-int constants: tile size and grid
  constants are static getters, `HexworldTile.get_direction(n)` /
  `get_directions()` / `DIRECTION_COUNT` replace a `DIRECTIONS` array,
  material slots are int constants `HexworldMaterial.SLOT_*`.
- Rust code calling back into Godot from a `&mut self` method on its own
  object (`add_child`, `emit_signal`, ...) goes through `self.base_mut()`,
  so the callbacks may bind the object again.
- The area plugin edits any node with a property `area_tiles`, found by
  name: a game's Rust classes can't extend `HexworldArea`, and in the
  editor they are placeholders (properties only, no methods to call).
  trap's `area_editor_check.gd` tests it.
- Tile updates are incremental: `add_tile` / `remove_tile` /
  `replace_tile` keep the index and record the changed keys, the next
  frame redraws only those tiles and their neighbours (multimesh instance =
  index in `tiles`, `remove_tile` moves the last tile into the hole), the
  height map pixels and the colliders. `force_update` / `set_tiles` (undo,
  scripts changing `tiles` or a tile directly) rebuild everything, the
  multimesh in one `set_buffer`. The editor's tools only replace tiles
  (`HexworldPlugin::begin_action` detaches the undo history's array), so a
  stroke costs the brush, not the world: on a 20 000 tile map a radius 5
  brush went from ~105 ms to ~0.5 ms a mouse move, an undo from 85 to
  ~35 ms. Draw data is read from plain Rust `Cell`s, not the tiles' `Gd`s
  (slow in bulk).
- The Add tool's cursor doesn't use physics beyond the tile hit
  (`Hexworld::find_empty_coordinate`): the ray is intersected with the
  planes of the existing levels' tile tops, the level of the closest tile
  wins, up to `MAX_EMPTY_DISTANCE` steps from existing tiles. A tile's
  *side* under the cursor counts as empty: with tiles higher than wide
  (trap: radius 0.1, height 0.2) it covers the whole place in front.
- The Slope tool's heights (`slope.rs`) depend only on the terrain before
  it was sloped (`HexworldPlugin.sloped_tiles`), the options and the tile's
  coordinate, so strokes over the same wall agree. All noise is in tiles
  and moves the tile's place on the curve, never its height directly. The
  curve is edited in an `EditorInspector` inside the panel: inspecting it
  in the dock would deselect the hexworld and close the panel. trap's
  `slope_tool_check.gd` tests it.
- Tile materials: one `Texture2DArray` per slot (a layer per material; at
  runtime only used ones, in the editor all available), the layer is
  passed via multimesh `INSTANCE_CUSTOM.r` (`INSTANCE_CUSTOM.gba` hold
  side drops, see `HexworldTile.encode_custom_data`). Missing materials
  are drawn magenta.
- Transitions: a tile with `transition` set has its top dithered
  (thresholded blob noise like the see-through, blob size by shader
  uniform `transition_grain`, mixing only in the middle
  `transition_width` part) between the two materials prevailing on its
  corners. A corner takes the materials of the plain (non-transition)
  tiles meeting there, or of the transition tiles when there are none, so
  the blend is continuous across neighbouring transition tiles. Data is
  packed into the multimesh instance color
  (`Hexworld.get_transition_color`, `HexworldTile.encode_transition`), so
  `tile.color` isn't drawn as a tint, it's only data (`navigable`).
  `hexworld/transition/style` = Pixel (lustveil) decides per pixel of the top
  texture instead: the blend at the pixel's center (the interpolated
  blend moved along its screen derivatives) against blob noise at the
  pixel mixed with per pixel noise (`pixel_noise`), so each texel shows
  one whole material. Passed to the shader as material parameters
  (`transition_pixels`, `transition_pixel_noise`) with the tile size.
- See-through (`Hexworld.see_through_*`, set by the game every frame on
  the player): tiles higher than the origin within a screen circle around
  it dither away (blob noise) where the camera ray behind them reaches a
  drawn surface (`reveals_surface` ray march). Only what is in front of
  the circle's center hides it: beyond the vertical plane through the
  center facing the camera tiles fade back in over `see_through_behind`
  (m, horizontal; negative = fade tiles behind too, the old behaviour), so
  a wall behind the player stays solid (before, a wall the player stood in
  front of got holes showing the room behind it, and a room's back wall
  showed the grass outside). The ray march counts tiles beyond that plane
  as drawn surfaces. Tiles lower than `see_through_min_height` fade only
  where their camera ray meets that plane above the origin's floor (they
  hide the player's space: from a low cutscene camera a 2-level step in
  front of the player covered its legs), fully above the floor and
  fading in over one level below it (`plane_hit_height`,
  `SEE_THROUGH_LOW_FADE`; a fade band above the floor left dithered
  bits over the feet and shins); the flag is
  the same for every point of a ray, so the ray march takes it along.
- `kra_to_material.py art/NAME.kra` exports Krita top-level groups
  `Albedo`, `SideAlbedo`, `TopAlbedo` into material `NAME` in the
  materials directory.
- Compatibility renderer (checked 2026-11-30 in trap): no shader errors,
  renders like Forward+ incl. transitions, toon shading, the stencil write
  and the see-through raymarch; textures are plain RGBA8
  `Texture2DArray`s, the height map R32F read with `texelFetch` (WebGL 2
  supports both). Without a `WorldEnvironment` with ambient light shadowed
  faces are black there.
