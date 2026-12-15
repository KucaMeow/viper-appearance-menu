//! Bone-based Face Sculptor (`FACIAL_*` / `FB_*` / `BM_*` bones in GTA VI 1.0.2.1 `crSkeleton`).
//!
//! Operates cleanly inside our chained `crSkeleton::PoseAndUpdateFused` & `crSkeleton::Update`
//! post-hook (AFTER `vi_body` / CBBE / VISF / `FaceEngine` finish posing), preserving live
//! facial expressions, eye blinking, and lip-sync dialogue while letting players sculpt facial
//! proportions independently for Jason (`slot 0`) and Lucia (`slot 1`).
//!
//! Verified GTA VI 1.0.2.1 facial bone tags (from live Jason/Lucia `crSkeleton` dumps):
//! - Facial Root: `FACIAL_C_FacialRoot` (`0x5453_2D85`), `FB_Root` (`0xD98E_1B63`)
//! - Jaw: `FB_Jaw` (`0x067C_5ECA`), `FB_Retargeting_Jaw` (`0x1BF6_7716`)
//! - Chin: `FB_Retargeting_C_Chin` (`0xB773_C434`), `BM_Chin` (`0xFBE4_A1C8`)
//! - Cheeks: `FB_Retargeting_L/R_Cheek` (`0xB35D_06FE` / `0x3F73_CEED`), `BM_L/R_Cheek` (`0x318E_D271` / `0x9C2D_2CC4`),
//!   `FB_Retargeting_L/R_CheekLower` (`0xD151_7197` / `0x4537_06BE`)
//! - Eyes & Lids: `FB_L/R_Eyeball` (`0x28FC_AB60` / `0x6790_4650`), `FB_Retargeting_L/R_EyeLid` (`0x7280_28E9` / `0xD801_62FE`)
//! - Eyebrows: `FB_Retargeting_L/R_EyebrowInner` (`0xC69B_F6FF` / `0x2259_CA4C`),
//!   `FB_Retargeting_L/R_EyebrowOuter` (`0x63A6_63D1` / `0xDDD6_C36F`)
//! - Lips & Mouth: `FB_Retargeting_C_MouthUpper` (`0x8FD7_25CF`), `FB_Retargeting_C_MouthLower` (`0x502B_39C2`),
//!   `FB_Retargeting_C/L/R_LipUpper` (`0xA108_AAAA` / `0x00E4_6AD8` / `0x528C_FDF4`),
//!   `FB_Retargeting_C/L/R_LipLower` (`0xB9ED_2A17` / `0xB6E4_6C54` / `0xAB9D_9967`)

use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

pub const NUM_FACE_CHANNELS: usize = 10;

/// Minimum/maximum value for every Face Sculptor channel (`-1.00..=+1.00`, `0.00` = Vanilla).
pub const MIN_VAL: f32 = -1.0;
pub const MAX_VAL: f32 = 1.0;

