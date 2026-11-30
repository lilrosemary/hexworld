//! [`HexworldPlugin`]: editor plugin with tools for painting hexworld tiles.

use std::collections::HashSet;

use godot::classes::base_material_3d::{ShadingMode, Transparency};
use godot::classes::editor_plugin::AfterGuiInput;
use godot::classes::geometry_instance_3d::ShadowCastingSetting;
use godot::classes::multi_mesh::TransformFormat;
use godot::classes::{
    Camera3D, Control, EditorInterface, EditorPlugin, IEditorPlugin, Input, InputEvent, InputEventMouse,
    InputEventMouseButton, MultiMesh, MultiMeshInstance3D, Node, Node3D, Object, PackedScene,
    PhysicsDirectSpaceState3D, PhysicsRayQueryParameters3D, PhysicsShapeQueryParameters3D, ProjectSettings,
    SphereShape3D, StandardMaterial3D, Texture2D,
};
use godot::global::{HorizontalAlignment, Key, MouseButton, MouseButtonMask};
use godot::prelude::*;
use godot::register::info::PropertyHint;

use crate::editor_panel::{HexworldEditor, Tool, ToolOptions};
use crate::hexworld::{self, DEFAULT_COLLISION_LAYER, Hexworld, SETTING_COLLISION_LAYER};
use crate::material::{self, DEFAULT_DIRECTORY, SETTING_DIRECTORY};
use crate::node::HexworldNode;
use crate::tile::{self, DEFAULT_HEIGHT, DEFAULT_RADIUS, HexworldTile, SETTING_HEIGHT, SETTING_RADIUS};

const EDITOR_SCENE: &str = "res://addons/hexworld/hexworld_editor.tscn";

const CAST_DISTANCE: f32 = 10000.;

/// Color of the overlay marking tiles affected by remove/height changes
const HIGHLIGHT_COLOR: Color = Color::from_rgba(1., 0.25, 0.2, 0.4);

/// Color of the overlay marking tiles with transition while the Transition
/// tool is selected
const TRANSITION_MARK_COLOR: Color = Color::from_rgba(0.2, 0.5, 1., 0.35);

/// Scale of the highlight overlay relative to the tile, so it encloses it
const HIGHLIGHT_SCALE: Vector3 = Vector3::new(1.04, 1.2, 1.04);

/// Scale of the transition marks, slightly smaller than the highlight so both
/// stay visible on the same tile
const TRANSITION_MARK_SCALE: Vector3 = Vector3::new(1.02, 1.1, 1.02);

/// Distance of the hovered tile coordinate label from the viewport's bottom
/// left corner, in pixels at editor scale 1
const COORDINATE_LABEL_MARGIN: Vector2 = Vector2::new(12., 12.);

/// Padding of the hovered tile coordinate label background
const COORDINATE_LABEL_PADDING: Vector2 = Vector2::new(6., 3.);

/// Editor plugin painting hexworld tiles (tools in its bottom panel,
/// [HexworldEditor]) and snapping selected [HexworldNode]s to tiles.
/// Registered automatically, registers the `hexworld/...` project settings.
#[derive(GodotClass)]
#[class(init, tool, base=EditorPlugin)]
pub struct HexworldPlugin {
    hovered_tile: Option<Gd<HexworldTile>>,

    /// Tiles that would be added by left click with current brush
    current_preview_tiles: Vec<Gd<HexworldTile>>,

    editor: Option<Gd<HexworldEditor>>,

    /// Preview of tiles added by left click, child of the edited hexworld
    preview_instance: Option<Gd<MultiMeshInstance3D>>,

    /// Overlay marking existing tiles within the brush around hovered tile
    highlight_instance: Option<Gd<MultiMeshInstance3D>>,

    /// Overlay marking tiles with transition while the Transition tool is
    /// selected
    transition_mark_instance: Option<Gd<MultiMeshInstance3D>>,

    /// Editor panel settings kept here so they survive the panel being
    /// recreated
    options: ToolOptions,

    /// Materials available when last checked, to detect added/removed
    /// directories
    known_materials: Vec<StringName>,

    /// Keys of tiles already moved by ShiftHeight during current click/drag, so
    /// each one moves only once
    stroke_shifted_keys: HashSet<i64>,

