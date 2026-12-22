//! Native GTA VI (1.0.2.1) continuous Body Sliders (`0x833288fb` expression store + `0x2deefadd`
//! rig inputs) and CBBE / `bbc-mods` (`vi_body.dll`) compatibility layer.
//!
//! - Drives all 36 verified native `GC*` body-shape channels directly at 60 FPS with zero outfit
//!   rebuild via `RVA_GET_ENT_TBL` (`0x04D9_FA40`), `RVA_SET_EXPR_FLOAT` (`0x04F8_2240`), and
//!   `RVA_SET_RIG_FLOAT` (`0x04F9_5310`).
//! - Ships CBBE-compatible starter presets (tuned inside GTA VI's clean rig envelope) and persists
//!   per-character slider sets independently for Jason (`slot 0`) and Lucia (`slot 1`) in
//!   `mods/viper_appearance_menu/body_sliders.txt`.
//! - Automatically detects external body/CBBE mods (`vi_body.dll`, VISF, etc.) by inspecting the
//!   prologues of `RVA_APPLY_BODYSHAPE` (`0x0118_2D30`), `RVA_CR_SKELETON_POSE_UPDATE`
//!   (`0x04DA_5740`), and `RVA_LOOKUP_FLEX31266` (`0x03E4_95E0`). When active (`Auto` + detected,
//!   or explicitly `On`), Appearance Menu yields `RVA_APPLY_BODYSHAPE` and protects CBBE/external
//!   body-mesh slots during preset/Body-Only/Full applies so there are zero hook conflicts and zero
//!   morph fighting.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

/// Persisted slider & compatibility settings file under `mods/viper_appearance_menu/`.
pub const FILE: &str = "body_sliders.txt";

/// Slider category grouping for the in-game `Body sliders` menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SliderCategory {
    #[default]
    BreastsChest,
    ButtHips,
    WaistAbs,
    LegsArms,
    TorsoProportions,
}

impl SliderCategory {
    pub const ALL: [SliderCategory; 5] = [
        Self::BreastsChest,
        Self::ButtHips,
        Self::WaistAbs,
        Self::LegsArms,
        Self::TorsoProportions,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::BreastsChest => "Breasts & Chest",
            Self::ButtHips => "Butt & Hips",
            Self::WaistAbs => "Waist, Belly & Abs",
            Self::LegsArms => "Legs & Arms",
            Self::TorsoProportions => "Torso & Proportions",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::BreastsChest => "Continuous bust size, height, spacing, cleavage, roundness, and chest fullness/muscle.",
            Self::ButtHips => "Continuous butt projection, fullness, glute lift, hip width, height, and curves.",
            Self::WaistAbs => "Continuous waist snatch, belly flatness/fullness, abs sculpt, and obliques.",
            Self::LegsArms => "Continuous thigh, calf, upper arm, biceps, triceps, and forearm fullness/muscle.",
            Self::TorsoProportions => "Continuous shoulders, back/lats, neck thickness/traps, and head scale.",
        }
    }
}

/// One verified native GTA VI `0x833288fb` expression -> `0x2deefadd` rig morph channel.
#[derive(Clone, Copy, Debug)]
pub struct MorphChannel {
    pub id: &'static str,
    pub label: &'static str,
    pub category: SliderCategory,
    pub female: bool,
    pub male: bool,
    pub expr_hash: u32,
    pub pos_rig_hash: u32,
    pub neg_rig_hash: Option<u32>,
    pub std_min: f32,
    pub std_max: f32,
    pub ext_min: f32,
    pub ext_max: f32,
}

impl MorphChannel {
    pub fn range(&self, uncapped: bool) -> (f32, f32) {
        if uncapped {
            (self.ext_min, self.ext_max)
        } else {
            (self.std_min, self.std_max)
        }
    }
}

/// All 36 verified native GTA VI 1.0.2.1 `Body_Shapes` expression/rig channels.
pub const CHANNELS: &[MorphChannel] = &[
    // --- Breasts & Chest (8) ---
    MorphChannel {
        id: "gcbreasts",
        label: "Breast Size",
        category: SliderCategory::BreastsChest,
        female: true,
        male: true,
        expr_hash: 0x70B0_D600,
        pos_rig_hash: 0x377B_0101,
        neg_rig_hash: Some(0x48F9_0678),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 2.2,
    },
    MorphChannel {
        id: "gcbreastheight",
        label: "Breast Height (Perk / Sag)",
        category: SliderCategory::BreastsChest,
        female: true,
        male: true,
        expr_hash: 0xB51B_08C2,
        pos_rig_hash: 0xF9BC_636E,
        neg_rig_hash: Some(0x12B6_DD5F),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.5,
        ext_max: 1.5,
    },
    MorphChannel {
        id: "gcbreastspacing",
        label: "Breast Spacing (Close / Wide)",
        category: SliderCategory::BreastsChest,
        female: true,
        male: true,
        expr_hash: 0x2651_EB30,
        pos_rig_hash: 0xB3E7_142F,
        neg_rig_hash: Some(0x36C8_00C8),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.5,
        ext_max: 1.5,
    },
    MorphChannel {
        id: "gccleavage",
        label: "Cleavage / Push-Up",
        category: SliderCategory::BreastsChest,
        female: true,
        male: false,
        expr_hash: 0x046F_C973,
        pos_rig_hash: 0xF9DC_7B4C,
        neg_rig_hash: Some(0xC771_7EDF),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcplasticbreasts",
        label: "Breast Roundness",
        category: SliderCategory::BreastsChest,
        female: true,
        male: false,
        expr_hash: 0xB0EA_E798,
        pos_rig_hash: 0x8A7D_0C78,
        neg_rig_hash: Some(0xB2EF_CB7F),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcchestheight",
        label: "Chest Height",
        category: SliderCategory::BreastsChest,
        female: true,
        male: true,
        expr_hash: 0xBD1A_803C,
        pos_rig_hash: 0xA064_C82B,
        neg_rig_hash: Some(0x9B89_A2B0),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.4,
        ext_max: 1.4,
    },
    MorphChannel {
        id: "gcweightchest",
        label: "Chest Fullness / Volume",
        category: SliderCategory::BreastsChest,
        female: true,
        male: true,
        expr_hash: 0x4C36_E931,
        pos_rig_hash: 0xFBC1_8785,
        neg_rig_hash: Some(0x4716_4EB7),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 2.0,
    },
    MorphChannel {
        id: "gcmusclechest",
        label: "Chest / Pecs Muscle",
        category: SliderCategory::BreastsChest,
        female: true,
        male: true,
        expr_hash: 0xACC9_E540,
        pos_rig_hash: 0xF8CA_1901,
        neg_rig_hash: Some(0xDBA5_F186),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.8,
    },
    // --- Butt & Hips (7) ---
    MorphChannel {
        id: "gcbutt",
        label: "Butt Shape / Projection",
        category: SliderCategory::ButtHips,
        female: true,
        male: true,
        expr_hash: 0x6771_D74B,
        pos_rig_hash: 0x5A50_2AE2,
        neg_rig_hash: Some(0xCCD0_4271),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 2.2,
    },
    MorphChannel {
        id: "gcweightbutt",
        label: "Butt Size / Fullness",
        category: SliderCategory::ButtHips,
        female: true,
        male: true,
        expr_hash: 0x7D60_5FDC,
        pos_rig_hash: 0xB65F_7951,
        neg_rig_hash: Some(0x1D70_BFC2),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 2.2,
    },
    MorphChannel {
        id: "gcmusclebutt",
        label: "Glute Muscle / Lift",
        category: SliderCategory::ButtHips,
        female: true,
        male: true,
        expr_hash: 0x1342_F586,
        pos_rig_hash: 0x2267_FEEB,
        neg_rig_hash: Some(0xC9A0_21C1),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gchipwidth",
        label: "Hip Width",
        category: SliderCategory::ButtHips,
        female: true,
        male: true,
        expr_hash: 0x7081_0061,
        pos_rig_hash: 0x6C83_D62B,
        neg_rig_hash: Some(0x5FEE_9DBE),
        std_min: -0.5,
        std_max: 1.0,
        ext_min: -1.0,
        ext_max: 2.0,
    },
    MorphChannel {
        id: "gchipheight",
        label: "Hip Height",
        category: SliderCategory::ButtHips,
        female: true,
        male: true,
        expr_hash: 0x6D8A_C802,
        pos_rig_hash: 0xA64A_2B22,
        neg_rig_hash: Some(0xEE16_A69C),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.4,
        ext_max: 1.4,
    },
    MorphChannel {
        id: "gcweighthip",
        label: "Hip Curves / Volume",
        category: SliderCategory::ButtHips,
        female: true,
        male: true,
        expr_hash: 0x15D0_A4A8,
        pos_rig_hash: 0x0978_BF99,
        neg_rig_hash: Some(0x596B_89F1),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 2.2,
    },
    MorphChannel {
        id: "gcmusclehip",
        label: "Hip Muscle",
        category: SliderCategory::ButtHips,
        female: true,
        male: true,
        expr_hash: 0x2BAE_83F2,
        pos_rig_hash: 0xFC1A_AED3,
        neg_rig_hash: Some(0xD480_A9EE),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.6,
    },
    // --- Waist, Belly & Abs (4) ---
    MorphChannel {
        id: "gcweightmuffin",
        label: "Waist Width (Neg=Snatched)",
        category: SliderCategory::WaistAbs,
        female: true,
        male: true,
        expr_hash: 0xDE96_EAB6,
        pos_rig_hash: 0xB0C8_1E7F,
        neg_rig_hash: Some(0x9FFE_C641),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.6,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcweightbelly",
        label: "Belly (Neg=Flat, Pos=Full)",
        category: SliderCategory::WaistAbs,
        female: true,
        male: true,
        expr_hash: 0x3CE4_43F0,
        pos_rig_hash: 0xEFC8_58C0,
        neg_rig_hash: Some(0x74A5_940E),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.4,
        ext_max: 2.0,
    },
    MorphChannel {
        id: "gcmusclebelly",
        label: "Abs / Core Sculpt",
        category: SliderCategory::WaistAbs,
        female: true,
        male: true,
        expr_hash: 0x9E38_A73E,
        pos_rig_hash: 0x860A_629A,
        neg_rig_hash: Some(0x561A_14CC),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcmusclemuffin",
        label: "Obliques / Side Abs",
        category: SliderCategory::WaistAbs,
        female: true,
        male: true,
        expr_hash: 0x020F_BAE0,
        pos_rig_hash: 0x3F08_8CD7,
        neg_rig_hash: Some(0x0CCC_E700),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.8,
    },
    // --- Legs & Arms (10) ---
    MorphChannel {
        id: "gcweightthigh",
        label: "Thigh Thickness / Curves",
        category: SliderCategory::LegsArms,
        female: true,
        male: true,
        expr_hash: 0x8AB1_6CDE,
        pos_rig_hash: 0x525A_6395,
        neg_rig_hash: Some(0x7636_CA63),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 2.0,
    },
    MorphChannel {
        id: "gcmusclethigh",
        label: "Thigh / Quad Muscle",
        category: SliderCategory::LegsArms,
        female: true,
        male: true,
        expr_hash: 0x5E04_6BF7,
        pos_rig_hash: 0x9E37_DC2E,
        neg_rig_hash: Some(0xEE5E_FE7C),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcweightcalf",
        label: "Calf Volume",
        category: SliderCategory::LegsArms,
        female: true,
        male: true,
        expr_hash: 0x04C1_466F,
        pos_rig_hash: 0x4C92_B04A,
        neg_rig_hash: Some(0xB392_5C52),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcmusclecalf",
        label: "Calf Muscle",
        category: SliderCategory::LegsArms,
        female: true,
        male: true,
        expr_hash: 0x38E8_3680,
        pos_rig_hash: 0x798A_A11F,
        neg_rig_hash: Some(0xE678_1BB4),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcweightupperarm",
        label: "Upper Arm Fullness",
        category: SliderCategory::LegsArms,
        female: true,
        male: true,
        expr_hash: 0x488A_AFC9,
        pos_rig_hash: 0xC8A4_1369,
        neg_rig_hash: Some(0x5A70_29E5),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcmuscleupperarm",
        label: "Upper Arm Muscle",
        category: SliderCategory::LegsArms,
        female: true,
        male: true,
        expr_hash: 0x7F76_781D,
        pos_rig_hash: 0x3765_7A6B,
        neg_rig_hash: Some(0x7C25_E2B8),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcmusclebiceps",
        label: "Biceps Peak",
        category: SliderCategory::LegsArms,
        female: true,
        male: true,
        expr_hash: 0xC88F_0058,
        pos_rig_hash: 0xC0FD_5915,
        neg_rig_hash: Some(0x6DB5_E9A1),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcmuscletriceps",
        label: "Triceps Definition",
        category: SliderCategory::LegsArms,
        female: true,
        male: true,
        expr_hash: 0x0C63_8D39,
        pos_rig_hash: 0xA981_E727,
        neg_rig_hash: Some(0x0D3E_1127),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcweightforearm",
        label: "Forearm Fullness",
        category: SliderCategory::LegsArms,
        female: true,
        male: true,
        expr_hash: 0xD58E_F471,
        pos_rig_hash: 0x7E5F_130B,
        neg_rig_hash: Some(0x49C5_AC98),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcmuscleforearm",
        label: "Forearm Muscle",
        category: SliderCategory::LegsArms,
        female: true,
        male: true,
        expr_hash: 0x10E5_DBA7,
        pos_rig_hash: 0x33C4_E1EA,
        neg_rig_hash: Some(0xA4B7_8DE6),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.8,
    },
    // --- Torso & Proportions (7) ---
    MorphChannel {
        id: "gcweightshoulder",
        label: "Shoulder Width / Mass",
        category: SliderCategory::TorsoProportions,
        female: true,
        male: true,
        expr_hash: 0x4FA3_7EEA,
        pos_rig_hash: 0x6D82_64CA,
        neg_rig_hash: Some(0xFB03_9566),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcmuscleshoulder",
        label: "Shoulder / Deltoid Muscle",
        category: SliderCategory::TorsoProportions,
        female: true,
        male: true,
        expr_hash: 0xF499_2B1F,
        pos_rig_hash: 0xAB82_DA7B,
        neg_rig_hash: Some(0xD986_861D),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcweightback",
        label: "Back Fullness",
        category: SliderCategory::TorsoProportions,
        female: true,
        male: true,
        expr_hash: 0x8D9F_6ACF,
        pos_rig_hash: 0x722B_3991,
        neg_rig_hash: Some(0xE794_22CF),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcmuscleback",
        label: "Back / Lats Muscle",
        category: SliderCategory::TorsoProportions,
        female: true,
        male: true,
        expr_hash: 0x9CE1_3CA4,
        pos_rig_hash: 0x083E_8443,
        neg_rig_hash: Some(0x54E5_2E85),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcweightneck",
        label: "Neck Thickness",
        category: SliderCategory::TorsoProportions,
        female: true,
        male: true,
        expr_hash: 0x9CED_FC34,
        pos_rig_hash: 0x3346_33C1,
        neg_rig_hash: Some(0xEFC4_DBFF),
        std_min: -1.0,
        std_max: 1.0,
        ext_min: -1.2,
        ext_max: 1.6,
    },
    MorphChannel {
        id: "gcmuscleneck",
        label: "Neck / Traps Muscle",
        category: SliderCategory::TorsoProportions,
        female: true,
        male: true,
        expr_hash: 0xAF12_3D68,
        pos_rig_hash: 0x97D1_11CF,
        neg_rig_hash: Some(0x260C_5EFD),
        std_min: 0.0,
        std_max: 1.0,
        ext_min: 0.0,
        ext_max: 1.8,
    },
    MorphChannel {
        id: "gcheadscale",
        label: "Head Scale",
        category: SliderCategory::TorsoProportions,
        female: true,
        male: false,
        expr_hash: 0xE7B0_939B,
        pos_rig_hash: 0x9C97_8205,
        neg_rig_hash: None,
        std_min: -0.5,
        std_max: 0.5,
        ext_min: -0.8,
        ext_max: 0.8,
    },
];

pub const NUM_CHANNELS: usize = 36;
const _: () = assert!(CHANNELS.len() == NUM_CHANNELS);

/// Finds the channel index for a string channel id (`"gcbreasts"`, etc.).
pub fn channel_index(id: &str) -> Option<usize> {
    CHANNELS.iter().position(|c| c.id.eq_ignore_ascii_case(id))
}

/// Built-in CBBE-compatible Body Slider starter preset.
#[derive(Clone, Copy, Debug)]
pub struct StarterPreset {
    #[allow(dead_code)]
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub uncapped: bool,
    pub values: &'static [(&'static str, f32)],
}

pub const STARTER_PRESETS: &[StarterPreset] = &[
    StarterPreset {
        id: "cbbe_curvy_hourglass",
        name: "CBBE Curvy Hourglass",
        description: "Classic CBBE silhouette: fuller bust, snatched waist, wide hips & lifted glutes inside GTA VI's clean rig envelope.",
        uncapped: false,
        values: &[
            ("gcbreasts", 0.85),
            ("gcplasticbreasts", 0.25),
            ("gcbreastheight", 0.20),
            ("gcbreastspacing", -0.20),
            ("gccleavage", 0.45),
            ("gcbutt", 0.05),
            ("gcweightbutt", 0.40),
            ("gcmusclebutt", 0.85),
            ("gchipwidth", 0.80),
            ("gcweighthip", 0.65),
            ("gcweightthigh", 0.60),
            ("gcweightmuffin", -0.20),
            ("gcweightbelly", -0.45),
            ("gcmusclebelly", 0.25),
        ],
    },
    StarterPreset {
        id: "fit_athletic_sixpack",
        name: "Fit Athletic Six-Pack",
        description: "Toned athletic physique with defined abs, lifted glutes, lean waist, and sculpted arms/legs.",
        uncapped: false,
        values: &[
            ("gcbreasts", 0.45),
            ("gcbreastheight", 0.40),
            ("gcbutt", 0.25),
            ("gcmusclebutt", 0.90),
            ("gchipwidth", 0.35),
            ("gcweightmuffin", -0.50),
            ("gcweightbelly", -0.70),
            ("gcmusclebelly", 0.95),
            ("gcmusclemuffin", 0.85),
            ("gcmusclethigh", 0.75),
            ("gcmusclecalf", 0.65),
            ("gcmuscleupperarm", 0.55),
            ("gcmusclebiceps", 0.60),
            ("gcmuscleshoulder", 0.55),
            ("gcmuscleback", 0.65),
        ],
    },
    StarterPreset {
        id: "bombshell_voluptuous",
        name: "Bombshell Voluptuous (Uncapped)",
        description: "Ultra-curvy bombshell proportions pushing GTA VI's extended rig range cleanly without pelvis-shelf distortion.",
        uncapped: true,
        values: &[
            ("gcbreasts", 1.10),
            ("gcplasticbreasts", 0.40),
            ("gcbreastheight", 0.25),
            ("gcbreastspacing", -0.25),
            ("gccleavage", 0.70),
            ("gcbutt", 0.10),
            ("gcweightbutt", 0.50),
            ("gcmusclebutt", 1.00),
            ("gchipwidth", 1.00),
            ("gcweighthip", 0.90),
            ("gcweightthigh", 0.85),
            ("gcweightmuffin", -0.15),
            ("gcweightbelly", -0.40),
        ],
    },
    StarterPreset {
        id: "slim_petite",
        name: "Slim Petite",
        description: "Slender, petite frame with light curves and a narrow waist.",
        uncapped: false,
        values: &[
            ("gcbreasts", 0.15),
            ("gcbreastheight", 0.35),
            ("gcweightbutt", -0.20),
            ("gcweighthip", -0.25),
            ("gcweightthigh", -0.35),
            ("gcweightmuffin", -0.60),
            ("gcweightbelly", -0.65),
            ("gcweightupperarm", -0.35),
            ("gcweightshoulder", -0.30),
        ],
    },
    StarterPreset {
        id: "thick_soft_curves",
        name: "Thick & Soft Curves (Uncapped)",
        description: "Full-figured curvy preset using GTA VI's heavy body channels cleanly.",
        uncapped: true,
        values: &[
            ("gcbreasts", 1.05),
            ("gcweightchest", 0.80),
            ("gcbutt", 0.25),
            ("gcweightbutt", 0.90),
            ("gchipwidth", 0.90),
            ("gcweighthip", 1.05),
            ("gcweightthigh", 1.05),
            ("gcweightcalf", 0.80),
            ("gcweightbelly", 0.75),
            ("gcweightmuffin", 0.75),
            ("gcweightupperarm", 0.65),
            ("gcweightback", 0.80),
        ],
    },
    StarterPreset {
        id: "fit_fantasy_v3",
        name: "Fit Fantasy Body v3 (CBBE 3BBB)",
        description: "Calibrated from the CBBE 3BBB Fit Fantasy Body v3 curve envelope.",
        uncapped: false,
        values: &[
            ("gcbreastheight", 0.20),
            ("gcbreasts", 0.75),
            ("gcbreastspacing", 0.05),
            ("gcchestheight", -0.05),
            ("gchipheight", -0.05),
            ("gcmusclebiceps", 0.15),
            ("gcmusclebutt", 0.65),
            ("gcmuscletriceps", 0.10),
            ("gcmuscleupperarm", 0.15),
            ("gcplasticbreasts", 0.40),
            ("gcweightback", 0.05),
            ("gcweightbelly", 0.05),
            ("gcweightbutt", 0.30),
            ("gcweightcalf", 0.35),
            ("gcweightchest", 0.20),
            ("gcweighthip", 0.40),
            ("gcweightmuffin", -0.45),
            ("gcweightshoulder", 0.35),
            ("gcweightthigh", 0.25),
            ("gcweightupperarm", 0.15),
        ],
    },
    StarterPreset {
        id: "athletic_male",
        name: "Athletic Muscular (Jason)",
        description: "Broad-shouldered athletic build with defined chest, abs, arms, and back.",
        uncapped: false,
        values: &[
            ("gcmusclechest", 0.85),
            ("gcmusclebelly", 0.85),
            ("gcmusclemuffin", 0.75),
            ("gcmuscleshoulder", 0.85),
            ("gcmuscleback", 0.80),
            ("gcmuscleupperarm", 0.80),
            ("gcmusclebiceps", 0.85),
            ("gcmuscletriceps", 0.80),
            ("gcmuscleforearm", 0.65),
            ("gcmusclethigh", 0.70),
            ("gcmusclecalf", 0.60),
            ("gcmuscleneck", 0.55),
            ("gcweightshoulder", 0.35),
            ("gcweightbelly", -0.45),
            ("gcweightmuffin", -0.40),
        ],
    },
];

