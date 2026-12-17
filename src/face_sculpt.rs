//! 38-Slider Face Sculptor: 17 LOD0 `0x4042` Head-Mesh Vertex Sliders (`face_mesh.rs`) +
//! 21 Skinned Face-Bone Controls with `S_SKEL_WORLD_POS` / `S_SKEL_WORLD_ROT` Parent-Frame
//! Projection, `pose_base()` Non-Compounding Latching, and `FsXtra` Cutscene Persistence.
//!
//! Portions of the 38-slider specification, bone projection (`fs_bind_set`), `pose_base()` per-axis
//! latching, `fs_mapping()` remap validation, and `FsXtra` companion/cutscene persistence are
//! adapted from `Modmee/modmee-character-editor` (`sculpt.inc`, `posehook.inc`), licensed under
//! GPL-3.0-or-later (matching `viper_appearance_menu`'s GPL-3.0-or-later license).
//!
//! Architecture & Hook Safety:
//! - ZERO new hooks on `0x04DA_5740` (`PoseAndUpdateFused`) or `0x04DA_4DB0` (`crSkeleton::Update`):
//!   `fs_pose(skel, orig_skel_update)` is invoked from `height.rs`'s existing chained
//!   `hook_pose_update` and calls `ORIG_SKEL_UPDATE` directly (zero re-entrancy!).
//! - Composes cleanly with `Head Size Scale (25%–300%)`, `vi_body.dll` CBBE, `bbc_mods.dll`,
//!   `mandy_overhaul.dll`, and `Hot-CofVIe v1.3.0`.
//! - `#![no_std]` + `alloc`, ZERO static Win32 imports, ZERO TLS.

use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::face_mesh::{
    FM_CHEEK_O, FM_CHEEK_S, FM_CHEEK_U, FM_CHIN_F, FM_CHIN_S, FM_CHIN_U, FM_CHIN_W, FM_JAW_F,
    FM_JAW_S, FM_JAW_U, FM_JAW_W, FM_LIP_F, FM_MOUTH_W, FM_NOSE_B, FM_NOSE_L, FM_NOSE_U, FM_NOSE_W,
    NUM_MESH_SLIDERS,
};

/// Compile-time lowercase JOAAT-32 hash matching GTA VI's `crSkeleton` bone tags.
pub const fn joaat32(s: &str) -> u32 {
    let b = s.as_bytes();
    let mut h: u32 = 0;
    let mut i = 0;
    while i < b.len() {
        let mut c = b[i];
        if c >= b'A' && c <= b'Z' {
            c += 32;
        }
        h = h.wrapping_add(c as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h = h.wrapping_add(h << 15);
    h
}

/// Face slider categories matching the 9 anatomical groups.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FaceCategory {
    #[default]
    Head,
    JawChin,
    Cheeks,
    Nose,
    Lips,
    Eyes,
    Ears,
    Teeth,
    HeadNeck,
}

impl FaceCategory {
    pub const ALL: [FaceCategory; 9] = [
        Self::Head,
        Self::JawChin,
        Self::Cheeks,
        Self::Nose,
        Self::Lips,
        Self::Eyes,
        Self::Ears,
        Self::Teeth,
        Self::HeadNeck,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Head => "Head (Bone Shape)",
            Self::JawChin => "Jaw & Chin (Mesh)",
            Self::Cheeks => "Cheeks (Mesh)",
            Self::Nose => "Nose (Mesh)",
            Self::Lips => "Lips (Mesh)",
            Self::Eyes => "Eyes (Bones)",
            Self::Ears => "Ears (Bones)",
            Self::Teeth => "Teeth (Bones)",
            Self::HeadNeck => "Head & Neck (Bones)",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Head => "Head width, height, and depth on bm_head (composes with Head Size Scale 25%-300%).",
            Self::JawChin => "8 LOD0 head-mesh sliders for jaw & chin with tooth-protection masking.",
            Self::Cheeks => "3 LOD0 head-mesh sliders for cheek fullness and zygomatic cheekbones.",
            Self::Nose => "4 LOD0 head-mesh sliders for nose width, length, tip height, and bridge.",
            Self::Lips => "2 LOD0 head-mesh sliders for lip fullness (seam stays shut) and mouth width.",
            Self::Eyes => "6 skinned bone sliders for eyeball size/position, iris size, and pupil size.",
            Self::Ears => "6 skinned bone sliders for ear size/position, earlobes, and ear tips.",
            Self::Teeth => "3 skinned bone sliders for upper & lower teeth position and size.",
            Self::HeadNeck => "3 skinned bone sliders for back of head, throat, and neck sides.",
        }
    }
}

/// Bone/unit action kind (matches Modmee `FS_SW..FS_MB`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SculptKind {
    /// Scale along head width (`side`) axis — percent unit.
    ScaleW = 0,
    /// Scale along head height (`up`) axis — percent unit.
    ScaleU = 1,
    /// Scale along head depth (`fwd`) axis — percent unit.
    ScaleF = 2,
    /// Uniform 3-axis scale — percent unit.
    ScaleAll = 3,
    /// Translate side (mirrored for right bone) — millimeter unit (stored in meters).
    MoveSide = 4,
    /// Translate up — millimeter unit (stored in meters).
    MoveUp = 5,
    /// Translate forward — millimeter unit (stored in meters).
    MoveFwd = 6,
    /// Translate backward — millimeter unit (stored in meters).
    MoveBack = 7,
}