    edited_object: Option<Gd<HexworldNode>>,

    /// State of hexworld.tiles when the current batch of edit actions started,
    /// None while no batch is being recorded
    action_start_tiles: Option<Array<Option<Gd<HexworldTile>>>>,

    /// Collision layer setting the colliders were built with, to rebuild them
    /// when it changes
    collision_layer: i64,

    base: Base<EditorPlugin>,
}

#[godot_api]
impl HexworldPlugin {
    #[func]
    fn _on_selection_changed(&mut self) {
        let nodes = EditorInterface::singleton()
            .get_selection()
            .map(|selection| selection.get_top_selected_nodes())
            .unwrap_or_default();
        if let Some(node) = nodes.get(0) {
            self.edited_object = node.try_cast::<HexworldNode>().ok();
        }
    }

    /// Load material textures again in all hexworlds of edited scene and in
    /// the editor panel.
    #[func]
    fn _reload_materials(&mut self) {
        material::HexworldMaterial::clear_cache();
        self.known_materials = material::list_available(false);
        for mut hexworld in edited_hexworlds() {
            hexworld.bind_mut().reload_materials();
            hexworld.notify_property_list_changed();
        }
        if let Some(editor) = &mut self.editor {
            editor.bind_mut().refresh_materials();
        }
    }

    /// Reload materials when a material directory was added or removed
    #[func]
    fn _on_filesystem_changed(&mut self) {
        if material::list_available(true) != self.known_materials {
            self._reload_materials();
        }
    }

    /// Reload materials when any of their textures was reimported
    #[func]
    fn _on_resources_reimported(&mut self, resources: PackedStringArray) {
        let dir = material::directory().to_string();
        if resources
            .as_slice()
            .iter()
            .any(|path| path.to_string().starts_with(&dir))
        {
            self._reload_materials();
        }
    }

    /// Rebuild all hexworlds in edited scene when tile size changes
    #[func]
    fn _on_project_settings_changed(&mut self) {
        if material::list_available(true) != self.known_materials {
            self._reload_materials();
        }
        let collision_layer = hexworld::collision_layer();
        if collision_layer != self.collision_layer {
            self.collision_layer = collision_layer;
            rebuild_hexworlds();
        }
        let old = tile::size();
        HexworldTile::reload_settings();
        let new = tile::size();
        if is_equal_approx(old.radius, new.radius) && is_equal_approx(old.height, new.height) {
            return;
        }
        let mesh = tile::tile_mesh();
        for instance in [
            &self.preview_instance,
            &self.highlight_instance,
            &self.transition_mark_instance,
        ]
        .into_iter()
        .flatten()
        {
            if instance.is_instance_valid()
                && let Some(mut multi) = instance.get_multimesh()
            {
                multi.set_mesh(&mesh);
            }
        }
        if let Some(preview) = &mut self.preview_instance
            && preview.is_instance_valid()
        {
            preview.set_instance_shader_parameter("tile_radius", &new.radius.to_variant());
        }
        rebuild_hexworlds();
    }
}

#[godot_api]
impl IEditorPlugin for HexworldPlugin {
    fn enter_tree(&mut self) {
        register_setting(
            SETTING_RADIUS,
            DEFAULT_RADIUS.to_variant(),
            PropertyHint::RANGE,
            "0.01,10,0.001,or_greater",
        );
        register_setting(
            SETTING_HEIGHT,
            DEFAULT_HEIGHT.to_variant(),
            PropertyHint::RANGE,
            "0.01,10,0.001,or_greater",
        );
        register_setting(SETTING_DIRECTORY, DEFAULT_DIRECTORY.to_variant(), PropertyHint::DIR, "");
        register_setting(
            SETTING_COLLISION_LAYER,
            DEFAULT_COLLISION_LAYER.to_variant(),
            PropertyHint::LAYERS_3D_PHYSICS,
            "",
        );
        self.collision_layer = hexworld::collision_layer();
        for (mut object, signal, method) in self.connections() {
            object.connect(signal, &Callable::from_object_method(&self.to_gd(), method));
        }
        self.known_materials = material::list_available(false);
        for mut hexworld in edited_hexworlds() {
            hexworld.bind_mut().force_update();
        }
    }

