//! [`HexworldMaterial`]: set of textures tiles are drawn with.

use std::cell::RefCell;
use std::collections::HashMap;

use godot::classes::image::{Format, Interpolation};
use godot::classes::{
    DirAccess, IRefCounted, Image, ProjectSettings, RefCounted, ResourceLoader, Texture2D, Texture2DArray,
};
use godot::global::Error;
use godot::prelude::*;

/// Project setting with the directory containing material directories. A
/// path segment may be `*`: every directory there is searched (e.g.
/// `res://packages/*/tiles`).
pub const SETTING_DIRECTORY: &str = "hexworld/materials/directory";

pub const DEFAULT_DIRECTORY: &str = "res://resources/hexworld_textures";

/// Number of texture slots of a material.
pub const SLOT_COUNT: usize = 5;

pub const SLOT_ALBEDO: usize = 0;
pub const SLOT_SIDE_ALBEDO: usize = 1;
pub const SLOT_TOP_ALBEDO: usize = 2;
pub const SLOT_NORMAL: usize = 3;
pub const SLOT_SIDE_NORMAL: usize = 4;

/// Image file name (without extension) of each slot inside material directory.
pub const SLOT_FILES: [&str; SLOT_COUNT] = ["albedo", "side_albedo", "top_albedo", "normal", "side_normal"];

/// Tile shader uniform the slot's texture array is bound to.
pub const SLOT_UNIFORMS: [&str; SLOT_COUNT] = [
    "texture_albedo",
    "texture_side_albedo",
    "texture_top_albedo",
    "texture_normal",
    "texture_side_normal",
];

/// Slots which may be missing in material directory.
const OPTIONAL_SLOTS: [usize; 2] = [SLOT_NORMAL, SLOT_SIDE_NORMAL];

const NORMAL_SLOTS: [usize; 2] = [SLOT_NORMAL, SLOT_SIDE_NORMAL];

const IMAGE_EXTENSIONS: [&str; 7] = ["png", "webp", "jpg", "jpeg", "tga", "bmp", "svg"];

/// Size of images generated for missing textures.
const PLACEHOLDER_SIZE: Vector2i = Vector2i::new(32, 32);

thread_local! {
    /// Loaded materials by name, None for names that failed to load.
    static CACHE: RefCell<HashMap<String, Option<Gd<HexworldMaterial>>>> = RefCell::new(HashMap::new());
    static PLACEHOLDER: RefCell<Option<Gd<HexworldMaterial>>> = const { RefCell::new(None) };
    /// Cached result of list_available, None until listed.
    static AVAILABLE: RefCell<Option<Vec<StringName>>> = const { RefCell::new(None) };
}

/// Release Godot objects kept in statics.
pub fn clear_static_state() {
    CACHE.with(|cache| cache.borrow_mut().clear());
    PLACEHOLDER.with(|placeholder| placeholder.borrow_mut().take());
    AVAILABLE.with(|available| available.borrow_mut().take());
}

/// Directory containing material directories.
pub fn directory() -> GString {
    ProjectSettings::singleton()
        .get_setting_ex(SETTING_DIRECTORY)
        .default_value(&DEFAULT_DIRECTORY.to_variant())
        .done()
        .try_to::<GString>()
        .unwrap_or_else(|_| DEFAULT_DIRECTORY.into())
}

/// Directories containing material directories: [`directory`] with its `*`
/// segments expanded to the directories found there, sorted.
pub fn directories() -> Vec<String> {
    let directory = directory().to_string();
    let (scheme, path) = match directory.split_once("://") {
        Some((scheme, path)) => (format!("{scheme}://"), path),
        None => (String::new(), directory.as_str()),
    };
    if !path.split('/').any(|segment| segment == "*") {
        return vec![directory];
    }
    let mut found = vec![scheme];
    for segment in path.split('/').filter(|segment| !segment.is_empty()) {
        found = found
            .iter()
            .flat_map(|base| {
                if segment == "*" {
                    list_subdirectories(base)
                        .iter()
                        .map(|name| path_join(base, name))
                        .collect()
                } else {
                    vec![path_join(base, segment)]
                }
            })
            .collect();
    }
    found.retain(|dir| DirAccess::dir_exists_absolute(dir));
    found
}

