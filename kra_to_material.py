#!/usr/bin/env python3
"""Create a hexworld material from a Krita file.

    addons/hexworld/kra_to_material.py art/sand.kra

The Krita file must contain top-level groups `Albedo`, `SideAlbedo` and
`TopAlbedo`. Each group is exported separately (other top-level groups hidden)
into `<materials directory>/<name>/` as `albedo.png`, `side_albedo.png` and
`top_albedo.png`, where `<name>` is the basename of the Krita file. The
materials directory is the Godot project's `hexworld/materials/directory`
setting (the project containing this addon); when that has a `*` segment
(`res://packages/*/tiles`), it's the Krita file's own directory. See `HexworldMaterial` for how
the textures are used.

Layers are composited by Krita itself (run headless through `kritarunner`), so
all blend modes, opacities and hidden layers inside the groups are respected.
Newly created PNGs get a lossless `.import` file, existing ones are kept.
Export is skipped when all PNGs are newer than the Krita file (use `--force`).
"""

import argparse
import os
import re
import subprocess
import sys
import time
from pathlib import Path

# Godot project containing this addon (<project>/addons/hexworld/)
PROJECT_DIR = Path(__file__).resolve().parent.parent.parent

# same as HexworldMaterial.SETTING_DIRECTORY / DEFAULT_DIRECTORY
SETTING_DIRECTORY = "hexworld/materials/directory"
DEFAULT_DIRECTORY = "res://resources/hexworld_textures"

# top-level group name -> exported file name
GROUPS = {
    "Albedo": "albedo.png",
    "SideAlbedo": "side_albedo.png",
    "TopAlbedo": "top_albedo.png",
}

ERROR_PREFIX = "kra_to_material: error: "

# Pixel art textures must not be VRAM compressed, Godot fills in the rest of
# the import settings on first import.
IMPORT_FILE = """[remap]

importer="texture"
type="CompressedTexture2D"

[params]

compress/mode=0
mipmaps/generate=true
roughness/mode=0
detect_3d/compress_to=0
"""


def get_materials_dir() -> Path | None:
    """Directory containing material directories, per the project settings;
    None when there are several (a `*` in the setting)."""
    directory = DEFAULT_DIRECTORY
    section = None
    project_file = PROJECT_DIR / "project.godot"
    if project_file.is_file():
        for line in project_file.read_text().splitlines():
            line = line.strip()
            if line.startswith("[") and line.endswith("]"):
                section = line[1:-1]
                continue
            key, sep, value = line.partition("=")
            if sep and f"{section}/{key.strip()}" == SETTING_DIRECTORY:
                directory = value.strip().strip('"')
    if "*" in directory.split("/"):
        return None
    return PROJECT_DIR / directory.removeprefix("res://")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("kra", type=Path, help="Krita file, its basename is the material name")
    parser.add_argument("--output-dir", type=Path, default=get_materials_dir(),
                        help="directory containing material directories (default: the project's, "
                             "or the Krita file's own directory when the project has several)")
    parser.add_argument("--force", action="store_true", help="export even if the PNGs are up to date")
    args = parser.parse_args()

    kra: Path = args.kra.resolve()
    if not kra.is_file():
        parser.error(f"{kra} doesn't exist")
    name = kra.stem
    # same rule as HexworldMaterial.is_valid_name
    if not re.fullmatch(r"[^#\s]\S*", name):
        parser.error(f"'{name}' is not a valid material name, it must not contain whitespace or start with #")

    out_dir: Path = (args.output_dir or kra.parent).resolve() / name
    out_dir.mkdir(parents=True, exist_ok=True)

    kra_mtime = kra.stat().st_mtime
    pngs = [out_dir / f for f in GROUPS.values()]
    if not args.force and all(png.is_file() and png.stat().st_mtime > kra_mtime for png in pngs):
        print(f"{name} is up to date, skipping")
        return 0

    started = time.time()
    env = dict(os.environ, PYTHONPATH=os.pathsep.join(
        filter(None, [str(Path(__file__).resolve().parent), os.environ.get("PYTHONPATH")])))
    # no window is needed, also allows running without a display
    env.setdefault("QT_QPA_PLATFORM", "offscreen")
    try:
        result = subprocess.run(
            ["kritarunner", "-s", Path(__file__).stem, "-f", "krita_export", str(kra), str(out_dir)],
            env=env, capture_output=True, text=True)
    except FileNotFoundError:
        print("kritarunner not found, Krita must be installed", file=sys.stderr)
        return 1

    # kritarunner exits with 0 even when the script raises, so check the output
    errors = [line.removeprefix(ERROR_PREFIX) for line in result.stdout.splitlines() if line.startswith(ERROR_PREFIX)]
    missing = [f for f in GROUPS.values() if not (out_dir / f).is_file() or (out_dir / f).stat().st_mtime < started]
    if errors or missing or result.returncode != 0:
        for error in errors:
            print(error, file=sys.stderr)
        if not errors:
            print(result.stdout + result.stderr, file=sys.stderr)
            print(f"not exported: {', '.join(missing)}", file=sys.stderr)
        return 1

    for file_name in GROUPS.values():
        import_path = out_dir / f"{file_name}.import"
        if not import_path.exists():
            import_path.write_text(IMPORT_FILE)
        print(out_dir / file_name)
    return 0


def krita_export(args: list[str]) -> None:
    """Entry point run inside Krita by kritarunner."""
    kra, out_dir = args
    try:
        _export_groups(kra, Path(out_dir))
    except Exception as e:
        print(f"{ERROR_PREFIX}{e}", flush=True)


def _export_groups(kra: str, out_dir: Path) -> None:
    from krita import InfoObject, Krita

    app = Krita.instance()
    app.setBatchmode(True)
    doc = app.openDocument(kra)
    if doc is None:
        raise RuntimeError(f"failed to open {kra}")
    try:
        doc.setBatchmode(True)
        nodes = {node.name(): node for node in doc.topLevelNodes()}
        missing = [group for group in GROUPS if group not in nodes]
        if missing:
            raise RuntimeError(f"{kra} has no top-level group {', '.join(missing)}")

        options = InfoObject()
        options.setProperty("alpha", True)
        options.setProperty("compression", 9)
        options.setProperty("indexed", False)
        options.setProperty("interlaced", False)
        options.setProperty("saveSRGBProfile", False)
        options.setProperty("forceSRGB", True)
        for group, file_name in GROUPS.items():
            for node in nodes.values():
                node.setVisible(node.name() == group)
            doc.refreshProjection()
            doc.waitForDone()
            path = out_dir / file_name
            if not doc.exportImage(str(path), options):
                raise RuntimeError(f"failed to export {group} to {path}")
    finally:
        # visibility changes are discarded
        doc.close()


if __name__ == "__main__":
    sys.exit(main())