    fn exit_tree(&mut self) {
        for (mut object, signal, method) in self.connections() {
            object.disconnect(signal, &Callable::from_object_method(&self.to_gd(), method));
        }
        self.edit(None);
        for instance in [
            self.preview_instance.take(),
            self.highlight_instance.take(),
            self.transition_mark_instance.take(),
        ]
        .into_iter()
        .flatten()
        {
            if instance.is_instance_valid() {
                instance.free();
            }
        }
    }

    fn handles(&self, object: Gd<Object>) -> bool {
        object.try_cast::<Hexworld>().is_ok()
    }

    fn edit(&mut self, object: Option<Gd<Object>>) {
        let hexworld = object.and_then(|object| object.try_cast::<Hexworld>().ok());
        for instance in [&mut self.highlight_instance, &mut self.transition_mark_instance]
            .into_iter()
            .flatten()
        {
            if instance.is_instance_valid() {
                instance.set_visible(false);
            }
        }
        if let Some(mut editor) = self.editor.take() {
            self.options = editor.bind().options().clone();
            self.base_mut().remove_control_from_bottom_panel(&editor);
            editor.queue_free();
        }
        self.set_hovered_tile(None);
        let Some(mut hexworld) = hexworld else {
            return;
        };
        let floor_material = hexworld.bind_mut().get_floor_material();
        if !hexworld.has_node("PreviewTile") {
            if let Some(preview) = self.preview_instance.take()
                && preview.is_instance_valid()
            {
                preview.free();
            }
            let preview = prepare_preview_instance();
            hexworld.add_child(&preview);
            self.preview_instance = Some(preview);
        }
        if let Some(preview) = &mut self.preview_instance {
            preview.set_material_override(&floor_material);
        }
        self.highlight_instance = ensure_overlay(
            self.highlight_instance.take(),
            &mut hexworld,
            "HighlightTiles",
            HIGHLIGHT_COLOR,
        );
        self.transition_mark_instance = ensure_overlay(
            self.transition_mark_instance.take(),
            &mut hexworld,
            "TransitionMarks",
            TRANSITION_MARK_COLOR,
        );
        let Ok(scene) = try_load::<PackedScene>(EDITOR_SCENE) else {
            godot_error!("Hexworld: failed to load {EDITOR_SCENE}");
            return;
        };
        let Some(mut editor) = scene.try_instantiate_as::<HexworldEditor>() else {
            godot_error!("Hexworld: root of {EDITOR_SCENE} isn't a HexworldEditor");
            return;
        };
        {
            let mut panel = editor.bind_mut();
            panel.hexworld = Some(hexworld);
            panel.set_options(self.options.clone());
        }
        editor
            .signals()
            .reload_materials_requested()
            .connect_other(&self.to_gd(), |plugin| plugin._reload_materials());
        self.base_mut().add_control_to_bottom_panel(&editor, "Hexworld");
        self.editor = Some(editor);
    }

    /// Snap hexworld nodes to the hexworld tiles
    fn process(&mut self, _delta: f64) {
        let Some(mut node) = self.edited_object.clone() else {
            return;
        };
        if !node.is_instance_valid() {
            self.edited_object = None;
            return;
        }
        if !node.is_inside_tree() {
            return;
        }
        let position = node.get_global_position();
        let Some(mut query) =
            PhysicsRayQueryParameters3D::create(position + Vector3::UP * 50., position + Vector3::DOWN * 50.)
        else {
            return;
        };
        query.set_collide_with_bodies(true);
        query.set_collision_mask(hexworld::collision_layer() as u32);
        let Some(mut space) = node.get_world_3d().and_then(|world| world.get_direct_space_state()) else {
            return;
        };
        if let Some(tile) = Hexworld::find_collision_tile(space.intersect_ray(&query)) {
            let (coordinate, world_position) = {
                let t = tile.bind();
                (t.position, t.get_world_position())
            };
            node.bind_mut().coordinate = coordinate;
            let lift = (tile::size().height / 2. - 0.05) as f32;
            node.set_global_position(world_position + Vector3::UP * lift);
        }
    }

    fn get_plugin_icon(&self) -> Option<Gd<Texture2D>> {
        EditorInterface::singleton()
            .get_editor_theme()
            .and_then(|theme| theme.get_icon("Editor", "GridMap"))
    }

