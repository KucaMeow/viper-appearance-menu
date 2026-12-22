# SPDX-License-Identifier: GPL-3.0-or-later
"""Appearance Menu Tools — item authoring layer (night-mode addition).

Companion to ``appearance_menu_tools.py``. It adds the metadata an own model
needs to become a FULL-FLEDGED, UNIQUE game item (own id / shader / material /
skeleton binding / hideable parts), and writes a grounded ``item.json`` sidecar
that the offline packer turns into a 0x7a wardrobe record + RPF9 pack.

Everything here is grounded in notes/research/sixng-format-harvest.md, which was
read statically from the SixNG reader sources for THIS game build. NONE of it is
verified in-game yet (the game cannot be launched while the local LLM holds
memory) — treat the exported sidecar as UNVERIFIED-IN-GAME.

The file is self-contained: it registers its own PropertyGroup + panel, so it can
be installed as a second add-on, or imported by the main add-on. The hash
functions (``joaat`` / ``asset_id``) are pure Python and are unit-checked against
SixNG's own test vectors (see ``_selftest`` at the bottom).
"""

bl_info = {
    "name": "Appearance Menu Tools — Item Authoring",
    "author": "KucaMeow",
    "version": (0, 1, 0),
    "blender": (4, 1, 0),
    "location": "3D View > Sidebar > Appearance Menu > Item",
    "description": "Declares model metadata (id/shader/material/skeleton/hide) and exports item.json",
    "category": "Import-Export",
}

import json
import os

import bpy
from bpy.props import (
    BoolProperty,
    CollectionProperty,
    EnumProperty,
    FloatProperty,
    FloatVectorProperty,
    IntProperty,
    PointerProperty,
    StringProperty,
)

SCHEMA = "am-item/1"

# --- Verified hashes (ports of sixng-core/meta7a.rs; checked vs its test vectors) ---

_M64 = (1 << 64) - 1
_M32 = (1 << 32) - 1


def joaat(s):
    """Jenkins one-at-a-time over the lower-cased bytes (RAGE name hash)."""
    h = 0
    for c in s.lower().encode("utf-8"):
        h = (h + c) & _M32
        h = (h + ((h << 10) & _M32)) & _M32
        h ^= h >> 6
    h = (h + ((h << 3) & _M32)) & _M32
    h ^= h >> 11
    h = (h + ((h << 15) & _M32)) & _M32
    return h


def _rotl(x, r):
    return ((x << r) | (x >> (64 - r))) & _M64


def _fmix(k):
    k ^= k >> 33
    k = (k * 0xFF51AFD7ED558CCD) & _M64
    k ^= k >> 33
    k = (k * 0xC4CEB9FE1A85EC53) & _M64
    k ^= k >> 33
    return k


def asset_id(name):
    """First 64 bits of MurmurHash3 x64-128 (seed 0) of the lower-cased name.

    This is the id a wardrobe item / mod part element gets (meta7a::asset_id).
    """
    c1 = 0x87C37B91114253D5
    c2 = 0x4CF5AD432745937F
    key = name.lower().encode("utf-8")
    n = len(key)

    def word(b):
        a = 0
        for i, c in enumerate(b):
            a |= c << (8 * i)
        return a & _M64

    h1 = 0
    h2 = 0
    nb = n // 16
    for i in range(nb):
        b = key[i * 16:(i + 1) * 16]
        h1 ^= (_rotl((word(b[:8]) * c1) & _M64, 31) * c2) & _M64
        h1 = ((_rotl(h1, 27) + h2) & _M64)
        h1 = ((h1 * 5) + 0x52DCE729) & _M64
        h2 ^= (_rotl((word(b[8:]) * c2) & _M64, 33) * c1) & _M64
        h2 = ((_rotl(h2, 31) + h1) & _M64)
        h2 = ((h2 * 5) + 0x38495AB5) & _M64
    tail = key[nb * 16:]
    if len(tail) > 8:
        h2 ^= (_rotl((word(tail[8:]) * c2) & _M64, 33) * c1) & _M64
    if len(tail) > 0:
        h1 ^= (_rotl((word(tail[:min(8, len(tail))]) * c1) & _M64, 31) * c2) & _M64
    h1 ^= n
    h2 ^= n
    h1 = (h1 + h2) & _M64
    h2 = (h2 + h1) & _M64
    return (_fmix(h1) + _fmix(h2)) & _M64