/// Names of the directories in `dir`, sorted. Unlike DirAccess, this works
/// in exported projects too.
fn list_subdirectories(dir: &str) -> Vec<String> {
    let mut names: Vec<String> = ResourceLoader::singleton()
        .list_directory(dir)
        .as_slice()
        .iter()
        .filter_map(|entry| entry.to_string().strip_suffix('/').map(str::to_owned))
        .collect();
    names.sort();
    names
}

/// Directory of the material `name`, None if there is none.
fn material_directory(name: &str) -> Option<String> {
    directories()
        .iter()
        .map(|dir| path_join(dir, name))
        .find(|dir| DirAccess::dir_exists_absolute(dir))
}

/// Names of all material directories, sorted, see
/// [`HexworldMaterial::list_available`].
pub fn list_available(refresh: bool) -> Vec<StringName> {
    AVAILABLE.with(|available| {
        let mut available = available.borrow_mut();
        if available.is_none() || refresh {
            *available = Some(scan_available());
        }
        available.clone().unwrap_or_default()
    })
}

/// Material of given name, None if it doesn't exist or lacks required
/// textures.
pub fn find(material_name: &StringName) -> Option<Gd<HexworldMaterial>> {
    if material_name.is_empty() {
        return None;
    }
    let key = material_name.to_string();
    if let Some(cached) = CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
        return cached;
    }
    // loading happens outside of the cache borrow, it calls into Godot
    let mut material = HexworldMaterial::create(material_name.clone());
    let ok = material.bind_mut().load();
    let loaded = ok.then_some(material);
    CACHE.with(|cache| cache.borrow_mut().insert(key, loaded.clone()));
    loaded
}

/// Material drawn in place of materials that failed to load.
pub fn placeholder() -> Gd<HexworldMaterial> {
    if let Some(placeholder) = PLACEHOLDER.with(|p| p.borrow().clone()) {
        return placeholder;
    }
    let mut placeholder = HexworldMaterial::create(StringName::default());
    {
        let mut material = placeholder.bind_mut();
        let magenta = filled_image(PLACEHOLDER_SIZE, Color::MAGENTA);
        material.images[SLOT_ALBEDO] = Some(magenta.clone());
        material.images[SLOT_SIDE_ALBEDO] = Some(magenta);
        material.images[SLOT_TOP_ALBEDO] = Some(filled_image(PLACEHOLDER_SIZE, Color::from_rgba(0., 0., 0., 0.)));
        material.is_placeholder = true;
    }
    PLACEHOLDER.with(|p| *p.borrow_mut() = Some(placeholder.clone()));
    placeholder
}

/// Texture arrays of all slots, see [`HexworldMaterial::create_texture_arrays`].
pub fn create_texture_arrays(materials: &[Gd<HexworldMaterial>]) -> Vec<(usize, Gd<Texture2DArray>)> {
    let mut out = Vec::new();
    if materials.is_empty() {
        return out;
    }
    let size = find_reference_size(materials);
    for (slot, file) in SLOT_FILES.iter().enumerate() {
        let mut array = Texture2DArray::new_gd();
        let images: Array<Gd<Image>> = create_layer_images(materials, slot, size).into_iter().collect();
        let err = array.create_from_images(&images);
        if err != Error::OK {
            godot_error!("HexworldMaterial: failed to create texture array for {file} ({err:?})");
        }
        out.push((slot, array));
    }
    out
}

/// See [`HexworldMaterial::create_layer_images`].
pub fn create_layer_images(materials: &[Gd<HexworldMaterial>], slot: usize, size: Vector2i) -> Vec<Gd<Image>> {
    materials
        .iter()
        .map(|material| material.bind().prepare_layer_image(slot, size))
        .collect()
}

