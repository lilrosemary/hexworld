//! [`HexworldAreaPlugin`]: editor plugin painting the tiles of areas.

use godot::classes::editor_plugin::AfterGuiInput;
use godot::classes::{
    Camera3D, EditorPlugin, IEditorPlugin, InputEvent, InputEventMouse, InputEventMouseButton, MultiMeshInstance3D,
    Node, Object, PackedScene,
};
use godot::global::{MouseButton, MouseButtonMask};
use godot::prelude::*;

use crate::area::{self, AreaTiles, TILES_PROPERTY};
use crate::area_panel::{AreaTool, AreaToolOptions, HexworldAreaEditor};
use crate::hexworld::Hexworld;
use crate::plugin::{HIGHLIGHT_SCALE, edited_hexworlds, ensure_overlay, find_tile_hit, show_overlay};
use crate::tile::HexworldTile;

const EDITOR_SCENE: &str = "res://addons/hexworld/hexworld_area_editor.tscn";

/// Color of the overlay marking the area's tiles
const AREA_COLOR: Color = Color::from_rgba(0.1, 0.9, 0.5, 0.4);

/// Color of the overlay marking tiles under the brush
const BRUSH_COLOR: Color = Color::from_rgba(1., 1., 1., 0.4);

/// Scale of the area marks, slightly smaller than the brush's so both stay
/// visible on the same tile
const AREA_SCALE: Vector3 = Vector3::new(1., 1.1, 1.);

/// Editor plugin painting the tiles of [HexworldArea]s, and of any other node
/// storing an `area_tiles` string, with the tools in its bottom panel
/// ([HexworldAreaEditor]). Registered automatically.
#[derive(GodotClass)]
#[class(init, tool, base=EditorPlugin)]
pub struct HexworldAreaPlugin {
    /// Node being edited
    node: Option<Gd<Node>>,

    /// Hexworld of the edited node
    hexworld: Option<Gd<Hexworld>>,

    panel: Option<Gd<HexworldAreaEditor>>,

    /// Panel settings kept here so they survive the panel being recreated
    options: AreaToolOptions,

    /// Text of the edited node's tiles the overlay shows
    drawn: Option<String>,

    area_instance: Option<Gd<MultiMeshInstance3D>>,

    brush_instance: Option<Gd<MultiMeshInstance3D>>,

    /// Text of the tiles before the current click/drag, None outside of one
    stroke_start: Option<String>,

    base: Base<EditorPlugin>,
}

#[godot_api]
impl HexworldAreaPlugin {
    #[func]
    fn _on_clear_requested(&mut self) {
        let Some(before) = self.read_tiles() else {
            return;
        };
        self.write_tiles("");
        self.commit("Clear hexworld area", &before);
    }
}

#[godot_api]
impl IEditorPlugin for HexworldAreaPlugin {
    fn exit_tree(&mut self) {
        self.edit(None);
        for instance in [self.area_instance.take(), self.brush_instance.take()]
            .into_iter()
            .flatten()
        {
            if instance.is_instance_valid() {
                instance.free();
            }
        }
    }

    fn get_plugin_name(&self) -> GString {
        "HexworldArea".into()
    }

    fn handles(&self, object: Gd<Object>) -> bool {
        is_area(&object)
    }

    fn edit(&mut self, object: Option<Gd<Object>>) {
        self.end_stroke();
        for instance in [&mut self.area_instance, &mut self.brush_instance]
            .into_iter()
            .flatten()
        {
            if instance.is_instance_valid() {
                instance.set_visible(false);
            }
        }
        if let Some(mut panel) = self.panel.take() {
            self.options = panel.bind().options().clone();
            self.base_mut().remove_control_from_bottom_panel(&panel);
            panel.queue_free();
        }
        self.node = None;
        self.hexworld = None;
        self.drawn = None;
        let Some(node) = object.filter(is_area).and_then(|object| object.try_cast::<Node>().ok()) else {
            return;
        };
        let hexworld = area::hexworld_of(&node).or_else(|| edited_hexworlds().into_iter().next());
        if let Some(mut hexworld) = hexworld {
            self.area_instance = ensure_overlay(self.area_instance.take(), &mut hexworld, "AreaTiles", AREA_COLOR);
            self.brush_instance = ensure_overlay(self.brush_instance.take(), &mut hexworld, "AreaBrush", BRUSH_COLOR);
            self.hexworld = Some(hexworld);
        }
        self.node = Some(node);
        let Ok(scene) = try_load::<PackedScene>(EDITOR_SCENE) else {
            godot_error!("Hexworld: failed to load {EDITOR_SCENE}");
            return;
        };
        let Some(mut panel) = scene.try_instantiate_as::<HexworldAreaEditor>() else {
            godot_error!("Hexworld: root of {EDITOR_SCENE} isn't a HexworldAreaEditor");
            return;
        };
        panel.bind_mut().set_options(self.options.clone());
        let on_clear = Callable::from_object_method(&self.to_gd(), "_on_clear_requested");
        panel.connect("clear_requested", &on_clear);
        self.base_mut().add_control_to_bottom_panel(&panel, "Hexworld area");
        self.panel = Some(panel);
    }

    /// Show the tiles, also after they changed by undo
    fn process(&mut self, _delta: f64) {
        self.redraw();
    }

