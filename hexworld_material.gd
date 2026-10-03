@tool
## Set of textures a [HexworldTile] is drawn with. Each material is a
## directory inside [method get_directory] named after the material, holding
## one image per [enum Slot] named by [constant SLOT_FILES] (e.g.
## `grass/albedo.png`). Normal maps are optional and default to flat normals.
## [br][br]
## `albedo` is repeated over the tile top, `side_albedo` over its sides and
## `top_albedo` is drawn once at the top edge of the sides, over
## `side_albedo` (which shows through its transparent parts).
## [br][br]
## Hexworld combines textures of all its materials into one [Texture2DArray]
## per slot (see [method create_texture_arrays]), so tiles of any material
## are drawn by a single multimesh and the shader can blend them.
class_name HexworldMaterial
extends RefCounted

## Project setting with the directory containing material directories.
const SETTING_DIRECTORY := "hexworld/materials/directory"

const DEFAULT_DIRECTORY := "res://resources/hexworld_textures"

## Image file name (without extension) of each slot inside material directory.
const SLOT_FILES: Dictionary[Slot, String] = {
	Slot.ALBEDO: "albedo",
	Slot.SIDE_ALBEDO: "side_albedo",
	Slot.TOP_ALBEDO: "top_albedo",
	Slot.NORMAL: "normal",
	Slot.SIDE_NORMAL: "side_normal",
}

## Tile shader uniform the slot's texture array is bound to.
const SLOT_UNIFORMS: Dictionary[Slot, StringName] = {
	Slot.ALBEDO: &"texture_albedo",
	Slot.SIDE_ALBEDO: &"texture_side_albedo",
	Slot.TOP_ALBEDO: &"texture_top_albedo",
	Slot.NORMAL: &"texture_normal",
	Slot.SIDE_NORMAL: &"texture_side_normal",
}

## Slots which may be missing in material directory.
const OPTIONAL_SLOTS: Array[Slot] = [Slot.NORMAL, Slot.SIDE_NORMAL]

const NORMAL_SLOTS: Array[Slot] = [Slot.NORMAL, Slot.SIDE_NORMAL]

const IMAGE_EXTENSIONS: Array[String] = ["png", "webp", "jpg", "jpeg", "tga", "bmp", "svg"]

## Size of images generated for missing textures.
const PLACEHOLDER_SIZE := Vector2i(32, 32)

## Loaded materials by name, null for names that failed to load.
static var _cache: Dictionary[StringName, HexworldMaterial] = {}

static var _placeholder: HexworldMaterial

## Cached result of [method list_available], null until listed.
static var _available: Variant = null


## Directory containing material directories.
static func get_directory() -> String:
	return ProjectSettings.get_setting(SETTING_DIRECTORY, DEFAULT_DIRECTORY)


## Names of all material directories, sorted. Cached until
## [method clear_cache] or until called with refresh.
static func list_available(refresh: bool = false) -> Array[StringName]:
	if _available == null or refresh:
		var out: Array[StringName]
		var dir := get_directory()
		if DirAccess.dir_exists_absolute(dir):
			# unlike DirAccess, this works in exported projects too
			for entry in ResourceLoader.list_directory(dir):
				if not entry.ends_with("/"):
					continue
				var material_name := entry.trim_suffix("/")
				if is_valid_name(material_name):
					out.append(StringName(material_name))
				else:
					push_warning("HexworldMaterial: '%s' is not a valid material name, it must not contain whitespace or start with #" % material_name)
		out.sort_custom(func (a: StringName, b: StringName) -> bool: return a < b)
		_available = out
	var available: Array[StringName] = _available
	return available.duplicate()


## Whether given name can be used for a material. Names are stored in
## [member Hexworld.tile_data] lines, so they can't contain whitespace or start
## with `#` (which marks colors there).
static func is_valid_name(material_name: String) -> bool:
	return RegEx.create_from_string("^[^#\\s]\\S*$").search(material_name) != null


## Get material of given name, or null if its directory doesn't exist or lacks
## required textures. Loaded materials are cached until [method clear_cache].
static func find(material_name: StringName) -> HexworldMaterial:
	if not material_name:
		return null
	if not _cache.has(material_name):
		var material := HexworldMaterial.new(material_name)
		_cache[material_name] = material if material._load() else null
	return _cache[material_name]


## Forget loaded and listed materials, so changed textures and directories
## get loaded again.
static func clear_cache() -> void:
	_cache.clear()
	_available = null


## Material drawn in place of materials that failed to load.
static func get_placeholder() -> HexworldMaterial:
	if not _placeholder:
		_placeholder = HexworldMaterial.new(&"")
		var magenta := Image.create_empty(PLACEHOLDER_SIZE.x, PLACEHOLDER_SIZE.y, false, Image.FORMAT_RGBA8)
		magenta.fill(Color.MAGENTA)
		var transparent := Image.create_empty(PLACEHOLDER_SIZE.x, PLACEHOLDER_SIZE.y, false, Image.FORMAT_RGBA8)
		transparent.fill(Color.TRANSPARENT)
		_placeholder._images = {
			Slot.ALBEDO: magenta,
			Slot.SIDE_ALBEDO: magenta,
			Slot.TOP_ALBEDO: transparent,
		}
	return _placeholder