/// Whether given name can be used for a material, see
/// [`HexworldMaterial::is_valid_name`].
pub fn is_valid_name(material_name: &str) -> bool {
    // same as regex ^[^#\s]\S*$
    let is_space = |c: char| c.is_ascii_whitespace() || c == '\x0b';
    match material_name.chars().next() {
        None => false,
        Some(first) => first != '#' && !material_name.chars().any(is_space),
    }
}

/// Godot's `String.path_join`.
pub fn path_join(base: &str, file: &str) -> String {
    if base.is_empty() {
        file.to_string()
    } else if base.ends_with('/') || file.starts_with('/') {
        format!("{base}{file}")
    } else {
        format!("{base}/{file}")
    }
}

fn scan_available() -> Vec<StringName> {
    let mut names: Vec<String> = Vec::new();
    for dir in directories() {
        if !DirAccess::dir_exists_absolute(&dir) {
            continue;
        }
        for name in list_subdirectories(&dir) {
            if !is_valid_name(&name) {
                godot_warn!(
                    "HexworldMaterial: '{name}' is not a valid material name, it must not contain whitespace or start with #"
                );
            } else if names.contains(&name) {
                godot_warn!("HexworldMaterial: another material is named '{name}' too, {dir}/{name} is not used");
            } else {
                names.push(name);
            }
        }
    }
    names.sort();
    names.iter().map(StringName::from).collect()
}

fn find_reference_size(materials: &[Gd<HexworldMaterial>]) -> Vector2i {
    for material in materials {
        let material = material.bind();
        if !material.is_placeholder
            && let Some(albedo) = &material.images[SLOT_ALBEDO]
        {
            return albedo.get_size();
        }
    }
    PLACEHOLDER_SIZE
}

fn filled_image(size: Vector2i, color: Color) -> Gd<Image> {
    let mut image = Image::create_empty(size.x, size.y, false, Format::RGBA8).expect("image can be created");
    image.fill(color);
    image
}

/// Set of textures a [HexworldTile] is drawn with. Each material is a
/// directory inside [method get_directories] named after the material, holding
/// one image per slot (see [constant SLOT_COUNT]) named by
/// [method get_slot_file] (e.g. `grass/albedo.png`). Normal maps are optional
/// and default to flat normals.
/// [br][br]
/// `albedo` is repeated over the tile top, `side_albedo` over its sides and
/// `top_albedo` is drawn once at the top edge of the sides, over
/// `side_albedo` (which shows through its transparent parts).
/// [br][br]
/// Hexworld combines textures of all its materials into one [Texture2DArray]
/// per slot (see [method create_texture_arrays]), so tiles of any material
/// are drawn by a single multimesh and the shader can blend them.
#[derive(GodotClass)]
#[class(init, tool, base=RefCounted)]
pub struct HexworldMaterial {
    /// Name of the material, which is also name of its directory.
    #[var]
    pub name: StringName,

    /// Loaded images, optional slots are missing when there is no image for
    /// them.
    images: [Option<Gd<Image>>; SLOT_COUNT],

    /// Textures the images were loaded from, see [method get_texture].
    textures: [Option<Gd<Texture2D>>; SLOT_COUNT],

    is_placeholder: bool,

    base: Base<RefCounted>,
}

impl HexworldMaterial {
    fn create(name: StringName) -> Gd<Self> {
        Gd::from_init_fn(|base| Self {
            name,
            images: Default::default(),
            textures: Default::default(),
            is_placeholder: false,
            base,
        })
    }

    /// Path of the image file of given slot in the material's directory
    /// `dir`, None if there is none.
    fn slot_path(dir: &str, slot: usize) -> Option<String> {
        let base = path_join(dir, SLOT_FILES[slot]);
        let mut loader = ResourceLoader::singleton();
        IMAGE_EXTENSIONS
            .iter()
            .map(|ext| format!("{base}.{ext}"))
            .find(|path| loader.exists(path))
    }