/// Compatibility mode for CBBE / `bbc-mods` (`vi_body.dll`) / external body mods.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CbbeCompatMode {
    /// Automatically detect `vi_body.dll` / VISF / CBBE hooks and yield body morphs & body meshes cleanly.
    #[default]
    Auto,
    /// Always protect external CBBE/body meshes & yield continuous `GC*` morphs.
    On,
    /// Always allow Appearance Menu to control Body Sliders and body-mesh slots directly.
    Off,
}

impl CbbeCompatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::On,
            Self::On => Self::Off,
            Self::Off => Self::Auto,
        }
    }

    pub fn as_key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }

    pub fn parse_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "on" | "true" | "1" | "yes" => Some(Self::On),
            "off" | "false" | "0" | "no" => Some(Self::Off),
            _ => None,
        }
    }

    pub fn label(self, detected: bool) -> &'static str {
        match self {
            Self::Auto if detected => "Auto (CBBE/vi_body detected)",
            Self::Auto => "Auto (standalone)",
            Self::On => "On (always yield body/morphs)",
            Self::Off => "Off (AM owns sliders)",
        }
    }
}

/// Core body-mesh kind hashes protected when CBBE / external body mod compatibility is active
/// so Appearance Menu presets never overwrite `vi_body` / CBBE / Mandy / Vicky base bodies.
pub const CBBE_PROTECTED_KINDS: &[u32] = &[
    0xC8F7_2E9C, // bodyuppers
    0x70E7_77E7, // bodylowers
    0x2A7A_13A4, // bodygenitals
    0xC8BC_4E01, // bodygenitals2
    0x560B_FB65, // bodynipples
    0xDC6B_933B, // bodynipples2
    0x0458_B227, // bodynippleareolas / skin of nipples
];

/// Returns `true` if `kind_hash` is a body-mesh or body-shape morph slot that should be left
/// untouched when CBBE / `vi_body` compatibility is yielding.
pub fn is_cbbe_protected_kind(kind_hash: u32, is_body_shape: bool) -> bool {
    is_body_shape || CBBE_PROTECTED_KINDS.contains(&kind_hash)
}

/// Per-character continuous slider state (`[0] = Jason`, `[1] = Lucia`).
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterSliders {
    pub active_preset: String,
    pub values: BTreeMap<String, f32>,
    /// Native `Mat34V` ped height multiplier (`0.50..=2.00`, `1.00` = Vanilla untouched).
    /// Always works independently of CBBE / `vi_body` yielding!
    pub height: f32,
    /// Independent Head Size Scale (`0.25..=3.00`, `1.00` = Vanilla untouched).
    /// Scales `SKEL_Head` + all face/eye/hair descendants cleanly after `vi_body`.
    pub head_scale: f32,
    /// Master / Breasts Jiggle Physics multiplier (`0.00..=2.50`, `1.00` = Vanilla untouched).
    /// When `jiggle_mirror_all == true` (default), mirrors seamlessly to ALL 5 jiggle zones
    /// (Breasts, Butt/Glutes, Thighs, Belly/Stomach, Male Genitals — 23 verified GTA VI bones!).
    pub breast_jiggle: f32,
    /// When `true` (default), mirrors `breast_jiggle` cleanly to ALL jiggle-capable body parts.
    pub jiggle_mirror_all: bool,
    /// Per-zone jiggle multipliers `[Breasts, Butt, Thighs, Belly, Genitals]` (`0.00..=2.50`).
    pub jiggle_zones: [f32; crate::height::NUM_JIGGLE_ZONES],
    /// Bone-based Face Sculptor sliders (`10` anatomical channels, `-1.00..=+1.00`, `0.00` = Vanilla).
    pub face: crate::face_sculpt::CharacterFace,
}

impl Default for CharacterSliders {
    fn default() -> Self {
        Self {
            active_preset: String::new(),
            values: BTreeMap::new(),
            height: crate::height::VANILLA_SCALE,
            head_scale: crate::height::VANILLA_SCALE,
            breast_jiggle: crate::height::VANILLA_SCALE,
            jiggle_mirror_all: true,
            jiggle_zones: [crate::height::VANILLA_SCALE; crate::height::NUM_JIGGLE_ZONES],
            face: crate::face_sculpt::CharacterFace::default(),
        }
    }
}

impl CharacterSliders {
    pub fn get(&self, id: &str) -> f32 {
        self.values.get(id).copied().unwrap_or(0.0)
    }

    pub fn set(&mut self, id: &str, value: f32) {
        if !value.is_finite() || value.abs() < 0.001 {
            self.values.remove(id);
        } else {
            let rounded = ((value * 100.0) as i32) as f32 / 100.0;
            self.values.insert(id.to_string(), rounded);
        }
    }

    pub fn height(&self) -> f32 {
        crate::height::clamp(self.height)
    }

    pub fn set_height(&mut self, value: f32) {
        self.height = crate::height::clamp(value);
    }

    pub fn reset_height(&mut self) {
        self.height = crate::height::VANILLA_SCALE;
    }

    pub fn has_custom_height(&self) -> bool {
        !crate::height::is_vanilla(self.height)
    }

    pub fn head_scale(&self) -> f32 {
        crate::height::clamp_head(self.head_scale)
    }

    pub fn set_head_scale(&mut self, value: f32) {
        self.head_scale = crate::height::clamp_head(value);
    }

    pub fn reset_head_scale(&mut self) {
        self.head_scale = crate::height::VANILLA_SCALE;
    }

    pub fn has_custom_head_scale(&self) -> bool {
        !crate::height::is_vanilla_head(self.head_scale)
    }

    pub fn breast_jiggle(&self) -> f32 {
        crate::height::clamp_jiggle(self.breast_jiggle)
    }

    pub fn set_breast_jiggle(&mut self, value: f32) {
        let c = crate::height::clamp_jiggle(value);
        self.breast_jiggle = c;
        self.jiggle_zones[0] = c;
        if self.jiggle_mirror_all {
            self.jiggle_zones = [c; crate::height::NUM_JIGGLE_ZONES];
        }
    }

    pub fn reset_breast_jiggle(&mut self) {
        self.breast_jiggle = crate::height::VANILLA_SCALE;
        self.jiggle_zones = [crate::height::VANILLA_SCALE; crate::height::NUM_JIGGLE_ZONES];
    }

    pub fn jiggle_zone(&self, zone: crate::height::JiggleZone) -> f32 {
        if self.jiggle_mirror_all {
            self.breast_jiggle()
        } else if zone == crate::height::JiggleZone::Breasts {
            self.breast_jiggle()
        } else {
            crate::height::clamp_jiggle(self.jiggle_zones[zone.index()])
        }
    }

    pub fn set_jiggle_zone(&mut self, zone: crate::height::JiggleZone, value: f32) {
        let c = crate::height::clamp_jiggle(value);
        if zone == crate::height::JiggleZone::Breasts {
            self.set_breast_jiggle(c);
        } else {
            self.jiggle_mirror_all = false;
            self.jiggle_zones[0] = self.breast_jiggle();
            self.jiggle_zones[zone.index()] = c;
        }
    }

    pub fn set_jiggle_mirror_all(&mut self, mirror: bool) {
        self.jiggle_mirror_all = mirror;
        if mirror {
            let m = self.breast_jiggle();
            self.jiggle_zones = [m; crate::height::NUM_JIGGLE_ZONES];
        } else {
            self.jiggle_zones[0] = self.breast_jiggle();
        }
    }

    pub fn effective_jiggle_zones(&self) -> [f32; crate::height::NUM_JIGGLE_ZONES] {
        if self.jiggle_mirror_all {
            [self.breast_jiggle(); crate::height::NUM_JIGGLE_ZONES]
        } else {
            [
                self.breast_jiggle(),
                crate::height::clamp_jiggle(self.jiggle_zones[1]),
                crate::height::clamp_jiggle(self.jiggle_zones[2]),
                crate::height::clamp_jiggle(self.jiggle_zones[3]),
                crate::height::clamp_jiggle(self.jiggle_zones[4]),
            ]
        }
    }

    pub fn has_custom_breast_jiggle(&self) -> bool {
        self.effective_jiggle_zones()
            .iter()
            .any(|&v| !crate::height::is_vanilla_jiggle(v))
    }

    pub fn has_any_scale_override(&self) -> bool {
        self.has_custom_height()
            || self.has_custom_head_scale()
            || self.has_custom_breast_jiggle()
            || !self.face.is_vanilla()
    }

    pub fn clear(&mut self) {
        self.active_preset.clear();
        self.values.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn apply_starter(&mut self, preset: &StarterPreset) {
        self.values.clear();
        self.active_preset = preset.name.to_string();
        for &(k, v) in preset.values {
            self.set(k, v);
        }
    }

    pub fn apply_disk_preset(&mut self, preset: &CbbeDiskPreset) {
        self.values.clear();
        self.active_preset = preset.name.clone();
        for (k, &v) in &preset.values {
            self.set(k, v);
        }
    }
}

// =================================================================================================
// Live Bidirectional CBBE / VI Body Studio Preset Sync (`mods\body_studio\presets\*.json`)
// =================================================================================================

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresetGender {
    #[default]
    Any,
    Female,
    Male,
}

impl PresetGender {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Female => "female",
            Self::Male => "male",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "female" | "f" | "lucia" => Self::Female,
            "male" | "m" | "jason" => Self::Male,
            _ => Self::Any,
        }
    }

    #[inline]
    pub fn matches_slot(self, is_male: bool) -> bool {
        match self {
            Self::Any => true,
            Self::Female => !is_male,
            Self::Male => is_male,
        }
    }
}

/// A live CBBE / VI Body Studio JSON preset synced from `<runtime_root>\mods\body_studio\presets\*.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct CbbeDiskPreset {
    pub slug: String,
    pub name: String,
    pub author: String,
    pub description: String,
    pub gender: PresetGender,
    pub uncapped: bool,
    pub normal_tier: String,
    pub values: BTreeMap<String, f32>,
    /// `true` for user-created presets (e.g. saved in Safehouse Wardrobe `BODY STUDIO` or AM).
    pub is_custom: bool,
}

impl CbbeDiskPreset {
    pub fn compatible_with_slot(&self, is_male: bool) -> bool {
        if self.gender != PresetGender::Any {
            return self.gender.matches_slot(is_male);
        }
        // Heuristic fallback for legacy `"gender": "any"` presets with breast morphs.
        let has_female_chest = self.values.iter().any(|(k, &v)| {
            v.abs() >= 0.005
                && matches!(
                    k.as_str(),
                    "gcbreasts" | "gcbreastheight" | "gcbreastspacing" | "gccleavage" | "gcplasticbreasts"
                )
        });
        if has_female_chest {
            !is_male
        } else {
            true
        }
    }
}

/// Matches VICBBE's `body_core::slugify`: lowercase ASCII alphanumerics separated by single `_`.
pub fn slugify_preset_name(name: &str) -> String {
    let mut out = String::new();
    let mut prev_sep = true;
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() {
            out.push((b.to_ascii_lowercase()) as char);
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        String::from("custom_preset")
    } else {
        out
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

/// Minimal, allocation-safe `#![no_std]` JSON scanner helpers for VICBBE preset & assignment files.
fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    i
}

fn parse_json_string(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    let mut i = skip_ws(bytes, start);
    if i >= bytes.len() || bytes[i] != b'"' {
        return None;
    }
    i += 1;
    let mut out = String::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            return Some((out, i + 1));
        }
        if b == b'\\' && i + 1 < bytes.len() {
            i += 1;
            match bytes[i] {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                other => out.push(other as char),
            }
            i += 1;
            continue;
        }
        // Decode UTF-8 cleanly from slice.
        let rest = core::str::from_utf8(&bytes[i..]).ok()?;
        let ch = rest.chars().next()?;
        out.push(ch);
        i += ch.len_utf8();
    }
    None
}

fn parse_json_token<'a>(bytes: &'a [u8], start: usize) -> Option<(&'a str, usize)> {
    let i = skip_ws(bytes, start);
    let mut end = i;
    while end < bytes.len() && !matches!(bytes[end], b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n') {
        end += 1;
    }
    if end == i {
        return None;
    }
    let s = core::str::from_utf8(&bytes[i..end]).ok()?;
    Some((s, end))
}

/// Finds the matching `}` (or `]`) closing the compound value starting at `open_idx`.
fn skip_json_value(bytes: &[u8], start: usize) -> Option<usize> {
    let i = skip_ws(bytes, start);
    if i >= bytes.len() {
        return None;
    }
    match bytes[i] {
        b'"' => parse_json_string(bytes, i).map(|(_, next)| next),
        b'{' | b'[' => {
            let mut depth = 0i32;
            let mut cur = i;
            while cur < bytes.len() {
                match bytes[cur] {
                    b'"' => {
                        let (_, next) = parse_json_string(bytes, cur)?;
                        cur = next;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(cur + 1);
                        }
                    }
                    _ => {}
                }
                cur += 1;
            }
            None
        }
        _ => parse_json_token(bytes, i).map(|(_, next)| next),
    }
}

fn parse_json_f32_map(bytes: &[u8], start: usize) -> Option<(BTreeMap<String, f32>, usize)> {
    let mut i = skip_ws(bytes, start);
    if i >= bytes.len() || bytes[i] != b'{' {
        return None;
    }
    i += 1;
    let mut map = BTreeMap::new();
    loop {
        i = skip_ws(bytes, i);
        if i >= bytes.len() {
            return None;
        }
        if bytes[i] == b'}' {
            return Some((map, i + 1));
        }
        let (key, after_k) = parse_json_string(bytes, i)?;
        i = skip_ws(bytes, after_k);
        if i >= bytes.len() || bytes[i] != b':' {
            return None;
        }
        let (tok, after_v) = parse_json_token(bytes, i + 1)?;
        if let Ok(v) = tok.parse::<f32>() {
            if v.is_finite() {
                let k_low = key.to_ascii_lowercase();
                if let Some(ch_idx) = channel_index(&k_low) {
                    let ch = &CHANNELS[ch_idx];
                    if v.abs() >= 0.001 {
                        map.insert(ch.id.to_string(), v.clamp(ch.ext_min, ch.ext_max));
                    }
                }
            }
        }
        i = skip_ws(bytes, after_v);
        if i < bytes.len() && bytes[i] == b',' {
            i += 1;
        } else if i < bytes.len() && bytes[i] == b'}' {
            return Some((map, i + 1));
        } else {
            return None;
        }
    }
}

fn parse_json_string_map(bytes: &[u8], start: usize) -> Option<(BTreeMap<String, String>, usize)> {
    let mut i = skip_ws(bytes, start);
    if i >= bytes.len() || bytes[i] != b'{' {
        return None;
    }
    i += 1;
    let mut map = BTreeMap::new();
    loop {
        i = skip_ws(bytes, i);
        if i >= bytes.len() {
            return None;
        }
        if bytes[i] == b'}' {
            return Some((map, i + 1));
        }
        let (key, after_k) = parse_json_string(bytes, i)?;
        i = skip_ws(bytes, after_k);
        if i >= bytes.len() || bytes[i] != b':' {
            return None;
        }
        let (val, after_v) = parse_json_string(bytes, i + 1)?;
        map.insert(key, val);
        i = skip_ws(bytes, after_v);
        if i < bytes.len() && bytes[i] == b',' {
            i += 1;
        } else if i < bytes.len() && bytes[i] == b'}' {
            return Some((map, i + 1));
        } else {
            return None;
        }
    }
}

/// Parses a VICBBE / VI Body Studio `mods\body_studio\presets\<slug>.json` file.
pub fn parse_cbbe_preset_json(slug: &str, json: &str) -> Option<CbbeDiskPreset> {
    let bytes = json.as_bytes();
    let mut i = skip_ws(bytes, 0);
    if i >= bytes.len() || bytes[i] != b'{' {
        return None;
    }
    i += 1;
    let mut name = String::new();
    let mut author = String::new();
    let mut description = String::new();
    let mut gender = PresetGender::Any;
    let mut uncapped = false;
    let mut normal_tier = String::from("auto");
    let mut values = BTreeMap::new();
    let mut saw_field = false;

    loop {
        i = skip_ws(bytes, i);
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'}' {
            break;
        }
        let (key, after_k) = parse_json_string(bytes, i)?;
        i = skip_ws(bytes, after_k);
        if i >= bytes.len() || bytes[i] != b':' {
            return None;
        }
        let v_start = skip_ws(bytes, i + 1);
        match key.as_str() {
            "name" => {
                let (s, next) = parse_json_string(bytes, v_start)?;
                name = s;
                saw_field = true;
                i = next;
            }
            "author" => {
                let (s, next) = parse_json_string(bytes, v_start)?;
                author = s;
                i = next;
            }
            "description" => {
                let (s, next) = parse_json_string(bytes, v_start)?;
                description = s;
                i = next;
            }
            "gender" => {
                let (s, next) = parse_json_string(bytes, v_start)?;
                gender = PresetGender::parse(&s);
                i = next;
            }
            "normal_tier" => {
                let (s, next) = parse_json_string(bytes, v_start)?;
                normal_tier = s;
                i = next;
            }
            "uncapped" => {
                let (tok, next) = parse_json_token(bytes, v_start)?;
                uncapped = tok.eq_ignore_ascii_case("true");
                i = next;
            }
            "morphs" => {
                let (m, next) = parse_json_f32_map(bytes, v_start)?;
                values = m;
                saw_field = true;
                i = next;
            }
            _ => {
                i = skip_json_value(bytes, v_start)?;
            }
        }
        i = skip_ws(bytes, i);
        if i < bytes.len() && bytes[i] == b',' {
            i += 1;
        } else if i < bytes.len() && bytes[i] == b'}' {
            break;
        }
    }

    if !saw_field {
        return None;
    }
    if name.trim().is_empty() {
        name = slug.replace('_', " ");
    }
    let is_custom = !author.eq_ignore_ascii_case("VI Body Studio")
        && !STARTER_PRESETS
            .iter()
            .any(|sp| sp.id.eq_ignore_ascii_case(slug) || sp.name.eq_ignore_ascii_case(&name));
    if description.trim().is_empty() {
        description = if is_custom {
            String::from("Custom CBBE preset synced from Wardrobe Body Studio.")
        } else {
            String::from("Synced CBBE Body Studio preset.")
        };
    }
    Some(CbbeDiskPreset {
        slug: slugify_preset_name(slug),
        name,
        author,
        description,
        gender,
        uncapped,
        normal_tier,
        values,
        is_custom,
    })
}