# --- Grounded catalogs (notes/research/sixng-format-harvest.md) ----------------------

# Piece kind -> which authoring systems it uses. Drives which sub-panels show.
PIECE_KINDS = [
    ("component", "Clothing / component", "A ped clothing or component drawable (shader + material + skeleton)"),
    ("body_part", "Body part", "A body-region drawable; may toggle hideable parts and move body-shape bones"),
    ("soft_body", "Soft body (cloth)", "A Verlet cloth garment (particles + stretch/shear/bend, dual GM_*/BM_* skin)"),
    ("fur", "Fur", "A fur asset: groom pieces bound by a partskin preset GUID"),
    ("hair", "Hair / groom", "A strand groom: guide strands with per-strand bone skinning"),
    ("prop", "Prop / accessory", "A standalone prop drawable"),
]

# Ped / clothing shaders: label -> (name, stored name-hash, render class).
# Hashes are SixNG's resolved shader name<->hash table (material.rs census).
PED_SHADERS = [
    ("ped_standard", "7574b09b", "opaque"),
    ("ped_standard_alpha", "1f747353", "alpha"),
    ("ped_standard_cutout", "a9dfb1e7", "cutout"),
    ("ped_standard_muv", "d5ed50f4", "opaque"),            # multi-UV layered fabric (main clothing)
    ("ped_standard_muv_alpha", "1c43a65b", "alpha"),
    ("ped_standard_muv_cutout", "c78a3e26", "cutout"),
    ("ped_standard_muv_blendshape", "73055d06", "opaque"),  # blendshapes / morph targets
    ("ped_standard_cloth", "7dd2a845", "opaque"),
    ("ped_standard_sheen_iridescence", "07a9e517", "opaque"),
    ("ped_standard_iridescence", "d00219c7", "opaque"),
    ("ped_standard_emissive_layer", "2e920e9f", "emissive"),
    ("ped_standard_skin", "210fbc6a", "opaque"),            # body skin (PBR 29)
    ("ped_standard_head", "379efcef", "opaque"),            # head / skin
    ("ped_standard_animal", "295b85a9", "opaque"),          # animal coat / fur base
    ("standard_fabric", "84027b84", "opaque"),
    ("standard_cloth", "d90edbb5", "opaque"),
]

# Render buckets (material.rs flag byte 4 mask). label -> bit.
RENDER_BUCKETS = [
    ("opaque", "Opaque", "0x01"),
    ("alpha", "Alpha (forward)", "0x02"),
    ("decal", "Decal", "0x04"),
    ("cutout", "Cutout", "0x08"),
    ("water", "Water", "0x40"),
]

# Layered-material (matlib) preset slots the item's e13ebaf8 field binds.
MATLIB_SLOTS = [
    "lyr0diffusetex", "lyr0normaltex", "lyr0materialatex", "lyr0materialbtex",
    "lyr1diffusetex", "lyr1normaltex", "lyr1materialatex", "lyr1materialbtex",
    "tintpalettetex", "dirtdiffusetex", "controltexturetex", "detailmaparray",
]

# Common per-shader texture slots (param name -> role).
TEXTURE_SLOTS = [
    ("diffusetex", "base_color"),
    ("normaltex", "normal"),
    ("speculartex", "metallic_roughness"),   # c6f46e79: R metallic, G roughness
    ("speculartex2", "detail"),              # 739e3d0d: skin detail / tint mask (.a)
    ("materialctexture", "head_material_c"),  # 12f4ebeb (head only)
]

# Wardrobe item slot categories (meta7a wardrobe.rs item.Category). The exact
# enum values live in the game's enum tables; here we expose the author-facing
# names and let the packer map them to the stored ids. (UNVERIFIED enum ids.)
ITEM_CATEGORIES = [
    "head", "berd", "hair", "uppr", "lowr", "hand", "feet", "teef",
    "accs", "task", "decl", "jbib", "mask", "eyes", "ears", "prop",
]

