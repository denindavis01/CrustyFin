//! The colours a theme is built from, as `0xRRGGBB`. Each app derives its own shades from these.

use crate::models::{ThemePreferences, built_in_theme_presets};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BaseColors {
    pub canvas: u32,
    pub surface: u32,
    pub recessed: u32,
    pub accent: u32,
    /// CrustyFin's own black and white theme.
    pub is_monochrome_default: bool,
}

/// The colours of the chosen theme, a saved custom one or a preset.
pub fn base_colors(prefs: &ThemePreferences, is_light: bool) -> BaseColors {
    if let Some(custom) = prefs.custom_themes.iter().find(|c| c.id == prefs.theme_id) {
        let t = (custom.tint_strength as f32 / 100.0).clamp(0.0, 0.60);
        let [canvas, surface, recessed] = if is_light {
            let lt = (t * 0.60).clamp(0.0, 0.35);
            [
                mix_rgb(0xF4F4F6, custom.tint_rgb, lt),
                mix_rgb(0xFFFFFF, custom.tint_rgb, lt * 0.45),
                mix_rgb(0xECECEF, custom.tint_rgb, lt * 0.85),
            ]
        } else {
            [
                mix_rgb(0x0D0D0F, custom.tint_rgb, t * 0.85),
                mix_rgb(0x17171A, custom.tint_rgb, t),
                mix_rgb(0x121215, custom.tint_rgb, t * 0.90),
            ]
        };
        return BaseColors {
            canvas,
            surface,
            recessed,
            accent: custom.accent_rgb,
            is_monochrome_default: false,
        };
    }

    let presets = built_in_theme_presets();
    let preset = presets
        .iter()
        .find(|p| p.id == prefs.theme_id)
        .unwrap_or(&presets[0]);
    let [canvas, surface, recessed, accent] = if is_light {
        [
            preset.light_canvas_rgb,
            preset.light_surface_rgb,
            preset.light_recessed_rgb,
            preset.light_accent_rgb,
        ]
    } else {
        [
            preset.dark_canvas_rgb,
            preset.dark_surface_rgb,
            preset.dark_recessed_rgb,
            preset.dark_accent_rgb,
        ]
    };
    BaseColors {
        canvas,
        surface,
        recessed,
        accent,
        is_monochrome_default: preset.is_monochrome_default,
    }
}

/// `a` moved towards `b` by `t`, from 0 to 1.
pub fn mix_rgb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |shift: u32| {
        let from = ((a >> shift) & 0xFF) as f32;
        let to = ((b >> shift) & 0xFF) as f32;
        ((from + (to - from) * t).round().clamp(0.0, 255.0) as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

/// How bright a colour looks, from 0 to 1.
pub fn luminance(rgb: u32) -> f32 {
    let channel = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}