/// Extracts `(penis_length, penis_girth)` multipliers from a VICBBE / VI Body Studio preset JSON's
/// `"bones"` object, defaulting cleanly to `(1.0, 1.0)` when omitted or malformed.
pub fn extract_penis_scales_from_json(json: &str) -> (f32, f32) {
    let bytes = json.as_bytes();
    let mut i = skip_ws(bytes, 0);
    if i >= bytes.len() || bytes[i] != b'{' {
        return (1.0, 1.0);
    }
    i += 1;
    let mut len = 1.0f32;
    let mut girth = 1.0f32;
    loop {
        i = skip_ws(bytes, i);
        if i >= bytes.len() || bytes[i] == b'}' {
            break;
        }
        let Some((key, after_k)) = parse_json_string(bytes, i) else {
            break;
        };
        i = skip_ws(bytes, after_k);
        if i >= bytes.len() || bytes[i] != b':' {
            break;
        }
        let v_start = skip_ws(bytes, i + 1);
        if key == "bones" {
            let mut bi = skip_ws(bytes, v_start);
            if bi < bytes.len() && bytes[bi] == b'{' {
                bi += 1;
                loop {
                    bi = skip_ws(bytes, bi);
                    if bi >= bytes.len() || bytes[bi] == b'}' {
                        break;
                    }
                    let Some((bk, after_bk)) = parse_json_string(bytes, bi) else {
                        break;
                    };
                    bi = skip_ws(bytes, after_bk);
                    if bi >= bytes.len() || bytes[bi] != b':' {
                        break;
                    }
                    let Some((tok, after_bv)) = parse_json_token(bytes, bi + 1) else {
                        break;
                    };
                    if let Ok(v) = tok.parse::<f32>() {
                        if v.is_finite() {
                            if bk.eq_ignore_ascii_case("penis_length") {
                                len = v.clamp(0.40, 2.50);
                            } else if bk.eq_ignore_ascii_case("penis_girth") {
                                girth = v.clamp(0.40, 2.50);
                            }
                        }
                    }
                    bi = skip_ws(bytes, after_bv);
                    if bi < bytes.len() && bytes[bi] == b',' {
                        bi += 1;
                    } else if bi < bytes.len() && bytes[bi] == b'}' {
                        break;
                    }
                }
            }
            break;
        } else {
            let Some(next) = skip_json_value(bytes, v_start) else {
                break;
            };
            i = next;
        }
        i = skip_ws(bytes, i);
        if i < bytes.len() && bytes[i] == b',' {
            i += 1;
        } else if i < bytes.len() && bytes[i] == b'}' {
            break;
        }
    }
    (len, girth)
}

/// Serializes a preset in 100% VICBBE `schema_version: 1` JSON format so `vi_body.dll` hot-reloads
/// it cleanly inside Safehouse Wardrobe `BODY STUDIO`.
pub fn format_cbbe_preset_json(preset: &CbbeDiskPreset) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str("  \"schema_version\": 1,\n");
    out.push_str(&format!("  \"name\": \"{}\",\n", json_escape(&preset.name)));
    let author = if preset.author.is_empty() { "Appearance Menu" } else { &preset.author };
    out.push_str(&format!("  \"author\": \"{}\",\n", json_escape(author)));
    out.push_str(&format!("  \"gender\": \"{}\",\n", preset.gender.as_str()));
    out.push_str(&format!("  \"description\": \"{}\",\n", json_escape(&preset.description)));
    out.push_str(&format!("  \"uncapped\": {},\n", if preset.uncapped { "true" } else { "false" }));
    let tier = if preset.normal_tier.is_empty() { "auto" } else { &preset.normal_tier };
    out.push_str(&format!("  \"normal_tier\": \"{}\",\n", json_escape(tier)));
    out.push_str("  \"skin_wetness\": 0.0,\n");
    out.push_str("  \"normal_strength\": 1.0,\n");
    out.push_str("  \"morphs\": {");
    if !preset.values.is_empty() {
        out.push('\n');
        let total = preset.values.len();
        for (idx, (k, &v)) in preset.values.iter().enumerate() {
            let comma = if idx + 1 < total { "," } else { "" };
            out.push_str(&format!("    \"{}\": {:.3}{comma}\n", json_escape(k), v));
        }
        out.push_str("  },\n");
    } else {
        out.push_str("},\n");
    }
    out.push_str("  \"bones\": {\n");
    out.push_str("    \"penis_length\": 1.0,\n");
    out.push_str("    \"penis_girth\": 1.0,\n");
    out.push_str("    \"penis_head\": 1.0,\n");
    out.push_str("    \"scrotum_size\": 1.0,\n");
    out.push_str("    \"breast_bone_scale\": 1.0,\n");
    out.push_str("    \"butt_bone_scale\": 1.0,\n");
    out.push_str("    \"waist_bone_scale\": 1.0,\n");
    out.push_str("    \"thigh_bone_scale\": 1.0,\n");
    out.push_str("    \"calf_bone_scale\": 1.0\n");
    out.push_str("  }\n");
    out.push_str("}\n");
    out
}

/// Formats only the `"morphs"` JSON object `{ ... }` for a `CbbeDiskPreset`.
fn format_morphs_object_json(values: &BTreeMap<String, f32>) -> String {
    let mut out = String::new();
    if values.is_empty() {
        out.push_str("{}");
        return out;
    }
    out.push_str("{\n");
    let total = values.len();
    for (idx, (k, &v)) in values.iter().enumerate() {
        let comma = if idx + 1 < total { "," } else { "" };
        out.push_str(&format!("    \"{}\": {:.3}{comma}\n", json_escape(k), v));
    }
    out.push_str("  }");
    out
}

/// Losslessly merges Appearance Menu's edited `morphs`, `name`, `gender`, and `uncapped` into an
/// existing VICBBE v1.4.x preset JSON string (if available), preserving 100% verbatim all extra
/// `vi_body.dll` fields (`normal_tier`, `skin_wetness`, `normal_strength`, `custom_skin_normal`,
/// `cbbe_sliders`, `bones`, `details` [pubic/armpit hair, cellulite, tanlines, facepaint, skin
/// shade, ethnicity, eyes], `lips`, `grooming`). Falls back to `format_cbbe_preset_json` if
/// `base_json` is `None` or malformed.
pub fn merge_morphs_into_preset_json(base_json: Option<&str>, preset: &CbbeDiskPreset) -> String {
    let Some(raw) = base_json else {
        return format_cbbe_preset_json(preset);
    };
    let bytes = raw.as_bytes();
    let mut i = skip_ws(bytes, 0);
    if i >= bytes.len() || bytes[i] != b'{' {
        return format_cbbe_preset_json(preset);
    }
    i += 1;
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut valid = false;
    while i < bytes.len() {
        i = skip_ws(bytes, i);
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'}' {
            valid = true;
            break;
        }
        let Some((key, after_k)) = parse_json_string(bytes, i) else {
            valid = false;
            break;
        };
        i = skip_ws(bytes, after_k);
        if i >= bytes.len() || bytes[i] != b':' {
            valid = false;
            break;
        }
        let v_start = skip_ws(bytes, i + 1);
        let Some(v_end) = skip_json_value(bytes, v_start) else {
            valid = false;
            break;
        };
        let raw_val = raw[v_start..v_end].trim();
        entries.push((key, String::from(raw_val)));
        i = skip_ws(bytes, v_end);
        if i < bytes.len() && bytes[i] == b',' {
            i += 1;
        } else if i < bytes.len() && bytes[i] == b'}' {
            valid = true;
            break;
        } else {
            valid = false;
            break;
        }
    }
    if !valid || entries.is_empty() {
        return format_cbbe_preset_json(preset);
    }

    let name_val = format!("\"{}\"", json_escape(&preset.name));
    let gender_val = format!("\"{}\"", preset.gender.as_str());
    let uncapped_val = String::from(if preset.uncapped { "true" } else { "false" });
    let morphs_val = format_morphs_object_json(&preset.values);
    let morphs_len = morphs_val.len();

    let mut saw_name = false;
    let mut saw_gender = false;
    let mut saw_uncapped = false;
    let mut saw_morphs = false;
    for (k, v) in &mut entries {
        match k.as_str() {
            "name" => {
                *v = name_val.clone();
                saw_name = true;
            }
            "gender" => {
                *v = gender_val.clone();
                saw_gender = true;
            }
            "uncapped" => {
                *v = uncapped_val.clone();
                saw_uncapped = true;
            }
            "morphs" => {
                *v = morphs_val.clone();
                saw_morphs = true;
            }
            _ => {}
        }
    }
    if !saw_name {
        entries.push((String::from("name"), name_val));
    }
    if !saw_gender {
        entries.push((String::from("gender"), gender_val));
    }
    if !saw_uncapped {
        entries.push((String::from("uncapped"), uncapped_val));
    }
    if !saw_morphs {
        entries.push((String::from("morphs"), morphs_val));
    }

    let mut out = String::with_capacity(raw.len() + morphs_len + 64);
    out.push_str("{\n");
    let total = entries.len();
    for (idx, (k, v)) in entries.iter().enumerate() {
        let comma = if idx + 1 < total { "," } else { "" };
        out.push_str(&format!("  \"{}\": {v}{comma}\n", json_escape(k)));
    }
    out.push_str("}\n");
    out
}

/// Canonical dedicated live-editing preset stem (`mods\body_studio\presets\am_live_<char>.json`)
/// used to drive `vi_body.dll`'s battle-tested `presets/*.json` + `assignments.json` hot-reload
/// path without ever mutating the user's saved preset files (e.g. `lucia_custom.json`).
pub fn live_preset_slug(char_key: &str) -> &'static str {
    match char_key {
        "jason" => "am_live_jason",
        "mandy" => "am_live_mandy",
        "vicky" => "am_live_vicky",
        _ => "am_live_lucia",
    }
}

/// Human-readable display name for `live_preset_slug(char_key)`.
pub fn live_preset_display_name(char_key: &str) -> &'static str {
    match char_key {
        "jason" => "Jason (AM Live)",
        "mandy" => "Mandy (AM Live)",
        "vicky" => "Vicky (AM Live)",
        _ => "Lucia (AM Live)",
    }
}

/// True if `slug` is one of Appearance Menu's internal `am_live_*` live-sync preset stems.
pub fn is_am_live_preset_slug(slug: &str) -> bool {
    slug.starts_with("am_live_")
}

/// True if `slug` is one of VICBBE's built-in starter presets (never overwritten in place).
pub fn is_starter_cbbe_slug(slug: &str) -> bool {
    let s = slug.trim();
    if s.is_empty() {
        return true;
    }
    const STARTERS: &[&str] = &[
        "cbbe_curvy_hourglass",
        "thick_soft_curves",
        "slim_petite",
        "fit_athletic_sixpack",
        "bombshell_voluptuous",
        "female_jacked_bodybuilder",
        "lucia_steroid_bodybuilder_lv5",
        "jason_hung_alpha",
        "jason_lean_runner",
        "jason_muscular_bulk",
        "jason_shredded_athletic",
        "jason_heavy_brawler",
        "fit_fantasy_body_v3_preset",
    ];
    STARTERS.iter().any(|st| st.eq_ignore_ascii_case(s))
}

/// Resolves the `(slug, display_name)` target when committing live Appearance Menu slider edits
/// to `mods\body_studio\presets\` on menu close ("last editor wins"):
/// - If a user custom preset is currently assigned (not empty, not a starter, not `am_live_*`),
///   commits directly into that preset so Wardrobe Body Studio & Appearance Menu share it seamlessly.
/// - Otherwise commits to `<char>_custom` / `<Char> Custom` (matching `vi_body.dll`'s convention
///   so built-in starter presets stay pristine).
pub fn commit_target_for_vi_body(
    char_key: &str,
    assigned_slug: Option<&str>,
    existing_name: Option<&str>,
) -> (String, String) {
    if let Some(slug) = assigned_slug.map(str::trim).filter(|s| !s.is_empty()) {
        if !is_starter_cbbe_slug(slug) && !is_am_live_preset_slug(slug) {
            let name = existing_name
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .unwrap_or(slug);
            return (String::from(slug), String::from(name));
        }
    }
    match char_key {
        "jason" => (String::from("jason_custom"), String::from("Jason Custom")),
        "mandy" => (String::from("mandy_custom"), String::from("Mandy Custom")),
        "vicky" => (String::from("vicky_custom"), String::from("Vicky Custom")),
        _ => (String::from("lucia_custom"), String::from("Lucia Custom")),
    }
}

/// Parses `characters[char_key]` (`"jason"` / `"lucia"`) from `mods\body_studio\assignments.json`.
/// Returns `Some(slug)` when non-empty and enabled, `None` when stock/unassigned or disabled.
pub fn parse_assignments_slot(json: &str, char_key: &str) -> Option<String> {
    let bytes = json.as_bytes();
    let mut i = skip_ws(bytes, 0);
    if i >= bytes.len() || bytes[i] != b'{' {
        return None;
    }
    i += 1;
    let mut enabled = true;
    let mut found: Option<String> = None;
    while i < bytes.len() {
        i = skip_ws(bytes, i);
        if i >= bytes.len() || bytes[i] == b'}' {
            break;
        }
        let Some((key, after_k)) = parse_json_string(bytes, i) else { break };
        i = skip_ws(bytes, after_k);
        if i >= bytes.len() || bytes[i] != b':' {
            break;
        }
        let v_start = skip_ws(bytes, i + 1);
        match key.as_str() {
            "enabled" => {
                if let Some((tok, next)) = parse_json_token(bytes, v_start) {
                    enabled = tok.eq_ignore_ascii_case("true");
                    i = next;
                } else {
                    break;
                }
            }
            "characters" => {
                if let Some((map, next)) = parse_json_string_map(bytes, v_start) {
                    for (ck, cv) in map {
                        if ck.eq_ignore_ascii_case(char_key) && !cv.trim().is_empty() {
                            found = Some(String::from(cv.trim()));
                        }
                    }
                    i = next;
                } else {
                    break;
                }
            }
            _ => {
                let Some(next) = skip_json_value(bytes, v_start) else { break };
                i = next;
            }
        }
        i = skip_ws(bytes, i);
        if i < bytes.len() && bytes[i] == b',' {
            i += 1;
        }
    }
    enabled.then_some(found).flatten()
}

/// Verified `vi_body.dll` + `bbc_mods.dll` Character Swap model keys & worn piece IDs
/// (`VICBBE/crates/vi-body/src/rva.rs:287-306, 984-1010` & `bbc-mods/swap/wears.rs:868-888`).
pub const MANDY_MODEL_KEY: u64 = 0x9546_0BFD_B390_7738;
pub const VICKI_MODEL_KEY: u64 = 0x6307_3D1E_E4A0_783A;
/// Mandy bodyuppers (`0x806B_7D17`), bodylowers (`0x2D33_8191`), nipples (`0x768F_20FB`), head (`0xDA41_B1AE`).
pub const MANDY_BODY_PIECES: [u32; 4] = [0x806B_7D17, 0x2D33_8191, 0x768F_20FB, 0xDA41_B1AE];
/// Vicki bodyuppers (`0x0E90_6361`), bodylowers (`0x322B_75C7`), nipples (`0xC4F3_ABEA`), areolas (`0xB6EB_5CA8`), head (`0xE76E_E9CC`).
pub const VICKI_BODY_PIECES: [u32; 5] = [0x0E90_6361, 0x322B_75C7, 0xC4F3_ABEA, 0xB6EB_5CA8, 0xE76E_E9CC];

/// Resolves the exact `CharacterSlot` JSON key (`"jason"`, `"mandy"`, `"vicky"`, or `"lucia"`)
/// that `vi_body.dll` assigns to a live ped — supporting BOTH standalone `cs_mandy`/`cs_vicki`
/// models AND `bbc_mods.dll` Character Swap (Lucia ped wearing Mandy/Vicki upper/lower/nipple pieces).
pub fn detect_vi_body_char_key(slot: usize, model_hash: u64, worn_hashes: &[u32]) -> &'static str {
    if slot == 0 {
        return "jason";
    }
    if model_hash == MANDY_MODEL_KEY {
        return "mandy";
    }
    if model_hash == VICKI_MODEL_KEY {
        return "vicky";
    }
    if worn_hashes.iter().any(|h| MANDY_BODY_PIECES.contains(h)) {
        return "mandy";
    }
    if worn_hashes.iter().any(|h| VICKI_BODY_PIECES.contains(h)) {
        return "vicky";
    }
    "lucia"
}

/// Serializes a VICBBE `LivePreviewPayload` (`mods\body_studio\live_preview.json`) using
/// `merge_morphs_into_preset_json` so `vi_body.dll` preserves all extra VICBBE v1.4.x fields.
/// `target` MUST match `vi_body.dll`'s resolved `CharacterSlot` (`"jason"`, `"lucia"`, `"mandy"`, or `"vicky"`).
pub fn format_live_preview_json_with_base(
    target: &str,
    revision: u64,
    preset: &CbbeDiskPreset,
    base_json: Option<&str>,
) -> String {
    let target = match target {
        "jason" | "lucia" | "mandy" | "vicky" => target,
        _ => "lucia",
    };
    let preset_json = merge_morphs_into_preset_json(base_json, preset);
    let mut out = String::with_capacity(preset_json.len() + 128);
    out.push_str("{\n");
    out.push_str("  \"active\": true,\n");
    out.push_str(&format!("  \"target\": \"{target}\",\n"));
    out.push_str(&format!("  \"revision\": {revision},\n"));
    out.push_str("  \"preset\": ");
    out.push_str(preset_json.trim_end());
    out.push_str("\n}\n");
    out
}

/// Serializes a VICBBE `LivePreviewPayload` (`mods\body_studio\live_preview.json`) so `vi_body.dll`'s
/// built-in `200 ms` `poll_hot_reload()` applies live Appearance Menu slider edits with zero hook conflicts!
/// `target` MUST match `vi_body.dll`'s resolved `CharacterSlot` (`"jason"`, `"lucia"`, `"mandy"`, or `"vicky"`).
pub fn format_live_preview_json(target: &str, revision: u64, preset: &CbbeDiskPreset) -> String {
    format_live_preview_json_with_base(target, revision, preset, None)
}