# Body-shape controls that move helper bones (bodyshape.rs). Author sets a
# default weight; the game drives these at runtime. For reference / presets.
BODYSHAPE_CONTROLS = [
    "gcweight", "gcmuscle", "gcbreast", "gcbelly", "gcbutt", "gcwaist",
]

# Named per-vertex cloth weight/pin channels (cloth.rs +0x238).
CLOTH_CHANNELS = [("default", "e4df46d5"), ("Legacy", "e3da9c8b")]


def _shader_items(_self, _ctx):
    return [(name, name, f"{cls} · hash {h}") for (name, h, cls) in PED_SHADERS]


def _category_items(_self, _ctx):
    return [(c, c, f"slot {c}") for c in ITEM_CATEGORIES]


def _kind_items(_self, _ctx):
    return [(k, label, desc) for (k, label, desc) in PIECE_KINDS]


def shader_hash_of(name):
    for n, h, _cls in PED_SHADERS:
        if n == name:
            return h
    return None


def shader_class_of(name):
    for n, _h, cls in PED_SHADERS:
        if n == name:
            return cls
    return "opaque"


# --- Property groups -----------------------------------------------------------------


class AMI_BoneBind(bpy.types.PropertyGroup):
    bone: StringProperty(name="Helper bone", description="A garment helper bone (root of this drawable's own skeleton), e.g. GM_U01_...")
    parent: StringProperty(name="Parent (shared ped)", description="Its parent in the shared ped skeleton, e.g. SKEL_Spine3, RB_L_Thigh01")


class AMI_HidePart(bpy.types.PropertyGroup):
    part: StringProperty(name="Hidden part", description="A body component this item hides when worn")


class AMI_TexSet(bpy.types.PropertyGroup):
    name: StringProperty(name="Texture set", description="A named colour/variant of this item")
    diffuse: StringProperty(name="Diffuse", subtype="FILE_PATH")


class AMI_Settings(bpy.types.PropertyGroup):
    enabled: BoolProperty(name="Author as a game item", default=False, description="Turn on to declare this model as a full game item and export item.json")
    display_name: StringProperty(name="Item name", default="My item", description="The name shown in the game / mod menu, e.g. Plague mask")
    id_name: StringProperty(name="Asset name", default="my_item_01", description="The internal model name; its asset_id (64-bit) is the item's unique id. Lower-case, no spaces, no LOD suffix")
    kind: EnumProperty(name="Kind", items=_kind_items)
    category: EnumProperty(name="Slot", items=_category_items)
    parent_item: StringProperty(name="Parent item", description="Asset name of a parent item this one attaches to (optional)")

    shader: EnumProperty(name="Shader", items=_shader_items)
    render_bucket: EnumProperty(name="Render", items=[(b, lbl, f"mask {bit}") for (b, lbl, bit) in RENDER_BUCKETS])

    # Material / tint (matlib preset e13ebaf8).
    use_matlib: BoolProperty(name="Layered material", default=True, description="Bind a layered-material (matlib) preset for this item")
    through_palette: BoolProperty(name="Tint through palette", default=True, description="Colour via a tint palette (speculartex2.a mask)")
    tint_strength: FloatProperty(name="Tint strength", default=1.0, min=0.0, max=1.0)
    tint_smooth: FloatProperty(name="Tint smooth (split)", default=0.0, min=0.0, max=1.0)

    binds: CollectionProperty(type=AMI_BoneBind)
    bind_at: IntProperty()
    hides: CollectionProperty(type=AMI_HidePart)
    hide_at: IntProperty()
    texsets: CollectionProperty(type=AMI_TexSet)
    texset_at: IntProperty()

    # Soft body (cloth) defaults.
    cloth_stretch_k: FloatProperty(name="Stretch k", default=1.0, min=0.0)
    cloth_shear_k: FloatProperty(name="Shear k", default=0.5, min=0.0)
    cloth_bend_k: FloatProperty(name="Bend k", default=0.1, min=0.0)
    cloth_mass: FloatProperty(name="Mass (kg)", default=0.4, min=0.0, description="Total cloth mass; sets per-particle inv_mass")

    # Fur.
    fur_slot: EnumProperty(name="Fur slot", items=[("body", "Body", ""), ("head", "Head", "")])

    # Hair / groom.
    hair_points: IntProperty(name="Points / strand", default=8, min=2, max=32, description="Guide-strand resolution (groom K)")
    hair_width: FloatProperty(name="Strand width (mm)", default=0.3, min=0.05, max=2.0)

    out_folder: StringProperty(name="Output folder", subtype="DIR_PATH", description="Where item.json and textures are written")