    /// Load images of all slots, returns false if any required one is missing.
    fn load(&mut self) -> bool {
        let Some(dir) = material_directory(&self.name.to_string()) else {
            godot_warn!(
                "HexworldMaterial: material '{}' not found in {}",
                self.name,
                directory()
            );
            return false;
        };
        for slot in 0..SLOT_COUNT {
            let Some(path) = Self::slot_path(&dir, slot) else {
                if OPTIONAL_SLOTS.contains(&slot) {
                    continue;
                }
                godot_warn!(
                    "HexworldMaterial: material '{}' has no {} texture",
                    self.name,
                    SLOT_FILES[slot]
                );
                return false;
            };
            let texture = try_load::<Texture2D>(&path).ok();
            let Some(image) = texture.as_ref().and_then(|texture| texture.get_image()) else {
                godot_warn!("HexworldMaterial: failed to load image '{path}'");
                return false;
            };
            self.textures[slot] = texture;
            self.images[slot] = Some(image);
        }
        true
    }

    /// Image of given slot converted to a format usable as texture array
    /// layer.
    fn prepare_layer_image(&self, slot: usize, size: Vector2i) -> Gd<Image> {
        let mut image = match &self.images[slot] {
            Some(source) => source.duplicate_resource(),
            None => filled_image(size, Color::from_rgb(0.5, 0.5, 1.)),
        };
        if image.is_compressed() {
            image.decompress();
        }
        image.clear_mipmaps();
        image.convert(Format::RGBA8);
        if image.get_size() != size {
            godot_warn!(
                "HexworldMaterial: {} texture of '{}' is {}, resizing to {}",
                SLOT_FILES[slot],
                self.name,
                image.get_size(),
                size
            );
            image
                .resize_ex(size.x, size.y)
                .interpolation(Interpolation::NEAREST)
                .done();
        }
        image
            .generate_mipmaps_ex()
            .renormalize(NORMAL_SLOTS.contains(&slot))
            .done();
        image
    }
}

/// Slot index from a Godot int, None (with an error) when out of range.
fn checked_slot(slot: i64) -> Option<usize> {
    let valid = (0..SLOT_COUNT as i64).contains(&slot);
    if !valid {
        godot_error!("HexworldMaterial: invalid slot {slot}");
    }
    valid.then_some(slot as usize)
}

#[godot_api]
impl HexworldMaterial {
    /// Top of the tile, repeated.
    #[constant]
    const SLOT_ALBEDO: i64 = SLOT_ALBEDO as i64;

    /// Sides of the tile, repeated.
    #[constant]
    const SLOT_SIDE_ALBEDO: i64 = SLOT_SIDE_ALBEDO as i64;

    /// Top edge of the sides, drawn once over the side albedo.
    #[constant]
    const SLOT_TOP_ALBEDO: i64 = SLOT_TOP_ALBEDO as i64;

    #[constant]
    const SLOT_NORMAL: i64 = SLOT_NORMAL as i64;

    #[constant]
    const SLOT_SIDE_NORMAL: i64 = SLOT_SIDE_NORMAL as i64;

    /// Number of texture slots, slots are 0 to SLOT_COUNT - 1.
    #[constant]
    const SLOT_COUNT: i64 = SLOT_COUNT as i64;

    /// Directory containing material directories (project setting
    /// `hexworld/materials/directory`), as set: segments may be `*`, see
    /// [method get_directories].
    #[func]
    pub fn get_directory() -> GString {
        directory()
    }

    /// The directories materials are looked for in: [method get_directory]
    /// with each `*` segment replaced by the directories found there
    /// (`res://packages/*/tiles`: the `tiles` of every package), sorted.
    /// The first one having a material of a name wins.
    #[func]
    pub fn get_directories() -> PackedStringArray {
        directories().iter().map(GString::from).collect()
    }