/// Updates `mods\body_studio\assignments.json` cleanly, setting `characters[char_key] = slug` and
/// bumping `revision += 1` so `vi_body.dll` hot-reloads the preset immediately in-game, while
/// preserving VICBBE v1.4.x `"face_characters"` assignments verbatim!
pub fn update_assignments_json(existing_json: Option<&str>, char_key: &str, slug: &str) -> String {
    let mut enabled = true;
    let mut apply_to_npcs = true;
    let mut revision: u64 = 0;
    let mut chars: BTreeMap<String, String> = BTreeMap::new();
    let mut face_chars: BTreeMap<String, String> = BTreeMap::new();
    chars.insert(String::from("jason"), String::new());
    chars.insert(String::from("lucia"), String::new());
    chars.insert(String::from("mandy"), String::new());
    chars.insert(String::from("vicky"), String::new());

    if let Some(json) = existing_json {
        let bytes = json.as_bytes();
        let mut i = skip_ws(bytes, 0);
        if i < bytes.len() && bytes[i] == b'{' {
            i += 1;
            while i < bytes.len() {
                i = skip_ws(bytes, i);
                if i >= bytes.len() || bytes[i] == b'}' {
                    break;
                }
                let Some((key, after_k)) = parse_json_string(bytes, i) else { break };
                i = skip_ws(bytes, after_k);
                if i >= bytes.len() || bytes[i] != b':' {
                    break;
                }
                let v_start = skip_ws(bytes, i + 1);
                match key.as_str() {
                    "enabled" => {
                        if let Some((tok, next)) = parse_json_token(bytes, v_start) {
                            enabled = tok.eq_ignore_ascii_case("true");
                            i = next;
                        } else {
                            break;
                        }
                    }
                    "apply_to_npcs" => {
                        if let Some((tok, next)) = parse_json_token(bytes, v_start) {
                            apply_to_npcs = tok.eq_ignore_ascii_case("true");
                            i = next;
                        } else {
                            break;
                        }
                    }
                    "revision" => {
                        if let Some((tok, next)) = parse_json_token(bytes, v_start) {
                            if let Ok(r) = tok.parse::<u64>() {
                                revision = r;
                            }
                            i = next;
                        } else {
                            break;
                        }
                    }
                    "characters" => {
                        if let Some((map, next)) = parse_json_string_map(bytes, v_start) {
                            for (ck, cv) in map {
                                chars.insert(ck, cv);
                            }
                            i = next;
                        } else {
                            break;
                        }
                    }
                    "face_presets" | "face_characters" => {
                        if let Some((map, next)) = parse_json_string_map(bytes, v_start) {
                            for (ck, cv) in map {
                                face_chars.insert(ck, cv);
                            }
                            i = next;
                        } else {
                            break;
                        }
                    }
                    _ => {
                        let Some(next) = skip_json_value(bytes, v_start) else { break };
                        i = next;
                    }
                }
                i = skip_ws(bytes, i);
                if i < bytes.len() && bytes[i] == b',' {
                    i += 1;
                }
            }
        }
    }

    chars.insert(String::from(char_key), String::from(slug));
    revision = revision.saturating_add(1);

    let mut out = String::new();
    out.push_str("{\n");
    out.push_str("  \"schema_version\": 1,\n");
    out.push_str(&format!("  \"enabled\": {},\n", if enabled { "true" } else { "false" }));
    out.push_str(&format!("  \"apply_to_npcs\": {},\n", if apply_to_npcs { "true" } else { "false" }));
    out.push_str(&format!("  \"revision\": {revision},\n"));
    out.push_str("  \"characters\": {\n");
    let total = chars.len();
    for (idx, (k, v)) in chars.iter().enumerate() {
        let comma = if idx + 1 < total { "," } else { "" };
        out.push_str(&format!("    \"{}\": \"{}\"{comma}\n", json_escape(k), json_escape(v)));
    }
    if face_chars.is_empty() {
        out.push_str("  }\n");
    } else {
        out.push_str("  },\n");
        out.push_str("  \"face_presets\": {\n");
        let ftotal = face_chars.len();
        for (idx, (k, v)) in face_chars.iter().enumerate() {
            let comma = if idx + 1 < ftotal { "," } else { "" };
            out.push_str(&format!("    \"{}\": \"{}\"{comma}\n", json_escape(k), json_escape(v)));
        }
        out.push_str("  }\n");
    }
    out.push_str("}\n");
    out
}

/// Maps Appearance Menu starter preset IDs to VICBBE / VI Body Studio's exact built-in preset
/// filename stems (`mods\body_studio\presets\<slug>.json`) so `assignments.json` NEVER receives
/// a non-existent slug that fails to load on the next game restart!
pub fn vicbbe_starter_slug(starter_id: &str) -> String {
    match starter_id {
        "fit_fantasy_v3" => String::from("fit_fantasy_body_v3_preset"),
        "athletic_male" => String::from("jason_shredded_athletic"),
        other => slugify_preset_name(other),
    }
}

/// Builds a next available numbered custom CBBE preset (`Lucia Preset 1`, `Jason Preset 1`, etc.)
/// that never collides with any existing slug on disk.
pub fn next_custom_cbbe_preset_name(is_male: bool, existing: &[CbbeDiskPreset]) -> (String, String) {
    let prefix = if is_male { "Jason Preset" } else { "Lucia Preset" };
    for n in 1..=999u32 {
        let candidate = format!("{prefix} {n}");
        let slug = slugify_preset_name(&candidate);
        if !existing.iter().any(|p| p.slug.eq_ignore_ascii_case(&slug)) {
            return (slug, candidate);
        }
    }
    let fallback = format!("{prefix} Custom");
    (slugify_preset_name(&fallback), fallback)
}

#[cfg(all(not(test), target_os = "windows", target_arch = "x86_64"))]
mod cbbe_disk {
    use super::*;
    use core::ffi::c_void;
    use viper_rt::win32;

    const INVALID_HANDLE_VALUE: *mut c_void = (-1isize) as *mut c_void;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const OPEN_EXISTING: u32 = 3;
    const CREATE_ALWAYS: u32 = 2;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;

    #[repr(C)]
    struct Win32FindDataW {
        file_attributes: u32,
        creation_time: [u32; 2],
        last_access_time: [u32; 2],
        last_write_time: [u32; 2],
        file_size_high: u32,
        file_size_low: u32,
        reserved0: u32,
        reserved1: u32,
        file_name: [u16; 260],
        alternate_file_name: [u16; 14],
    }

    struct K32Fs {
        get_module_file_name_w: unsafe extern "system" fn(*mut c_void, *mut u16, u32) -> u32,
        get_current_directory_w: unsafe extern "system" fn(u32, *mut u16) -> u32,
        get_env_w: unsafe extern "system" fn(*const u16, *mut u16, u32) -> u32,
        find_first_file_w: unsafe extern "system" fn(*const u16, *mut Win32FindDataW) -> *mut c_void,
        find_next_file_w: unsafe extern "system" fn(*mut c_void, *mut Win32FindDataW) -> i32,
        find_close: unsafe extern "system" fn(*mut c_void) -> i32,
        create_directory_w: unsafe extern "system" fn(*const u16, *mut c_void) -> i32,
        create_file_w: unsafe extern "system" fn(*const u16, u32, u32, *mut c_void, u32, u32, *mut c_void) -> *mut c_void,
        read_file: unsafe extern "system" fn(*mut c_void, *mut u8, u32, *mut u32, *mut c_void) -> i32,
        write_file: unsafe extern "system" fn(*mut c_void, *const u8, u32, *mut u32, *mut c_void) -> i32,
        close_handle: unsafe extern "system" fn(*mut c_void) -> i32,
        get_file_attributes_w: unsafe extern "system" fn(*const u16) -> u32,
        move_file_ex_w: Option<unsafe extern "system" fn(*const u16, *const u16, u32) -> i32>,
        delete_file_w: Option<unsafe extern "system" fn(*const u16) -> i32>,
    }

    unsafe fn resolve_fs() -> Option<K32Fs> {
        Some(K32Fs {
            get_module_file_name_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "GetModuleFileNameW")?),
            get_current_directory_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "GetCurrentDirectoryW")?),
            get_env_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "GetEnvironmentVariableW")?),
            find_first_file_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "FindFirstFileW")?),
            find_next_file_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "FindNextFileW")?),
            find_close: core::mem::transmute(win32::resolve_proc("kernel32.dll", "FindClose")?),
            create_directory_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "CreateDirectoryW")?),
            create_file_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "CreateFileW")?),
            read_file: core::mem::transmute(win32::resolve_proc("kernel32.dll", "ReadFile")?),
            write_file: core::mem::transmute(win32::resolve_proc("kernel32.dll", "WriteFile")?),
            close_handle: core::mem::transmute(win32::resolve_proc("kernel32.dll", "CloseHandle")?),
            get_file_attributes_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "GetFileAttributesW")?),
            move_file_ex_w: win32::resolve_proc("kernel32.dll", "MoveFileExW")
                .map(|p| core::mem::transmute(p)),
            delete_file_w: win32::resolve_proc("kernel32.dll", "DeleteFileW")
                .map(|p| core::mem::transmute(p)),
        })
    }

    fn wide_nul(s: &str) -> Vec<u16> {
        let mut out: Vec<u16> = s.encode_utf16().collect();
        out.push(0);
        out
    }

    fn from_wide(slice: &[u16]) -> String {
        let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let mut s = String::with_capacity(end);
        for c in core::char::decode_utf16(slice[..end].iter().copied()) {
            if let Ok(ch) = c {
                s.push(ch);
            }
        }
        s
    }

    fn env_str(fs: &K32Fs, name: &str) -> Option<String> {
        let wn = wide_nul(name);
        let mut buf = [0u16; 1024];
        let n = unsafe { (fs.get_env_w)(wn.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        let s = from_wide(&buf[..n]);
        let trimmed = s.trim();
        (!trimmed.is_empty()).then(|| String::from(trimmed))
    }

    fn parent_dir(path: &str) -> Option<&str> {
        let t = path.trim_end_matches(|c| c == '\\' || c == '/');
        let idx = t.rfind(|c| c == '\\' || c == '/')?;
        let p = &t[..idx];
        (!p.is_empty()).then_some(p)
    }

    fn dir_exists(fs: &K32Fs, path: &str) -> bool {
        let w = wide_nul(path);
        let attr = unsafe { (fs.get_file_attributes_w)(w.as_ptr()) };
        attr != u32::MAX && (attr & FILE_ATTRIBUTE_DIRECTORY) != 0
    }

    fn ensure_dir_chain(fs: &K32Fs, path: &str) {
        let clean = path.trim_end_matches(|c| c == '\\' || c == '/');
        if clean.is_empty() || dir_exists(fs, clean) {
            return;
        }
        if let Some(p) = parent_dir(clean) {
            if p.len() >= 3 {
                ensure_dir_chain(fs, p);
            }
        }
        let w = wide_nul(clean);
        unsafe {
            let _ = (fs.create_directory_w)(w.as_ptr(), core::ptr::null_mut());
        }
    }

    /// Resolves `mods\body_studio` using the exact same priority order as `VICBBE/crates/vi-body/src/state.rs`.
    fn resolve_body_studio_roots(fs: &K32Fs) -> Vec<String> {
        let mut roots: Vec<String> = Vec::new();
        let mut push_unique = |p: String| {
            let clean = p.trim_end_matches(|c| c == '\\' || c == '/');
            if !clean.is_empty() && !roots.iter().any(|e| e.eq_ignore_ascii_case(clean)) {
                roots.push(String::from(clean));
            }
        };
        if let Some(vr) = env_str(fs, "VI_BODY_STUDIO_DIR") {
            push_unique(vr);
        }
        if let Some(vr) = env_str(fs, "VI_BODY_ROOT") {
            push_unique(vr);
        }
        let mut buf = [0u16; 1024];
        let n = unsafe { (fs.get_module_file_name_w)(core::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n > 0 && n < buf.len() {
            let full = from_wide(&buf[..n]);
            if let Some(exe_dir) = parent_dir(&full) {
                let tail = exe_dir.rsplit(|c| c == '\\' || c == '/').next().unwrap_or("");
                let base = if tail.eq_ignore_ascii_case("bin") {
                    parent_dir(exe_dir).unwrap_or(exe_dir)
                } else {
                    exe_dir
                };
                push_unique(format!("{base}\\mods\\body_studio"));
                if base != exe_dir {
                    push_unique(format!("{exe_dir}\\mods\\body_studio"));
                }
            }
        }
        let cn = unsafe { (fs.get_current_directory_w)(buf.len() as u32, buf.as_mut_ptr()) } as usize;
        if cn > 0 && cn < buf.len() {
            let cwd = from_wide(&buf[..cn]);
            push_unique(format!("{}\\mods\\body_studio", cwd.trim_end_matches(|c| c == '\\' || c == '/')));
        }
        if let Some(la) = env_str(fs, "LOCALAPPDATA") {
            push_unique(format!("{}\\VIper\\mods\\body_studio", la.trim_end_matches(|c| c == '\\' || c == '/')));
        }
        roots
    }

    fn primary_root(fs: &K32Fs) -> Option<String> {
        let roots = resolve_body_studio_roots(fs);
        for r in &roots {
            if dir_exists(fs, &format!("{r}\\presets")) || dir_exists(fs, r) {
                return Some(r.clone());
            }
        }
        roots.into_iter().next()
    }

    fn read_small_utf8(fs: &K32Fs, path: &str) -> Option<String> {
        let w = wide_nul(path);
        let h = unsafe {
            (fs.create_file_w)(
                w.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                core::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                core::ptr::null_mut(),
            )
        };
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut out = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let mut got = 0u32;
            let ok = unsafe { (fs.read_file)(h, chunk.as_mut_ptr(), chunk.len() as u32, &mut got, core::ptr::null_mut()) };
            if ok == 0 || got == 0 {
                break;
            }
            if out.len() + got as usize > 256 * 1024 {
                break;
            }
            out.extend_from_slice(&chunk[..got as usize]);
        }
        unsafe { (fs.close_handle)(h) };
        String::from_utf8(out).ok()
    }

    fn write_utf8(fs: &K32Fs, path: &str, text: &str) -> bool {
        let w = wide_nul(path);
        let h = unsafe {
            (fs.create_file_w)(
                w.as_ptr(),
                GENERIC_WRITE,
                FILE_SHARE_READ,
                core::ptr::null_mut(),
                CREATE_ALWAYS,
                FILE_ATTRIBUTE_NORMAL,
                core::ptr::null_mut(),
            )
        };
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            return false;
        }
        let bytes = text.as_bytes();
        let mut written = 0u32;
        let ok = unsafe {
            (fs.write_file)(
                h,
                bytes.as_ptr(),
                bytes.len() as u32,
                &mut written,
                core::ptr::null_mut(),
            )
        };
        unsafe { (fs.close_handle)(h) };
        ok != 0 && written as usize == bytes.len()
    }

    fn file_exists(fs: &K32Fs, path: &str) -> bool {
        let w = wide_nul(path);
        let attr = unsafe { (fs.get_file_attributes_w)(w.as_ptr()) };
        attr != u32::MAX && (attr & FILE_ATTRIBUTE_DIRECTORY) == 0
    }

    fn write_utf8_atomic(fs: &K32Fs, path: &str, text: &str) -> bool {
        if let Some(move_ex) = fs.move_file_ex_w {
            let tmp = format!("{path}.tmp");
            if write_utf8(fs, &tmp, text) {
                let w_src = wide_nul(&tmp);
                let w_dst = wide_nul(path);
                if unsafe { move_ex(w_src.as_ptr(), w_dst.as_ptr(), MOVEFILE_REPLACE_EXISTING) } != 0 {
                    return true;
                }
            }
        }
        write_utf8(fs, path, text)
    }

    pub fn scan_presets() -> Vec<CbbeDiskPreset> {
        let Some(fs) = (unsafe { resolve_fs() }) else {
            return Vec::new();
        };
        let mut found: Vec<CbbeDiskPreset> = Vec::new();
        for root in resolve_body_studio_roots(&fs) {
            let pdir = format!("{root}\\presets");
            if !dir_exists(&fs, &pdir) {
                continue;
            }
            let pat = wide_nul(&format!("{pdir}\\*.json"));
            let mut data = core::mem::MaybeUninit::<Win32FindDataW>::zeroed();
            let h = unsafe { (fs.find_first_file_w)(pat.as_ptr(), data.as_mut_ptr()) };
            if h.is_null() || h == INVALID_HANDLE_VALUE {
                continue;
            }
            loop {
                let d = unsafe { &*data.as_ptr() };
                if (d.file_attributes & FILE_ATTRIBUTE_DIRECTORY) == 0 {
                    let fname = from_wide(&d.file_name);
                    if let Some(stem) = fname.strip_suffix(".json").or_else(|| fname.strip_suffix(".JSON")) {
                        // CRITICAL: preserve the EXACT on-disk file stem (`vi_body.dll` keys
                        // `BTreeMap<String, BodyPreset>` by exact `Path::file_stem()`, NOT slugified!).
                        let exact_stem = String::from(stem);
                        if !found.iter().any(|p| p.slug.eq_ignore_ascii_case(&exact_stem)) {
                            let full = format!("{pdir}\\{fname}");
                            if let Some(text) = read_small_utf8(&fs, &full) {
                                if let Some(parsed) = parse_cbbe_preset_json(&exact_stem, &text) {
                                    found.push(parsed);
                                }
                            }
                        }
                    }
                }
                if unsafe { (fs.find_next_file_w)(h, data.as_mut_ptr()) } == 0 {
                    break;
                }
            }
            unsafe { (fs.find_close)(h) };
        }
        // Sort custom user Wardrobe presets first, then built-in starters, alphabetically within each group.
        found.sort_by(|a, b| {
            b.is_custom
                .cmp(&a.is_custom)
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });
        found
    }

    pub fn save_preset_with_base(preset: &CbbeDiskPreset, base_json: Option<&str>) -> Option<String> {
        let fs = unsafe { resolve_fs() }?;
        let root = primary_root(&fs)?;
        let pdir = format!("{root}\\presets");
        ensure_dir_chain(&fs, &pdir);
        let slug = slugify_preset_name(&preset.slug);
        let path = format!("{pdir}\\{slug}.json");
        let text = merge_morphs_into_preset_json(base_json, preset);
        if write_utf8_atomic(&fs, &path, &text) {
            viper::log!("sliders: synced CBBE preset '{}' -> {}", preset.name, path);
            Some(path)
        } else {
            None
        }
    }

    pub fn read_preset_raw_json(slug: &str) -> Option<String> {
        if slug.trim().is_empty() {
            return None;
        }
        let fs = unsafe { resolve_fs() }?;
        let norm = slugify_preset_name(slug);
        for root in resolve_body_studio_roots(&fs) {
            let exact = format!("{root}\\presets\\{slug}.json");
            if let Some(text) = read_small_utf8(&fs, &exact) {
                return Some(text);
            }
            if !norm.eq_ignore_ascii_case(slug) {
                let slugged = format!("{root}\\presets\\{norm}.json");
                if let Some(text) = read_small_utf8(&fs, &slugged) {
                    return Some(text);
                }
            }
        }
        None
    }

    pub fn sync_assignment(char_key: &str, slug: &str) -> bool {
        let Some(fs) = (unsafe { resolve_fs() }) else {
            return false;
        };
        let Some(root) = primary_root(&fs) else {
            return false;
        };
        ensure_dir_chain(&fs, &root);
        // Never write a dangling non-existent slug into `vi_body.dll`'s `assignments.json`
        // (which would make `vi_body.dll` fall back to vanilla stock on the next game load!).
        if !slug.is_empty() {
            let exact = format!("{root}\\presets\\{slug}.json");
            let slugged = format!("{root}\\presets\\{}.json", slugify_preset_name(slug));
            if !file_exists(&fs, &exact) && !file_exists(&fs, &slugged) {
                viper::log!(
                    "sliders: skipped assignments.json sync for missing preset slug '{slug}' in {root}\\presets\\"
                );
                return false;
            }
        }
        let path = format!("{root}\\assignments.json");
        let existing = read_small_utf8(&fs, &path);
        let updated = update_assignments_json(existing.as_deref(), char_key, slug);
        write_utf8_atomic(&fs, &path, &updated)
    }

    static LIVE_PREVIEW_REV: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);

    pub fn read_assigned_slug(char_key: &str) -> Option<String> {
        let fs = unsafe { resolve_fs() }?;
        for root in resolve_body_studio_roots(&fs) {
            let path = format!("{root}\\assignments.json");
            if let Some(text) = read_small_utf8(&fs, &path) {
                if let Some(slug) = parse_assignments_slot(&text, char_key) {
                    return Some(slug);
                }
            }
        }
        None
    }

    /// Pure native `live_preview.json` live sync to `vi_body.dll`:
    /// Atomically writes `mods\body_studio\live_preview.json` with a lossless merged `BodyPreset`
    /// (`merge_morphs_into_preset_json`, preserving all VICBBE v1.4.x fields verbatim) — NEVER
    /// writes temporary files into `presets\` (zero OBody NPC auto-distribution leakage!) and NEVER
    /// mutates `assignments.json` until the user explicitly saves or switches presets.
    pub fn sync_live_to_vi_body(
        char_key: &str,
        preset: &CbbeDiskPreset,
        base_json: Option<&str>,
    ) -> ViBodyLiveSyncResult {
        let slug = String::from(live_preset_slug(char_key));
        let Some(fs) = (unsafe { resolve_fs() }) else {
            return ViBodyLiveSyncResult {
                preset_ok: true,
                assign_ok: true,
                preview_ok: false,
                slug,
                path: String::from("<no-k32-fs>"),
                bytes: 0,
            };
        };
        let Some(root) = primary_root(&fs) else {
            return ViBodyLiveSyncResult {
                preset_ok: true,
                assign_ok: true,
                preview_ok: false,
                slug,
                path: String::from("<no-body-studio-root>"),
                bytes: 0,
            };
        };
        ensure_dir_chain(&fs, &root);

        let rev = LIVE_PREVIEW_REV.fetch_add(1, Ordering::Relaxed);
        let preview_json = format_live_preview_json_with_base(char_key, rev, preset, base_json);
        let preview_path = format!("{root}\\live_preview.json");
        let preview_ok = write_utf8_atomic(&fs, &preview_path, &preview_json);

        ViBodyLiveSyncResult {
            preset_ok: true,
            assign_ok: true,
            preview_ok,
            slug,
            path: preview_path,
            bytes: preview_json.len(),
        }
    }

    /// One-time self-heal for leftover `beta.59` `presets\am_live_<char>.json` files so they never
    /// leak onto ambient street NPCs via `vi_body.dll`'s OBody World Auto-Distribution.
    /// If `assignments.json` was left pointing to `am_live_<char>`, restores `<char>_custom` when
    /// present on disk (or clears to stock) before deleting the stray `am_live_<char>.json`.
    pub fn cleanup_legacy_am_live_presets() {
        let Some(fs) = (unsafe { resolve_fs() }) else {
            return;
        };
        let keys = ["jason", "lucia", "mandy", "vicky"];
        for root in resolve_body_studio_roots(&fs) {
            let assign_path = format!("{root}\\assignments.json");
            let mut existing_assign = read_small_utf8(&fs, &assign_path);
            for &ck in &keys {
                let slug = live_preset_slug(ck);
                let live_path = format!("{root}\\presets\\{slug}.json");
                let assigned_to_live = existing_assign
                    .as_deref()
                    .and_then(|t| parse_assignments_slot(t, ck))
                    .is_some_and(|cur| cur.eq_ignore_ascii_case(slug));
                if assigned_to_live {
                    let custom_slug = format!("{ck}_custom");
                    let custom_path = format!("{root}\\presets\\{custom_slug}.json");
                    let restore_slug = if file_exists(&fs, &custom_path) {
                        custom_slug.as_str()
                    } else {
                        ""
                    };
                    let updated = update_assignments_json(existing_assign.as_deref(), ck, restore_slug);
                    if write_utf8_atomic(&fs, &assign_path, &updated) {
                        existing_assign = Some(updated);
                        viper::log!(
                            "sliders: migrated legacy am_live assignment for {ck} -> {:?} in {assign_path}",
                            restore_slug
                        );
                    }
                }
                if file_exists(&fs, &live_path) {
                    if let Some(del) = fs.delete_file_w {
                        let w = wide_nul(&live_path);
                        if unsafe { del(w.as_ptr()) } != 0 {
                            viper::log!("sliders: removed legacy {live_path} (prevents NPC auto-distribution leakage)");
                        }
                    }
                }
            }
        }
    }

    pub fn clear_live_preset(char_key: &str) -> bool {
        let Some(fs) = (unsafe { resolve_fs() }) else {
            return false;
        };
        let slug = live_preset_slug(char_key);
        let mut removed = false;
        for root in resolve_body_studio_roots(&fs) {
            let path = format!("{root}\\presets\\{slug}.json");
            if !file_exists(&fs, &path) {
                continue;
            }
            if let Some(del) = fs.delete_file_w {
                let w = wide_nul(&path);
                if unsafe { del(w.as_ptr()) } != 0 {
                    removed = true;
                }
            }
        }
        removed
    }

    pub fn clear_live_preview() -> bool {
        let Some(fs) = (unsafe { resolve_fs() }) else {
            return false;
        };
        let mut cleared = false;
        for root in resolve_body_studio_roots(&fs) {
            let path = format!("{root}\\live_preview.json");
            if !file_exists(&fs, &path) {
                continue;
            }
            if let Some(del) = fs.delete_file_w {
                let w = wide_nul(&path);
                if unsafe { del(w.as_ptr()) } != 0 {
                    cleared = true;
                    continue;
                }
            }
            // Fallback if DeleteFileW is unavailable or locked: write `active: false` so `vi_body.dll` ignores it.
            let rev = LIVE_PREVIEW_REV.fetch_add(1, Ordering::Relaxed);
            let inactive = format!(
                "{{\n  \"active\": false,\n  \"target\": \"lucia\",\n  \"revision\": {rev},\n  \"preset\": {{}}\n}}\n"
            );
            if write_utf8_atomic(&fs, &path, &inactive) {
                cleared = true;
            }
        }
        cleared
    }
}