impl SculptKind {
    #[inline]
    pub const fn is_percent(self) -> bool {
        (self as u8) <= (Self::ScaleAll as u8)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FaceChannel {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub category: FaceCategory,
    pub kind: SculptKind,
    pub lo: f32,
    pub hi: f32,
    /// `Some(FM_*)` for the 17 LOD0 head-mesh vertex sliders; `None` for the 21 bone sliders.
    pub mesh: Option<usize>,
    /// Left / primary and optional right bone tags (`0` = unused).
    pub bone_tags: [u32; 2],
}

impl FaceChannel {
    #[inline]
    pub fn clamp(&self, v: f32) -> f32 {
        if !v.is_finite() {
            return 0.0;
        }
        let c = v.clamp(self.lo, self.hi);
        if c.abs() < 1e-5 { 0.0 } else { c }
    }

    /// Standard menu step size (`2%` / `5%` or `0.5 mm` / `1.0 mm` depending on range).
    pub fn step_sizes(&self) -> (f32, f32, f32) {
        let span = (self.hi - self.lo).abs();
        if self.kind.is_percent() {
            if span >= 0.80 {
                (0.05, 0.15, 0.02)
            } else if span >= 0.40 {
                (0.04, 0.10, 0.01)
            } else {
                (0.02, 0.05, 0.01)
            }
        } else {
            // Millimeters (stored in meters)
            if span >= 0.016 {
                (0.001, 0.003, 0.0005)
            } else {
                (0.0005, 0.002, 0.0002)
            }
        }
    }

    pub fn format_value(&self, v: f32) -> String {
        let c = self.clamp(v);
        if c.abs() < 1e-5 {
            return if self.kind.is_percent() {
                String::from("0% (Vanilla)")
            } else {
                String::from("0.0 mm (Vanilla)")
            };
        }
        if self.kind.is_percent() {
            let pct = c * 100.0;
            format!("{pct:+.0}%")
        } else {
            let mm = c * 1000.0;
            format!("{mm:+.1} mm")
        }
    }

    pub fn format_range(&self) -> String {
        if self.kind.is_percent() {
            format!("{:+.0}% to {:+.0}%", self.lo * 100.0, self.hi * 100.0)
        } else {
            format!("{:+.1} mm to {:+.1} mm", self.lo * 1000.0, self.hi * 1000.0)
        }
    }
}

pub const NUM_FACE_CHANNELS: usize = 38;

// Canonical channel indices
pub const IDX_HEAD_W: usize = 0;
pub const IDX_HEAD_H: usize = 1;
pub const IDX_HEAD_D: usize = 2;
pub const IDX_JAW_S: usize = 3;
pub const IDX_JAW_WM: usize = 4;
pub const IDX_JAW_F: usize = 5;
pub const IDX_JAW_U: usize = 6;
pub const IDX_CHIN_S: usize = 7;
pub const IDX_CHIN_W: usize = 8;
pub const IDX_CHIN_F: usize = 9;
pub const IDX_CHIN_U: usize = 10;
pub const IDX_CHEEK_S: usize = 11;
pub const IDX_CHEEK_O: usize = 12;
pub const IDX_CHEEK_U: usize = 13;
pub const IDX_NOSE_W: usize = 14;
pub const IDX_NOSE_L: usize = 15;
pub const IDX_NOSE_U: usize = 16;
pub const IDX_NOSE_B: usize = 17;
pub const IDX_LIP_F: usize = 18;
pub const IDX_MOUTH_W: usize = 19;
pub const IDX_EYE_S: usize = 20;
pub const IDX_EYE_O: usize = 21;
pub const IDX_EYE_U: usize = 22;
pub const IDX_EYE_F: usize = 23;
pub const IDX_IRIS_S: usize = 24;
pub const IDX_PUPIL_S: usize = 25;
pub const IDX_EAR_S: usize = 26;
pub const IDX_EAR_O: usize = 27;
pub const IDX_EAR_U: usize = 28;
pub const IDX_EAR_LOBE: usize = 29;
pub const IDX_EAR_TOP_U: usize = 30;
pub const IDX_EAR_TOP_O: usize = 31;
pub const IDX_TEETH_U: usize = 32;
pub const IDX_TEETH_F: usize = 33;
pub const IDX_TEETH_S: usize = 34;
pub const IDX_OCC: usize = 35;
pub const IDX_THROAT: usize = 36;
pub const IDX_NECK_W: usize = 37;

// Verified bone tags (compile-time JOAAT32)
const TAG_BM_HEAD: u32 = joaat32("bm_head");
const TAG_SKEL_HEAD: u32 = joaat32("skel_head");
const TAG_SKEL_NECK1: u32 = joaat32("skel_neck1");
const TAG_FB_L_EYEBALL: u32 = joaat32("fb_l_eyeball");
const TAG_FB_R_EYEBALL: u32 = joaat32("fb_r_eyeball");
const TAG_FB_L_IRIS: u32 = joaat32("fb_l_iris");
const TAG_FB_R_IRIS: u32 = joaat32("fb_r_iris");
const TAG_FB_L_PUPIL: u32 = joaat32("fb_l_pupil");
const TAG_FB_R_PUPIL: u32 = joaat32("fb_r_pupil");
const TAG_EAR_L_CANAL: u32 = joaat32("earrig_l_canal");
const TAG_EAR_R_CANAL: u32 = joaat32("earrig_r_canal");
const TAG_EAR_L_LOBE: u32 = joaat32("earrig_l_lobe");
const TAG_EAR_R_LOBE: u32 = joaat32("earrig_r_lobe");
const TAG_EAR_L_TOP: u32 = joaat32("earrig_l_top");
const TAG_EAR_R_TOP: u32 = joaat32("earrig_r_top");
const TAG_TEETH_TOP: u32 = joaat32("fb_teeth_root_top");
const TAG_TEETH_BOT: u32 = joaat32("fb_teeth_root_bot");
const TAG_BM_OCC: u32 = joaat32("bm_occipitalis");
const TAG_BM_THROAT2: u32 = joaat32("bm_throat2");
const TAG_BM_L_MASTOID2: u32 = joaat32("bm_l_mastoid2");
const TAG_BM_R_MASTOID2: u32 = joaat32("bm_r_mastoid2");

pub const CHANNELS: [FaceChannel; NUM_FACE_CHANNELS] = [
    // --- Head (3 bone sliders) ---
    FaceChannel {
        id: "head_w", label: "Head Width", description: "Widens or narrows the head bone (bm_head).",
        category: FaceCategory::Head, kind: SculptKind::ScaleW, lo: -0.15, hi: 0.10,
        mesh: None, bone_tags: [TAG_BM_HEAD, 0],
    },
    FaceChannel {
        id: "head_h", label: "Head Height", description: "Elongates or shortens the head bone (bm_head).",
        category: FaceCategory::Head, kind: SculptKind::ScaleU, lo: -0.15, hi: 0.10,
        mesh: None, bone_tags: [TAG_BM_HEAD, 0],
    },
    FaceChannel {
        id: "head_d", label: "Head Depth", description: "Adjusts front-to-back head depth (bm_head).",
        category: FaceCategory::Head, kind: SculptKind::ScaleF, lo: -0.15, hi: 0.10,
        mesh: None, bone_tags: [TAG_BM_HEAD, 0],
    },
    // --- Jaw & Chin (8 LOD0 mesh sliders) ---
    FaceChannel {
        id: "jaw_s", label: "Jaw Size", description: "Overall jaw volume on the LOD0 head mesh (teeth protected).",
        category: FaceCategory::JawChin, kind: SculptKind::ScaleAll, lo: -0.12, hi: 0.12,
        mesh: Some(FM_JAW_S), bone_tags: [0, 0],
    },
    FaceChannel {
        id: "jaw_wm", label: "Jaw Width", description: "Widens or tapers the jawline on the LOD0 head mesh.",
        category: FaceCategory::JawChin, kind: SculptKind::MoveSide, lo: -0.010, hi: 0.012,
        mesh: Some(FM_JAW_W), bone_tags: [0, 0],
    },
    FaceChannel {
        id: "jaw_f", label: "Jaw Forward", description: "Moves the jaw forward or back on the LOD0 head mesh.",
        category: FaceCategory::JawChin, kind: SculptKind::MoveFwd, lo: -0.008, hi: 0.008,
        mesh: Some(FM_JAW_F), bone_tags: [0, 0],
    },
    FaceChannel {
        id: "jaw_u", label: "Jaw Length", description: "Lengthens or raises the lower jaw contour.",
        category: FaceCategory::JawChin, kind: SculptKind::MoveUp, lo: -0.008, hi: 0.008,
        mesh: Some(FM_JAW_U), bone_tags: [0, 0],
    },
    FaceChannel {
        id: "chin_s", label: "Chin Size", description: "Scales the chin volume around the pogonion.",
        category: FaceCategory::JawChin, kind: SculptKind::ScaleAll, lo: -0.30, hi: 0.30,
        mesh: Some(FM_CHIN_S), bone_tags: [0, 0],
    },
    FaceChannel {
        id: "chin_w", label: "Chin Width", description: "Broadens or sharpens chin width.",
        category: FaceCategory::JawChin, kind: SculptKind::ScaleW, lo: -0.30, hi: 0.30,
        mesh: Some(FM_CHIN_W), bone_tags: [0, 0],
    },
    FaceChannel {
        id: "chin_f", label: "Chin Forward", description: "Projects or recesses the chin tip forward.",
        category: FaceCategory::JawChin, kind: SculptKind::MoveFwd, lo: -0.010, hi: 0.010,
        mesh: Some(FM_CHIN_F), bone_tags: [0, 0],
    },
    FaceChannel {
        id: "chin_u", label: "Chin Height", description: "Raises or lowers the chin height.",
        category: FaceCategory::JawChin, kind: SculptKind::MoveUp, lo: -0.008, hi: 0.008,
        mesh: Some(FM_CHIN_U), bone_tags: [0, 0],
    },
    // --- Cheeks (3 LOD0 mesh sliders) ---
    FaceChannel {
        id: "cheek_s", label: "Cheek Fullness", description: "Full or hollow mid-cheeks on the LOD0 head mesh.",
        category: FaceCategory::Cheeks, kind: SculptKind::ScaleAll, lo: -0.30, hi: 0.30,
        mesh: Some(FM_CHEEK_S), bone_tags: [0, 0],
    },
    FaceChannel {
        id: "cheek_o", label: "Cheekbones Out", description: "Pushes zygomatic cheekbones wider or narrower.",
        category: FaceCategory::Cheeks, kind: SculptKind::MoveSide, lo: -0.008, hi: 0.010,
        mesh: Some(FM_CHEEK_O), bone_tags: [0, 0],
    },
    FaceChannel {
        id: "cheek_u", label: "Cheekbone Height", description: "Raises or lowers cheekbone prominence.",
        category: FaceCategory::Cheeks, kind: SculptKind::MoveUp, lo: -0.006, hi: 0.006,
        mesh: Some(FM_CHEEK_U), bone_tags: [0, 0],
    },
    // --- Nose (4 LOD0 mesh sliders) ---
    FaceChannel {
        id: "nose_w", label: "Nose Width", description: "Narrows or widens nose alae on the LOD0 head mesh.",
        category: FaceCategory::Nose, kind: SculptKind::ScaleW, lo: -0.30, hi: 0.30,
        mesh: Some(FM_NOSE_W), bone_tags: [0, 0],
    },
    FaceChannel {
        id: "nose_l", label: "Nose Length (Shorter)", description: "Shortens nose tip projection (0 to -6 mm).",
        category: FaceCategory::Nose, kind: SculptKind::MoveFwd, lo: -0.006, hi: 0.0,
        mesh: Some(FM_NOSE_L), bone_tags: [0, 0],
    },
    FaceChannel {
        id: "nose_u", label: "Nose Tip Height", description: "Turns the nose tip slightly upward or downward.",
        category: FaceCategory::Nose, kind: SculptKind::MoveUp, lo: -0.005, hi: 0.005,
        mesh: Some(FM_NOSE_U), bone_tags: [0, 0],
    },
    FaceChannel {
        id: "nose_b", label: "Nose Bridge", description: "Raises or recesses the upper nose bridge.",
        category: FaceCategory::Nose, kind: SculptKind::MoveFwd, lo: -0.005, hi: 0.005,
        mesh: Some(FM_NOSE_B), bone_tags: [0, 0],
    },
    // --- Lips (2 LOD0 mesh sliders) ---
    FaceChannel {
        id: "lip_f", label: "Lip Fullness", description: "Plumps or thins lips while keeping the lip seam shut.",
        category: FaceCategory::Lips, kind: SculptKind::ScaleAll, lo: -0.30, hi: 0.30,
        mesh: Some(FM_LIP_F), bone_tags: [0, 0],
    },
    FaceChannel {
        id: "mouth_w", label: "Mouth Width", description: "Widens or narrows the mouth corners.",
        category: FaceCategory::Lips, kind: SculptKind::ScaleW, lo: -0.25, hi: 0.25,
        mesh: Some(FM_MOUTH_W), bone_tags: [0, 0],
    },
    // --- Eyes (6 bone sliders) ---
    FaceChannel {
        id: "eye_s", label: "Eye Size", description: "Scales left & right eyeball bones uniformly.",
        category: FaceCategory::Eyes, kind: SculptKind::ScaleAll, lo: -0.12, hi: 0.12,
        mesh: None, bone_tags: [TAG_FB_L_EYEBALL, TAG_FB_R_EYEBALL],
    },
    FaceChannel {
        id: "eye_o", label: "Eyes Apart", description: "Moves left & right eyes wider apart or closer together.",
        category: FaceCategory::Eyes, kind: SculptKind::MoveSide, lo: -0.004, hi: 0.004,
        mesh: None, bone_tags: [TAG_FB_L_EYEBALL, TAG_FB_R_EYEBALL],
    },
    FaceChannel {
        id: "eye_u", label: "Eye Height", description: "Raises or lowers both eyes.",
        category: FaceCategory::Eyes, kind: SculptKind::MoveUp, lo: -0.004, hi: 0.004,
        mesh: None, bone_tags: [TAG_FB_L_EYEBALL, TAG_FB_R_EYEBALL],
    },
    FaceChannel {
        id: "eye_f", label: "Eye Depth", description: "Moves eyes forward or deeper set.",
        category: FaceCategory::Eyes, kind: SculptKind::MoveFwd, lo: -0.004, hi: 0.004,
        mesh: None, bone_tags: [TAG_FB_L_EYEBALL, TAG_FB_R_EYEBALL],
    },
    FaceChannel {
        id: "iris_s", label: "Iris Size", description: "Scales left & right iris bones.",
        category: FaceCategory::Eyes, kind: SculptKind::ScaleAll, lo: -0.25, hi: 0.25,
        mesh: None, bone_tags: [TAG_FB_L_IRIS, TAG_FB_R_IRIS],
    },
    FaceChannel {
        id: "pupil_s", label: "Pupil Size", description: "Dilates or constricts left & right pupil bones.",
        category: FaceCategory::Eyes, kind: SculptKind::ScaleAll, lo: -0.50, hi: 0.80,
        mesh: None, bone_tags: [TAG_FB_L_PUPIL, TAG_FB_R_PUPIL],
    },
    // --- Ears (6 bone sliders) ---
    FaceChannel {
        id: "ear_s", label: "Ear Size", description: "Scales both ears uniformly.",
        category: FaceCategory::Ears, kind: SculptKind::ScaleAll, lo: -0.25, hi: 0.30,
        mesh: None, bone_tags: [TAG_EAR_L_CANAL, TAG_EAR_R_CANAL],
    },
    FaceChannel {
        id: "ear_o", label: "Ears Out", description: "Flairs ears outward or tucks closer to the head.",
        category: FaceCategory::Ears, kind: SculptKind::MoveSide, lo: -0.008, hi: 0.008,
        mesh: None, bone_tags: [TAG_EAR_L_CANAL, TAG_EAR_R_CANAL],
    },
    FaceChannel {
        id: "ear_u", label: "Ear Height", description: "Raises or lowers both ears.",
        category: FaceCategory::Ears, kind: SculptKind::MoveUp, lo: -0.008, hi: 0.008,
        mesh: None, bone_tags: [TAG_EAR_L_CANAL, TAG_EAR_R_CANAL],
    },
    FaceChannel {
        id: "ear_lobe", label: "Earlobe Size", description: "Scales both earlobes.",
        category: FaceCategory::Ears, kind: SculptKind::ScaleAll, lo: -0.40, hi: 0.60,
        mesh: None, bone_tags: [TAG_EAR_L_LOBE, TAG_EAR_R_LOBE],
    },
    FaceChannel {
        id: "ear_top_u", label: "Ear Tips Height", description: "Raises or lowers the upper ear tips.",
        category: FaceCategory::Ears, kind: SculptKind::MoveUp, lo: -0.006, hi: 0.008,
        mesh: None, bone_tags: [TAG_EAR_L_TOP, TAG_EAR_R_TOP],
    },
    FaceChannel {
        id: "ear_top_o", label: "Ear Tips Out", description: "Flares or tucks the upper ear tips.",
        category: FaceCategory::Ears, kind: SculptKind::MoveSide, lo: -0.006, hi: 0.008,
        mesh: None, bone_tags: [TAG_EAR_L_TOP, TAG_EAR_R_TOP],
    },
    // --- Teeth (3 bone sliders) ---
    FaceChannel {
        id: "teeth_u", label: "Teeth Up / Down", description: "Raises or lowers upper & lower teeth roots.",
        category: FaceCategory::Teeth, kind: SculptKind::MoveUp, lo: -0.010, hi: 0.010,
        mesh: None, bone_tags: [TAG_TEETH_TOP, TAG_TEETH_BOT],
    },
    FaceChannel {
        id: "teeth_f", label: "Teeth Forward / Back", description: "Shifts teeth forward or recessed back.",
        category: FaceCategory::Teeth, kind: SculptKind::MoveFwd, lo: -0.010, hi: 0.010,
        mesh: None, bone_tags: [TAG_TEETH_TOP, TAG_TEETH_BOT],
    },
    FaceChannel {
        id: "teeth_s", label: "Teeth Size", description: "Scales upper & lower teeth roots.",
        category: FaceCategory::Teeth, kind: SculptKind::ScaleAll, lo: -0.12, hi: 0.15,
        mesh: None, bone_tags: [TAG_TEETH_TOP, TAG_TEETH_BOT],
    },
    // --- Head & Neck (3 bone sliders) ---
    FaceChannel {
        id: "occ", label: "Back of Head", description: "Adjusts occipital cranium fullness (bm_occipitalis).",
        category: FaceCategory::HeadNeck, kind: SculptKind::MoveBack, lo: -0.010, hi: 0.012,
        mesh: None, bone_tags: [TAG_BM_OCC, 0],
    },
    FaceChannel {
        id: "throat", label: "Throat (Adam's Apple)", description: "Adjusts throat projection (bm_throat2).",
        category: FaceCategory::HeadNeck, kind: SculptKind::MoveFwd, lo: -0.008, hi: 0.010,
        mesh: None, bone_tags: [TAG_BM_THROAT2, 0],
    },
    FaceChannel {
        id: "neck_w", label: "Neck Sides", description: "Widens or narrows neck sides (bm_l/r_mastoid2).",
        category: FaceCategory::HeadNeck, kind: SculptKind::MoveSide, lo: -0.008, hi: 0.010,
        mesh: None, bone_tags: [TAG_BM_L_MASTOID2, TAG_BM_R_MASTOID2],
    },
];

/// Resolves a canonical 38-slider channel index (with or without `face_sculpt_` prefix).
pub fn channel_index(key: &str) -> Option<usize> {
    let stripped = key.strip_prefix("face_sculpt_").unwrap_or(key);
    CHANNELS.iter().position(|c| c.id.eq_ignore_ascii_case(stripped))
}

/// Backward-compatible parser for `body_sliders.txt`: accepts all 38 canonical `face_sculpt_<id>`
/// keys AND legacy 10-slider keys (`face_width`, `face_length`, `jaw_size`, `chin_length`,
/// `cheekbones`, `eye_size`, `eye_spacing`, `lip_fullness`, `mouth_width`).
pub fn parse_persisted_key(key: &str, raw_val: f32) -> Option<(usize, f32)> {
    if !raw_val.is_finite() {
        return None;
    }
    let stripped = key.strip_prefix("face_sculpt_").unwrap_or(key);
    if let Some(idx) = CHANNELS.iter().position(|c| c.id.eq_ignore_ascii_case(stripped)) {
        return Some((idx, CHANNELS[idx].clamp(raw_val)));
    }
    // Legacy v0.1.22-beta.15..41 keys stored in normalized `-1.0..+1.0` scale:
    let legacy_idx = match stripped.to_ascii_lowercase().as_str() {
        "face_width" => Some(IDX_HEAD_W),
        "face_length" => Some(IDX_HEAD_H),
        "jaw_size" => Some(IDX_JAW_S),
        "chin_length" => Some(IDX_CHIN_F),
        "cheekbones" => Some(IDX_CHEEK_S),
        "eye_size" => Some(IDX_EYE_S),
        "eye_spacing" => Some(IDX_EYE_O),
        "lip_fullness" => Some(IDX_LIP_F),
        "mouth_width" => Some(IDX_MOUTH_W),
        _ => None,
    }?;
    let ch = &CHANNELS[legacy_idx];
    let norm = raw_val.clamp(-1.0, 1.0);
    let mapped = if norm >= 0.0 { norm * ch.hi } else { -norm * ch.lo };
    Some((legacy_idx, ch.clamp(mapped)))
}

#[derive(Clone, Copy, Debug)]
pub struct FacePreset {
    pub name: &'static str,
    pub description: &'static str,
    pub values: &'static [(usize, f32)],
}

pub const PRESETS: &[FacePreset] = &[
    FacePreset {
        name: "Restore Face to Vanilla",
        description: "Resets all 38 face sliders (17 LOD0 mesh + 21 face bones) back to Vanilla.",
        values: &[],
    },
    FacePreset {
        name: "Sculpted / Sharp Jaw",
        description: "Chiseled cheekbones, defined jawline, sharper chin, and subtle nose refinement.",
        values: &[
            (IDX_HEAD_W, -0.03),
            (IDX_JAW_WM, 0.005),
            (IDX_JAW_F, 0.003),
            (IDX_CHIN_W, -0.12),
            (IDX_CHIN_F, 0.004),
            (IDX_CHEEK_S, -0.10),
            (IDX_CHEEK_O, 0.005),
            (IDX_CHEEK_U, 0.003),
            (IDX_NOSE_W, -0.10),
        ],
    },
    FacePreset {
        name: "Soft / Doll Face",
        description: "Slightly larger eyes, fuller cheeks & lips, softer narrow jaw, petite nose.",
        values: &[
            (IDX_HEAD_H, -0.03),
            (IDX_JAW_S, -0.06),
            (IDX_JAW_WM, -0.005),
            (IDX_CHIN_S, -0.12),
            (IDX_CHEEK_S, 0.16),
            (IDX_NOSE_W, -0.14),
            (IDX_NOSE_L, -0.002),
            (IDX_NOSE_U, 0.002),
            (IDX_LIP_F, 0.18),
            (IDX_EYE_S, 0.08),
            (IDX_IRIS_S, 0.10),
        ],
    },
    FacePreset {
        name: "Runway Model",
        description: "High prominent cheekbones, refined narrow nose, fuller lips, sleek jawline.",
        values: &[
            (IDX_HEAD_W, -0.04),
            (IDX_JAW_WM, -0.004),
            (IDX_CHIN_F, 0.003),
            (IDX_CHEEK_O, 0.007),
            (IDX_CHEEK_U, 0.004),
            (IDX_CHEEK_S, -0.12),
            (IDX_NOSE_W, -0.15),
            (IDX_NOSE_B, 0.002),
            (IDX_LIP_F, 0.20),
            (IDX_MOUTH_W, 0.08),
            (IDX_EYE_S, 0.05),
        ],
    },
    FacePreset {
        name: "Caricature / Stylized",
        description: "Exaggerated playful proportions for screenshots and stylized looks.",
        values: &[
            (IDX_HEAD_W, 0.08),
            (IDX_JAW_S, 0.10),
            (IDX_CHIN_F, 0.008),
            (IDX_CHEEK_O, 0.008),
            (IDX_NOSE_U, 0.004),
            (IDX_LIP_F, 0.28),
            (IDX_MOUTH_W, 0.20),
            (IDX_EYE_S, 0.12),
            (IDX_EAR_S, 0.25),
            (IDX_EAR_O, 0.006),
        ],
    },
];

/// Per-protagonist persisted face sculpt state (all 38 sliders).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterFace {
    pub values: [f32; NUM_FACE_CHANNELS],
}

impl Default for CharacterFace {
    fn default() -> Self {
        Self { values: [0.0; NUM_FACE_CHANNELS] }
    }
}

impl CharacterFace {
    #[inline]
    pub fn get(&self, idx: usize) -> f32 {
        self.values.get(idx).copied().unwrap_or(0.0)
    }