#[derive(Clone, Copy, Debug)]
pub struct FaceChannel {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

pub const CHANNELS: [FaceChannel; NUM_FACE_CHANNELS] = [
    FaceChannel {
        id: "face_width",
        label: "Face Width",
        description: "Narrows (-1.0) or widens (+1.0) the face across the cheeks and facial root.",
    },
    FaceChannel {
        id: "face_length",
        label: "Face Length",
        description: "Shortens (-1.0) or lengthens (+1.0) vertical facial proportions.",
    },
    FaceChannel {
        id: "jaw_size",
        label: "Jaw Width & Size",
        description: "Slims (-1.0) or strengthens (+1.0) the jaw and lower cheek bones.",
    },
    FaceChannel {
        id: "chin_length",
        label: "Chin Length & Forward",
        description: "Recesses/shortens (-1.0) or extends/projects (+1.0) the chin bone.",
    },
    FaceChannel {
        id: "cheekbones",
        label: "Cheekbones (Fullness & Lift)",
        description: "Hollows (-1.0) or lifts/fulls (+1.0) left and right cheekbone rig groups.",
    },
    FaceChannel {
        id: "eye_size",
        label: "Eye Size",
        description: "Scales left & right eyeballs together with upper/lower eyelids (-1.0 smaller, +1.0 larger).",
    },
    FaceChannel {
        id: "eye_spacing",
        label: "Eye Spacing",
        description: "Moves eyes & eyelids closer together (-1.0) or wider apart (+1.0).",
    },
    FaceChannel {
        id: "brow_height",
        label: "Brow Height & Arch",
        description: "Lowers (-1.0 intense) or raises (+1.0 arched) inner and outer eyebrows.",
    },
    FaceChannel {
        id: "lip_fullness",
        label: "Lip Fullness",
        description: "Thins (-1.0) or plumps (+1.0) upper and lower lip bones cleanly.",
    },
    FaceChannel {
        id: "mouth_width",
        label: "Mouth Width",
        description: "Narrows (-1.0) or widens (+1.0) left and right lip corners symmetrically.",
    },
];

pub const IDX_FACE_WIDTH: usize = 0;
pub const IDX_FACE_LENGTH: usize = 1;
pub const IDX_JAW_SIZE: usize = 2;
pub const IDX_CHIN_LENGTH: usize = 3;
pub const IDX_CHEEKBONES: usize = 4;
pub const IDX_EYE_SIZE: usize = 5;
pub const IDX_EYE_SPACING: usize = 6;
pub const IDX_BROW_HEIGHT: usize = 7;
pub const IDX_LIP_FULLNESS: usize = 8;
pub const IDX_MOUTH_WIDTH: usize = 9;

#[derive(Clone, Copy, Debug)]
pub struct FacePreset {
    #[allow(dead_code)]
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub values: [f32; NUM_FACE_CHANNELS],
}

pub const PRESETS: &[FacePreset] = &[
    FacePreset {
        id: "vanilla",
        name: "Restore Face to Vanilla (Default)",
        description: "Resets all 10 facial bone sculptor sliders back to exact 0.00 Vanilla.",
        values: [0.0; NUM_FACE_CHANNELS],
    },
    FacePreset {
        id: "sculpted_sharp",
        name: "Sculpted / Sharp Jaw",
        description: "Slightly narrower face with defined jaw, high cheekbones, and lifted brows.",
        values: [-0.20, 0.10, 0.35, 0.25, 0.45, 0.05, 0.0, 0.25, 0.05, 0.05],
    },
    FacePreset {
        id: "soft_doll",
        name: "Soft / Doll Face",
        description: "Fuller cheeks, larger eyes, plump lips, and softer slimmed jaw.",
        values: [-0.15, -0.15, -0.35, -0.20, 0.30, 0.45, 0.15, 0.20, 0.45, -0.10],
    },
    FacePreset {
        id: "runway_model",
        name: "Runway Model",
        description: "High prominent cheekbones, slim lower face, full lips, and subtle brow lift.",
        values: [-0.25, 0.15, -0.20, 0.15, 0.60, 0.20, 0.10, 0.35, 0.35, 0.10],
    },
    FacePreset {
        id: "caricature",
        name: "Caricature / Stylized",
        description: "Big expressive eyes, high cheeks, strong chin, and full mouth — fun paired with Head Size Scale!",
        values: [0.25, -0.20, 0.45, 0.50, 0.65, 0.85, 0.35, 0.55, 0.65, 0.45],
    },
];

/// Verified GTA VI 1.0.2.1 lowercase JOAAT bone tag hashes for the 24 tracked facial rig slots.
pub const NUM_FACE_BONES: usize = 24;

pub const BONE_FACIAL_ROOT: usize = 0;
pub const BONE_FB_ROOT: usize = 1;
pub const BONE_JAW: usize = 2;
pub const BONE_RETARGET_JAW: usize = 3;
pub const BONE_CHIN: usize = 4;
pub const BONE_BM_CHIN: usize = 5;
pub const BONE_L_CHEEK: usize = 6;
pub const BONE_R_CHEEK: usize = 7;
pub const BONE_BM_L_CHEEK: usize = 8;
pub const BONE_BM_R_CHEEK: usize = 9;
pub const BONE_L_CHEEK_LOWER: usize = 10;
pub const BONE_R_CHEEK_LOWER: usize = 11;
pub const BONE_L_EYE: usize = 12;
pub const BONE_R_EYE: usize = 13;
pub const BONE_L_LID: usize = 14;
pub const BONE_R_LID: usize = 15;
pub const BONE_L_BROW_IN: usize = 16;
pub const BONE_R_BROW_IN: usize = 17;
pub const BONE_L_BROW_OUT: usize = 18;
pub const BONE_R_BROW_OUT: usize = 19;
pub const BONE_C_LIP_UP: usize = 20;
pub const BONE_C_LIP_DN: usize = 21;
pub const BONE_L_LIP_UP: usize = 22;
pub const BONE_R_LIP_UP: usize = 23;

pub const FACE_BONE_TAGS: [u32; NUM_FACE_BONES] = [
    0x5453_2D85, // FACIAL_C_FacialRoot
    0xD98E_1B63, // FB_Root
    0x067C_5ECA, // FB_Jaw
    0x1BF6_7716, // FB_Retargeting_Jaw
    0xB773_C434, // FB_Retargeting_C_Chin
    0xFBE4_A1C8, // BM_Chin
    0xB35D_06FE, // FB_Retargeting_L_Cheek
    0x3F73_CEED, // FB_Retargeting_R_Cheek
    0x318E_D271, // BM_L_Cheek
    0x9C2D_2CC4, // BM_R_Cheek
    0xD151_7197, // FB_Retargeting_L_CheekLower
    0x4537_06BE, // FB_Retargeting_R_CheekLower
    0x28FC_AB60, // FB_L_Eyeball
    0x6790_4650, // FB_R_Eyeball
    0x7280_28E9, // FB_Retargeting_L_EyeLid
    0xD801_62FE, // FB_Retargeting_R_EyeLid
    0xC69B_F6FF, // FB_Retargeting_L_EyebrowInner
    0x2259_CA4C, // FB_Retargeting_R_EyebrowInner
    0x63A6_63D1, // FB_Retargeting_L_EyebrowOuter
    0xDDD6_C36F, // FB_Retargeting_R_EyebrowOuter
    0xA108_AAAA, // FB_Retargeting_C_LipUpper
    0xB9ED_2A17, // FB_Retargeting_C_LipLower
    0x00E4_6AD8, // FB_Retargeting_L_LipUpper
    0x528C_FDF4, // FB_Retargeting_R_LipUpper
];

/// Extra lip/mouth bones included alongside the primary lip group (scaled/shifted together).
pub const EXTRA_LIP_TAGS: [u32; 4] = [
    0x8FD7_25CF, // FB_Retargeting_C_MouthUpper
    0x502B_39C2, // FB_Retargeting_C_MouthLower
    0xB6E4_6C54, // FB_Retargeting_L_LipLower
    0xAB9D_9967, // FB_Retargeting_R_LipLower
];

#[inline]
pub fn clamp(v: f32) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    let c = v.clamp(MIN_VAL, MAX_VAL);
    let r = ((c * 100.0 + if c >= 0.0 { 0.5 } else { -0.5 }) as i32) as f32 / 100.0;
    if r.abs() < 0.005 { 0.0 } else { r }
}