#[cfg(not(all(not(test), target_os = "windows", target_arch = "x86_64")))]
mod cbbe_disk {
    use super::*;
    pub fn scan_presets() -> Vec<CbbeDiskPreset> {
        Vec::new()
    }
    pub fn save_preset_with_base(_preset: &CbbeDiskPreset, _base_json: Option<&str>) -> Option<String> {
        None
    }
    pub fn read_preset_raw_json(_slug: &str) -> Option<String> {
        None
    }
    pub fn sync_assignment(_char_key: &str, _slug: &str) -> bool {
        false
    }
    pub fn read_assigned_slug(_char_key: &str) -> Option<String> {
        None
    }
    pub fn sync_live_to_vi_body(
        char_key: &str,
        _preset: &CbbeDiskPreset,
        _base_json: Option<&str>,
    ) -> ViBodyLiveSyncResult {
        ViBodyLiveSyncResult {
            preset_ok: false,
            assign_ok: false,
            preview_ok: false,
            slug: String::from(live_preset_slug(char_key)),
            path: String::new(),
            bytes: 0,
        }
    }
    pub fn clear_live_preset(_char_key: &str) -> bool {
        false
    }
    pub fn clear_live_preview() -> bool {
        false
    }
    pub fn cleanup_legacy_am_live_presets() {}
}

#[derive(Clone, Debug)]
pub struct ViBodyLiveSyncResult {
    pub preset_ok: bool,
    pub assign_ok: bool,
    pub preview_ok: bool,
    pub slug: String,
    pub path: String,
    pub bytes: usize,
}

pub fn scan_cbbe_presets_from_disk() -> Vec<CbbeDiskPreset> {
    cbbe_disk::scan_presets()
}

pub fn save_cbbe_preset_to_disk(preset: &CbbeDiskPreset) -> Option<String> {
    cbbe_disk::save_preset_with_base(preset, None)
}

pub fn save_cbbe_preset_to_disk_with_base(preset: &CbbeDiskPreset, base_json: Option<&str>) -> Option<String> {
    cbbe_disk::save_preset_with_base(preset, base_json)
}

pub fn read_cbbe_preset_raw_json_from_disk(slug: &str) -> Option<String> {
    cbbe_disk::read_preset_raw_json(slug)
}

pub fn sync_cbbe_assignment_to_disk(char_key: &str, slug: &str) -> bool {
    cbbe_disk::sync_assignment(char_key, slug)
}

pub fn read_cbbe_assigned_slug_from_disk(char_key: &str) -> Option<String> {
    cbbe_disk::read_assigned_slug(char_key)
}

pub fn sync_cbbe_live_to_vi_body(
    char_key: &str,
    preset: &CbbeDiskPreset,
    base_json: Option<&str>,
) -> ViBodyLiveSyncResult {
    cbbe_disk::sync_live_to_vi_body(char_key, preset, base_json)
}

pub fn clear_cbbe_live_preset_on_disk(char_key: &str) -> bool {
    cbbe_disk::clear_live_preset(char_key)
}

pub fn clear_cbbe_live_preview_on_disk() -> bool {
    cbbe_disk::clear_live_preview()
}

pub fn cleanup_legacy_am_live_presets_on_disk() {
    cbbe_disk::cleanup_legacy_am_live_presets();
}

/// Persistent store for Body Sliders, CBBE compatibility, Native Wardrobe, Anchor Accessory,
/// Body & Genital Hair persistence, Head Scale, Breast Jiggle Physics, and Intimacy Scale Yield.
#[derive(Clone, Debug, PartialEq)]
pub struct SliderStore {
    pub leads: [CharacterSliders; 2],
    pub uncapped: bool,
    pub cbbe_compat: CbbeCompatMode,
    pub native_wardrobe: bool,
    pub keep_anchor_accessory: bool,
    pub persist_body_hair: bool,
    pub yield_scale_in_intimacy: bool,
    pub auto_align_intimacy: bool,
    pub auto_reset_align_on_exit: bool,
    pub align_contact_mode: crate::height::AlignContactMode,
    /// Manual alignment step in millimetres (one of `height::ALIGN_STEPS_MM`).
    pub align_step_mm: i32,
    /// Learned toe rest rotations `[slot][foot]` (see `height::toe_rest`).
    pub toe_rest: [[Option<[f32; 4]>; 2]; 2],
    pub toml_cbbe: Option<CbbeCompatMode>,
    pub toml_native_wardrobe: Option<bool>,
    pub toml_uncapped: Option<bool>,
    pub toml_keep_anchor: Option<bool>,
    pub toml_persist_body_hair: Option<bool>,
    pub toml_yield_scale_in_intimacy: Option<bool>,
    pub toml_auto_align_intimacy: Option<bool>,
    pub toml_auto_reset_align: Option<bool>,
    pub toml_align_contact_mode: Option<crate::height::AlignContactMode>,
    pub toml_height: [Option<f32>; 2],
    pub toml_head_scale: [Option<f32>; 2],
    pub toml_breast_jiggle: [Option<f32>; 2],
    /// Live-synced CBBE / VI Body Studio presets loaded from `mods\body_studio\presets\*.json`.
    pub cbbe_presets: Vec<CbbeDiskPreset>,
    /// Raw JSON of the currently hydrated `vi_body.dll` preset per lead slot so live slider edits
    /// preserve 100% of VICBBE v1.4.x fields (`normal_tier`, `bones`, `details`, `lips`, `grooming`).
    pub vi_body_base_json: [Option<String>; 2],
    pub loaded: bool,
}

impl Default for SliderStore {
    fn default() -> Self {
        Self {
            leads: [CharacterSliders::default(), CharacterSliders::default()],
            uncapped: false,
            cbbe_compat: CbbeCompatMode::Auto,
            native_wardrobe: true,
            keep_anchor_accessory: true,
            persist_body_hair: true,
            yield_scale_in_intimacy: true,
            auto_align_intimacy: true,
            auto_reset_align_on_exit: true,
            align_contact_mode: crate::height::AlignContactMode::Auto,
            align_step_mm: crate::height::DEFAULT_ALIGN_STEP_MM,
            toe_rest: [[None; 2]; 2],
            toml_cbbe: None,
            toml_native_wardrobe: None,
            toml_uncapped: None,
            toml_keep_anchor: None,
            toml_persist_body_hair: None,
            toml_yield_scale_in_intimacy: None,
            toml_auto_align_intimacy: None,
            toml_auto_reset_align: None,
            toml_align_contact_mode: None,
            toml_height: [None, None],
            toml_head_scale: [None, None],
            toml_breast_jiggle: [None, None],
            cbbe_presets: Vec::new(),
            vi_body_base_json: [None, None],
            loaded: false,
        }
    }
}

