//! [`HexworldEditor`]: bottom panel with hexworld editing tools and their
//! options.

use godot::classes::control::SizeFlags;
use godot::classes::{Button, CheckBox, Control, EditorInspector, IVBoxContainer, ItemList, SpinBox, VBoxContainer};
use godot::global::randi;
use godot::prelude::*;

use crate::hexworld::Hexworld;
use crate::material;
use crate::slope::{self, SlopeOptions};

/// Seeds picked by the New seed button are below this.
const MAX_SEED: i64 = 10000;

/// Tool applied by left click in the 3D viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    /// No tool, viewport clicks work as usual (e.g. selecting nodes)
    #[default]
    None,
    /// Add tiles to empty space next to existing tiles
    Add,
    /// Remove hovered tiles
    Remove,
    /// Set y coordinate of hovered tiles to target_height
    SetHeight,
    /// Add height_delta to y coordinate of hovered tiles
    ShiftHeight,
    /// Reshape the step between hovered tiles into a slope
    Slope,
    /// Set material of hovered tiles to current_material
    Paint,
    /// Set HexworldTile.transition of hovered tiles to transition
    Transition,
}

/// Values of the panel's options, kept by the plugin while there is no panel.
#[derive(Clone, Debug)]
pub struct ToolOptions {
    /// Tool applied by left click in the 3D viewport. While any tool but None
    /// is selected, left clicks in the viewport never reach the editor
    /// selection.
    pub tool: Tool,
    /// Radius of the area affected by the tools, 1 = single tile
    pub brush_size: i64,
    /// Y coordinate tiles are set to by the SetHeight tool
    pub target_height: i64,
    /// Change of y coordinate applied by the ShiftHeight tool
    pub height_delta: i64,
    /// How the Slope tool reshapes tiles
    pub slope: SlopeOptions,
    /// Name of the material new tiles get and the Paint tool applies. Empty
    /// means the hexworld's default material.
    pub material: StringName,
    /// Value of HexworldTile.transition the Transition tool applies
    pub transition: bool,
}

impl Default for ToolOptions {
    fn default() -> Self {
        Self {
            tool: Tool::None,
            brush_size: 1,
            target_height: 0,
            height_delta: 1,
            slope: SlopeOptions::default(),
            material: StringName::default(),
            transition: true,
        }
    }
}

/// Bottom panel of the hexworld editor plugin with editing tools and their
/// options, root of `hexworld_editor.tscn`.
#[derive(GodotClass)]
#[class(init, tool, base=VBoxContainer)]
pub struct HexworldEditor {
    /// Hexworld being edited.
    #[var]
    pub hexworld: Option<Gd<Hexworld>>,

    options: ToolOptions,

    #[init(node = "%NoneTool")]
    none_button: OnReady<Gd<Button>>,
    #[init(node = "%AddTool")]
    add_button: OnReady<Gd<Button>>,
    #[init(node = "%RemoveTool")]
    remove_button: OnReady<Gd<Button>>,
    #[init(node = "%SetHeightTool")]
    set_height_button: OnReady<Gd<Button>>,
    #[init(node = "%ShiftHeightTool")]
    shift_height_button: OnReady<Gd<Button>>,
    #[init(node = "%SlopeTool")]
    slope_button: OnReady<Gd<Button>>,
    #[init(node = "%PaintTool")]
    paint_button: OnReady<Gd<Button>>,
    #[init(node = "%TransitionTool")]
    transition_button: OnReady<Gd<Button>>,
    #[init(node = "%BrushSize")]
    brush_size_input: OnReady<Gd<SpinBox>>,
    #[init(node = "%HeightRow")]
    height_row: OnReady<Gd<Control>>,
    #[init(node = "%Height")]
    height_input: OnReady<Gd<SpinBox>>,
    #[init(node = "%DeltaRow")]
    delta_row: OnReady<Gd<Control>>,
    #[init(node = "%Delta")]
    delta_input: OnReady<Gd<SpinBox>>,
    #[init(node = "%SlopeRow")]
    slope_row: OnReady<Gd<Control>>,
    #[init(node = "%SlopeWidth")]
    slope_width_input: OnReady<Gd<SpinBox>>,
    #[init(node = "%SlopeVariation")]
    slope_variation_input: OnReady<Gd<SpinBox>>,
    #[init(node = "%SlopeRoughness")]
    slope_roughness_input: OnReady<Gd<SpinBox>>,
    #[init(node = "%SlopeSeed")]
    slope_seed_input: OnReady<Gd<SpinBox>>,
    #[init(node = "%SlopeNewSeed")]
    slope_new_seed_button: OnReady<Gd<Button>>,
    #[init(node = "%SlopeResetCurve")]
    slope_reset_curve_button: OnReady<Gd<Button>>,
    #[init(node = "%SlopeCurve")]
    slope_curve_parent: OnReady<Gd<Control>>,
    #[init(node = "%TransitionRow")]
    transition_row: OnReady<Gd<Control>>,
    #[init(node = "%Transition")]
    transition_input: OnReady<Gd<CheckBox>>,
    #[init(node = "%MaterialRow")]
    material_row: OnReady<Gd<Control>>,
    #[init(node = "%Materials")]
    materials_list: OnReady<Gd<ItemList>>,
    #[init(node = "%ReloadMaterials")]
    reload_materials_button: OnReady<Gd<Button>>,