    fn forward_3d_gui_input(&mut self, camera: Option<Gd<Camera3D>>, event: Option<Gd<InputEvent>>) -> i32 {
        let pass = AfterGuiInput::PASS.ord();
        let (Some(panel), Some(camera), Some(hexworld)) = (&self.panel, camera, self.valid_hexworld()) else {
            return pass;
        };
        let Some(mouse) = event.and_then(|event| event.try_cast::<InputEventMouse>().ok()) else {
            return pass;
        };
        let options = panel.bind().options().clone();
        if options.tool == AreaTool::None {
            self.end_stroke();
            show_overlay(self.brush_instance.as_mut(), &[], HIGHLIGHT_SCALE);
            return pass;
        }
        let brush: Vec<Gd<HexworldTile>> = match find_tile_hit(&camera, mouse.get_position(), &hexworld) {
            Some(hit) => {
                let center = hit.tile.bind().position;
                hexworld
                    .bind()
                    .find_area_tiles(center, options.brush_size - 1, false)
                    .iter_shared()
                    .collect()
            }
            None => Vec::new(),
        };
        show_overlay(self.brush_instance.as_mut(), &brush, HIGHLIGHT_SCALE);

        let button = mouse.clone().try_cast::<InputEventMouseButton>().ok();
        let left_button = button.filter(|b| b.get_button_index() == MouseButton::LEFT);
        let left_held = mouse.get_button_mask().is_set(MouseButtonMask::LEFT);
        match &left_button {
            Some(button) if button.is_pressed() => self.stroke_start = self.read_tiles(),
            Some(_) => self.end_stroke(),
            // released outside of the viewport
            None if !left_held => self.end_stroke(),
            None => {}
        }
        if self.stroke_start.is_some() {
            let inside = (options.tool == AreaTool::Paint) != mouse.is_ctrl_pressed();
            self.paint(&brush, inside);
        }

        // left clicks and drags never reach the editor, so the area doesn't
        // get deselected (or box selection started)
        if left_button.is_some() || left_held {
            AfterGuiInput::STOP.ord()
        } else {
            pass
        }
    }
}

impl HexworldAreaPlugin {
    fn valid_node(&self) -> Option<Gd<Node>> {
        self.node.as_ref().filter(|node| node.is_instance_valid()).cloned()
    }

    fn valid_hexworld(&self) -> Option<Gd<Hexworld>> {
        self.hexworld
            .as_ref()
            .filter(|hexworld| hexworld.is_instance_valid() && hexworld.is_inside_tree())
            .cloned()
    }

    /// Text of the edited node's tiles.
    fn read_tiles(&self) -> Option<String> {
        let value = self.valid_node()?.get(TILES_PROPERTY);
        Some(
            value
                .try_to::<GString>()
                .map(|text| text.to_string())
                .unwrap_or_default(),
        )
    }

    fn write_tiles(&mut self, text: &str) {
        if let Some(mut node) = self.valid_node() {
            node.set(TILES_PROPERTY, &GString::from(text).to_variant());
        }
        self.redraw();
    }

    /// Add tiles to the area or remove them from it.
    fn paint(&mut self, brush: &[Gd<HexworldTile>], inside: bool) {
        let Some(text) = self.read_tiles() else {
            return;
        };
        let mut tiles = AreaTiles::parse(&text);
        let mut changed = false;
        for tile in brush {
            let position = tile.bind().position;
            changed |= tiles.set(position.x, position.z, inside);
        }
        if changed {
            self.write_tiles(&tiles.to_text());
        }
    }

    /// Store the current click/drag in undo history as single step.
    fn end_stroke(&mut self) {
        if let Some(before) = self.stroke_start.take() {
            self.commit("Paint hexworld area", &before);
        }
    }

    /// Store the change of the tiles from `before` in undo history.
    fn commit(&mut self, action: &str, before: &str) {
        let (Some(node), Some(after)) = (self.valid_node(), self.read_tiles()) else {
            return;
        };
        if after == before {
            return;
        }
        let Some(mut history) = self.base_mut().get_undo_redo() else {
            return;
        };
        let object: Gd<Object> = node.upcast();
        history.create_action(action);
        history.add_do_property(&object, TILES_PROPERTY, &GString::from(after.as_str()).to_variant());
        history.add_undo_property(&object, TILES_PROPERTY, &GString::from(before).to_variant());
        history.commit_action();
    }

    /// Show the node's tiles unless they are shown already.
    fn redraw(&mut self) {
        let Some(text) = self.read_tiles() else {
            return;
        };
        if self.drawn.as_ref() == Some(&text) {
            return;
        }
        let tiles = AreaTiles::parse(&text);
        self.drawn = Some(text);
        let hexworld = self.valid_hexworld();
        let status = match &hexworld {
            None => "No Hexworld in the scene".to_owned(),
            Some(_) if tiles.is_empty() => "No tiles".to_owned(),
            Some(_) => format!("Tiles: {}", tiles.len()),
        };
        let existing: Vec<Gd<HexworldTile>> = match &hexworld {
            Some(hexworld) => {
                let hexworld = hexworld.bind();
                tiles
                    .iter()
                    .filter_map(|(x, z)| hexworld.find_tile(Vector3i::new(x, 0, z)))
                    .collect()
            }
            None => Vec::new(),
        };
        show_overlay(self.area_instance.as_mut(), &existing, AREA_SCALE);
        if let Some(panel) = &mut self.panel {
            panel.bind_mut().set_status(&status);
        }
    }
}

/// Whether the object is a node with paintable tiles. Asked by property, not
/// class: Rust classes of games can't extend [`area::HexworldArea`], and in
/// the editor they are placeholders without methods.
fn is_area(object: &Gd<Object>) -> bool {
    object.is_class("Node")
        && object.get_property_list().iter_shared().any(|property| {
            property
                .get("name")
                .is_some_and(|name| name.to_string() == TILES_PROPERTY)
        })
}