#[inline]
pub fn step(cur: f32, delta: f32) -> f32 {
    clamp(clamp(cur) + delta)
}

pub fn channel_index(id: &str) -> Option<usize> {
    let key = id.trim();
    let stripped = key.strip_prefix("face_sculpt_").unwrap_or(key);
    CHANNELS.iter().position(|c| c.id == stripped)
}

pub fn format_val(v: f32) -> String {
    let c = clamp(v);
    if c.abs() < 0.005 {
        String::from("0.00 (Vanilla)")
    } else {
        format!("{c:+.2}")
    }
}

/// Per-character Face Sculptor values (`[0] = Jason`, `[1] = Lucia`).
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
    pub fn get(&self, idx: usize) -> f32 {
        self.values.get(idx).copied().map(clamp).unwrap_or(0.0)
    }

    pub fn set(&mut self, idx: usize, v: f32) {
        if idx < NUM_FACE_CHANNELS {
            self.values[idx] = clamp(v);
        }
    }

    #[allow(dead_code)]
    pub fn reset(&mut self) {
        self.values = [0.0; NUM_FACE_CHANNELS];
    }

    pub fn apply_preset(&mut self, preset: &FacePreset) {
        for i in 0..NUM_FACE_CHANNELS {
            self.values[i] = clamp(preset.values[i]);
        }
    }

    pub fn is_vanilla(&self) -> bool {
        self.values.iter().all(|&v| v.abs() < 0.005)
    }

    pub fn active_count(&self) -> usize {
        self.values.iter().filter(|&&v| v.abs() >= 0.005).count()
    }
}