## Create one texture array per slot whose layer `n` contains the slot's
## texture of `materials[n]`. Missing normal maps are replaced by flat
## normals. All textures are expected to have the same size, mismatching ones
## are resized.
static func create_texture_arrays(materials: Array[HexworldMaterial]) -> Dictionary[Slot, Texture2DArray]:
	var out: Dictionary[Slot, Texture2DArray]
	if materials.is_empty():
		return out
	var size := _find_reference_size(materials)
	for slot: Slot in SLOT_FILES:
		var array := Texture2DArray.new()
		var err := array.create_from_images(create_layer_images(materials, slot, size))
		if err != OK:
			push_error("HexworldMaterial: failed to create texture array for %s (%s)" % [SLOT_FILES[slot], error_string(err)])
		out[slot] = array
	return out


## Images of given slot of each material converted to the same format and
## given size with mipmaps, as required by [Texture2DArray] layers.
static func create_layer_images(materials: Array[HexworldMaterial], slot: Slot, size: Vector2i) -> Array[Image]:
	var images: Array[Image]
	for material in materials:
		images.append(material._prepare_layer_image(slot, size))
	return images


static func _find_reference_size(materials: Array[HexworldMaterial]) -> Vector2i:
	for material in materials:
		if material != _placeholder:
			return material._images[Slot.ALBEDO].get_size()
	return PLACEHOLDER_SIZE


static func _create_flat_normal(size: Vector2i) -> Image:
	var image := Image.create_empty(size.x, size.y, false, Image.FORMAT_RGBA8)
	image.fill(Color(0.5, 0.5, 1.))
	return image

########## Static end

## Name of the material, which is also name of its directory.
var name: StringName

## Loaded images, optional slots are missing when there is no image for them.
var _images: Dictionary[Slot, Image]

## Textures the images were loaded from, see [method get_texture].
var _textures: Dictionary[Slot, Texture2D]


func _init(i_name: StringName) -> void:
	name = i_name


## Texture of given slot as imported, or null if the slot has none (or this
## is the placeholder material).
func get_texture(slot: Slot) -> Texture2D:
	return _textures.get(slot, null)


## Path of the image file of given slot, empty if there is none.
func find_slot_path(slot: Slot) -> String:
	var base := get_directory().path_join(name).path_join(SLOT_FILES[slot])
	for ext in IMAGE_EXTENSIONS:
		var path := "%s.%s" % [base, ext]
		if ResourceLoader.exists(path):
			return path
	return ""


## Load images of all slots, returns false if any required one is missing.
func _load() -> bool:
	if not DirAccess.dir_exists_absolute(get_directory().path_join(name)):
		push_warning("HexworldMaterial: material '%s' not found in %s" % [name, get_directory()])
		return false
	for slot: Slot in SLOT_FILES:
		var path := find_slot_path(slot)
		if path.is_empty():
			if slot in OPTIONAL_SLOTS:
				continue
			push_warning("HexworldMaterial: material '%s' has no %s texture" % [name, SLOT_FILES[slot]])
			return false
		var texture := load(path) as Texture2D
		var image := texture.get_image() if texture else null
		if not image:
			push_warning("HexworldMaterial: failed to load image '%s'" % path)
			return false
		_textures[slot] = texture
		_images[slot] = image
	return true


## Image of given slot converted to a format usable as texture array layer.
func _prepare_layer_image(slot: Slot, size: Vector2i) -> Image:
	var source: Image = _images.get(slot, null)
	var image := source.duplicate() as Image if source else _create_flat_normal(size)
	if image.is_compressed():
		image.decompress()
	image.clear_mipmaps()
	image.convert(Image.FORMAT_RGBA8)
	if image.get_size() != size:
		push_warning("HexworldMaterial: %s texture of '%s' is %s, resizing to %s" % [SLOT_FILES[slot], name, image.get_size(), size])
		image.resize(size.x, size.y, Image.INTERPOLATE_NEAREST)
	image.generate_mipmaps(slot in NORMAL_SLOTS)
	return image


func _to_string() -> String:
	return "<HexworldMaterial_%s#%s>" % [name, get_instance_id()]


## Texture types a material consists of.
enum Slot {
	## Top of the tile, repeated
	ALBEDO,
	## Sides of the tile, repeated
	SIDE_ALBEDO,
	## Top edge of the sides, drawn once over SIDE_ALBEDO
	TOP_ALBEDO,
	NORMAL,
	SIDE_NORMAL,
}