    fn forward_3d_gui_input(&mut self, camera: Option<Gd<Camera3D>>, event: Option<Gd<InputEvent>>) -> i32 {
        let pass = AfterGuiInput::PASS.ord();
        let (Some(editor), Some(camera)) = (self.editor.clone(), camera) else {
            return pass;
        };
        let Some(mouse) = event.and_then(|event| event.try_cast::<InputEventMouse>().ok()) else {
            return pass;
        };
        let Some(hexworld) = editor.bind().hexworld.clone() else {
            return pass;
        };
        let current_tool = editor.bind().options().tool;
        let mouse_position = mouse.get_position();
        self.set_hovered_tile(find_hovered_tile(&camera, mouse_position, &hexworld));
        if current_tool == Tool::None {
            self.preview_tiles(&[]);
            self.highlight_tiles(&[]);
            self.mark_transition_tiles(&[]);
            return pass;
        }
        let mut after = pass;

        self.current_preview_tiles.clear();
        if current_tool == Tool::Add && self.hovered_tile.is_none() {
            let center = find_empty_tile(&camera, mouse_position);
            self.current_preview_tiles = self.brush_new_tiles(&hexworld, center);
        }

        let button = mouse.clone().try_cast::<InputEventMouseButton>().ok();
        let left_pressed = mouse.get_button_mask().is_set(MouseButtonMask::LEFT);
        let is_left_button = button
            .as_ref()
            .is_some_and(|b| b.get_button_index() == MouseButton::LEFT);
        if is_left_button && button.as_ref().is_some_and(|b| b.is_pressed()) {
            self.stroke_shifted_keys.clear();
            self.apply_tool(&hexworld);
        } else if left_pressed {
            self.apply_tool(&hexworld);
        }

        // with a tool selected, left clicks and drags never reach the editor so
        // the hexworld doesn't get deselected (or box selection started)
        if is_left_button || left_pressed {
            after = AfterGuiInput::STOP.ord();
        }

        if button.as_ref().is_some_and(|b| !b.is_pressed()) {
            self.commit_action(&hexworld);
        }

        let preview = self.current_preview_tiles.clone();
        self.preview_tiles(&preview);
        // computed after the edits so it reflects removed/moved tiles
        let highlighted = match &self.hovered_tile {
            Some(hovered) if current_tool != Tool::Add => self.brush_existing_tiles(&hexworld, hovered),
            _ => Vec::new(),
        };
        self.highlight_tiles(&highlighted);
        let transition_tiles: Vec<Gd<HexworldTile>> = if current_tool == Tool::Transition {
            hexworld
                .bind()
                .get_tiles()
                .iter_shared()
                .flatten()
                .filter(|tile| tile.bind().transition)
                .collect()
        } else {
            Vec::new()
        };
        self.mark_transition_tiles(&transition_tiles);

        after
    }

    /// Show coordinate of the hovered tile in the viewport's bottom left corner
    fn forward_3d_draw_over_viewport(&mut self, viewport_control: Option<Gd<Control>>) {
        let (Some(_), Some(hovered), Some(mut control)) = (&self.editor, &self.hovered_tile, viewport_control) else {
            return;
        };
        let position = hovered.bind().position;
        let text = format!("{}, {}, {}", position.x, position.y, position.z);
        let interface = EditorInterface::singleton();
        let Some(theme) = interface.get_editor_theme() else {
            return;
        };
        let Some(font) = theme.get_font("main", "EditorFonts") else {
            return;
        };
        let font_size = theme.get_font_size("main_size", "EditorFonts");
        let scale = interface.get_editor_scale();
        let padding = COORDINATE_LABEL_PADDING * scale;
        let text_size = font
            .get_string_size_ex(&text)
            .alignment(HorizontalAlignment::LEFT)
            .width(-1.)
            .font_size(font_size)
            .done();
        let box_size = text_size + padding * 2.;
        let box_position = Vector2::new(
            COORDINATE_LABEL_MARGIN.x * scale,
            control.get_size().y - COORDINATE_LABEL_MARGIN.y * scale - box_size.y,
        );
        control.draw_rect(Rect2::new(box_position, box_size), Color::from_rgba(0., 0., 0., 0.6));
        let ascent = font.get_ascent_ex().font_size(font_size).done();
        let baseline = box_position + Vector2::new(padding.x, padding.y + ascent);
        control
            .draw_string_ex(&font, baseline, &text)
            .alignment(HorizontalAlignment::LEFT)
            .width(-1.)
            .font_size(font_size)
            .modulate(Color::WHITE)
            .done();
    }
}