/// Lock-free atomic Face Sculptor snapshots read inside `crSkeleton` post-hooks (scaled x1000).
static FACE_ACTIVE: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static FACE_VALS_X1000: [[AtomicI32; NUM_FACE_CHANNELS]; 2] =
    [const { [const { AtomicI32::new(0) }; NUM_FACE_CHANNELS] }; 2];
static FACE_LOGGED_BEST: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

pub fn publish_slot(slot: usize, face: &CharacterFace) {
    if slot >= 2 {
        return;
    }
    let mut any = false;
    for i in 0..NUM_FACE_CHANNELS {
        let c = clamp(face.values[i]);
        if c.abs() >= 0.005 {
            any = true;
        }
        let x1000 = (c * 1000.0 + if c >= 0.0 { 0.5 } else { -0.5 }) as i32;
        FACE_VALS_X1000[slot][i].store(x1000, Ordering::Relaxed);
    }
    FACE_ACTIVE[slot].store(any, Ordering::Release);
}

#[inline]
pub fn is_slot_active(slot: usize) -> bool {
    slot < 2 && FACE_ACTIVE[slot].load(Ordering::Acquire)
}

#[inline]
pub fn snapshot_slot(slot: usize) -> [f32; NUM_FACE_CHANNELS] {
    let mut out = [0.0f32; NUM_FACE_CHANNELS];
    if slot < 2 {
        for i in 0..NUM_FACE_CHANNELS {
            out[i] = (FACE_VALS_X1000[slot][i].load(Ordering::Relaxed) as f32 / 1000.0)
                .clamp(MIN_VAL, MAX_VAL);
        }
    }
    out
}

pub fn should_log_resolve(slot: usize, count: usize) -> bool {
    if slot >= 2 || count == 0 {
        return false;
    }
    let c = count as u32;
    let prev = FACE_LOGGED_BEST[slot].load(Ordering::Acquire);
    if c > prev {
        FACE_LOGGED_BEST[slot].store(c, Ordering::Release);
        true
    } else {
        false
    }
}

pub fn reset_resolve_logs() {
    FACE_LOGGED_BEST[0].store(0, Ordering::Release);
    FACE_LOGGED_BEST[1].store(0, Ordering::Release);
}

/// Pure bone transform recipe returned for one facial bone given the 10 Face Sculptor values:
/// - `uniform_scale`: idempotent local scale `[s, s, s]` (safe across repeated `crSkeleton::Update`!)
/// - `head_space_shift`: additive offset in character-aligned head space `[right_m, fwd_m, up_m]`
///   applied onto `obj[sl].t` (also 100% idempotent because `orig(...)` always recomputes `obj[]`!).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneSculptDelta {
    pub scale_xyz: [f32; 3],
    pub head_shift_rfu: [f32; 3],
}

impl BoneSculptDelta {
    pub const IDENTITY: Self = Self {
        scale_xyz: [1.0, 1.0, 1.0],
        head_shift_rfu: [0.0, 0.0, 0.0],
    };

    #[inline]
    #[allow(dead_code)]
    pub fn is_identity(&self) -> bool {
        (self.scale_xyz[0] - 1.0).abs() < 1e-4
            && (self.scale_xyz[1] - 1.0).abs() < 1e-4
            && (self.scale_xyz[2] - 1.0).abs() < 1e-4
            && self.head_shift_rfu[0].abs() < 1e-5
            && self.head_shift_rfu[1].abs() < 1e-5
            && self.head_shift_rfu[2].abs() < 1e-5
    }
}