    #[inline]
    pub fn set(&mut self, idx: usize, v: f32) {
        if idx < NUM_FACE_CHANNELS {
            self.values[idx] = CHANNELS[idx].clamp(v);
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        self.values = [0.0; NUM_FACE_CHANNELS];
    }

    #[inline]
    pub fn reset(&mut self) {
        self.clear();
    }

    pub fn apply_preset(&mut self, preset: &FacePreset) {
        self.clear();
        for &(idx, v) in preset.values {
            self.set(idx, v);
        }
    }

    pub fn is_vanilla(&self) -> bool {
        self.values.iter().all(|&v| v.abs() < 1e-5)
    }

    pub fn has_bone_edits(&self) -> bool {
        CHANNELS
            .iter()
            .enumerate()
            .any(|(i, c)| c.mesh.is_none() && self.values[i].abs() >= 1e-5)
    }

    pub fn has_mesh_edits(&self) -> bool {
        CHANNELS
            .iter()
            .enumerate()
            .any(|(i, c)| c.mesh.is_some() && self.values[i].abs() >= 1e-5)
    }

    pub fn active_count(&self) -> usize {
        self.values.iter().filter(|&&v| v.abs() >= 1e-5).count()
    }

    pub fn active_in_category(&self, cat: FaceCategory) -> usize {
        CHANNELS
            .iter()
            .enumerate()
            .filter(|&(i, c)| c.category == cat && self.values[i].abs() >= 1e-5)
            .count()
    }

    /// Extracts the 17 LOD0 head-mesh slider values in `FM_JAW_S..=FM_MOUTH_W` order.
    pub fn mesh_values(&self) -> [f32; NUM_MESH_SLIDERS] {
        let mut out = [0.0f32; NUM_MESH_SLIDERS];
        for (i, ch) in CHANNELS.iter().enumerate() {
            if let Some(m) = ch.mesh {
                if m < NUM_MESH_SLIDERS {
                    out[m] = self.values[i];
                }
            }
        }
        out
    }
}

/// Steps one face channel by `delta`, clamping cleanly to `[ch.lo, ch.hi]` and snapping near 0.
pub fn step_channel(idx: usize, cur: f32, delta: f32) -> f32 {
    let Some(ch) = CHANNELS.get(idx) else {
        return 0.0;
    };
    let next = ch.clamp(cur + delta);
    // Cleanly round to 0.0001 precision (0.1 mm / 0.01%) so no floating-point drift accumulates.
    let q = if next >= 0.0 {
        ((next * 10_000.0 + 0.5) as i64) as f32 / 10_000.0
    } else {
        -((-next * 10_000.0 + 0.5) as i64) as f32 / 10_000.0
    };
    ch.clamp(q)
}

// --- Pure `pose_base()`, `fs_adjust()`, `fs_mapping()`, and `FsSet` (host-testable!) ------------

pub const FS_MAX_ENT: usize = 40;

#[derive(Clone, Copy, Debug)]
pub struct FsEnt {
    pub slot: i32,
    pub bone: i32,
    pub t: [f32; 3],
    pub s: [f32; 3],
    pub lt: [f32; 3],
    pub bt: [f32; 3],
    pub ls: [f32; 3],
    pub bs: [f32; 3],
    pub seen: bool,
}

impl FsEnt {
    pub const fn empty() -> Self {
        Self {
            slot: -1,
            bone: -1,
            t: [0.0; 3],
            s: [1.0, 1.0, 1.0],
            lt: [0.0; 3],
            bt: [0.0; 3],
            ls: [0.0; 3],
            bs: [1.0, 1.0, 1.0],
            seen: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FsSet {
    pub skel: usize,
    pub n: usize,
    pub slots: i32,
    pub count: i32,
    pub pending: bool,
    pub e: [FsEnt; FS_MAX_ENT],
}

impl FsSet {
    pub const fn empty() -> Self {
        Self {
            skel: 0,
            n: 0,
            slots: 0,
            count: 0,
            pending: false,
            e: [FsEnt::empty(); FS_MAX_ENT],
        }
    }
}

/// Per-axis non-compounding pose latching (`sculpt.inc::pose_base`):
/// A pose update can rewrite one axis and leave our previous output on the other axes.
/// Keep each untouched axis latched on its unmodified game `base` so repeated passes NEVER compound!
pub fn pose_base(seen: bool, now: &[f32; 3], last: &[f32; 3], base: &mut [f32; 3]) -> bool {
    for i in 0..3 {
        if !now[i].is_finite() {
            return false;
        }
    }
    for i in 0..3 {
        if !seen || now[i] != last[i] {
            base[i] = now[i];
        }
    }
    true
}

/// Applies one `FsEnt`'s `(t, s)` onto a 12-float local pose transform `[quat(4), trans(4), scale(4)]`
/// using `pose_base()` per-axis latching.
pub fn fs_adjust(e: &mut FsEnt, d: &mut [f32; 12]) {
    let mut bt = e.bt;
    let mut bs = e.bs;
    let now_t = [d[4], d[5], d[6]];
    let now_s = [d[8], d[9], d[10]];
    if !pose_base(e.seen, &now_t, &e.lt, &mut bt) || !pose_base(e.seen, &now_s, &e.ls, &mut bs) {
        return;
    }
    let mut nt = [0.0f32; 3];
    let mut ns = [0.0f32; 3];
    for i in 0..3 {
        nt[i] = bt[i] + e.t[i];
        ns[i] = bs[i] * e.s[i];
        if !nt[i].is_finite() || !ns[i].is_finite() {
            return;
        }
    }
    e.bt = bt;
    e.bs = bs;
    d[4] = nt[0];
    d[5] = nt[1];
    d[6] = nt[2];
    d[8] = ns[0];
    d[9] = ns[1];
    d[10] = ns[2];
    e.lt = nt;
    e.ls = ns;
    e.seen = true;
}

/// Validates live `crSkeleton` remap table against our bound `FsSet` so we never steer a slot
/// after the head sub-skeleton streams in or changes layout (`sculpt.inc::fs_mapping`).
pub fn fs_mapping(s: &FsSet, n: i32, count: i32, map: &[i16]) -> bool {
    if n != s.slots || count != s.count || count <= 0 || count > 4096 || n <= 0 || n > 2048 {
        return false;
    }
    if map.len() < count as usize {
        return false;
    }
    for i in 0..s.n {
        let e = &s.e[i];
        if e.bone < 0
            || e.bone >= count
            || e.slot < 0
            || e.slot >= n
            || i32::from(map[e.bone as usize]) != e.slot
        {
            return false;
        }
    }
    true
}

// --- Lock-free Per-Slot Published State (Jason = 0, Lucia = 1) -----------------------------------

static SLOT_VAL_BITS: [[AtomicU32; NUM_FACE_CHANNELS]; 2] =
    [const { [const { AtomicU32::new(0) }; NUM_FACE_CHANNELS] }; 2];
static SLOT_ACTIVE: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static SLOT_GEN: [AtomicU32; 2] = [AtomicU32::new(1), AtomicU32::new(1)];

pub fn publish_slot(slot: usize, face: &CharacterFace) {
    if slot >= 2 {
        return;
    }
    let mut active = false;
    for i in 0..NUM_FACE_CHANNELS {
        let v = CHANNELS[i].clamp(face.values[i]);
        if v.abs() >= 1e-5 {
            active = true;
        }
        SLOT_VAL_BITS[slot][i].store(v.to_bits(), Ordering::Relaxed);
    }
    SLOT_ACTIVE[slot].store(active, Ordering::Release);
    SLOT_GEN[slot].fetch_add(1, Ordering::AcqRel);
}

#[inline]
pub fn is_slot_active(slot: usize) -> bool {
    slot < 2 && SLOT_ACTIVE[slot].load(Ordering::Acquire)
}

pub fn snapshot_slot(slot: usize) -> [f32; NUM_FACE_CHANNELS] {
    let mut out = [0.0f32; NUM_FACE_CHANNELS];
    if slot < 2 {
        for i in 0..NUM_FACE_CHANNELS {
            out[i] = f32::from_bits(SLOT_VAL_BITS[slot][i].load(Ordering::Relaxed));
        }
    }
    out
}

pub fn snapshot_mesh_slot(slot: usize) -> [f32; NUM_MESH_SLIDERS] {
    let vals = snapshot_slot(slot);
    let mut out = [0.0f32; NUM_MESH_SLIDERS];
    for (i, ch) in CHANNELS.iter().enumerate() {
        if let Some(m) = ch.mesh {
            if m < NUM_MESH_SLIDERS {
                out[m] = vals[i];
            }
        }
    }
    out
}

#[inline]
fn slot_has_bone_edits(vals: &[f32; NUM_FACE_CHANNELS]) -> bool {
    CHANNELS
        .iter()
        .enumerate()
        .any(|(i, c)| c.mesh.is_none() && vals[i].abs() >= 1e-5)
}

// =================================================================================================
// Windows x64 Runtime: Bind-Time Parent-Frame Projection, Double-Buffered `FsSet`, `FsXtra`, `fs_pose`
// =================================================================================================

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod runtime {
    use super::*;
    use core::sync::atomic::{AtomicPtr, AtomicUsize};
    use viper_rt::hooks;

    const RVA_GET_ENTITY_SKELETON: u32 = 0x04E2_58A0;
    const RVA_BONE_ID_TO_IDX: u32 = 0x0007_46E0;
    const RVA_SKEL_WORLD_POS: u32 = 0x04FB_4F10;
    const RVA_SKEL_WORLD_ROT: u32 = 0x0512_9280;

    const PROLOGUE_WORLD_POS: &[u8] = &[
        0x56, 0x57, 0x48, 0x83, 0xEC, 0x68, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x50, 0x41, 0x83, 0xF8, 0xFF,
    ];
    const PROLOGUE_WORLD_ROT: &[u8] = &[
        0x56, 0x57, 0x48, 0x81, 0xEC, 0x98, 0x00, 0x00, 0x00, 0xC5, 0x78, 0x29, 0x8C, 0x24, 0x80, 0x00,
    ];

    const FS_XN: usize = 6;

    static ENABLED: AtomicBool = AtomicBool::new(true);
    static mut PLAYER_SETS: [FsSet; 2] = [FsSet::empty(), FsSet::empty()];
    static PLAYER_LIVE: AtomicPtr<FsSet> = AtomicPtr::new(core::ptr::null_mut());
    static PLAYER_HITS: AtomicU32 = AtomicU32::new(0);

    struct FsXtra {
        ped: usize,
        slot: usize,
        bound_gen: u32,
        next_bind_ms: u64,
        missing: i32,
        partial_since_ms: u64,
        sets: [FsSet; 2],
        live: AtomicPtr<FsSet>,
        hits: AtomicU32,
    }

    impl FsXtra {
        const fn empty() -> Self {
            Self {
                ped: 0,
                slot: 0,
                bound_gen: 0,
                next_bind_ms: 0,
                missing: 0,
                partial_since_ms: 0,
                sets: [FsSet::empty(), FsSet::empty()],
                live: AtomicPtr::new(core::ptr::null_mut()),
                hits: AtomicU32::new(0),
            }
        }
    }

    static mut XTRA: [FsXtra; FS_XN] = [const { FsXtra::empty() }; FS_XN];
    static XTRA_COUNT: AtomicUsize = AtomicUsize::new(0);

    struct PlayerBindState {
        last_ped: usize,
        last_slot: usize,
        last_gen: u32,
        next_liveness_ms: u64,
        next_retry_ms: u64,
        missing: i32,
        partial_since_ms: u64,
        logged_skel: usize,
        last_fail_log_ms: u64,
        last_fail_code: u8,
    }

    static mut PSTATE: PlayerBindState = PlayerBindState {
        last_ped: 0,
        last_slot: usize::MAX,
        last_gen: 0,
        next_liveness_ms: 0,
        next_retry_ms: 0,
        missing: 0,
        partial_since_ms: 0,
        logged_skel: 0,
        last_fail_log_ms: 0,
        last_fail_code: 0,
    };

    #[inline]
    fn valid_ptr(p: usize) -> bool {
        p >= 0x1_0000 && p < 0x0000_7FFF_FFFF_FFFF && (p & 3) == 0
    }

    /// Zero-syscall VEH-guarded read via `crate::safe_mem::try_read`!
    #[inline]
    fn rd<T: Copy>(addr: usize) -> Option<T> {
        crate::safe_mem::try_read::<T>(addr)
    }

    fn sqrt_f32(x: f32) -> f32 {
        if x <= 0.0 || !x.is_finite() {
            return 0.0;
        }
        let mut g = x * 0.5 + 0.5;
        for _ in 0..7 {
            g = 0.5 * (g + x / g);
        }
        g
    }

    fn vec_norm(v: &mut [f32; 3]) -> bool {
        let l = sqrt_f32(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
        if !(l > 1e-6) || !l.is_finite() {
            return false;
        }
        v[0] /= l;
        v[1] /= l;
        v[2] /= l;
        true
    }

    #[inline]
    fn qrot(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
        let ux = q[1] * v[2] - q[2] * v[1];
        let uy = q[2] * v[0] - q[0] * v[2];
        let uz = q[0] * v[1] - q[1] * v[0];
        let uux = q[1] * uz - q[2] * uy;
        let uuy = q[2] * ux - q[0] * uz;
        let uuz = q[0] * uy - q[1] * ux;
        [
            v[0] + 2.0 * (q[3] * ux + uux),
            v[1] + 2.0 * (q[3] * uy + uuy),
            v[2] + 2.0 * (q[3] * uz + uuz),
        ]
    }

    fn sites_ok() -> Option<usize> {
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 || size == 0 {
            return None;
        }
        let wp_ok = unsafe { !hooks::is_prologue_patched(base, size, RVA_SKEL_WORLD_POS, PROLOGUE_WORLD_POS) };
        let wr_ok = unsafe { !hooks::is_prologue_patched(base, size, RVA_SKEL_WORLD_ROT, PROLOGUE_WORLD_ROT) };
        (wp_ok && wr_ok && (RVA_BONE_ID_TO_IDX as usize) < size).then_some(base)
    }

    /// Resolves `ped`'s live `crSkeleton*` via GTA VI `1.0.2.1`'s verified `GetEntitySkeleton(ped)`
    /// (`RVA 0x04E2_58A0`, matching `height.rs` & `VICBBE`) with `vtable[0xA8](ped)` fallback
    /// (matching Modmee `posehook.inc:29-32`).
    fn resolve_ped_skeleton(ped: usize) -> Option<usize> {
        if !valid_ptr(ped) {
            return None;
        }
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 || size == 0 {
            return None;
        }
        if (RVA_GET_ENTITY_SKELETON as usize) < size {
            let f: unsafe extern "system" fn(usize) -> usize =
                unsafe { core::mem::transmute(base + RVA_GET_ENTITY_SKELETON as usize) };
            let skel = unsafe { f(ped) };
            if valid_ptr(skel) {
                return Some(skel);
            }
        }
        // Fallback: `ped->vtable[0xA8](ped)` (Modmee `st_open`).
        let vt = rd::<usize>(ped)?;
        if vt < base || vt >= base.saturating_add(size) {
            return None;
        }
        let getter = rd::<usize>(vt + 0xA8)?;
        if getter < base || getter >= base.saturating_add(size) {
            return None;
        }
        let f: unsafe extern "system" fn(usize) -> usize = unsafe { core::mem::transmute(getter) };
        let skel = unsafe { f(ped) };
        valid_ptr(skel).then_some(skel)
    }

    fn open_skel(ped: usize) -> Option<(usize, usize, i32, i32, i32)> {
        let skel = resolve_ped_skeleton(ped)?;
        let buf = rd::<usize>(skel)?;
        let n0 = rd::<i32>(skel + 0x1D0)?;
        let count = rd::<i32>(skel + 0x1D4)?;
        let slots = rd::<i32>(skel + 0x1D8)?;
        if !valid_ptr(buf) || n0 <= 0 || count <= 0 || slots <= 0 || count > 4096 || slots > 2048 || n0 > count {
            return None;
        }
        Some((skel, buf, n0, count, slots))
    }

    #[repr(C, align(16))]
    struct AlignedV4([f32; 4]);

    /// Verified GTA VI 1.0.2.1 `crSkeleton::GetBoneIndexFromTag(skel, tag, *mut i32) -> u8` (`0x0007_46E0`).
    fn bone_idx(base: usize, skel: usize, tag: u32) -> i32 {
        if tag == 0 {
            return -1;
        }
        let mut out: i32 = -1;
        let f: unsafe extern "system" fn(usize, u32, *mut i32) -> u8 =
            unsafe { core::mem::transmute(base + RVA_BONE_ID_TO_IDX as usize) };
        if unsafe { f(skel, tag, &mut out) } != 0 {
            out
        } else {
            -1
        }
    }

    fn world_pos(base: usize, skel: usize, bidx: i32) -> Option<[f32; 3]> {
        if bidx < 0 {
            return None;
        }
        let mut out = AlignedV4([0.0f32; 4]);
        let f: unsafe extern "system" fn(usize, *mut AlignedV4, i32) =
            unsafe { core::mem::transmute(base + RVA_SKEL_WORLD_POS as usize) };
        unsafe { f(skel, &mut out, bidx) };
        if (out.0[0] + out.0[1] + out.0[2]).is_finite() {
            Some([out.0[0], out.0[1], out.0[2]])
        } else {
            None
        }
    }

    fn world_rot(base: usize, skel: usize, bidx: i32) -> Option<[f32; 4]> {
        if bidx < 0 {
            return None;
        }
        let mut out = AlignedV4([0.0f32; 4]);
        let f: unsafe extern "system" fn(usize, *mut AlignedV4, i32) =
            unsafe { core::mem::transmute(base + RVA_SKEL_WORLD_ROT as usize) };
        unsafe { f(skel, &mut out, bidx) };
        let n2 = out.0[0] * out.0[0] + out.0[1] * out.0[1] + out.0[2] * out.0[2] + out.0[3] * out.0[3];
        if (out.0[0] + out.0[1] + out.0[2] + out.0[3]).is_finite() && n2 > 1e-8 {
            Some(out.0)
        } else {
            None
        }
    }

    fn parent_of(skel: usize, n0: i32, bidx: i32) -> i32 {
        if bidx < 0 {
            return -1;
        }
        if bidx < n0 {
            let sd = rd::<usize>(skel + 0x18).unwrap_or(0);
            if valid_ptr(sd) {
                let par0 = rd::<usize>(sd + 0x40).unwrap_or(0);
                if valid_ptr(par0) {
                    return i32::from(rd::<i16>(par0 + (bidx as usize) * 2).unwrap_or(-1));
                }
            }
        } else {
            let par1 = rd::<usize>(skel + 0x198).unwrap_or(0);
            if valid_ptr(par1) {
                return i32::from(rd::<i16>(par1 + ((bidx - n0) as usize) * 2).unwrap_or(-1));
            }
        }
        -1
    }

    fn set_still_current(s: &FsSet, skel: usize, buf: usize, count: i32, slots: i32) -> bool {
        if s.skel != skel || s.slots != slots || s.count != count {
            return false;
        }
        let remap = buf + (2 * (slots as usize) + 1) * 48;
        for i in 0..s.n {
            let e = &s.e[i];
            if e.bone < 0 || e.bone >= count {
                return false;
            }
            let Some(sl) = rd::<i16>(remap + (e.bone as usize) * 2) else {
                return false;
            };
            if i32::from(sl) != e.slot {
                return false;
            }
        }
        true
    }

    /// Binds the 21 bone sliders into `out` using Modmee's `S_SKEL_WORLD_POS` + `S_SKEL_WORLD_ROT`
    /// bind-time parent-frame projection, preserving latched `pose_base` values from `live`.
    fn bind_set(
        ped: usize,
        vals: &[f32; NUM_FACE_CHANNELS],
        out: &mut FsSet,
        live: Option<&FsSet>,
    ) -> Result<i32, u8> {
        let base = sites_ok().ok_or(1u8)?;
        let (skel, buf, n0, count, slots) = open_skel(ped).ok_or(1u8)?;
        let remap = buf + (2 * (slots as usize) + 1) * 48;

        let el = world_pos(base, skel, bone_idx(base, skel, TAG_FB_L_EYEBALL)).ok_or(2u8)?;
        let er = world_pos(base, skel, bone_idx(base, skel, TAG_FB_R_EYEBALL)).ok_or(2u8)?;
        let hd = world_pos(base, skel, bone_idx(base, skel, TAG_SKEL_HEAD)).ok_or(2u8)?;
        let nk = world_pos(base, skel, bone_idx(base, skel, TAG_SKEL_NECK1)).ok_or(2u8)?;

        let mut side = [el[0] - er[0], el[1] - er[1], el[2] - er[2]];
        let mut up = [hd[0] - nk[0], hd[1] - nk[1], hd[2] - nk[2]];
        if !vec_norm(&mut side) {
            return Err(3);
        }
        let du = up[0] * side[0] + up[1] * side[1] + up[2] * side[2];
        for i in 0..3 {
            up[i] -= side[i] * du;
        }
        if !vec_norm(&mut up) {
            return Err(3);
        }
        let mut fwd = [
            side[1] * up[2] - side[2] * up[1],
            side[2] * up[0] - side[0] * up[2],
            side[0] * up[1] - side[1] * up[0],
        ];
        let em = [
            (el[0] + er[0]) * 0.5 - hd[0],
            (el[1] + er[1]) * 0.5 - hd[1],
            (el[2] + er[2]) * 0.5 - hd[2],
        ];
        if fwd[0] * em[0] + fwd[1] * em[1] + fwd[2] * em[2] < 0.0 {
            fwd = [-fwd[0], -fwd[1], -fwd[2]];
        }
        let dirs = [side, up, fwd];

        *out = FsSet::empty();
        out.skel = skel;
        out.slots = slots;
        out.count = count;

        let mut missing = 0i32;

        for (ci, ch) in CHANNELS.iter().enumerate() {
            if ch.mesh.is_some() {
                continue;
            }
            let v = ch.clamp(vals[ci]);
            for (k, &tag) in ch.bone_tags.iter().enumerate() {
                if tag == 0 {
                    continue;
                }
                let b = bone_idx(base, skel, tag);
                let sl = if b >= 0 && b < count {
                    rd::<i16>(remap + (b as usize) * 2).map(i32::from).unwrap_or(-1)
                } else {
                    -1
                };
                if sl < 0 || sl >= slots {
                    missing += 1;
                    if v.abs() >= 1e-5 {
                        out.pending = true;
                    }
                    continue;
                }
                // Find or allocate FsEnt for this slot.
                let ent_idx = match (0..out.n).find(|&i| out.e[i].slot == sl) {
                    Some(i) => i,
                    None => {
                        if out.n >= FS_MAX_ENT {
                            continue;
                        }
                        let i = out.n;
                        out.n += 1;
                        out.e[i] = FsEnt::empty();
                        out.e[i].slot = sl;
                        out.e[i].bone = b;
                        if let Some(lv) = live {
                            if lv.skel == skel && lv.slots == slots {
                                for j in 0..lv.n {
                                    if lv.e[j].slot == sl && lv.e[j].bone == b && lv.e[j].seen {
                                        out.e[i].lt = lv.e[j].lt;
                                        out.e[i].bt = lv.e[j].bt;
                                        out.e[i].ls = lv.e[j].ls;
                                        out.e[i].bs = lv.e[j].bs;
                                        out.e[i].seen = true;
                                        break;
                                    }
                                }
                            }
                        }
                        i
                    }
                };
                if v.abs() < 1e-5 {
                    continue;
                }
                let right = k == 1;
                match ch.kind {
                    SculptKind::ScaleAll => {
                        for ax in 0..3 {
                            out.e[ent_idx].s[ax] *= 1.0 + v;
                        }
                    }
                    SculptKind::ScaleW | SculptKind::ScaleU | SculptKind::ScaleF => {
                        let Some(q) = world_rot(base, skel, b) else {
                            missing += 1;
                            out.pending = true;
                            continue;
                        };
                        let want = dirs[ch.kind as usize];
                        let mut best = 0usize;
                        let mut bd = -1.0f32;
                        for ax in 0..3 {
                            let unit = [
                                if ax == 0 { 1.0 } else { 0.0 },
                                if ax == 1 { 1.0 } else { 0.0 },
                                if ax == 2 { 1.0 } else { 0.0 },
                            ];
                            let w = qrot(q, unit);
                            let d = (w[0] * want[0] + w[1] * want[1] + w[2] * want[2]).abs();
                            if d > bd {
                                bd = d;
                                best = ax;
                            }
                        }
                        out.e[ent_idx].s[best] *= 1.0 + v;
                    }
                    SculptKind::MoveSide | SculptKind::MoveUp | SculptKind::MoveFwd | SculptKind::MoveBack => {
                        let pa = parent_of(skel, n0, b);
                        let Some(q) = world_rot(base, skel, pa) else {
                            missing += 1;
                            out.pending = true;
                            continue;
                        };
                        let dir_i = match ch.kind {
                            SculptKind::MoveSide => 0,
                            SculptKind::MoveUp => 1,
                            SculptKind::MoveFwd | SculptKind::MoveBack => 2,
                            _ => 0,
                        };
                        let want = dirs[dir_i];
                        let sg = if (ch.kind == SculptKind::MoveSide && right)
                            || ch.kind == SculptKind::MoveBack
                        {
                            -1.0
                        } else {
                            1.0
                        };
                        let wv = [want[0] * v * sg, want[1] * v * sg, want[2] * v * sg];
                        let qc = [-q[0], -q[1], -q[2], q[3]];
                        let lv = qrot(qc, wv);
                        if (lv[0] + lv[1] + lv[2]).is_finite() {
                            for ax in 0..3 {
                                out.e[ent_idx].t[ax] += lv[ax];
                            }
                        }
                    }
                }
            }
        }
        if out.n == 0 {
            return Err(4);
        }
        Ok(missing)
    }

    /// Game-thread tick: binds/rebinds the active protagonist AND up to 6 `FsXtra` companion /
    /// cutscene protagonist copies (`extras: &[(ped_addr, slot)]`) scanned every 0.5 s!
    pub fn tick(player_ped: usize, player_slot: usize, extras: &[(usize, usize)], now_ms: u64) {
        if !ENABLED.load(Ordering::Acquire) {
            return;
        }
        // 1. Active player protagonist binding.
        let ps = unsafe { &mut *core::ptr::addr_of_mut!(PSTATE) };
        if player_slot < 2 && valid_ptr(player_ped) {
            let gen = SLOT_GEN[player_slot].load(Ordering::Acquire);
            let vals = snapshot_slot(player_slot);
            let want_bones = slot_has_bone_edits(&vals);
            if !want_bones {
                if !PLAYER_LIVE.load(Ordering::Acquire).is_null() {
                    PLAYER_LIVE.store(core::ptr::null_mut(), Ordering::Release);
                }
                ps.last_ped = player_ped;
                ps.last_slot = player_slot;
                ps.last_gen = gen;
                ps.missing = 0;
                ps.partial_since_ms = 0;
            } else {
                let live_ptr = PLAYER_LIVE.load(Ordering::Acquire);
                let live_ref = if live_ptr.is_null() { None } else { Some(unsafe { &*live_ptr }) };
                let edited = ps.last_gen != gen || ps.last_slot != player_slot || ps.last_ped != player_ped;
                // Throttle steady-state skeleton liveness checks to once per 500 ms (runs immediately on edit!).
                let check_liveness = edited || now_ms >= ps.next_liveness_ms;
                let skel_changed = if check_liveness {
                    ps.next_liveness_ms = now_ms.saturating_add(500);
                    match (live_ref, open_skel(player_ped)) {
                        (Some(lv), Some((sk, buf, _, cnt, sl))) => !set_still_current(lv, sk, buf, cnt, sl),
                        (None, Some(_)) => true,
                        _ => false,
                    }
                } else {
                    false
                };
                let partial_retry = ps.missing > 0
                    && ps.partial_since_ms != 0
                    && now_ms.saturating_sub(ps.partial_since_ms) < 60_000
                    && now_ms >= ps.next_retry_ms;
                let need_bind = edited
                    || skel_changed
                    || (live_ref.is_none() && now_ms >= ps.next_retry_ms)
                    || partial_retry;
                if need_bind {
                    let sets = unsafe { &mut *core::ptr::addr_of_mut!(PLAYER_SETS) };
                    let target_i = if core::ptr::eq(live_ptr, &sets[0] as *const FsSet) { 1 } else { 0 };
                    let target = &mut sets[target_i];
                    match bind_set(player_ped, &vals, target, live_ref) {
                        Ok(missing) => {
                            let partial_before = ps.partial_since_ms != 0
                                && live_ref.is_some_and(|lv| lv.skel == target.skel && lv.slots == target.slots);
                            if edited || !partial_before || missing <= ps.missing {
                                let new_skel = target.skel;
                                let new_n = target.n;
                                PLAYER_LIVE.store(target as *mut FsSet, Ordering::Release);
                                ps.last_ped = player_ped;
                                ps.last_slot = player_slot;
                                ps.last_gen = gen;
                                ps.missing = missing;
                                if missing > 0 {
                                    if ps.partial_since_ms == 0 {
                                        ps.partial_since_ms = now_ms;
                                    }
                                    ps.next_retry_ms = now_ms.saturating_add(1_000);
                                } else {
                                    ps.partial_since_ms = 0;
                                    ps.next_retry_ms = 0;
                                }
                                ps.last_fail_code = 0;
                                if ps.logged_skel != new_skel || edited {
                                    ps.logged_skel = new_skel;
                                    let active_bones = CHANNELS
                                        .iter()
                                        .enumerate()
                                        .filter(|&(i, c)| c.mesh.is_none() && vals[i].abs() >= 1e-5)
                                        .count();
                                    let who = if player_slot == 0 { "Jason" } else { "Lucia" };
                                    viper::log!(
                                        "face_sculpt: bound {new_n} bone entries on {who} (skel={new_skel:#x}, active_bones={active_bones}, missing={missing}, hits={})",
                                        PLAYER_HITS.load(Ordering::Relaxed)
                                    );
                                }
                            } else {
                                ps.next_retry_ms = now_ms.saturating_add(1_000);
                            }
                        }
                        Err(code) => {
                            ps.next_retry_ms = now_ms.saturating_add(1_000);
                            if code != ps.last_fail_code || now_ms.saturating_sub(ps.last_fail_log_ms) >= 5_000 {
                                ps.last_fail_code = code;
                                ps.last_fail_log_ms = now_ms;
                                let who = if player_slot == 0 { "Jason" } else { "Lucia" };
                                viper::log!(
                                    "face_sculpt: bind failed on {who} (err={code}, ped={player_ped:#x}, hits={})",
                                    PLAYER_HITS.load(Ordering::Relaxed)
                                );
                            }
                        }
                    }
                }
            }
        } else {
            PLAYER_LIVE.store(core::ptr::null_mut(), Ordering::Release);
        }

        // 2. FsXtra companion & cutscene protagonist copies (up to 6 slots).
        let xtra = unsafe { &mut *core::ptr::addr_of_mut!(XTRA) };
        // Clear any slot whose ped is no longer in `extras`.
        for x in xtra.iter_mut() {
            if x.ped != 0 && !extras.iter().any(|&(p, _)| p == x.ped) {
                x.live.store(core::ptr::null_mut(), Ordering::Release);
                x.ped = 0;
                x.missing = 0;
                x.partial_since_ms = 0;
            }
        }
        // Assign / bind each extra protagonist ped that has bone edits.
        for &(eped, eslot) in extras {
            if eslot >= 2 || !valid_ptr(eped) || eped == player_ped {
                continue;
            }
            let vals = snapshot_slot(eslot);
            let want_bones = slot_has_bone_edits(&vals);
            let existing = xtra.iter().position(|x| x.ped == eped);
            if !want_bones {
                if let Some(idx) = existing {
                    xtra[idx].live.store(core::ptr::null_mut(), Ordering::Release);
                }
                continue;
            }
            let idx = match existing {
                Some(i) => i,
                None => match xtra.iter().position(|x| x.ped == 0) {
                    Some(i) => {
                        xtra[i].ped = eped;
                        xtra[i].slot = eslot;
                        xtra[i].bound_gen = 0;
                        xtra[i].next_bind_ms = 0;
                        xtra[i].missing = 0;
                        xtra[i].partial_since_ms = 0;
                        i
                    }
                    None => continue,
                },
            };
            let x = &mut xtra[idx];
            x.slot = eslot;
            let gen = SLOT_GEN[eslot].load(Ordering::Acquire);
            let live_ptr = x.live.load(Ordering::Acquire);
            let live_ref = if live_ptr.is_null() { None } else { Some(unsafe { &*live_ptr }) };
            let skel_changed = match (live_ref, open_skel(eped)) {
                (Some(lv), Some((sk, buf, _, cnt, sl))) => !set_still_current(lv, sk, buf, cnt, sl),
                (None, Some(_)) => true,
                _ => false,
            };
            let edited = x.bound_gen != gen;
            let partial_retry = x.missing > 0
                && x.partial_since_ms != 0
                && now_ms.saturating_sub(x.partial_since_ms) < 60_000
                && now_ms >= x.next_bind_ms;
            if edited
                || skel_changed
                || (live_ref.is_none() && now_ms >= x.next_bind_ms)
                || partial_retry
            {
                let target_i = if core::ptr::eq(live_ptr, &x.sets[0] as *const FsSet) { 1 } else { 0 };
                let target = &mut x.sets[target_i];
                match bind_set(eped, &vals, target, live_ref) {
                    Ok(missing) => {
                        x.live.store(target as *mut FsSet, Ordering::Release);
                        x.bound_gen = gen;
                        x.missing = missing;
                        if missing > 0 {
                            if x.partial_since_ms == 0 {
                                x.partial_since_ms = now_ms;
                            }
                            x.next_bind_ms = now_ms.saturating_add(1_000);
                        } else {
                            x.partial_since_ms = 0;
                            x.next_bind_ms = 0;
                        }
                    }
                    Err(_) => {
                        x.next_bind_ms = now_ms.saturating_add(1_000);
                    }
                }
            }
        }
        let max_used = xtra.iter().rposition(|x| x.ped != 0).map_or(0, |i| i + 1);
        XTRA_COUNT.store(max_used, Ordering::Release);
    }

    /// Invoked from `height.rs`'s existing chained `hook_pose_update` (`0x04DA_5740`) on whichever
    /// worker thread posed `skel`. Calls `orig_skel_update(skel)` directly (ZERO re-entrancy!).
    pub unsafe fn fs_pose(skel: usize, orig_skel_update: usize) {
        if !ENABLED.load(Ordering::Acquire) || !valid_ptr(skel) {
            return;
        }
        let mut set_ptr = PLAYER_LIVE.load(Ordering::Acquire);
        let mut hits: &AtomicU32 = &PLAYER_HITS;
        if set_ptr.is_null() || (*set_ptr).skel != skel {
            set_ptr = core::ptr::null_mut();
            let xn = XTRA_COUNT.load(Ordering::Acquire).min(FS_XN);
            let xtra = &*core::ptr::addr_of!(XTRA);
            for i in 0..xn {
                let xp = xtra[i].live.load(Ordering::Acquire);
                if !xp.is_null() && (*xp).skel == skel {
                    set_ptr = xp;
                    hits = &xtra[i].hits;
                    break;
                }
            }
            if set_ptr.is_null() {
                return;
            }
        }
        let s = &mut *set_ptr;
        let buf = *(skel as *const usize);
        let count = *((skel + 0x1D4) as *const i32);
        let n = *((skel + 0x1D8) as *const i32);
        if !valid_ptr(buf) || n != s.slots || count != s.count || count <= 0 || n <= 0 {
            return;
        }
        let remap_ptr = (buf + (2 * (n as usize) + 1) * 48) as *const i16;
        let map = core::slice::from_raw_parts(remap_ptr, count as usize);
        if !fs_mapping(s, n, count, map) {
            return;
        }
        for i in 0..s.n {
            let e = &mut s.e[i];
            if e.slot < 0 || e.slot >= n {
                continue;
            }
            let d = &mut *((buf + (e.slot as usize) * 48) as *mut [f32; 12]);
            fs_adjust(e, d);
        }
        if orig_skel_update != 0 {
            let f: unsafe extern "win64" fn(usize) = core::mem::transmute(orig_skel_update);
            f(skel);
        }
        hits.fetch_add(1, Ordering::Relaxed);
    }

    pub fn shutdown() {
        ENABLED.store(false, Ordering::Release);
        PLAYER_LIVE.store(core::ptr::null_mut(), Ordering::Release);
        XTRA_COUNT.store(0, Ordering::Release);
        let xtra = unsafe { &mut *core::ptr::addr_of_mut!(XTRA) };
        for x in xtra.iter_mut() {
            x.live.store(core::ptr::null_mut(), Ordering::Release);
            x.ped = 0;
        }
    }
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
mod runtime {
    pub fn tick(_player_ped: usize, _player_slot: usize, _extras: &[(usize, usize)], _now_ms: u64) {}
    pub unsafe fn fs_pose(_skel: usize, _orig_skel_update: usize) {}
    pub fn shutdown() {}
}

pub fn tick(player_ped: usize, player_slot: usize, extras: &[(usize, usize)], now_ms: u64) {
    runtime::tick(player_ped, player_slot, extras, now_ms);
}

/// # Safety
/// Must be called from `height.rs`'s chained `hook_pose_update` with a valid live `crSkeleton`
/// pointer and `ORIG_SKEL_UPDATE` trampoline pointer.
pub unsafe fn fs_pose(skel: usize, orig_skel_update: usize) {
    runtime::fs_pose(skel, orig_skel_update);
}

pub fn shutdown() {
    runtime::shutdown();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thirty_eight_sliders_17_mesh_21_bone() {
        assert_eq!(CHANNELS.len(), 38);
        let mesh_cnt = CHANNELS.iter().filter(|c| c.mesh.is_some()).count();
        let bone_cnt = CHANNELS.iter().filter(|c| c.mesh.is_none()).count();
        assert_eq!(mesh_cnt, 17);
        assert_eq!(bone_cnt, 21);
        // Verify compile-time JOAAT matches verified GTA VI bone hashes.
        assert_eq!(TAG_BM_HEAD, 0x89EA_2ED6);
        assert_eq!(TAG_SKEL_HEAD, 0x34C5_3E77);
        // All 17 mesh indices 0..17 appear exactly once.
        let mut seen = [false; NUM_MESH_SLIDERS];
        for c in &CHANNELS {
            if let Some(m) = c.mesh {
                assert!(!seen[m], "duplicate mesh index {m}");
                seen[m] = true;
            } else {
                assert!(c.bone_tags[0] != 0, "bone channel {} missing bone tag", c.id);
            }
        }
        assert!(seen.iter().all(|&b| b));
    }

    #[test]
    fn pose_base_never_compounds_across_frames_or_partial_axis_updates() {
        let mut ent = FsEnt::empty();
        ent.t = [0.005, -0.002, 0.003];
        ent.s = [1.08, 0.95, 1.0];

        // Frame 1: game writes fresh pose.
        let mut d = [0.0, 0.0, 0.0, 1.0, 0.10, 0.20, 0.30, 0.0, 1.0, 1.0, 1.0, 0.0];
        fs_adjust(&mut ent, &mut d);
        assert!((d[4] - 0.105).abs() < 1e-6);
        assert!((d[5] - 0.198).abs() < 1e-6);
        assert!((d[8] - 1.08).abs() < 1e-6);

        // Frame 2: game does NOT rewrite `d` (reuses our previous output) — MUST NOT compound!
        fs_adjust(&mut ent, &mut d);
        assert!((d[4] - 0.105).abs() < 1e-6, "X compounded: {}", d[4]);
        assert!((d[8] - 1.08).abs() < 1e-6, "SX compounded: {}", d[8]);

        // Frame 3: game updates ONLY Y translation (d[5]) to 0.25, leaving X & Z untouched!
        d[5] = 0.25;
        fs_adjust(&mut ent, &mut d);
        assert!((d[4] - 0.105).abs() < 1e-6, "untouched X drifted: {}", d[4]);
        assert!((d[5] - 0.248).abs() < 1e-6, "updated Y wrong: {}", d[5]);
        assert!((d[6] - 0.303).abs() < 1e-6, "untouched Z drifted: {}", d[6]);
        assert!((d[8] - 1.08).abs() < 1e-6, "untouched scale drifted: {}", d[8]);
    }

    #[test]
    fn fs_mapping_rejects_remapped_slots() {
        let mut s = FsSet::empty();
        s.slots = 10;
        s.count = 16;
        s.n = 2;
        s.e[0].bone = 3;
        s.e[0].slot = 2;
        s.e[1].bone = 7;
        s.e[1].slot = 5;

        let mut map = [-1i16; 16];
        map[3] = 2;
        map[7] = 5;
        assert!(fs_mapping(&s, 10, 16, &map));
        assert!(!fs_mapping(&s, 11, 16, &map));
        map[7] = 6; // bone 7 moved to a different slot!
        assert!(!fs_mapping(&s, 10, 16, &map));
    }

    #[test]
    fn legacy_and_canonical_key_parsing() {
        assert_eq!(parse_persisted_key("face_sculpt_jaw_wm", 0.008), Some((IDX_JAW_WM, 0.008)));
        assert_eq!(parse_persisted_key("face_sculpt_pupil_s", 0.50), Some((IDX_PUPIL_S, 0.50)));
        // Legacy beta.15..41 keys map cleanly into new slider ranges!
        let (idx, val) = parse_persisted_key("face_sculpt_cheekbones", 0.50).unwrap();
        assert_eq!(idx, IDX_CHEEK_S);
        assert!((val - 0.15).abs() < 1e-5);
        let (idx2, val2) = parse_persisted_key("face_sculpt_jaw_size", 0.50).unwrap();
        assert_eq!(idx2, IDX_JAW_S);
        assert!((val2 - 0.06).abs() < 1e-5);
        assert_eq!(parse_persisted_key("face_sculpt_brow_height", 0.5), None);
    }
}