impl HexworldPlugin {
    /// Signals the plugin listens to: (object, signal, method).
    fn connections(&self) -> Vec<(Gd<Object>, &'static str, &'static str)> {
        let interface = EditorInterface::singleton();
        let mut out: Vec<(Gd<Object>, &'static str, &'static str)> = vec![(
            ProjectSettings::singleton().upcast(),
            "settings_changed",
            "_on_project_settings_changed",
        )];
        if let Some(filesystem) = interface.get_resource_filesystem() {
            out.push((
                filesystem.clone().upcast(),
                "filesystem_changed",
                "_on_filesystem_changed",
            ));
            out.push((filesystem.upcast(), "resources_reimported", "_on_resources_reimported"));
        }
        if let Some(selection) = interface.get_selection() {
            out.push((selection.upcast(), "selection_changed", "_on_selection_changed"));
        }
        out
    }

    /// Change hovered tile, redrawing the coordinate overlay when it moved
    fn set_hovered_tile(&mut self, tile: Option<Gd<HexworldTile>>) {
        let position = |tile: &Option<Gd<HexworldTile>>| tile.as_ref().map(|t| t.bind().position);
        let changed = position(&tile) != position(&self.hovered_tile);
        self.hovered_tile = tile;
        if changed {
            self.base_mut().update_overlays();
        }
    }

    /// Apply current tool at the cursor position
    fn apply_tool(&mut self, hexworld: &Gd<Hexworld>) {
        let Some(mut editor) = self.editor.clone() else {
            return;
        };
        let options = editor.bind().options().clone();
        let ctrl = Input::singleton().is_key_label_pressed(Key::CTRL);
        if options.tool == Tool::Add {
            for tile in std::mem::take(&mut self.current_preview_tiles) {
                self.add_tile(hexworld, tile);
            }
            return;
        }
        let Some(hovered) = self.hovered_tile.clone() else {
            return;
        };
        match options.tool {
            Tool::Remove => {
                for tile in self.brush_existing_tiles(hexworld, &hovered) {
                    self.remove_tile(hexworld, &tile);
                }
            }
            Tool::SetHeight if ctrl => {
                let height = hovered.bind().get_height();
                editor.bind_mut().set_target_height(height);
            }
            Tool::SetHeight => {
                for tile in self.brush_existing_tiles(hexworld, &hovered) {
                    self.set_tile_height(hexworld, &tile, options.target_height);
                }
            }
            Tool::ShiftHeight => {
                for tile in self.brush_existing_tiles(hexworld, &hovered) {
                    let (key, height) = {
                        let t = tile.bind();
                        (t.get_key(), t.get_height())
                    };
                    if self.stroke_shifted_keys.insert(key) {
                        self.set_tile_height(hexworld, &tile, height + options.height_delta);
                    }
                }
            }
            Tool::Paint if ctrl => {
                let material_name = hexworld.bind().get_tile_material(hovered.clone());
                editor.bind_mut().set_material(material_name);
            }
            Tool::Paint => {
                let effective = editor.bind().effective_material();
                let material_name = hexworld.bind().normalize_material(effective);
                for tile in self.brush_existing_tiles(hexworld, &hovered) {
                    self.set_tile_material(hexworld, &tile, material_name.clone());
                }
            }
            Tool::Transition if ctrl => {
                let transition = hovered.bind().transition;
                editor.bind_mut().set_transition(transition);
            }
            Tool::Transition => {
                for tile in self.brush_existing_tiles(hexworld, &hovered) {
                    self.set_tile_transition(hexworld, &tile, options.transition);
                }
            }
            Tool::None | Tool::Add => {}
        }
    }