# --- Sidecar builder -----------------------------------------------------------------


def build_item_dict(s):
    """Serialize the authoring settings into the grounded item.json schema.

    This is the INVERSE of SixNG's model.json: the offline packer reads it to
    emit a 0x7a wardrobe item record + layered-material preset + RPF9 pack.
    """
    name = s.id_name.strip() or "my_item_01"
    sh = s.shader
    item = {
        "schema": SCHEMA,
        "unverified_in_game": True,
        "item": {
            "display_name": s.display_name,
            "asset_name": name,
            "asset_id": f"0x{asset_id(name):016x}",       # meta7a::asset_id, verified port
            "name_hash": f"0x{joaat(name):08x}",           # joaat, verified port
            "kind": s.kind,
            "category": s.category,                        # wardrobe item.Category slot
            "parent_item": s.parent_item.strip() or None,
            "shader": sh,
            "shader_hash": shader_hash_of(sh),
            "render_bucket": s.render_bucket,
            "material": {
                "layered": bool(s.use_matlib),
                "matlib_slots": MATLIB_SLOTS if s.use_matlib else [],
                "tint": {
                    "through_palette": bool(s.through_palette),
                    "strength": round(s.tint_strength, 4),
                    "smooth": round(s.tint_smooth, 4),
                },
            },
            "skeleton_binding": [
                {
                    "bone": b.bone,
                    "parent": b.parent,
                    "parent_joaat": f"0x{joaat(b.parent):08x}" if b.parent else None,
                }
                for b in s.binds if b.bone
            ],
            "hide_parts": [h.part for h in s.hides if h.part],
            "texture_sets": [
                {"name": t.name, "diffuse": t.diffuse} for t in s.texsets if t.name
            ],
        },
    }
    if s.kind == "soft_body":
        item["item"]["cloth"] = {
            "stretch_k": round(s.cloth_stretch_k, 4),
            "shear_k": round(s.cloth_shear_k, 4),
            "bend_k": round(s.cloth_bend_k, 4),
            "mass_kg": round(s.cloth_mass, 4),
            "weight_channels": [{"name": n, "hash": f"0x{h}"} for (n, h) in CLOTH_CHANNELS],
            "note": "dual skin: GM_* body-slider rig (primary) + BM_*/MH_*/RB_* anim skeleton (secondary)",
        }
    elif s.kind == "fur":
        item["item"]["fur"] = {
            "slot": s.fur_slot,
            "preset": "partskin",
            "guid_field": "41acf8eb",
            "note": "placeholder drawable <root>_fur_<slot>_<variant>; groom pieces bound by asset GUID",
        }
    elif s.kind == "hair":
        item["item"]["hair"] = {
            "points_per_strand": s.hair_points,
            "strand_width_mm": round(s.hair_width, 4),
            "note": "groom: S strands x K points (4xf16), root triangles, per-strand 8-bone skin",
        }
    return item


# --- Operators -----------------------------------------------------------------------


class AMI_OT_add_bind(bpy.types.Operator):
    bl_idname = "ami.add_bind"
    bl_label = "Add bone binding"
    bl_options = {"REGISTER", "UNDO"}

    def execute(self, context):
        context.scene.am_item.binds.add()
        return {"FINISHED"}