    /// Image file name (without extension) of given slot inside a material
    /// directory.
    #[func]
    pub fn get_slot_file(slot: i64) -> GString {
        checked_slot(slot)
            .map(|slot| SLOT_FILES[slot].into())
            .unwrap_or_default()
    }

    /// Tile shader uniform the slot's texture array is bound to.
    #[func]
    pub fn get_slot_uniform(slot: i64) -> StringName {
        checked_slot(slot)
            .map(|slot| SLOT_UNIFORMS[slot].into())
            .unwrap_or_default()
    }

    /// Names of all material directories, sorted. Cached until
    /// [method clear_cache] or until called with refresh.
    #[func]
    pub fn list_available(#[opt(default = false)] refresh: bool) -> Array<StringName> {
        list_available(refresh).into_iter().collect()
    }

    /// Whether given name can be used for a material. Names are stored in
    /// [member Hexworld.tile_data] lines, so they can't contain whitespace or
    /// start with `#` (which marks colors there).
    #[func]
    pub fn is_valid_name(material_name: GString) -> bool {
        is_valid_name(&material_name.to_string())
    }

    /// Get material of given name, or null if its directory doesn't exist or
    /// lacks required textures. Loaded materials are cached until
    /// [method clear_cache].
    #[func]
    pub fn find(material_name: StringName) -> Option<Gd<HexworldMaterial>> {
        find(&material_name)
    }

    /// Forget loaded and listed materials, so changed textures and directories
    /// get loaded again.
    #[func]
    pub fn clear_cache() {
        CACHE.with(|cache| cache.borrow_mut().clear());
        AVAILABLE.with(|available| available.borrow_mut().take());
    }

    /// Material drawn in place of materials that failed to load.
    #[func]
    pub fn get_placeholder() -> Gd<HexworldMaterial> {
        placeholder()
    }

    /// Create one texture array per slot (keys are slots) whose layer `n`
    /// contains the slot's texture of `materials[n]`. Missing normal maps are
    /// replaced by flat normals. All textures are expected to have the same
    /// size, mismatching ones are resized.
    #[func]
    pub fn create_texture_arrays(materials: Array<Gd<HexworldMaterial>>) -> Dictionary<i64, Gd<Texture2DArray>> {
        let materials: Vec<_> = materials.iter_shared().collect();
        let mut out = Dictionary::new();
        for (slot, array) in create_texture_arrays(&materials) {
            out.set(slot as i64, &array);
        }
        out
    }

    /// Images of given slot of each material converted to the same format and
    /// given size with mipmaps, as required by [Texture2DArray] layers.
    #[func]
    pub fn create_layer_images(materials: Array<Gd<HexworldMaterial>>, slot: i64, size: Vector2i) -> Array<Gd<Image>> {
        let Some(slot) = checked_slot(slot) else {
            return Array::new();
        };
        let materials: Vec<_> = materials.iter_shared().collect();
        create_layer_images(&materials, slot, size).into_iter().collect()
    }

    /// Texture of given slot as imported, or null if the slot has none (or
    /// this is the placeholder material).
    #[func]
    pub fn get_texture(&self, slot: i64) -> Option<Gd<Texture2D>> {
        checked_slot(slot).and_then(|slot| self.textures[slot].clone())
    }

    /// Path of the image file of given slot, empty if there is none.
    #[func]
    pub fn find_slot_path(&self, slot: i64) -> GString {
        checked_slot(slot)
            .zip(material_directory(&self.name.to_string()))
            .and_then(|(slot, dir)| Self::slot_path(&dir, slot))
            .map(|path| GString::from(path.as_str()))
            .unwrap_or_default()
    }
}

#[godot_api]
impl IRefCounted for HexworldMaterial {
    fn to_string(&self) -> GString {
        GString::from(format!("<HexworldMaterial_{}#{}>", self.name, self.base().instance_id()).as_str())
    }
}