    base: Base<VBoxContainer>,
}

#[godot_api]
impl HexworldEditor {
    /// Emitted when user asks to load material textures again.
    #[signal]
    pub fn reload_materials_requested();

    /// Fill the material palette with currently available materials.
    #[func]
    pub fn refresh_materials(&mut self) {
        if !self.base().is_node_ready() {
            return;
        }
        self.materials_list.clear();
        for material_name in material::list_available(false) {
            let hex_material = material::find(&material_name);
            let icon = hex_material
                .as_ref()
                .and_then(|material| material.bind().get_texture(material::SLOT_ALBEDO as i64));
            let mut list = self.materials_list.clone();
            let idx = list
                .add_item_ex(&GString::from(&material_name))
                .icon(icon.as_ref())
                .done();
            list.set_item_metadata(idx, &material_name.to_variant());
            if hex_material.is_none() {
                list.set_item_tooltip(idx, &format!("{material_name} (failed to load, see output)"));
            }
        }
        self.update_ui();
    }
}

impl HexworldEditor {
    pub fn options(&self) -> &ToolOptions {
        &self.options
    }

    /// Set all options at once.
    pub fn set_options(&mut self, options: ToolOptions) {
        self.options = options;
        self.update_ui();
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.options.tool = tool;
        self.update_ui();
    }

    pub fn set_target_height(&mut self, height: i64) {
        self.options.target_height = height;
        self.update_ui();
    }

    pub fn set_material(&mut self, material_name: StringName) {
        self.options.material = material_name;
        self.update_ui();
    }

    pub fn set_transition(&mut self, transition: bool) {
        self.options.transition = transition;
        self.update_ui();
    }

    /// Name of the material the tools use, resolving the default.
    pub fn effective_material(&self) -> StringName {
        if !self.options.material.is_empty() {
            return self.options.material.clone();
        }
        match &self.hexworld {
            Some(hexworld) => hexworld.bind().get_default_material(),
            None => StringName::default(),
        }
    }

    fn connect_slope_input(input: &Gd<SpinBox>, this: &Gd<Self>, set: fn(&mut SlopeOptions, f64)) {
        input
            .signals()
            .value_changed()
            .connect_other(this, move |editor, value: f64| {
                set(&mut editor.options.slope, value);
                editor.update_ui();
            });
    }

    /// The editor's own curve editor (an inspector of the curve), so the
    /// hexworld stays selected while the curve is edited.
    fn add_curve_editor(&mut self) {
        let Some(curve) = &self.options.slope.curve else {
            return;
        };
        let mut inspector = EditorInspector::new_alloc();
        inspector.set_v_size_flags(SizeFlags::EXPAND_FILL);
        inspector.set_h_size_flags(SizeFlags::EXPAND_FILL);
        self.slope_curve_parent.add_child(&inspector);
        inspector.edit(curve);
    }

    fn connect_tool(button: &Gd<Button>, this: &Gd<Self>, tool: Tool) {
        button
            .signals()
            .pressed()
            .connect_other(this, move |editor| editor.set_tool(tool));
    }