/// Computes the exact idempotent bone scale & head-space shift for primary face bone `bone_k` (`0..NUM_FACE_BONES`).
/// Every coefficient is bounded inside clean anatomical limits so meshes never tear or invert.
pub fn bone_delta(bone_k: usize, vals: &[f32; NUM_FACE_CHANNELS]) -> BoneSculptDelta {
    let fw = vals[IDX_FACE_WIDTH];
    let fl = vals[IDX_FACE_LENGTH];
    let jaw = vals[IDX_JAW_SIZE];
    let chin = vals[IDX_CHIN_LENGTH];
    let cheek = vals[IDX_CHEEKBONES];
    let eye_s = vals[IDX_EYE_SIZE];
    let eye_sp = vals[IDX_EYE_SPACING];
    let brow = vals[IDX_BROW_HEIGHT];
    let lip_f = vals[IDX_LIP_FULLNESS];
    let mouth_w = vals[IDX_MOUTH_WIDTH];

    let uni = |s: f32| {
        let c = s.clamp(0.65, 1.45);
        [c, c, c]
    };

    match bone_k {
        BONE_FACIAL_ROOT | BONE_FB_ROOT => {
            // Uniform subtle facial-root scale (axis-convention invariant across all RAGE9 rigs);
            // directional Face Width & Face Length sculpting is applied in live head RFU basis below!
            let s = (1.0 + (fw + fl) * 0.05).clamp(0.88, 1.12);
            BoneSculptDelta { scale_xyz: [s, s, s], head_shift_rfu: [0.0, 0.0, 0.0] }
        }
        BONE_JAW | BONE_RETARGET_JAW => BoneSculptDelta {
            scale_xyz: uni(1.0 + jaw * 0.18),
            head_shift_rfu: [0.0, jaw * 0.005, -fl * 0.009],
        },
        BONE_CHIN | BONE_BM_CHIN => BoneSculptDelta {
            scale_xyz: uni(1.0 + chin * 0.22 + jaw * 0.08),
            head_shift_rfu: [0.0, chin * 0.014, -chin * 0.011 - fl * 0.012],
        },
        BONE_L_CHEEK | BONE_BM_L_CHEEK => BoneSculptDelta {
            scale_xyz: uni(1.0 + cheek * 0.24),
            head_shift_rfu: [-(cheek * 0.010 + fw * 0.011), cheek * 0.007, cheek * 0.006 + fl * 0.003],
        },
        BONE_R_CHEEK | BONE_BM_R_CHEEK => BoneSculptDelta {
            scale_xyz: uni(1.0 + cheek * 0.24),
            head_shift_rfu: [cheek * 0.010 + fw * 0.011, cheek * 0.007, cheek * 0.006 + fl * 0.003],
        },
        BONE_L_CHEEK_LOWER => BoneSculptDelta {
            scale_xyz: uni(1.0 + jaw * 0.16 + cheek * 0.10),
            head_shift_rfu: [-(jaw * 0.009 + fw * 0.010), 0.0, -fl * 0.005],
        },
        BONE_R_CHEEK_LOWER => BoneSculptDelta {
            scale_xyz: uni(1.0 + jaw * 0.16 + cheek * 0.10),
            head_shift_rfu: [jaw * 0.009 + fw * 0.010, 0.0, -fl * 0.005],
        },
        BONE_L_EYE | BONE_L_LID => BoneSculptDelta {
            scale_xyz: uni(1.0 + eye_s * 0.25),
            head_shift_rfu: [-(eye_sp * 0.010 + fw * 0.004), 0.0, fl * 0.004],
        },
        BONE_R_EYE | BONE_R_LID => BoneSculptDelta {
            scale_xyz: uni(1.0 + eye_s * 0.25),
            head_shift_rfu: [eye_sp * 0.010 + fw * 0.004, 0.0, fl * 0.004],
        },
        BONE_L_BROW_IN | BONE_L_BROW_OUT => BoneSculptDelta {
            scale_xyz: uni(1.0 + brow * 0.08),
            head_shift_rfu: [-(eye_sp * 0.004 + fw * 0.004), 0.0, brow * 0.012 + fl * 0.007],
        },
        BONE_R_BROW_IN | BONE_R_BROW_OUT => BoneSculptDelta {
            scale_xyz: uni(1.0 + brow * 0.08),
            head_shift_rfu: [eye_sp * 0.004 + fw * 0.004, 0.0, brow * 0.012 + fl * 0.007],
        },
        BONE_C_LIP_UP => BoneSculptDelta {
            scale_xyz: uni(1.0 + lip_f * 0.28),
            head_shift_rfu: [0.0, lip_f * 0.006, lip_f * 0.002 - fl * 0.004],
        },
        BONE_C_LIP_DN => BoneSculptDelta {
            scale_xyz: uni(1.0 + lip_f * 0.28),
            head_shift_rfu: [0.0, lip_f * 0.006, -lip_f * 0.002 - fl * 0.006],
        },
        BONE_L_LIP_UP => BoneSculptDelta {
            scale_xyz: uni(1.0 + lip_f * 0.20),
            head_shift_rfu: [-(mouth_w * 0.010 + fw * 0.004), lip_f * 0.004, -fl * 0.005],
        },
        BONE_R_LIP_UP => BoneSculptDelta {
            scale_xyz: uni(1.0 + lip_f * 0.20),
            head_shift_rfu: [mouth_w * 0.010 + fw * 0.004, lip_f * 0.004, -fl * 0.005],
        },
        _ => BoneSculptDelta::IDENTITY,
    }
}