class AMI_OT_del_bind(bpy.types.Operator):
    bl_idname = "ami.del_bind"
    bl_label = "Remove bone binding"
    bl_options = {"REGISTER", "UNDO"}

    def execute(self, context):
        s = context.scene.am_item
        if 0 <= s.bind_at < len(s.binds):
            s.binds.remove(s.bind_at)
            s.bind_at = max(0, s.bind_at - 1)
        return {"FINISHED"}


class AMI_OT_add_hide(bpy.types.Operator):
    bl_idname = "ami.add_hide"
    bl_label = "Add hidden part"
    bl_options = {"REGISTER", "UNDO"}

    def execute(self, context):
        context.scene.am_item.hides.add()
        return {"FINISHED"}


class AMI_OT_del_hide(bpy.types.Operator):
    bl_idname = "ami.del_hide"
    bl_label = "Remove hidden part"
    bl_options = {"REGISTER", "UNDO"}

    def execute(self, context):
        s = context.scene.am_item
        if 0 <= s.hide_at < len(s.hides):
            s.hides.remove(s.hide_at)
            s.hide_at = max(0, s.hide_at - 1)
        return {"FINISHED"}


class AMI_OT_add_texset(bpy.types.Operator):
    bl_idname = "ami.add_texset"
    bl_label = "Add texture set"
    bl_options = {"REGISTER", "UNDO"}

    def execute(self, context):
        context.scene.am_item.texsets.add()
        return {"FINISHED"}


class AMI_OT_del_texset(bpy.types.Operator):
    bl_idname = "ami.del_texset"
    bl_label = "Remove texture set"
    bl_options = {"REGISTER", "UNDO"}

    def execute(self, context):
        s = context.scene.am_item
        if 0 <= s.texset_at < len(s.texsets):
            s.texsets.remove(s.texset_at)
            s.texset_at = max(0, s.texset_at - 1)
        return {"FINISHED"}


class AMI_OT_export(bpy.types.Operator):
    """Writes item.json next to the model (the packer's authoring sidecar)"""

    bl_idname = "ami.export"
    bl_label = "Export item.json"
    bl_options = {"REGISTER"}

    def execute(self, context):
        s = context.scene.am_item
        if not s.id_name.strip():
            self.report({"ERROR"}, "Set an asset name first")
            return {"CANCELLED"}
        folder = bpy.path.abspath(s.out_folder) if s.out_folder else bpy.path.abspath("//")
        if not folder or not os.path.isdir(folder):
            self.report({"ERROR"}, "Set an output folder that exists")
            return {"CANCELLED"}
        data = build_item_dict(s)
        path = os.path.join(folder, "item.json")
        with open(path, "w", encoding="utf-8") as fh:
            json.dump(data, fh, indent=2, ensure_ascii=False)
        self.report({"INFO"}, f"item.json written (asset_id {data['item']['asset_id']}) — UNVERIFIED in-game")
        return {"FINISHED"}


# --- Panel ---------------------------------------------------------------------------