    fn preview_tiles(&mut self, tiles: &[Gd<HexworldTile>]) {
        let (Some(preview), Some(editor)) = (&mut self.preview_instance, &self.editor) else {
            return;
        };
        if !preview.is_instance_valid() {
            return;
        }
        let Some(mut multi) = preview.get_multimesh() else {
            return;
        };
        multi.set_instance_count(tiles.len() as i32);
        let layer = {
            let panel = editor.bind();
            match &panel.hexworld {
                Some(hexworld) => hexworld.bind().get_material_layer(panel.effective_material()),
                None => 0,
            }
        };
        let custom_data = tile::encode_custom_data(layer, &[1; 6], false);
        for (idx, tile) in tiles.iter().enumerate() {
            multi.set_instance_transform(idx as i32, tile.bind().get_transform());
            multi.set_instance_custom_data(idx as i32, custom_data);
        }
        preview.set_visible(!tiles.is_empty());
    }

    fn highlight_tiles(&mut self, tiles: &[Gd<HexworldTile>]) {
        show_overlay(self.highlight_instance.as_mut(), tiles, HIGHLIGHT_SCALE);
    }

    fn mark_transition_tiles(&mut self, tiles: &[Gd<HexworldTile>]) {
        show_overlay(self.transition_mark_instance.as_mut(), tiles, TRANSITION_MARK_SCALE);
    }

    /// New tiles at the same height as center tile for every empty coordinate
    /// within the brush around it (center included if empty).
    fn brush_new_tiles(&self, hexworld: &Gd<Hexworld>, center: Option<Gd<HexworldTile>>) -> Vec<Gd<HexworldTile>> {
        let (Some(center), Some(editor)) = (center, &self.editor) else {
            return Vec::new();
        };
        let (effective, brush_size) = {
            let panel = editor.bind();
            (panel.effective_material(), panel.options().brush_size)
        };
        let hexworld = hexworld.bind();
        let material_name = hexworld.normalize_material(effective);
        let center = center.bind().position;
        HexworldTile::coordinates_in_range(center, brush_size - 1, 0)
            .iter_shared()
            .filter(|coord| hexworld.find_tile(*coord).is_none())
            .map(|coord| HexworldTile::create(coord, Color::WHITE, material_name.clone(), false))
            .collect()
    }

    /// Existing tiles within the brush around center tile (center included).
    fn brush_existing_tiles(&self, hexworld: &Gd<Hexworld>, center: &Gd<HexworldTile>) -> Vec<Gd<HexworldTile>> {
        let brush_size = self
            .editor
            .as_ref()
            .map_or(1, |editor| editor.bind().options().brush_size);
        let center = center.bind().position;
        hexworld
            .bind()
            .find_area_tiles(center, brush_size - 1, false)
            .iter_shared()
            .collect()
    }

    /// Remove tile as part of current batch of edits
    fn remove_tile(&mut self, hexworld: &Gd<Hexworld>, tile: &Gd<HexworldTile>) {
        self.begin_action(hexworld);
        hexworld.clone().bind_mut().remove_tile(tile.clone());
    }

    /// Add tile as part of current batch of edits
    fn add_tile(&mut self, hexworld: &Gd<Hexworld>, tile: Gd<HexworldTile>) {
        self.begin_action(hexworld);
        hexworld.clone().bind_mut().add_tile(tile);
    }

    /// Replace tile by its copy changed by given function, as part of current
    /// batch of edits. The tile is replaced instead of modified, so the tiles
    /// stored in undo history stay unchanged.
    fn replace_tile(
        &mut self,
        hexworld: &Gd<Hexworld>,
        tile: &Gd<HexworldTile>,
        change: impl FnOnce(&mut HexworldTile),
    ) {
        let new_tile = tile.bind().copy();
        change(&mut new_tile.clone().bind_mut());
        self.remove_tile(hexworld, tile);
        self.add_tile(hexworld, new_tile);
    }

    /// Change tile's y coordinate as part of current batch of edits.
    fn set_tile_height(&mut self, hexworld: &Gd<Hexworld>, tile: &Gd<HexworldTile>, y: i64) {
        if tile.bind().get_height() == y {
            return;
        }
        self.replace_tile(hexworld, tile, |new_tile| new_tile.position.y = y as i32);
    }

    /// Change tile's material as part of current batch of edits.
    fn set_tile_material(&mut self, hexworld: &Gd<Hexworld>, tile: &Gd<HexworldTile>, material_name: StringName) {
        if tile.bind().material == material_name {
            return;
        }
        self.replace_tile(hexworld, tile, |new_tile| new_tile.material = material_name);
    }