/// Bone sculpt delta for the 4 extra lip/mouth bones (`EXTRA_LIP_TAGS`: C_MouthUpper, C_MouthLower, L_LipLower, R_LipLower).
pub fn extra_lip_delta(extra_k: usize, vals: &[f32; NUM_FACE_CHANNELS]) -> BoneSculptDelta {
    let lip_f = vals[IDX_LIP_FULLNESS];
    let mouth_w = vals[IDX_MOUTH_WIDTH];
    let s = (1.0 + lip_f * 0.22).clamp(0.70, 1.35);
    match extra_k {
        0 => BoneSculptDelta { scale_xyz: [s, s, s], head_shift_rfu: [0.0, lip_f * 0.004, 0.0] },
        1 => BoneSculptDelta { scale_xyz: [s, s, s], head_shift_rfu: [0.0, lip_f * 0.004, 0.0] },
        2 => BoneSculptDelta { scale_xyz: [s, s, s], head_shift_rfu: [-mouth_w * 0.010, lip_f * 0.003, 0.0] },
        3 => BoneSculptDelta { scale_xyz: [s, s, s], head_shift_rfu: [mouth_w * 0.010, lip_f * 0.003, 0.0] },
        _ => BoneSculptDelta::IDENTITY,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_presets_and_symmetry_are_bounded_and_vanilla_is_identity() {
        assert_eq!(CHANNELS.len(), NUM_FACE_CHANNELS);
        assert!(PRESETS.len() >= 5);
        assert!(PRESETS[0].values.iter().all(|&v| v == 0.0));

        let zeros = [0.0; NUM_FACE_CHANNELS];
        for k in 0..NUM_FACE_BONES {
            assert!(bone_delta(k, &zeros).is_identity(), "bone {k} must be identity at vanilla");
        }
        for k in 0..4 {
            assert!(extra_lip_delta(k, &zeros).is_identity());
        }

        // Verify left/right symmetry on eyes, cheeks, brows, and lips!
        let mut f = CharacterFace::default();
        f.set(IDX_EYE_SIZE, 0.80);
        f.set(IDX_EYE_SPACING, 0.60);
        f.set(IDX_CHEEKBONES, 0.70);
        f.set(IDX_BROW_HEIGHT, 0.50);
        f.set(IDX_MOUTH_WIDTH, 0.90);
        assert!(!f.is_vanilla());
        assert_eq!(f.active_count(), 5);

        let le = bone_delta(BONE_L_EYE, &f.values);
        let re = bone_delta(BONE_R_EYE, &f.values);
        assert_eq!(le.scale_xyz, re.scale_xyz);
        assert!((le.head_shift_rfu[0] + re.head_shift_rfu[0]).abs() < 1e-6);

        let lc = bone_delta(BONE_L_CHEEK, &f.values);
        let rc = bone_delta(BONE_R_CHEEK, &f.values);
        assert_eq!(lc.scale_xyz, rc.scale_xyz);
        assert!((lc.head_shift_rfu[0] + rc.head_shift_rfu[0]).abs() < 1e-6);
        assert_eq!(lc.head_shift_rfu[2], rc.head_shift_rfu[2]);

        // Publish & snapshot round-trip.
        publish_slot(1, &f);
        assert!(is_slot_active(1));
        let snap = snapshot_slot(1);
        assert!((snap[IDX_EYE_SIZE] - 0.80).abs() < 0.002);
        assert!((snap[IDX_MOUTH_WIDTH] - 0.90).abs() < 0.002);

        f.reset();
        assert!(f.is_vanilla());
        publish_slot(1, &f);
        assert!(!is_slot_active(1));
    }
}