    fn update_ui(&mut self) {
        if !self.base().is_node_ready() {
            return;
        }
        let options = self.options.clone();
        let buttons = [
            (&mut self.none_button, Tool::None),
            (&mut self.add_button, Tool::Add),
            (&mut self.remove_button, Tool::Remove),
            (&mut self.set_height_button, Tool::SetHeight),
            (&mut self.shift_height_button, Tool::ShiftHeight),
            (&mut self.slope_button, Tool::Slope),
            (&mut self.paint_button, Tool::Paint),
            (&mut self.transition_button, Tool::Transition),
        ];
        for (button, tool) in buttons {
            button.set_pressed_no_signal(options.tool == tool);
        }
        self.transition_input.set_pressed_no_signal(options.transition);
        self.transition_row.set_visible(options.tool == Tool::Transition);
        self.brush_size_input.set_value_no_signal(options.brush_size as f64);
        self.height_input.set_value_no_signal(options.target_height as f64);
        self.height_row.set_visible(options.tool == Tool::SetHeight);
        self.delta_input.set_value_no_signal(options.height_delta as f64);
        self.delta_row.set_visible(options.tool == Tool::ShiftHeight);
        let slope = options.slope;
        self.slope_width_input.set_value_no_signal(slope.width as f64);
        self.slope_variation_input.set_value_no_signal(slope.variation);
        self.slope_roughness_input.set_value_no_signal(slope.roughness);
        self.slope_seed_input.set_value_no_signal(slope.seed as f64);
        self.slope_row.set_visible(options.tool == Tool::Slope);
        self.material_row
            .set_visible(matches!(options.tool, Tool::Add | Tool::Paint));
        let selected = self.effective_material().to_variant();
        let mut list = self.materials_list.clone();
        list.deselect_all();
        for idx in 0..list.get_item_count() {
            if list.get_item_metadata(idx) == selected {
                list.select(idx);
            }
        }
    }
}

#[godot_api]
impl IVBoxContainer for HexworldEditor {
    fn ready(&mut self) {
        let this = self.to_gd();
        let tool_buttons = [
            (&*self.none_button, Tool::None),
            (&*self.add_button, Tool::Add),
            (&*self.remove_button, Tool::Remove),
            (&*self.set_height_button, Tool::SetHeight),
            (&*self.shift_height_button, Tool::ShiftHeight),
            (&*self.slope_button, Tool::Slope),
            (&*self.paint_button, Tool::Paint),
            (&*self.transition_button, Tool::Transition),
        ];
        for (button, tool) in tool_buttons {
            Self::connect_tool(button, &this, tool);
        }
        self.transition_input
            .signals()
            .toggled()
            .connect_other(&this, |editor, on: bool| editor.set_transition(on));
        let list = self.materials_list.clone();
        self.materials_list
            .signals()
            .item_selected()
            .connect_other(&this, move |editor, idx: i64| {
                let material_name = list
                    .get_item_metadata(idx as i32)
                    .try_to::<StringName>()
                    .unwrap_or_default();
                editor.set_material(material_name);
            });
        self.reload_materials_button
            .signals()
            .pressed()
            .connect_other(&this, |editor| {
                // through base_mut, the plugin's handler refreshes this panel
                editor.base_mut().emit_signal("reload_materials_requested", &[]);
            });
        self.brush_size_input
            .signals()
            .value_changed()
            .connect_other(&this, |editor, value: f64| {
                editor.options.brush_size = value as i64;
                editor.update_ui();
            });
        self.height_input
            .signals()
            .value_changed()
            .connect_other(&this, |editor, value: f64| editor.set_target_height(value as i64));
        self.delta_input
            .signals()
            .value_changed()
            .connect_other(&this, |editor, value: f64| {
                editor.options.height_delta = value as i64;
                editor.update_ui();
            });
        Self::connect_slope_input(&self.slope_width_input, &this, |slope, value| {
            slope.width = value as i64
        });
        Self::connect_slope_input(&self.slope_variation_input, &this, |slope, value| {
            slope.variation = value
        });
        Self::connect_slope_input(&self.slope_roughness_input, &this, |slope, value| {
            slope.roughness = value
        });
        Self::connect_slope_input(&self.slope_seed_input, &this, |slope, value| slope.seed = value as i64);
        self.slope_new_seed_button
            .signals()
            .pressed()
            .connect_other(&this, |editor| {
                editor.options.slope.seed = randi() % MAX_SEED;
                editor.update_ui();
            });
        self.slope_reset_curve_button
            .signals()
            .pressed()
            .connect_other(&this, |editor| {
                if let Some(curve) = &mut editor.options.slope.curve {
                    slope::reset_curve(curve);
                }
            });
        self.add_curve_editor();
        self.refresh_materials();
    }
}
