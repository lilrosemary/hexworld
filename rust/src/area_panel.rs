//! [`HexworldAreaEditor`]: bottom panel with the tools painting an area's
//! tiles.

use godot::classes::{Button, IVBoxContainer, Label, SpinBox, VBoxContainer};
use godot::prelude::*;

/// Tool applied by left click in the 3D viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AreaTool {
    /// No tool, viewport clicks work as usual (e.g. selecting nodes)
    #[default]
    None,
    /// Add hovered tiles to the area (Ctrl: remove)
    Paint,
    /// Remove hovered tiles from the area (Ctrl: add)
    Erase,
}

/// Values of the panel's options, kept by the plugin while there is no panel.
#[derive(Clone, Debug)]
pub struct AreaToolOptions {
    pub tool: AreaTool,
    /// Radius of the area affected by the tools, 1 = single tile
    pub brush_size: i64,
}

impl Default for AreaToolOptions {
    fn default() -> Self {
        Self {
            tool: AreaTool::None,
            brush_size: 1,
        }
    }
}

/// Bottom panel of the editor plugin painting areas ([HexworldArea]), root
/// of `hexworld_area_editor.tscn`.
#[derive(GodotClass)]
#[class(init, tool, base=VBoxContainer)]
pub struct HexworldAreaEditor {
    options: AreaToolOptions,

    #[init(node = "%NoneTool")]
    none_button: OnReady<Gd<Button>>,
    #[init(node = "%PaintTool")]
    paint_button: OnReady<Gd<Button>>,
    #[init(node = "%EraseTool")]
    erase_button: OnReady<Gd<Button>>,
    #[init(node = "%BrushSize")]
    brush_size_input: OnReady<Gd<SpinBox>>,
    #[init(node = "%Status")]
    status_label: OnReady<Gd<Label>>,
    #[init(node = "%Clear")]
    clear_button: OnReady<Gd<Button>>,

    base: Base<VBoxContainer>,
}

#[godot_api]
impl HexworldAreaEditor {
    /// Emitted when user asks to remove all tiles of the area.
    #[signal]
    pub fn clear_requested();
}

impl HexworldAreaEditor {
    pub fn options(&self) -> &AreaToolOptions {
        &self.options
    }

    /// Set all options at once.
    pub fn set_options(&mut self, options: AreaToolOptions) {
        self.options = options;
        self.update_ui();
    }

    pub fn set_status(&mut self, text: &str) {
        if self.base().is_node_ready() {
            self.status_label.set_text(text);
        }
    }

    fn set_tool(&mut self, tool: AreaTool) {
        self.options.tool = tool;
        self.update_ui();
    }

    fn update_ui(&mut self) {
        if !self.base().is_node_ready() {
            return;
        }
        let tool = self.options.tool;
        self.none_button.set_pressed_no_signal(tool == AreaTool::None);
        self.paint_button.set_pressed_no_signal(tool == AreaTool::Paint);
        self.erase_button.set_pressed_no_signal(tool == AreaTool::Erase);
        self.brush_size_input
            .set_value_no_signal(self.options.brush_size as f64);
    }
}

#[godot_api]
impl IVBoxContainer for HexworldAreaEditor {
    fn ready(&mut self) {
        let this = self.to_gd();
        let buttons = [
            (&*self.none_button, AreaTool::None),
            (&*self.paint_button, AreaTool::Paint),
            (&*self.erase_button, AreaTool::Erase),
        ];
        for (button, tool) in buttons {
            button
                .signals()
                .pressed()
                .connect_other(&this, move |editor| editor.set_tool(tool));
        }
        self.brush_size_input
            .signals()
            .value_changed()
            .connect_other(&this, |editor, value: f64| editor.options.brush_size = value as i64);
        self.clear_button.signals().pressed().connect_other(&this, |editor| {
            editor.base_mut().emit_signal("clear_requested", &[]);
        });
        self.update_ui();
    }
}