    /// Change tile's transition as part of current batch of edits.
    fn set_tile_transition(&mut self, hexworld: &Gd<Hexworld>, tile: &Gd<HexworldTile>, transition: bool) {
        if tile.bind().transition == transition {
            return;
        }
        self.replace_tile(hexworld, tile, |new_tile| new_tile.transition = transition);
    }

    /// Start a batch of edit actions unless already started
    fn begin_action(&mut self, hexworld: &Gd<Hexworld>) {
        if self.action_start_tiles.is_some() {
            return;
        }
        // the current array may be referenced by undo history, so keep it
        // untouched and edit a copy instead
        let mut hexworld = hexworld.clone();
        let tiles = hexworld.bind().get_tiles();
        let copy = tiles.duplicate_shallow();
        self.action_start_tiles = Some(tiles);
        hexworld.set("tiles", &copy.to_variant());
    }

    /// Ends current batch of edit actions storing them in undo history as
    /// single step.
    fn commit_action(&mut self, hexworld: &Gd<Hexworld>) {
        let Some(start_tiles) = self.action_start_tiles.take() else {
            return;
        };
        let tiles = hexworld.bind().get_tiles();
        if start_tiles == tiles {
            return;
        }
        let Some(mut history) = self.base_mut().get_undo_redo() else {
            return;
        };
        let object: Gd<Object> = hexworld.clone().upcast();
        history.create_action("Edit hexworld");
        history.add_do_property(&object, "tiles", &tiles.to_variant());
        history.add_undo_property(&object, "tiles", &start_tiles.to_variant());
        history.add_do_method(&object, "force_update", &[]);
        history.add_undo_method(&object, "force_update", &[]);
        history.commit_action();
    }
}

fn is_equal_approx(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() < (a.abs() * 0.00001).max(0.00001)
}

/// Hexworlds in the edited scene.
fn edited_hexworlds() -> Vec<Gd<Hexworld>> {
    let Some(root) = EditorInterface::singleton().get_edited_scene_root() else {
        return Vec::new();
    };
    root.find_children_ex("")
        .type_("Hexworld")
        .done()
        .iter_shared()
        .filter_map(|node| node.try_cast::<Hexworld>().ok())
        .collect()
}

/// Rebuild meshes and colliders of all hexworlds in the edited scene.
fn rebuild_hexworlds() {
    for mut hexworld in edited_hexworlds() {
        hexworld.bind_mut().rebuild();
    }
}

/// Add project setting with given default unless it already exists
fn register_setting(name: &str, default: Variant, hint: PropertyHint, hint_string: &str) {
    let mut settings = ProjectSettings::singleton();
    if !settings.has_setting(name) {
        settings.set_setting(name, &default);
    }
    settings.set_initial_value(name, &default);
    let info = vdict! {
        "name" => name,
        "type" => default.get_type().ord(),
        "hint" => hint.ord(),
        "hint_string" => hint_string,
    };
    settings.add_property_info(&info);
}

fn prepare_preview_instance() -> Gd<MultiMeshInstance3D> {
    let mut multi = MultiMesh::new_gd();
    multi.set_mesh(&tile::tile_mesh());
    multi.set_transform_format(TransformFormat::TRANSFORM_3D);
    multi.set_use_custom_data(true);
    let mut instance = MultiMeshInstance3D::new_alloc();
    instance.set_multimesh(&multi);
    instance.set_visible(false);
    instance.set_name("PreviewTile");
    instance.set_instance_shader_parameter("tile_radius", &tile::size().radius.to_variant());
    instance
}

/// Overlay drawing given color over tiles set by [`show_overlay`].
fn prepare_overlay_instance(name: &str, color: Color) -> Gd<MultiMeshInstance3D> {
    let mut multi = MultiMesh::new_gd();
    multi.set_mesh(&tile::tile_mesh());
    multi.set_transform_format(TransformFormat::TRANSFORM_3D);
    let mut material = StandardMaterial3D::new_gd();
    material.set_shading_mode(ShadingMode::UNSHADED);
    material.set_transparency(Transparency::ALPHA);
    material.set_albedo(color);
    let mut instance = MultiMeshInstance3D::new_alloc();
    instance.set_multimesh(&multi);
    instance.set_material_override(&material);
    instance.set_cast_shadows_setting(ShadowCastingSetting::OFF);
    instance.set_visible(false);
    instance.set_name(name);
    instance
}