impl SliderStore {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        toml_cbbe: Option<CbbeCompatMode>,
        toml_native_wardrobe: Option<bool>,
        toml_uncapped: Option<bool>,
        toml_keep_anchor: Option<bool>,
        toml_persist_body_hair: Option<bool>,
        toml_yield_scale_in_intimacy: Option<bool>,
        toml_auto_align_intimacy: Option<bool>,
        toml_auto_reset_align: Option<bool>,
        toml_align_contact_mode: Option<crate::height::AlignContactMode>,
        toml_height: [Option<f32>; 2],
        toml_head_scale: [Option<f32>; 2],
        toml_breast_jiggle: [Option<f32>; 2],
    ) -> Self {
        let mut leads = [CharacterSliders::default(), CharacterSliders::default()];
        for slot in 0..2 {
            if let Some(h) = toml_height[slot] {
                leads[slot].set_height(h);
            }
            if let Some(hs) = toml_head_scale[slot] {
                leads[slot].set_head_scale(hs);
            }
            if let Some(bj) = toml_breast_jiggle[slot] {
                leads[slot].set_breast_jiggle(bj);
            }
        }
        let store = Self {
            leads,
            uncapped: toml_uncapped.unwrap_or(false),
            cbbe_compat: toml_cbbe.unwrap_or(CbbeCompatMode::Auto),
            native_wardrobe: toml_native_wardrobe.unwrap_or(true),
            keep_anchor_accessory: toml_keep_anchor.unwrap_or(true),
            persist_body_hair: toml_persist_body_hair.unwrap_or(true),
            yield_scale_in_intimacy: toml_yield_scale_in_intimacy.unwrap_or(true),
            auto_align_intimacy: toml_auto_align_intimacy.unwrap_or(true),
            auto_reset_align_on_exit: toml_auto_reset_align.unwrap_or(true),
            align_contact_mode: toml_align_contact_mode.unwrap_or(crate::height::AlignContactMode::Auto),
            align_step_mm: crate::height::DEFAULT_ALIGN_STEP_MM,
            toe_rest: [[None; 2]; 2],
            toml_cbbe,
            toml_native_wardrobe,
            toml_uncapped,
            toml_keep_anchor,
            toml_persist_body_hair,
            toml_yield_scale_in_intimacy,
            toml_auto_align_intimacy,
            toml_auto_reset_align,
            toml_align_contact_mode,
            toml_height: [
                toml_height[0].map(crate::height::clamp),
                toml_height[1].map(crate::height::clamp),
            ],
            toml_head_scale: [
                toml_head_scale[0].map(crate::height::clamp_head),
                toml_head_scale[1].map(crate::height::clamp_head),
            ],
            toml_breast_jiggle: [
                toml_breast_jiggle[0].map(crate::height::clamp_jiggle),
                toml_breast_jiggle[1].map(crate::height::clamp_jiggle),
            ],
            cbbe_presets: scan_cbbe_presets_from_disk(),
            vi_body_base_json: [None, None],
            loaded: false,
        };
        crate::height::set_yield_in_intimacy(store.yield_scale_in_intimacy);
        crate::bbc_host::set_external_yield_state(store.yield_scale_in_intimacy);
        crate::bbc_host::set_external_slot_scale(0, store.leads[0].height());
        crate::bbc_host::set_external_slot_scale(1, store.leads[1].height());
        crate::height::set_auto_align_config(store.auto_align_intimacy, store.align_contact_mode);
        store
    }

    /// Re-scans `mods\body_studio\presets\*.json` live from disk so any custom preset saved inside
    /// Safehouse Wardrobe `BODY STUDIO` immediately appears in Appearance Menu's preset list.
    pub fn refresh_cbbe_presets(&mut self) {
        self.cbbe_presets = scan_cbbe_presets_from_disk();
    }

    /// Hydrates `leads[slot]` from `vi_body.dll`'s currently assigned preset for `char_key`
    /// (`"jason"`, `"lucia"`, `"mandy"`, or `"vicky"`) in `mods\body_studio\assignments.json` so
    /// Appearance Menu's sliders start synced to the live Wardrobe CBBE shape instead of `0.00`.
    pub fn hydrate_slot_from_vi_body(&mut self, slot: usize, char_key: &str) -> bool {
        if slot >= 2 || !self.cbbe_yielding() {
            return false;
        }
        cleanup_legacy_am_live_presets_on_disk();
        self.refresh_cbbe_presets();
        let Some(assigned) = read_cbbe_assigned_slug_from_disk(char_key) else {
            return false;
        };
        let norm = slugify_preset_name(&assigned);
        let is_male = slot == 0;
        let Some(preset) = self
            .cbbe_presets
            .iter()
            .find(|p| {
                p.compatible_with_slot(is_male)
                    && (p.slug.eq_ignore_ascii_case(&assigned)
                        || p.slug.eq_ignore_ascii_case(&norm)
                        || p.name.eq_ignore_ascii_case(&assigned))
            })
            .cloned()
        else {
            return false;
        };
        if preset.uncapped {
            self.uncapped = true;
        }
        self.vi_body_base_json[slot] = read_cbbe_preset_raw_json_from_disk(&preset.slug)
            .or_else(|| read_cbbe_preset_raw_json_from_disk(&assigned));
        self.leads[slot].apply_disk_preset(&preset);
        self.sync_atomics();
        viper::log!(
            "sliders: hydrated slot={slot} ({char_key}) from vi_body assignment '{}' ({} channels, base_json={})",
            preset.name,
            preset.values.len(),
            self.vi_body_base_json[slot].is_some()
        );
        true
    }

    /// Builds a `CbbeDiskPreset` snapshot of `leads[slot]` ready for live `vi_body.dll` sync.
    pub fn live_preview_preset(&self, slot: usize) -> CbbeDiskPreset {
        let char_key = if slot == 0 { "jason" } else { "lucia" };
        self.live_preview_preset_for_char(slot, char_key)
    }

    /// Builds a `CbbeDiskPreset` snapshot of `leads[slot]` targeting exact `char_key`
    /// (`"jason"`, `"lucia"`, `"mandy"`, or `"vicky"`).
    pub fn live_preview_preset_for_char(&self, slot: usize, char_key: &str) -> CbbeDiskPreset {
        let is_male = slot == 0 || char_key == "jason";
        let lead = &self.leads[slot.min(1)];
        let name = String::from(live_preset_display_name(char_key));
        CbbeDiskPreset {
            slug: String::from(live_preset_slug(char_key)),
            name,
            author: String::from("Appearance Menu (Live)"),
            description: String::from("Live slider preset synced from Appearance Menu to vi_body.dll."),
            gender: if is_male { PresetGender::Male } else { PresetGender::Female },
            uncapped: self.uncapped,
            normal_tier: String::from("auto"),
            values: lead.values.clone(),
            is_custom: true,
        }
    }

    /// True if Appearance Menu should yield body morphs & CBBE base meshes to an external mod.
    pub fn cbbe_yielding(&self) -> bool {
        match self.cbbe_compat {
            CbbeCompatMode::On => true,
            CbbeCompatMode::Off => false,
            CbbeCompatMode::Auto => external_body_mod_detected(),
        }
    }

    /// Parses `body_sliders.txt`, reconciling any launcher TOML changes cleanly.
    /// Returns `true` if the file should be rewritten.
    pub fn load_text(&mut self, text: &str) -> bool {
        let mut stored_cbbe: Option<CbbeCompatMode> = None;
        let mut seen_toml_cbbe: Option<Option<CbbeCompatMode>> = None;
        let mut stored_nw: Option<bool> = None;
        let mut seen_toml_nw: Option<Option<bool>> = None;
        let mut stored_uncapped: Option<bool> = None;
        let mut seen_toml_uncapped: Option<Option<bool>> = None;
        let mut stored_anchor: Option<bool> = None;
        let mut seen_toml_anchor: Option<Option<bool>> = None;
        let mut stored_bh: Option<bool> = None;
        let mut seen_toml_bh: Option<Option<bool>> = None;
        let mut stored_yield_intimacy: Option<bool> = None;
        let mut seen_toml_yield_intimacy: Option<Option<bool>> = None;
        let mut stored_auto_align: Option<bool> = None;
        let mut seen_toml_auto_align: Option<Option<bool>> = None;
        let mut stored_auto_reset_align: Option<bool> = None;
        let mut seen_toml_auto_reset_align: Option<Option<bool>> = None;
        let mut stored_align_mode: Option<crate::height::AlignContactMode> = None;
        let mut seen_toml_align_mode: Option<Option<crate::height::AlignContactMode>> = None;
        let mut stored_height: [Option<f32>; 2] = [None, None];
        let mut seen_toml_height: [Option<Option<f32>>; 2] = [None, None];
        let mut stored_head: [Option<f32>; 2] = [None, None];
        let mut seen_toml_head: [Option<Option<f32>>; 2] = [None, None];
        let mut stored_jiggle: [Option<f32>; 2] = [None, None];
        let mut seen_toml_jiggle: [Option<Option<f32>>; 2] = [None, None];
        let mut section: Option<usize> = None;
        self.leads = [CharacterSliders::default(), CharacterSliders::default()];

        for raw in text.trim_start_matches('\u{FEFF}').lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line == "[jason]" {
                section = Some(0);
                continue;
            }
            if line == "[lucia]" {
                section = Some(1);
                continue;
            }
            if line == "[options]" {
                section = None;
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match section {
                None => match k {
                    "cbbe_compat" => stored_cbbe = CbbeCompatMode::parse_key(v),
                    "toml_cbbe" => {
                        seen_toml_cbbe = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            CbbeCompatMode::parse_key(v)
                        });
                    }
                    "native_wardrobe" => stored_nw = parse_bool(v),
                    "toml_native_wardrobe" => {
                        seen_toml_nw = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            parse_bool(v)
                        });
                    }
                    "uncapped" => stored_uncapped = parse_bool(v),
                    "toml_uncapped" => {
                        seen_toml_uncapped = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            parse_bool(v)
                        });
                    }
                    "keep_anchor_accessory" => stored_anchor = parse_bool(v),
                    "toml_keep_anchor" => {
                        seen_toml_anchor = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            parse_bool(v)
                        });
                    }
                    "persist_body_hair" => stored_bh = parse_bool(v),
                    "toml_persist_body_hair" => {
                        seen_toml_bh = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            parse_bool(v)
                        });
                    }
                    "yield_scale_in_intimacy" => stored_yield_intimacy = parse_bool(v),
                    "toml_yield_scale_in_intimacy" => {
                        seen_toml_yield_intimacy = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            parse_bool(v)
                        });
                    }
                    "auto_align_intimacy" => stored_auto_align = parse_bool(v),
                    "toml_auto_align_intimacy" => {
                        seen_toml_auto_align = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            parse_bool(v)
                        });
                    }
                    "auto_reset_align_on_exit" => stored_auto_reset_align = parse_bool(v),
                    k if k.starts_with("toe_rest_") => {
                        let mut parts = k["toe_rest_".len()..].split('_');
                        let (Some(sl), Some(ft)) = (
                            parts.next().and_then(|x| x.parse::<usize>().ok()),
                            parts.next().and_then(|x| x.parse::<usize>().ok()),
                        ) else {
                            continue;
                        };
                        let q: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse::<f32>().ok()).collect();
                        if sl < 2 && ft < 2 && q.len() == 4 {
                            self.toe_rest[sl][ft] = Some([q[0], q[1], q[2], q[3]]);
                        }
                    }
                    "toml_auto_reset_align" => {
                        seen_toml_auto_reset_align = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            parse_bool(v)
                        });
                    }
                    "align_contact_mode" => stored_align_mode = crate::height::AlignContactMode::parse_key(v),
                    "align_step_mm" => {
                        if let Ok(n) = v.trim().parse::<i32>() {
                            self.align_step_mm = crate::height::normalize_align_step(n);
                        }
                    }
                    "toml_align_contact_mode" => {
                        seen_toml_align_mode = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            crate::height::AlignContactMode::parse_key(v)
                        });
                    }
                    "toml_height_jason" => {
                        seen_toml_height[0] = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            crate::height::parse_value(v)
                        });
                    }
                    "toml_height_lucia" => {
                        seen_toml_height[1] = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            crate::height::parse_value(v)
                        });
                    }
                    "toml_head_jason" => {
                        seen_toml_head[0] = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            crate::height::parse_head_value(v)
                        });
                    }
                    "toml_head_lucia" => {
                        seen_toml_head[1] = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            crate::height::parse_head_value(v)
                        });
                    }
                    "toml_jiggle_jason" => {
                        seen_toml_jiggle[0] = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            crate::height::parse_jiggle_value(v)
                        });
                    }
                    "toml_jiggle_lucia" => {
                        seen_toml_jiggle[1] = Some(if v.eq_ignore_ascii_case("none") {
                            None
                        } else {
                            crate::height::parse_jiggle_value(v)
                        });
                    }
                    _ => {}
                },
                Some(slot) => {
                    if k == "preset" {
                        self.leads[slot].active_preset = v.to_string();
                    } else if k == "height" {
                        if let Some(h) = crate::height::parse_value(v) {
                            stored_height[slot] = Some(h);
                        }
                    } else if k == "head_scale" {
                        if let Some(hs) = crate::height::parse_head_value(v) {
                            stored_head[slot] = Some(hs);
                        }
                    } else if k == "breast_jiggle" {
                        if let Some(bj) = crate::height::parse_jiggle_value(v) {
                            stored_jiggle[slot] = Some(bj);
                        }
                    } else if k == "jiggle_mirror_all" {
                        if let Some(b) = parse_bool(v) {
                            self.leads[slot].jiggle_mirror_all = b;
                        }
                    } else if let Some(zone) = crate::height::JiggleZone::ALL
                        .iter()
                        .copied()
                        .find(|z| z.key() == k)
                    {
                        if let Some(val) = crate::height::parse_jiggle_value(v) {
                            self.leads[slot].jiggle_zones[zone.index()] = val;
                            if zone == crate::height::JiggleZone::Breasts {
                                stored_jiggle[slot] = Some(val);
                            }
                        }
                    } else if let Some((fi, mapped)) = v
                        .parse::<f32>()
                        .ok()
                        .and_then(|val| crate::face_sculpt::parse_persisted_key(k, val))
                    {
                        self.leads[slot].face.set(fi, mapped);
                    } else if channel_index(k).is_some() {
                        if let Ok(val) = v.parse::<f32>() {
                            if val.is_finite() {
                                self.leads[slot].set(k, val.clamp(-3.0, 3.0));
                            }
                        }
                    }
                }
            }
        }

        let mut rewrite = false;
        if let Some(prev) = seen_toml_cbbe {
            if prev != self.toml_cbbe {
                self.cbbe_compat = self.toml_cbbe.unwrap_or(CbbeCompatMode::Auto);
                rewrite = true;
            } else if let Some(s) = stored_cbbe {
                self.cbbe_compat = s;
            }
        } else if let Some(s) = stored_cbbe {
            self.cbbe_compat = s;
        }

        if let Some(prev) = seen_toml_nw {
            if prev != self.toml_native_wardrobe {
                self.native_wardrobe = self.toml_native_wardrobe.unwrap_or(true);
                rewrite = true;
            } else if let Some(s) = stored_nw {
                self.native_wardrobe = s;
            }
        } else if let Some(s) = stored_nw {
            self.native_wardrobe = s;
        }

        if let Some(prev) = seen_toml_uncapped {
            if prev != self.toml_uncapped {
                self.uncapped = self.toml_uncapped.unwrap_or(false);
                rewrite = true;
            } else if let Some(s) = stored_uncapped {
                self.uncapped = s;
            }
        } else if let Some(s) = stored_uncapped {
            self.uncapped = s;
        }

        if let Some(prev) = seen_toml_anchor {
            if prev != self.toml_keep_anchor {
                self.keep_anchor_accessory = self.toml_keep_anchor.unwrap_or(true);
                rewrite = true;
            } else if let Some(s) = stored_anchor {
                self.keep_anchor_accessory = s;
            }
        } else if let Some(s) = stored_anchor {
            self.keep_anchor_accessory = s;
        }

        if let Some(prev) = seen_toml_bh {
            if prev != self.toml_persist_body_hair {
                self.persist_body_hair = self.toml_persist_body_hair.unwrap_or(true);
                rewrite = true;
            } else if let Some(s) = stored_bh {
                self.persist_body_hair = s;
            }
        } else if let Some(s) = stored_bh {
            self.persist_body_hair = s;
        }

        if let Some(prev) = seen_toml_yield_intimacy {
            if prev != self.toml_yield_scale_in_intimacy {
                self.yield_scale_in_intimacy = self.toml_yield_scale_in_intimacy.unwrap_or(true);
                rewrite = true;
            } else if let Some(s) = stored_yield_intimacy {
                self.yield_scale_in_intimacy = s;
            }
        } else if let Some(s) = stored_yield_intimacy {
            self.yield_scale_in_intimacy = s;
        }

        if let Some(prev) = seen_toml_auto_align {
            if prev != self.toml_auto_align_intimacy {
                self.auto_align_intimacy = self.toml_auto_align_intimacy.unwrap_or(true);
                rewrite = true;
            } else if let Some(s) = stored_auto_align {
                self.auto_align_intimacy = s;
            }
        } else if let Some(s) = stored_auto_align {
            self.auto_align_intimacy = s;
        }

        if let Some(prev) = seen_toml_auto_reset_align {
            if prev != self.toml_auto_reset_align {
                self.auto_reset_align_on_exit = self.toml_auto_reset_align.unwrap_or(true);
                rewrite = true;
            } else if let Some(s) = stored_auto_reset_align {
                self.auto_reset_align_on_exit = s;
            }
        } else if let Some(s) = stored_auto_reset_align {
            self.auto_reset_align_on_exit = s;
        }

        if let Some(prev) = seen_toml_align_mode {
            if prev != self.toml_align_contact_mode {
                self.align_contact_mode = self
                    .toml_align_contact_mode
                    .unwrap_or(crate::height::AlignContactMode::Auto);
                rewrite = true;
            } else if let Some(s) = stored_align_mode {
                self.align_contact_mode = s;
            }
        } else if let Some(s) = stored_align_mode {
            self.align_contact_mode = s;
        }

        for slot in 0..2 {
            let cur_toml = self.toml_height[slot];
            let prev_changed = match seen_toml_height[slot] {
                Some(prev) => {
                    let prev_x = prev.map(crate::height::to_x100);
                    let cur_x = cur_toml.map(crate::height::to_x100);
                    prev_x != cur_x
                }
                None => cur_toml.is_some(),
            };
            if prev_changed {
                self.leads[slot].set_height(cur_toml.unwrap_or(crate::height::VANILLA_SCALE));
                rewrite = true;
            } else if let Some(h) = stored_height[slot] {
                self.leads[slot].set_height(h);
            } else {
                self.leads[slot].reset_height();
            }

            let cur_head_toml = self.toml_head_scale[slot];
            let head_changed = match seen_toml_head[slot] {
                Some(prev) => {
                    let prev_x = prev.map(crate::height::head_to_x100);
                    let cur_x = cur_head_toml.map(crate::height::head_to_x100);
                    prev_x != cur_x
                }
                None => cur_head_toml.is_some(),
            };
            if head_changed {
                self.leads[slot].set_head_scale(cur_head_toml.unwrap_or(crate::height::VANILLA_SCALE));
                rewrite = true;
            } else if let Some(hs) = stored_head[slot] {
                self.leads[slot].set_head_scale(hs);
            } else {
                self.leads[slot].reset_head_scale();
            }

            let cur_jig_toml = self.toml_breast_jiggle[slot];
            let jig_changed = match seen_toml_jiggle[slot] {
                Some(prev) => {
                    let prev_x = prev.map(crate::height::jiggle_to_x100);
                    let cur_x = cur_jig_toml.map(crate::height::jiggle_to_x100);
                    prev_x != cur_x
                }
                None => cur_jig_toml.is_some(),
            };
            if jig_changed {
                self.leads[slot].set_breast_jiggle(cur_jig_toml.unwrap_or(crate::height::VANILLA_SCALE));
                rewrite = true;
            } else if let Some(bj) = stored_jiggle[slot] {
                self.leads[slot].set_breast_jiggle(bj);
            } else if self.leads[slot].jiggle_mirror_all {
                self.leads[slot].reset_breast_jiggle();
            } else {
                self.leads[slot].breast_jiggle = crate::height::VANILLA_SCALE;
                self.leads[slot].jiggle_zones[0] = crate::height::VANILLA_SCALE;
            }
        }

        self.sync_atomics();
        rewrite
    }

    pub fn format_text(&self) -> String {
        let mut out = String::new();
        out.push_str("[options]\n");
        out.push_str(&format!("cbbe_compat={}\n", self.cbbe_compat.as_key()));
        out.push_str(&format!(
            "toml_cbbe={}\n",
            self.toml_cbbe.map_or("none", CbbeCompatMode::as_key)
        ));
        out.push_str(&format!("native_wardrobe={}\n", self.native_wardrobe));
        out.push_str(&format!(
            "toml_native_wardrobe={}\n",
            match self.toml_native_wardrobe {
                Some(true) => "true",
                Some(false) => "false",
                None => "none",
            }
        ));
        out.push_str(&format!("uncapped={}\n", self.uncapped));
        out.push_str(&format!(
            "toml_uncapped={}\n",
            match self.toml_uncapped {
                Some(true) => "true",
                Some(false) => "false",
                None => "none",
            }
        ));
        out.push_str(&format!("keep_anchor_accessory={}\n", self.keep_anchor_accessory));
        out.push_str(&format!(
            "toml_keep_anchor={}\n",
            match self.toml_keep_anchor {
                Some(true) => "true",
                Some(false) => "false",
                None => "none",
            }
        ));
        out.push_str(&format!("persist_body_hair={}\n", self.persist_body_hair));
        out.push_str(&format!(
            "toml_persist_body_hair={}\n",
            match self.toml_persist_body_hair {
                Some(true) => "true",
                Some(false) => "false",
                None => "none",
            }
        ));
        out.push_str(&format!("yield_scale_in_intimacy={}\n", self.yield_scale_in_intimacy));
        out.push_str(&format!(
            "toml_yield_scale_in_intimacy={}\n",
            match self.toml_yield_scale_in_intimacy {
                Some(true) => "true",
                Some(false) => "false",
                None => "none",
            }
        ));
        out.push_str(&format!("auto_align_intimacy={}\n", self.auto_align_intimacy));
        out.push_str(&format!(
            "toml_auto_align_intimacy={}\n",
            match self.toml_auto_align_intimacy {
                Some(true) => "true",
                Some(false) => "false",
                None => "none",
            }
        ));
        out.push_str(&format!("auto_reset_align_on_exit={}\n", self.auto_reset_align_on_exit));
        for sl in 0..2 {
            for ft in 0..2 {
                if let Some(q) = self.toe_rest[sl][ft] {
                    out.push_str(&format!("toe_rest_{sl}_{ft}={},{},{},{}\n", q[0], q[1], q[2], q[3]));
                }
            }
        }
        out.push_str(&format!(
            "toml_auto_reset_align={}\n",
            match self.toml_auto_reset_align {
                Some(true) => "true",
                Some(false) => "false",
                None => "none",
            }
        ));
        out.push_str(&format!("align_contact_mode={}\n", self.align_contact_mode.as_key()));
        out.push_str(&format!("align_step_mm={}\n", self.align_step_mm));
        out.push_str(&format!(
            "toml_align_contact_mode={}\n",
            self.toml_align_contact_mode
                .map_or("none", crate::height::AlignContactMode::as_key)
        ));
        for (slot, key) in [(0usize, "toml_height_jason"), (1usize, "toml_height_lucia")] {
            match self.toml_height[slot] {
                Some(h) => out.push_str(&format!("{key}={:.2}\n", crate::height::clamp(h))),
                None => out.push_str(&format!("{key}=none\n")),
            }
        }
        for (slot, key) in [(0usize, "toml_head_jason"), (1usize, "toml_head_lucia")] {
            match self.toml_head_scale[slot] {
                Some(hs) => out.push_str(&format!("{key}={:.2}\n", crate::height::clamp_head(hs))),
                None => out.push_str(&format!("{key}=none\n")),
            }
        }
        for (slot, key) in [(0usize, "toml_jiggle_jason"), (1usize, "toml_jiggle_lucia")] {
            match self.toml_breast_jiggle[slot] {
                Some(bj) => out.push_str(&format!("{key}={:.2}\n", crate::height::clamp_jiggle(bj))),
                None => out.push_str(&format!("{key}=none\n")),
            }
        }
        for (slot, header) in [(0usize, "[jason]"), (1usize, "[lucia]")] {
            out.push('\n');
            out.push_str(header);
            out.push('\n');
            let lead = &self.leads[slot];
            if !lead.active_preset.is_empty() {
                out.push_str(&format!("preset={}\n", lead.active_preset));
            }
            if lead.has_custom_height() {
                out.push_str(&format!("height={:.2}\n", lead.height()));
            }
            if lead.has_custom_head_scale() {
                out.push_str(&format!("head_scale={:.2}\n", lead.head_scale()));
            }
            if !crate::height::is_vanilla_jiggle(lead.breast_jiggle()) {
                out.push_str(&format!("breast_jiggle={:.2}\n", lead.breast_jiggle()));
            }
            if !lead.jiggle_mirror_all {
                out.push_str("jiggle_mirror_all=false\n");
                for zone in &crate::height::JiggleZone::ALL[1..] {
                    let zv = crate::height::clamp_jiggle(lead.jiggle_zones[zone.index()]);
                    if !crate::height::is_vanilla_jiggle(zv) {
                        out.push_str(&format!("{}={:.2}\n", zone.key(), zv));
                    }
                }
            }
            for (i, ch) in crate::face_sculpt::CHANNELS.iter().enumerate() {
                let fv = lead.face.get(i);
                if fv.abs() >= 1e-5 {
                    out.push_str(&format!("face_sculpt_{}={fv:.4}\n", ch.id));
                }
            }
            for (k, v) in &lead.values {
                if v.is_finite() && v.abs() >= 0.001 {
                    out.push_str(&format!("{k}={v:.2}\n"));
                }
            }
        }
        out
    }

    /// Publishes lock-free atomic slider snapshots for `hook_apply_bodyshape`, `height`, and `face_sculpt`.
    pub fn sync_atomics(&self) {
        SLIDERS_YIELDING.store(self.cbbe_yielding(), Ordering::Release);
        SLIDERS_UNCAPPED.store(self.uncapped, Ordering::Release);
        crate::height::set_yield_in_intimacy(self.yield_scale_in_intimacy);
        crate::bbc_host::set_external_yield_state(self.yield_scale_in_intimacy);
        crate::height::set_auto_align_config(self.auto_align_intimacy, self.align_contact_mode);
        for sl in 0..2 {
            crate::bbc_host::set_external_slot_scale(sl, self.leads[sl].height());
            for ft in 0..2 {
                if self.toe_rest[sl][ft].is_some() {
                    crate::height::set_toe_rest(sl, ft, self.toe_rest[sl][ft]);
                }
            }
        }
        for slot in 0..2 {
            let lead = &self.leads[slot];
            crate::face_sculpt::publish_slot(slot, &lead.face);
            crate::height::set_slot_jiggle_zones(slot, lead.effective_jiggle_zones());
            let active = !lead.is_empty();
            for (i, ch) in CHANNELS.iter().enumerate() {
                let v = lead.get(ch.id);
                SLOT_VALUES[slot][i].store(v.to_bits(), Ordering::Relaxed);
            }
            SLOT_ACTIVE[slot].store(active, Ordering::Release);
        }
    }
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

// --- Lock-free atomic state shared with `hook_apply_bodyshape` ---

static EXTERNAL_BODY_MOD: AtomicBool = AtomicBool::new(false);
static BODYSHAPE_HOOK_INSTALLED: AtomicBool = AtomicBool::new(false);
static SLIDERS_YIELDING: AtomicBool = AtomicBool::new(false);
static SLIDERS_UNCAPPED: AtomicBool = AtomicBool::new(false);
static SLOT_ACTIVE: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static SLOT_VALUES: [[AtomicU32; NUM_CHANNELS]; 2] =
    [const { [const { AtomicU32::new(0) }; NUM_CHANNELS] }; 2];
static ORIG_APPLY_BODYSHAPE: AtomicUsize = AtomicUsize::new(0);
static HOOK_APPLIES: AtomicU32 = AtomicU32::new(0);

/// Returns `true` if an external CBBE / `vi_body` / VISF body hook was detected in the game image.
pub fn external_body_mod_detected() -> bool {
    EXTERNAL_BODY_MOD.load(Ordering::Acquire)
}

/// Returns `true` if Appearance Menu installed its own `RVA_APPLY_BODYSHAPE` post-hook.
#[allow(dead_code)]
pub fn hook_installed() -> bool {
    BODYSHAPE_HOOK_INSTALLED.load(Ordering::Acquire)
}

/// Number of outfit rebuilds where our `RVA_APPLY_BODYSHAPE` hook re-applied live sliders.
#[allow(dead_code)]
pub fn hook_apply_count() -> u32 {
    HOOK_APPLIES.load(Ordering::Relaxed)
}

/// Test-only helper to simulate detection of an external body mod (`vi_body.dll` / CBBE).
#[cfg(test)]
pub fn set_external_body_mod_for_test(detected: bool) {
    EXTERNAL_BODY_MOD.store(detected, Ordering::Release);
}

// --- Verified GTA VI 1.0.2.1 RVAs & Prologues ---

#[cfg(all(not(test), target_os = "windows", target_arch = "x86_64"))]
mod runtime {
    use super::*;
    use core::ffi::c_void;
    use viper_rt::hooks;