class AMI_PT_panel(bpy.types.Panel):
    bl_label = "Item (metadata)"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "Appearance Menu"
    bl_options = {"DEFAULT_CLOSED"}

    def draw(self, context):
        s = context.scene.am_item
        col = self.layout.column()
        col.prop(s, "enabled")
        if not s.enabled:
            col.label(text="Turn on to author this model as a game item.")
            return
        col.prop(s, "display_name")
        col.prop(s, "id_name")
        if s.id_name.strip():
            col.label(text=f"id {asset_id(s.id_name):#018x}", icon="KEYINGSET")
        col.prop(s, "kind")
        col.prop(s, "category")
        col.prop(s, "parent_item")

        box = self.layout.box()
        box.label(text="Look", icon="MATERIAL")
        box.prop(s, "shader")
        box.prop(s, "render_bucket")
        box.prop(s, "use_matlib")
        if s.use_matlib:
            box.prop(s, "through_palette")
            row = box.row()
            row.prop(s, "tint_strength")
            row.prop(s, "tint_smooth")

        if s.kind in {"component", "body_part", "soft_body"}:
            box = self.layout.box()
            box.label(text="Skeleton binding (helper bone -> shared ped)", icon="BONE_DATA")
            row = box.row()
            row.template_list("UI_UL_list", "ami_binds", s, "binds", s, "bind_at", rows=2)
            colb = row.column(align=True)
            colb.operator("ami.add_bind", text="", icon="ADD")
            colb.operator("ami.del_bind", text="", icon="REMOVE")
            if 0 <= s.bind_at < len(s.binds):
                b = s.binds[s.bind_at]
                box.prop(b, "bone")
                box.prop(b, "parent")

        if s.kind in {"component", "body_part"}:
            box = self.layout.box()
            box.label(text="Hidden body parts", icon="HIDE_ON")
            row = box.row()
            row.template_list("UI_UL_list", "ami_hides", s, "hides", s, "hide_at", rows=2)
            colb = row.column(align=True)
            colb.operator("ami.add_hide", text="", icon="ADD")
            colb.operator("ami.del_hide", text="", icon="REMOVE")
            if 0 <= s.hide_at < len(s.hides):
                box.prop(s.hides[s.hide_at], "part")

        if s.kind == "soft_body":
            box = self.layout.box()
            box.label(text="Soft body (Verlet cloth)", icon="MOD_CLOTH")
            box.prop(s, "cloth_mass")
            row = box.row()
            row.prop(s, "cloth_stretch_k")
            row.prop(s, "cloth_shear_k")
            row.prop(s, "cloth_bend_k")
        elif s.kind == "fur":
            box = self.layout.box()
            box.label(text="Fur", icon="OUTLINER_OB_HAIR")
            box.prop(s, "fur_slot")
        elif s.kind == "hair":
            box = self.layout.box()
            box.label(text="Hair / groom", icon="CURVES")
            box.prop(s, "hair_points")
            box.prop(s, "hair_width")

        box = self.layout.box()
        box.label(text="Texture sets", icon="TEXTURE")
        row = box.row()
        row.template_list("UI_UL_list", "ami_texsets", s, "texsets", s, "texset_at", rows=2)
        colb = row.column(align=True)
        colb.operator("ami.add_texset", text="", icon="ADD")
        colb.operator("ami.del_texset", text="", icon="REMOVE")
        if 0 <= s.texset_at < len(s.texsets):
            t = s.texsets[s.texset_at]
            box.prop(t, "name")
            box.prop(t, "diffuse")

        self.layout.prop(s, "out_folder")
        self.layout.operator("ami.export", icon="EXPORT")
        self.layout.label(text="Exported sidecar is UNVERIFIED in-game.", icon="ERROR")


# --- Registration --------------------------------------------------------------------

_CLASSES = (
    AMI_BoneBind,
    AMI_HidePart,
    AMI_TexSet,
    AMI_Settings,
    AMI_OT_add_bind,
    AMI_OT_del_bind,
    AMI_OT_add_hide,
    AMI_OT_del_hide,
    AMI_OT_add_texset,
    AMI_OT_del_texset,
    AMI_OT_export,
    AMI_PT_panel,
)


def register():
    for c in _CLASSES:
        bpy.utils.register_class(c)
    bpy.types.Scene.am_item = PointerProperty(type=AMI_Settings)


def unregister():
    del bpy.types.Scene.am_item
    for c in reversed(_CLASSES):
        bpy.utils.unregister_class(c)


# --- Self-test (hash ports vs SixNG meta7a.rs test vectors) --------------------------


def _selftest():
    assert joaat("default") == 0xE4DF46D5, hex(joaat("default"))
    assert joaat("Legacy") == 0xE3DA9C8B, hex(joaat("Legacy"))
    vectors = {
        "declasse500_bumf_01": 0x2DA250CDAD02445C,
        "declasse500_pickup": 0xE0DA7376852EA1FA,
        "Declasse500_Sunshade": 0x41C75E89DF709658,
        "declasse500": 0xB9B9435DF4F32CE5,
    }
    for name, exp in vectors.items():
        got = asset_id(name)
        assert got == exp, f"asset_id({name})={got:#x} != {exp:#x}"
    return True


if __name__ == "__main__":
    print("selftest:", "PASS" if _selftest() else "FAIL")