/// Overlay instance which is a child of given hexworld, creates a new one
/// (freeing the old) if needed.
fn ensure_overlay(
    current: Option<Gd<MultiMeshInstance3D>>,
    hexworld: &mut Gd<Hexworld>,
    name: &str,
    color: Color,
) -> Option<Gd<MultiMeshInstance3D>> {
    if let Some(current) = current
        && current.is_instance_valid()
    {
        let parent: Option<Gd<Node>> = current.get_parent();
        if parent == Some(hexworld.clone().upcast()) {
            return Some(current);
        }
        current.free();
    }
    let instance = prepare_overlay_instance(name, color);
    hexworld.add_child(&instance);
    Some(instance)
}

/// Draw overlay instance created by [`prepare_overlay_instance`] over given
/// tiles, hide it if there are none.
fn show_overlay(instance: Option<&mut Gd<MultiMeshInstance3D>>, tiles: &[Gd<HexworldTile>], scale: Vector3) {
    let Some(instance) = instance else {
        return;
    };
    if !instance.is_instance_valid() {
        return;
    }
    let Some(mut multi) = instance.get_multimesh() else {
        return;
    };
    multi.set_instance_count(tiles.len() as i32);
    for (idx, tile) in tiles.iter().enumerate() {
        multi.set_instance_transform(idx as i32, tile.bind().get_transform().scaled_local(scale));
    }
    instance.set_visible(!tiles.is_empty());
}

fn find_hovered_tile(
    camera: &Gd<Camera3D>,
    mouse_position: Vector2,
    hexworld: &Gd<Hexworld>,
) -> Option<Gd<HexworldTile>> {
    let normal = camera.project_ray_normal(mouse_position);
    let origin = camera.project_ray_origin(mouse_position);
    let mut space = space_state(hexworld.clone().upcast())?;
    let mut query = PhysicsRayQueryParameters3D::create(origin, origin + normal * CAST_DISTANCE)?;
    query.set_collide_with_bodies(true);
    query.set_collision_mask(hexworld::collision_layer() as u32);
    Hexworld::find_collision_tile(space.intersect_ray(&query))
}

/// New tile (not added to the hexworld) on the empty coordinate next to the
/// tile nearest to the cursor.
fn find_empty_tile(camera: &Gd<Camera3D>, mouse_position: Vector2) -> Option<Gd<HexworldTile>> {
    let normal = camera.project_ray_normal(mouse_position);
    let origin = camera.project_ray_origin(mouse_position);
    let mut space = space_state(camera.clone().upcast())?;
    let mut shape = SphereShape3D::new_gd();
    let radius = tile::size().radius as f32;
    shape.set_radius(radius);
    let mut query = PhysicsShapeQueryParameters3D::new_gd();
    query.set_collide_with_bodies(true);
    query.set_shape(&shape);
    query.set_motion(normal * CAST_DISTANCE);
    query.set_collision_mask(hexworld::collision_layer() as u32);
    query.set_transform(Transform3D::IDENTITY.translated(origin));
    let motion = space.cast_motion(&query);
    let unsafe_fraction = motion.get(1).unwrap_or(1.);
    if unsafe_fraction == 1. {
        return None;
    }
    let transform = query
        .get_transform()
        .translated(normal * CAST_DISTANCE * unsafe_fraction);
    query.set_transform(transform);
    let intersection = space.intersect_shape(&query);
    let near_tile = Hexworld::find_collision_tile(intersection.get(0)?)?;
    let near_position = transform.origin + normal * radius;
    let (near_world, near_coordinate) = {
        let t = near_tile.bind();
        (t.get_world_position(), t.position)
    };
    let direction = Hexworld::vec3_to_direction(near_position - near_world);
    let position = near_coordinate + tile::direction_offset(direction);
    Some(HexworldTile::create(
        position,
        Color::WHITE,
        StringName::default(),
        false,
    ))
}

fn space_state(node: Gd<Node3D>) -> Option<Gd<PhysicsDirectSpaceState3D>> {
    node.get_world_3d()?.get_direct_space_state()
}