    const RVA_APPLY_BODYSHAPE: u32 = 0x0118_2D30;
    const PROLOGUE_APPLY_BODYSHAPE: &[u8] = &[
        0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x83, 0xB9, 0x60, 0x01, 0x00, 0x00,
        0x00,
    ];
    const RVA_CR_SKELETON_POSE_UPDATE: u32 = 0x04DA_5740;
    const PROLOGUE_SKELETON_POSE: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
    const RVA_LOOKUP_FLEX31266: u32 = 0x03E4_95E0;
    const PROLOGUE_FLEX31266: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28];

    const RVA_GET_ENT_TBL: usize = 0x04D9_FA40;
    const RVA_EXPR_COMP_IDX: usize = 0x0ABC_3B18;
    const RVA_RIG_PARENT_IDX: usize = 0x099A_9FE8;
    const RVA_RIG_COMP_IDX: usize = 0x0A95_DF30;
    const RVA_SET_EXPR_FLOAT: usize = 0x04F8_2240;
    const RVA_SET_RIG_FLOAT: usize = 0x04F9_5310;

    const ENT_HANDLE_OFF: usize = 0x9C;
    const NS_BODY_EXPR: u64 = 0x8332_88FB;
    const JASON_MODEL: u64 = 0xFBF1_DAE4_1545_B75D;
    const LUCIA_MODEL: u64 = 0x6B13_B6B4_3F95_9856;

    #[inline]
    fn valid_ptr(p: usize) -> bool {
        (0x1_0000..=0x7FFF_FFFF_FFFF).contains(&p)
    }

    #[inline]
    fn rd<T: Copy>(addr: usize) -> Option<T> {
        if !valid_ptr(addr) {
            return None;
        }
        // SAFETY: `addr` is a canonical user-mode pointer inside a live GTA VI 1.0.2.1 struct.
        Some(unsafe { viper_rt::engine::rd::<T>(addr) })
    }

    fn lookup_ent_component(ent_tbl: usize, comp_idx_byte: u8) -> Option<usize> {
        let base_off = 0x18 + (comp_idx_byte as usize) * 6;
        for k in 0..6 {
            let slot = rd::<u8>(ent_tbl + base_off + k)?;
            if slot != 0x1E {
                return rd::<usize>(ent_tbl + 0xA0 + (slot as usize) * 8).filter(|&p| valid_ptr(p));
            }
        }
        None
    }

    /// Reads the ped's model key (`[ped + 0x20] -> +0x60`) and maps Jason -> 0, Lucia -> 1.
    fn lead_slot_of_ped(ped: usize) -> Option<usize> {
        let arch = rd::<usize>(ped + 0x20).filter(|&p| valid_ptr(p))?;
        let key = rd::<u64>(arch + 0x60)?;
        match key {
            JASON_MODEL => Some(0),
            LUCIA_MODEL => Some(1),
            _ => None,
        }
    }

    /// Applies an array of 36 continuous channel floats directly to a live ped pointer.
    /// Returns `(expr_ok, rig_ok)`.
    pub fn apply_values_to_ped(
        ped_addr: usize,
        is_male: bool,
        uncapped: bool,
        values: &[f32; NUM_CHANNELS],
    ) -> (bool, bool) {
        let base = hooks::game_base();
        if base == 0 || !valid_ptr(ped_addr) {
            return (false, false);
        }
        let Some(ped_handle) = rd::<u32>(ped_addr + ENT_HANDLE_OFF) else {
            return (false, false);
        };
        // SAFETY: verified GTA VI 1.0.2.1 `RVA_GET_ENT_TBL` read-only handle->component table lookup.
        let get_ent_tbl: unsafe extern "system" fn(u32) -> usize =
            unsafe { core::mem::transmute(base + RVA_GET_ENT_TBL) };
        let ent_tbl = unsafe { get_ent_tbl(ped_handle) };
        if !valid_ptr(ent_tbl) {
            return (false, false);
        }

        let mut expr_ok = false;
        let mut rig_ok = false;

        // 1. Expression store (`expr_comp + 0xA8`).
        if let Some(idx) = rd::<u8>(base + RVA_EXPR_COMP_IDX) {
            if let Some(expr_comp) = lookup_ent_component(ent_tbl, idx) {
                let set_expr: unsafe extern "system" fn(usize, u64, f32, u32) =
                    unsafe { core::mem::transmute(base + RVA_SET_EXPR_FLOAT) };
                let store = expr_comp + 0xA8;
                for (i, ch) in CHANNELS.iter().enumerate() {
                    if (is_male && !ch.male) || (!is_male && !ch.female) {
                        continue;
                    }
                    let (lo, hi) = ch.range(uncapped);
                    let val = values[i].clamp(lo, hi);
                    let key64 = (NS_BODY_EXPR << 32) | u64::from(ch.expr_hash);
                    // SAFETY: verified `RVA_SET_EXPR_FLOAT(store, key64, val, 2)` on live ped.
                    unsafe { set_expr(store, key64, val, 2) };
                }
                expr_ok = true;
            }
        }

        // 2. Rig float inputs (`RVA_SET_RIG_FLOAT`).
        if let (Some(p_idx), Some(r_idx)) = (
            rd::<u8>(base + RVA_RIG_PARENT_IDX),
            rd::<u8>(base + RVA_RIG_COMP_IDX),
        ) {
            if let Some(parent_comp) = lookup_ent_component(ent_tbl, p_idx) {
                if let Some(rig_holder) =
                    rd::<usize>(parent_comp + 0x18).filter(|&p| valid_ptr(p))
                {
                    if let Some(u) = rd::<u8>(rig_holder + 0xC0 + r_idx as usize)
                        .filter(|&u| u != 0xFF)
                    {
                        if let Some(rig_comp) = rd::<usize>(rig_holder + 0x10 + (u as usize) * 8)
                            .filter(|&p| valid_ptr(p))
                        {
                            let set_rig: unsafe extern "system" fn(usize, u32, f32) =
                                unsafe { core::mem::transmute(base + RVA_SET_RIG_FLOAT) };
                            for (i, ch) in CHANNELS.iter().enumerate() {
                                if (is_male && !ch.male) || (!is_male && !ch.female) {
                                    continue;
                                }
                                let (lo, hi) = ch.range(uncapped);
                                let val = values[i].clamp(lo, hi);
                                if val >= 0.0 {
                                    unsafe { set_rig(rig_comp, ch.pos_rig_hash, val) };
                                    if let Some(neg) = ch.neg_rig_hash {
                                        unsafe { set_rig(rig_comp, neg, 0.0) };
                                    }
                                } else {
                                    unsafe { set_rig(rig_comp, ch.pos_rig_hash, 0.0) };
                                    if let Some(neg) = ch.neg_rig_hash {
                                        unsafe { set_rig(rig_comp, neg, -val) };
                                    }
                                }
                            }
                            rig_ok = true;
                        }
                    }
                }
            }
        }

        (expr_ok, rig_ok)
    }

    unsafe extern "system" fn hook_apply_bodyshape(ped_cloth_comp: usize, apply_shapes: u32) {
        let orig_addr = ORIG_APPLY_BODYSHAPE.load(Ordering::Acquire);
        if orig_addr != 0 {
            let orig: unsafe extern "system" fn(usize, u32) = core::mem::transmute(orig_addr);
            orig(ped_cloth_comp, apply_shapes);
        }
        if SLIDERS_YIELDING.load(Ordering::Acquire)
            || (apply_shapes & 0xFF) == 0
            || !valid_ptr(ped_cloth_comp)
        {
            return;
        }
        if rd::<u32>(ped_cloth_comp + 0x160).unwrap_or(0) == 0 {
            return;
        }
        let Some(raw_ped) = rd::<u64>(ped_cloth_comp + 8) else {
            return;
        };
        let ped = (raw_ped & !0xF) as usize;
        if !valid_ptr(ped) {
            return;
        }
        let Some(slot) = lead_slot_of_ped(ped) else {
            return;
        };
        if !SLOT_ACTIVE[slot].load(Ordering::Acquire) {
            return;
        }
        let mut vals = [0.0f32; NUM_CHANNELS];
        for i in 0..NUM_CHANNELS {
            vals[i] = f32::from_bits(SLOT_VALUES[slot][i].load(Ordering::Relaxed));
        }
        let uncapped = SLIDERS_UNCAPPED.load(Ordering::Acquire);
        let (e_ok, r_ok) = apply_values_to_ped(ped, slot == 0, uncapped, &vals);
        if e_ok || r_ok {
            HOOK_APPLIES.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Probes for external CBBE / `vi_body` / VISF hooks and installs our `RVA_APPLY_BODYSHAPE`
    /// post-hook only when safe (pristine stock prologue & not yielding).
    pub fn install(mode: CbbeCompatMode) {
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 {
            return;
        }
        // SAFETY: `base..base+size` is the mapped game image.
        // Detect external body-slider mods (`vi_body.dll` / `mandy_overhaul.dll`) strictly via
        // `ApplyBodyshape` (`0x0118_2D30`) and `LookupFlex31266` (`0x03E4_95E0`) — NEVER via
        // `PoseAndUpdateFused` (`0x04DA_5740`), which is also hooked by posing/animation mods
        // (`VISF`, `chainsaw.dll`, `Hot-CofVIe`) that do not own body sliders.
        let bodyshape_patched = unsafe {
            hooks::is_prologue_patched(base, size, RVA_APPLY_BODYSHAPE, PROLOGUE_APPLY_BODYSHAPE)
        };
        let flex_patched = unsafe {
            hooks::is_prologue_patched(base, size, RVA_LOOKUP_FLEX31266, PROLOGUE_FLEX31266)
        };
        let ext = bodyshape_patched || flex_patched;
        EXTERNAL_BODY_MOD.store(ext, Ordering::Release);

        let yielding = match mode {
            CbbeCompatMode::On => true,
            CbbeCompatMode::Off => false,
            CbbeCompatMode::Auto => ext,
        };
        SLIDERS_YIELDING.store(yielding, Ordering::Release);

        if ext {
            viper::log!(
                "sliders: external CBBE/body mod detected (bodyshape={bodyshape_patched}, flex={flex_patched}); compat={} yielding={yielding}",
                mode.as_key()
            );
        }

        if bodyshape_patched || yielding {
            return;
        }

        // SAFETY: exact 16-byte position-independent prologue verified against 1.0.2.1.
        match unsafe {
            hooks::detour_prologue(
                base,
                size,
                RVA_APPLY_BODYSHAPE,
                PROLOGUE_APPLY_BODYSHAPE,
                hook_apply_bodyshape as *const c_void,
                Some(&ORIG_APPLY_BODYSHAPE),
            )
        } {
            Ok(Some(_)) => {
                BODYSHAPE_HOOK_INSTALLED.store(true, Ordering::Release);
                viper::log!("sliders: installed ApplyBodyshape hook ({NUM_CHANNELS} native GC* channels ready)");
            }
            Ok(None) => {
                EXTERNAL_BODY_MOD.store(true, Ordering::Release);
                if mode == CbbeCompatMode::Auto {
                    SLIDERS_YIELDING.store(true, Ordering::Release);
                }
                viper::log!("sliders: ApplyBodyshape already hooked externally; yielding safely");
            }
            Err(e) => {
                viper::log!("sliders: ApplyBodyshape hook skipped: {e}");
            }
        }
    }
    /// Re-probes `ApplyBodyshape` (`0x0118_2D30`) and `LookupFlex31266` (`0x03E4_95E0`) after
    /// external BBC plugins (such as `vi_body.dll`) load so `EXTERNAL_BODY_MOD` updates immediately.
    pub fn reprobe_external_body_mod() {
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 {
            return;
        }
        let bodyshape_patched = !BODYSHAPE_HOOK_INSTALLED.load(Ordering::Acquire)
            && unsafe {
                hooks::is_prologue_patched(base, size, RVA_APPLY_BODYSHAPE, PROLOGUE_APPLY_BODYSHAPE)
            };
        let flex_patched = unsafe {
            hooks::is_prologue_patched(base, size, RVA_LOOKUP_FLEX31266, PROLOGUE_FLEX31266)
        };
        if bodyshape_patched || flex_patched {
            let prev = EXTERNAL_BODY_MOD.swap(true, Ordering::AcqRel);
            if !prev {
                SLIDERS_YIELDING.store(true, Ordering::Release);
                viper::log!(
                    "sliders: re-probe detected external CBBE/vi_body mod (bodyshape={bodyshape_patched}, flex={flex_patched}); yielding body sliders cleanly"
                );
            }
        }
    }
}

#[cfg(not(all(not(test), target_os = "windows", target_arch = "x86_64")))]
mod runtime {
    use super::*;

    pub fn apply_values_to_ped(
        _ped_addr: usize,
        _is_male: bool,
        _uncapped: bool,
        _values: &[f32; NUM_CHANNELS],
    ) -> (bool, bool) {
        (false, false)
    }

    pub fn install(mode: CbbeCompatMode) {
        let yielding = match mode {
            CbbeCompatMode::On => true,
            CbbeCompatMode::Off => false,
            CbbeCompatMode::Auto => external_body_mod_detected(),
        };
        SLIDERS_YIELDING.store(yielding, Ordering::Release);
    }

    pub fn reprobe_external_body_mod() {}
}

/// Probes external body mods and installs the `ApplyBodyshape` hook when safe.
pub fn install(mode: CbbeCompatMode) {
    runtime::install(mode);
}

/// Re-probes `EXTERNAL_BODY_MOD` right after loading external BBC plugins (e.g. `vi_body.dll`).
pub fn reprobe_external_body_mod() {
    runtime::reprobe_external_body_mod();
}

/// Disables slider re-application cleanly on mod unload.
pub fn shutdown() {
    SLIDERS_YIELDING.store(true, Ordering::Release);
    SLOT_ACTIVE[0].store(false, Ordering::Release);
    SLOT_ACTIVE[1].store(false, Ordering::Release);
}

/// Applies `sliders` immediately onto a live ped address (60 FPS, zero outfit rebuild).
pub fn apply_to_ped(
    ped_addr: usize,
    is_male: bool,
    uncapped: bool,
    sliders: &CharacterSliders,
) -> (bool, bool) {
    let mut vals = [0.0f32; NUM_CHANNELS];
    for (i, ch) in CHANNELS.iter().enumerate() {
        vals[i] = sliders.get(ch.id);
    }
    runtime::apply_values_to_ped(ped_addr, is_male, uncapped, &vals)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeSet;

    #[test]
    fn all_36_channels_have_unique_ids_and_valid_ranges() {
        let mut ids = BTreeSet::new();
        let mut exprs = BTreeSet::new();
        let mut pos_rigs = BTreeSet::new();
        for ch in CHANNELS {
            assert!(ids.insert(ch.id), "duplicate id {}", ch.id);
            assert!(exprs.insert(ch.expr_hash), "duplicate expr {:#x}", ch.expr_hash);
            assert!(pos_rigs.insert(ch.pos_rig_hash), "duplicate pos_rig {:#x}", ch.pos_rig_hash);
            assert!(ch.std_min <= ch.std_max, "bad std range on {}", ch.id);
            assert!(ch.ext_min <= ch.std_min && ch.ext_max >= ch.std_max, "bad ext range on {}", ch.id);
        }
        assert_eq!(CHANNELS.len(), 36);
    }

    #[test]
    fn all_starter_presets_reference_valid_channels() {
        assert!(STARTER_PRESETS.len() >= 7);
        for p in STARTER_PRESETS {
            assert!(!p.values.is_empty(), "empty preset {}", p.id);
            for &(k, v) in p.values {
                let idx = channel_index(k).unwrap_or_else(|| panic!("unknown channel {k} in {}", p.id));
                let ch = &CHANNELS[idx];
                let (lo, hi) = ch.range(p.uncapped);
                assert!(
                    v >= lo - 1e-4 && v <= hi + 1e-4,
                    "preset {} channel {k}={v} outside [{lo}, {hi}]",
                    p.id
                );
            }
        }
    }

    #[test]
    fn slider_store_round_trip_and_toml_reconcile() {
        let mut s = SliderStore::new(None, None, None, None, None, None, None, None, None, [None, None], [None, None], [None, None]);
        s.cbbe_compat = CbbeCompatMode::On;
        s.native_wardrobe = false;
        s.uncapped = true;
        s.keep_anchor_accessory = false;
        s.persist_body_hair = false;
        s.yield_scale_in_intimacy = false;
        s.auto_align_intimacy = false;
        s.auto_reset_align_on_exit = false;
        s.align_contact_mode = crate::height::AlignContactMode::Oral;
        s.align_step_mm = 1;
        s.toe_rest[1][0] = Some([0.1, -0.2, 0.05, 0.97]);
        s.leads[1].apply_starter(&STARTER_PRESETS[0]);
        s.leads[1].set_height(1.35);
        s.leads[1].set_head_scale(2.50);
        s.leads[1].set_breast_jiggle(1.75);
        s.leads[1].face.set(crate::face_sculpt::IDX_CHEEK_S, 0.20);
        s.leads[1].face.set(crate::face_sculpt::IDX_LIP_F, 0.18);
        s.leads[1].face.set(crate::face_sculpt::IDX_JAW_WM, 0.0045);
        s.leads[1].face.set(crate::face_sculpt::IDX_EYE_O, 0.0025);
        s.leads[0].set("gcmusclechest", 0.75);
        s.leads[0].set_height(0.75);
        s.leads[0].set_head_scale(0.35);
        s.leads[0].face.set(crate::face_sculpt::IDX_JAW_S, 0.08);
        s.leads[0].face.set(crate::face_sculpt::IDX_HEAD_W, -0.05);

        let text = s.format_text();
        assert!(text.contains("height=0.75"));
        assert!(text.contains("height=1.35"));
        assert!(text.contains("head_scale=0.35"));
        assert!(text.contains("head_scale=2.50"));
        assert!(text.contains("breast_jiggle=1.75"));
        assert!(text.contains("yield_scale_in_intimacy=false"));
        assert!(text.contains("auto_align_intimacy=false"));
        assert!(text.contains("auto_reset_align_on_exit=false"));
        assert!(text.contains("align_contact_mode=oral"));
        assert!(text.contains("align_step_mm=1"));
        assert!(text.contains("face_sculpt_cheek_s=0.2000"));
        assert!(text.contains("face_sculpt_jaw_wm=0.0045"));
        assert!(text.contains("face_sculpt_jaw_s=0.0800"));
        let mut loaded = SliderStore::new(None, None, None, None, None, None, None, None, None, [None, None], [None, None], [None, None]);
        assert!(!loaded.load_text(&text));
        assert_eq!(loaded.cbbe_compat, CbbeCompatMode::On);
        assert!(!loaded.native_wardrobe);
        assert!(loaded.uncapped);
        assert!(!loaded.keep_anchor_accessory);
        assert!(!loaded.persist_body_hair);
        assert!(!loaded.yield_scale_in_intimacy);
        assert!(!loaded.auto_align_intimacy);
        assert!(!loaded.auto_reset_align_on_exit);
        assert_eq!(loaded.align_contact_mode, crate::height::AlignContactMode::Oral);
        assert_eq!(loaded.align_step_mm, 1);
        assert_eq!(loaded.toe_rest[1][0], Some([0.1, -0.2, 0.05, 0.97]));
        assert_eq!(loaded.toe_rest[0][1], None);
        assert_eq!(loaded.leads[1].active_preset, "CBBE Curvy Hourglass");
        assert!((loaded.leads[1].get("gcbreasts") - 0.85).abs() < 0.01);
        assert!((loaded.leads[1].height() - 1.35).abs() < 0.005);
        assert!((loaded.leads[1].head_scale() - 2.50).abs() < 0.005);
        assert!((loaded.leads[1].breast_jiggle() - 1.75).abs() < 0.005);
        assert!((loaded.leads[1].face.get(crate::face_sculpt::IDX_CHEEK_S) - 0.20).abs() < 1e-4);
        assert!((loaded.leads[1].face.get(crate::face_sculpt::IDX_LIP_F) - 0.18).abs() < 1e-4);
        assert!((loaded.leads[1].face.get(crate::face_sculpt::IDX_JAW_WM) - 0.0045).abs() < 1e-4);
        assert!((loaded.leads[1].face.get(crate::face_sculpt::IDX_EYE_O) - 0.0025).abs() < 1e-4);
        assert!((loaded.leads[0].get("gcmusclechest") - 0.75).abs() < 0.01);
        assert!((loaded.leads[0].height() - 0.75).abs() < 0.005);
        assert!((loaded.leads[0].head_scale() - 0.35).abs() < 0.005);
        assert!((loaded.leads[0].face.get(crate::face_sculpt::IDX_JAW_S) - 0.08).abs() < 1e-4);
        assert!((loaded.leads[0].face.get(crate::face_sculpt::IDX_HEAD_W) - (-0.05)).abs() < 1e-4);

        // Resetting height/head/jiggle/face to vanilla omits their lines cleanly.
        loaded.leads[0].reset_height();
        loaded.leads[0].reset_head_scale();
        loaded.leads[0].face.reset();
        loaded.leads[1].reset_breast_jiggle();
        assert!(!loaded.leads[0].has_custom_height());
        assert!(!loaded.leads[0].has_custom_head_scale());
        assert!(loaded.leads[0].face.is_vanilla());
        assert!(!loaded.leads[1].has_custom_breast_jiggle());
        let text2 = loaded.format_text();
        assert!(!text2.contains("height=0.75"));
        assert!(!text2.contains("head_scale=0.35"));
        assert!(!text2.contains("face_sculpt_jaw_s=0.0800"));
        assert!(!text2.contains("breast_jiggle=1.75"));
        assert!(text2.contains("height=1.35"));
        assert!(text2.contains("head_scale=2.50"));

        // Backward compatibility: legacy beta.15..41 face_sculpt keys load cleanly into 38-slider schema.
        let mut legacy = SliderStore::new(None, None, None, None, None, None, None, None, None, [None, None], [None, None], [None, None]);
        let legacy_txt = "[lucia]\nface_sculpt_cheekbones=0.50\nface_sculpt_lip_fullness=0.50\nface_sculpt_brow_height=0.40\n";
        let _ = legacy.load_text(legacy_txt);
        assert!((legacy.leads[1].face.get(crate::face_sculpt::IDX_CHEEK_S) - 0.15).abs() < 1e-4);
        assert!((legacy.leads[1].face.get(crate::face_sculpt::IDX_LIP_F) - 0.15).abs() < 1e-4);

        // Changing launcher TOML overrides stored file option cleanly.
        let mut from_toml = SliderStore::new(
            Some(CbbeCompatMode::Off),
            Some(true),
            Some(false),
            Some(true),
            Some(true),
            Some(true),
            Some(true),
            Some(true),
            Some(crate::height::AlignContactMode::Pelvis),
            [Some(1.50), Some(1.00)],
            [Some(1.00), Some(3.00)],
            [None, Some(2.00)],
        );
        assert!(from_toml.load_text(&text));
        assert_eq!(from_toml.cbbe_compat, CbbeCompatMode::Off);
        assert!(from_toml.native_wardrobe);
        assert!(!from_toml.uncapped);
        assert!(from_toml.keep_anchor_accessory);
        assert!(from_toml.persist_body_hair);
        assert!(from_toml.yield_scale_in_intimacy);
        assert!(from_toml.auto_align_intimacy);
        assert!(from_toml.auto_reset_align_on_exit);
        assert_eq!(from_toml.align_contact_mode, crate::height::AlignContactMode::Pelvis);
        assert!((from_toml.leads[0].height() - 1.50).abs() < 0.005);
        assert!((from_toml.leads[1].height() - 1.00).abs() < 0.005);
        assert!((from_toml.leads[1].head_scale() - 3.00).abs() < 0.005);
        assert!((from_toml.leads[1].breast_jiggle() - 2.00).abs() < 0.005);
    }

    #[test]
    fn cbbe_compat_auto_detects_and_protects_body_kinds() {
        set_external_body_mod_for_test(false);
        let mut s = SliderStore::new(None, None, None, None, None, None, None, None, None, [None, None], [None, None], [None, None]);
        assert!(!s.cbbe_yielding());

        set_external_body_mod_for_test(true);
        assert!(s.cbbe_yielding());

        s.cbbe_compat = CbbeCompatMode::Off;
        assert!(!s.cbbe_yielding());

        s.cbbe_compat = CbbeCompatMode::On;
        set_external_body_mod_for_test(false);
        assert!(s.cbbe_yielding());

        // Body upper/lower/genitals/nipples + BodyShape morphs are protected; clothing & body hair are NOT.
        assert!(is_cbbe_protected_kind(0xC8F7_2E9C, false));
        assert!(is_cbbe_protected_kind(0x70E7_77E7, false));
        assert!(is_cbbe_protected_kind(0x1234_5678, true));
        assert!(!is_cbbe_protected_kind(0x1D4C_528A, false)); // pants
        for bh in crate::body_hair::BODY_HAIR_KINDS {
            assert!(!is_cbbe_protected_kind(bh, false), "CBBE compat must NEVER block body hair kind {bh:#010x}");
        }
    }

    #[test]
    fn jiggle_mirror_all_and_per_part_persistence_roundtrip() {
        let mut store = SliderStore::new(None, None, None, None, None, None, None, None, None, [None, None], [None, None], [None, None]);
        assert!(store.leads[1].jiggle_mirror_all);
        store.leads[1].set_breast_jiggle(1.75);
        assert_eq!(store.leads[1].effective_jiggle_zones(), [1.75; 5]);

        store.leads[1].set_jiggle_zone(crate::height::JiggleZone::Butt, 2.25);
        store.leads[1].set_jiggle_zone(crate::height::JiggleZone::Thighs, 1.50);
        assert!(!store.leads[1].jiggle_mirror_all);
        let eff = store.leads[1].effective_jiggle_zones();
        assert!((eff[0] - 1.75).abs() < 0.01);
        assert!((eff[1] - 2.25).abs() < 0.01);
        assert!((eff[2] - 1.50).abs() < 0.01);
        assert!((eff[3] - 1.75).abs() < 0.01);
        assert!((eff[4] - 1.75).abs() < 0.01);

        let text = store.format_text();
        assert!(text.contains("jiggle_mirror_all=false"));
        assert!(text.contains("jiggle_butt=2.25"));
        assert!(text.contains("jiggle_thighs=1.50"));

        let mut loaded = SliderStore::new(None, None, None, None, None, None, None, None, None, [None, None], [None, None], [None, None]);
        loaded.load_text(&text);
        assert!(!loaded.leads[1].jiggle_mirror_all);
        assert!((loaded.leads[1].jiggle_zone(crate::height::JiggleZone::Butt) - 2.25).abs() < 0.01);
        assert!((loaded.leads[1].jiggle_zone(crate::height::JiggleZone::Thighs) - 1.50).abs() < 0.01);
    }

    #[test]
    fn cbbe_json_preset_parses_real_vicbbe_schema_and_round_trips() {
        let real_vicbbe = r#"{
  "schema_version": 1,
  "name": "Lucia Preset 1",
  "author": "Custom (In-Game)",
  "gender": "female",
  "description": "Custom body preset created in-game for Lucia.",
  "uncapped": true,
  "normal_tier": "auto",
  "morphs": {
    "gcbreastheight": 0.25,
    "gcbreasts": 1.1,
    "gcbreastspacing": -0.25,
    "gcbutt": 0.1,
    "gccleavage": 0.7,
    "gchipwidth": 1.0,
    "gcmusclebutt": 1.0,
    "gcweightbelly": -0.4
  },
  "bones": {
    "penis_length": 1.0,
    "breast_bone_scale": 1.03
  }
}"#;
        let parsed = parse_cbbe_preset_json("lucia_preset_1", real_vicbbe).expect("must parse real VICBBE JSON");
        assert_eq!(parsed.slug, "lucia_preset_1");
        assert_eq!(parsed.name, "Lucia Preset 1");
        assert_eq!(parsed.gender, PresetGender::Female);
        assert!(parsed.uncapped);
        assert!(parsed.is_custom, "Custom (In-Game) presets must be flagged as custom");
        assert!(parsed.compatible_with_slot(false));
        assert!(!parsed.compatible_with_slot(true));
        assert!((parsed.values["gcbreasts"] - 1.1).abs() < 1e-4);
        assert!((parsed.values["gcweightbelly"] + 0.4).abs() < 1e-4);

        // Round-trip through our VICBBE serializer!
        let serialized = format_cbbe_preset_json(&parsed);
        assert!(serialized.contains("\"schema_version\": 1"));
        assert!(serialized.contains("\"bones\": {"));
        let reparsed = parse_cbbe_preset_json(&parsed.slug, &serialized).expect("round-trip must parse");
        assert_eq!(reparsed.name, parsed.name);
        assert_eq!(reparsed.gender, parsed.gender);
        assert_eq!(reparsed.uncapped, parsed.uncapped);
        assert_eq!(reparsed.values.len(), parsed.values.len());
        for (k, v) in &parsed.values {
            assert!((reparsed.values[k] - v).abs() < 1e-3, "mismatch on {k}");
        }

        // Next custom preset numbering skips existing slug cleanly.
        let (slug2, name2) = next_custom_cbbe_preset_name(false, &[parsed]);
        assert_eq!(slug2, "lucia_preset_2");
        assert_eq!(name2, "Lucia Preset 2");
    }

    #[test]
    fn cbbe_assignments_json_update_preserves_other_characters_and_bumps_revision() {
        let initial = r#"{
  "schema_version": 1,
  "enabled": true,
  "apply_to_npcs": true,
  "revision": 7,
  "characters": {
    "jason": "jason_shredded_athletic",
    "lucia": "cbbe_curvy_hourglass",
    "mandy": "bombshell_voluptuous",
    "vicky": "vicky_custom"
  }
}"#;
        let updated = update_assignments_json(Some(initial), "lucia", "lucia_preset_1");
        assert!(updated.contains("\"revision\": 8"), "revision must increment: {updated}");
        assert!(updated.contains("\"lucia\": \"lucia_preset_1\""));
        assert!(updated.contains("\"jason\": \"jason_shredded_athletic\""));
        assert!(updated.contains("\"mandy\": \"bombshell_voluptuous\""));
        assert!(updated.contains("\"vicky\": \"vicky_custom\""));

        // Starter ID -> VICBBE built-in slug mapping must match on-disk JSON stems!
        assert_eq!(vicbbe_starter_slug("fit_fantasy_v3"), "fit_fantasy_body_v3_preset");
        assert_eq!(vicbbe_starter_slug("athletic_male"), "jason_shredded_athletic");
        assert_eq!(vicbbe_starter_slug("cbbe_curvy_hourglass"), "cbbe_curvy_hourglass");

        // Parsing active character slot from assignments.json for live vi_body hydration:
        assert_eq!(parse_assignments_slot(initial, "lucia").as_deref(), Some("cbbe_curvy_hourglass"));
        assert_eq!(parse_assignments_slot(initial, "jason").as_deref(), Some("jason_shredded_athletic"));
        assert_eq!(parse_assignments_slot(&updated, "lucia").as_deref(), Some("lucia_preset_1"));
    }

    #[test]
    fn commit_target_preserves_custom_preset_and_protects_built_in_starters() {
        assert_eq!(
            commit_target_for_vi_body("lucia", Some("lucia_custom"), Some("Lucia Custom")),
            (String::from("lucia_custom"), String::from("Lucia Custom"))
        );
        assert_eq!(
            commit_target_for_vi_body("lucia", Some("my_favorite_look"), Some("My Favorite Look")),
            (String::from("my_favorite_look"), String::from("My Favorite Look"))
        );
        assert_eq!(
            commit_target_for_vi_body("lucia", Some("cbbe_curvy_hourglass"), Some("CBBE Curvy Hourglass")),
            (String::from("lucia_custom"), String::from("Lucia Custom"))
        );
        assert_eq!(
            commit_target_for_vi_body("jason", None, None),
            (String::from("jason_custom"), String::from("Jason Custom"))
        );
        assert_eq!(
            commit_target_for_vi_body("mandy", Some("am_live_mandy"), None),
            (String::from("mandy_custom"), String::from("Mandy Custom"))
        );
    }

    #[test]
    fn cbbe_live_preview_json_matches_vicbbe_schema_for_all_four_character_slots() {
        let mut vals = BTreeMap::new();
        vals.insert(String::from("gcbreasts"), 1.35);
        vals.insert(String::from("gcbutt"), 0.85);
        let p = CbbeDiskPreset {
            slug: String::from("mandy_live"),
            name: String::from("Mandy Live Edit"),
            author: String::from("Appearance Menu (Live)"),
            description: String::from("Live preview"),
            gender: PresetGender::Female,
            uncapped: true,
            normal_tier: String::from("auto"),
            values: vals,
            is_custom: true,
        };
        let lucia_json = format_live_preview_json("lucia", 42, &p);
        assert!(lucia_json.contains("\"active\": true"));
        assert!(lucia_json.contains("\"target\": \"lucia\""));
        assert!(lucia_json.contains("\"revision\": 42"));
        assert!(lucia_json.contains("\"skin_wetness\": 0.0"));
        assert!(lucia_json.contains("\"normal_strength\": 1.0"));
        assert!(lucia_json.contains("\"gcbreasts\": 1.350"));
        assert!(lucia_json.contains("\"gcbutt\": 0.850"));

        let mandy_json = format_live_preview_json("mandy", 43, &p);
        assert!(mandy_json.contains("\"target\": \"mandy\""));
        let vicky_json = format_live_preview_json("vicky", 44, &p);
        assert!(vicky_json.contains("\"target\": \"vicky\""));
        let male_json = format_live_preview_json("jason", 45, &p);
        assert!(male_json.contains("\"target\": \"jason\""));

        // Verify Mandy / Vicky / Lucia / Jason CharacterSlot detection matches VICBBE rva.rs 1:1!
        assert_eq!(detect_vi_body_char_key(0, 0xFBF1_DAE4_1545_B75D, &[]), "jason");
        assert_eq!(detect_vi_body_char_key(1, 0x6B13_B6B4_3F95_9856, &[]), "lucia");
        assert_eq!(
            detect_vi_body_char_key(1, 0x6B13_B6B4_3F95_9856, &[0x1111_2222, MANDY_BODY_PIECES[0]]),
            "mandy"
        );
        // Mandy/Vicky head piece alone (bbc_mods Character Swap) must also resolve Mandy/Vicky!
        assert_eq!(
            detect_vi_body_char_key(1, 0x6B13_B6B4_3F95_9856, &[0xDA41_B1AE]),
            "mandy"
        );
        assert_eq!(
            detect_vi_body_char_key(1, 0x6B13_B6B4_3F95_9856, &[VICKI_BODY_PIECES[1]]),
            "vicky"
        );
        assert_eq!(
            detect_vi_body_char_key(1, 0x6B13_B6B4_3F95_9856, &[0xE76E_E9CC]),
            "vicky"
        );
        assert_eq!(detect_vi_body_char_key(1, MANDY_MODEL_KEY, &[]), "mandy");
        assert_eq!(detect_vi_body_char_key(1, VICKI_MODEL_KEY, &[]), "vicky");
        assert!(lucia_json.contains("\"calf_bone_scale\": 1.0"));
    }

    #[test]
    fn merge_morphs_into_preset_json_preserves_all_vicbbe_v141_fields() {
        let base = r#"{
  "schema_version": 1,
  "name": "Lucia Custom",
  "author": "VI Body Studio",
  "gender": "female",
  "description": "My saved look",
  "uncapped": false,
  "normal_tier": "ripped",
  "skin_wetness": 0.35,
  "normal_strength": 1.25,
  "morphs": {
    "gcbreasts": 0.400,
    "gcbutt": 0.200
  },
  "bones": {
    "penis_length": 1.0,
    "penis_girth": 1.0,
    "penis_head": 1.0,
    "scrotum_size": 1.0,
    "breast_bone_scale": 1.15,
    "butt_bone_scale": 1.20,
    "waist_bone_scale": 0.95,
    "thigh_bone_scale": 1.05,
    "calf_bone_scale": 1.02
  },
  "details": {
    "pubic_hair_style": "trimmed",
    "facepaint_opacity": 0.6
  },
  "lips": {
    "fullness": 0.45
  },
  "grooming": {
    "0x12345678": "0xabcdef01:0x0"
  }
}"#;
        let mut vals = BTreeMap::new();
        vals.insert(String::from("gcbreasts"), 1.50);
        vals.insert(String::from("gcbutt"), 0.90);
        let live = CbbeDiskPreset {
            slug: String::from("am_live_lucia"),
            name: String::from("Lucia (AM Live)"),
            author: String::from("Appearance Menu (Live)"),
            description: String::from("Live edit"),
            gender: PresetGender::Female,
            uncapped: true,
            normal_tier: String::from("auto"),
            values: vals,
            is_custom: true,
        };
        let merged = merge_morphs_into_preset_json(Some(base), &live);
        assert!(merged.contains("\"name\": \"Lucia (AM Live)\""));
        assert!(merged.contains("\"gender\": \"female\""));
        assert!(merged.contains("\"uncapped\": true"));
        assert!(merged.contains("\"gcbreasts\": 1.500"));
        assert!(merged.contains("\"gcbutt\": 0.900"));
        assert!(!merged.contains("0.400"));
        // Extra VICBBE v1.4.1 fields MUST survive verbatim!
        assert!(merged.contains("\"normal_tier\": \"ripped\""));
        assert!(merged.contains("\"skin_wetness\": 0.35"));
        assert!(merged.contains("\"normal_strength\": 1.25"));
        assert!(merged.contains("\"breast_bone_scale\": 1.15"));
        assert!(merged.contains("\"calf_bone_scale\": 1.02"));
        assert!(merged.contains("\"pubic_hair_style\": \"trimmed\""));
        assert!(merged.contains("\"fullness\": 0.45"));
        assert!(merged.contains("\"0x12345678\": \"0xabcdef01:0x0\""));

        // Round-trip back through our parser:
        let reparsed = parse_cbbe_preset_json("am_live_lucia", &merged).expect("merged json must parse");
        assert_eq!(reparsed.name, "Lucia (AM Live)");
        assert_eq!(reparsed.normal_tier, "ripped");
        assert!(reparsed.uncapped);
        assert!((reparsed.values["gcbreasts"] - 1.50).abs() < 1e-4);
        assert!((reparsed.values["gcbutt"] - 0.90).abs() < 1e-4);

        // Live slug helpers cover all 4 VICBBE character slots:
        assert_eq!(live_preset_slug("jason"), "am_live_jason");
        assert_eq!(live_preset_slug("lucia"), "am_live_lucia");
        assert_eq!(live_preset_slug("mandy"), "am_live_mandy");
        assert_eq!(live_preset_slug("vicky"), "am_live_vicky");
        assert!(is_am_live_preset_slug("am_live_lucia"));
        assert!(!is_am_live_preset_slug("lucia_custom"));

        // update_assignments_json preserves VICBBE v1.4.x `face_presets` (and migrates legacy `face_characters`)!
        let assign_in = r#"{
  "schema_version": 1,
  "enabled": true,
  "apply_to_npcs": true,
  "revision": 7,
  "characters": {
    "jason": "",
    "lucia": "lucia_custom",
    "mandy": "",
    "vicky": ""
  },
  "face_presets": {
    "lucia": "lucia_glam_face"
  }
}"#;
        let assign_out = update_assignments_json(Some(assign_in), "lucia", "lucia_custom_2");
        assert!(assign_out.contains("\"lucia\": \"lucia_custom_2\""));
        assert!(assign_out.contains("\"face_presets\""));
        assert!(!assign_out.contains("\"face_characters\""));
        assert!(assign_out.contains("\"lucia\": \"lucia_glam_face\""));
    }

    #[test]
    fn extract_penis_scales_from_json_reads_bones_and_clamps() {
        let j = r#"{
            "name": "Jason Custom",
            "morphs": { "gcwaist": 0.1 },
            "bones": {
                "penis_length": 1.35,
                "penis_girth": 1.25,
                "penis_head": 1.10
            }
        }"#;
        let (l, g) = extract_penis_scales_from_json(j);
        assert!((l - 1.35).abs() < 1e-4);
        assert!((g - 1.25).abs() < 1e-4);

        // Missing bones object defaults to (1.0, 1.0)
        assert_eq!(extract_penis_scales_from_json(r#"{"name":"Plain"}"#), (1.0, 1.0));
        // Out-of-range values clamp cleanly
        let (l2, g2) = extract_penis_scales_from_json(r#"{"bones":{"penis_length":9.0,"penis_girth":0.05}}"#);
        assert!((l2 - 2.50).abs() < 1e-4);
        assert!((g2 - 0.40).abs() < 1e-4);
    }
}
