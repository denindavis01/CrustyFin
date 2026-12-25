//! The theme's colours as Android takes them: `0xAARRGGBB`. The shades follow the desktop's at its
//! default contrast.

use crustyfin_core::models::{ColorSchemeMode, ThemePreferences};
use crustyfin_core::theme::{base_colors, luminance, mix_rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ColorScheme {
    System,
    Light,
    Dark,
}

impl From<ColorSchemeMode> for ColorScheme {
    fn from(m: ColorSchemeMode) -> Self {
        match m {
            ColorSchemeMode::System => Self::System,
            ColorSchemeMode::Light => Self::Light,
            ColorSchemeMode::Dark => Self::Dark,
        }
    }
}

impl From<ColorScheme> for ColorSchemeMode {
    fn from(s: ColorScheme) -> Self {
        match s {
            ColorScheme::System => Self::System,
            ColorScheme::Light => Self::Light,
            ColorScheme::Dark => Self::Dark,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ThemeChoice {
    pub id: String,
    pub name: String,
    /// The colours that stand for it in a list.
    pub light: u32,
    pub dark: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Theme {
    pub scheme: ColorScheme,
    pub id: String,
    pub choices: Vec<ThemeChoice>,
    pub colors: ThemeColors,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ThemeColors {
    pub is_light: bool,
    pub canvas: u32,
    pub surface: u32,
    pub recessed: u32,
    /// Menus and dialogs.
    pub raised: u32,
    /// Where a picture is still loading.
    pub placeholder: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub text: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
    pub text_faint: u32,
    pub border: u32,
    pub border_strong: u32,
    pub pill: u32,
    pub error: u32,
    pub success: u32,
}

const OPAQUE: u32 = 0xFF00_0000;

pub(crate) fn opaque(rgb: u32) -> u32 {
    OPAQUE | rgb
}

fn with_alpha(rgb: u32, alpha: f32) -> u32 {
    ((alpha * 255.0).round() as u32) << 24 | rgb
}

pub(crate) fn colors(prefs: &ThemePreferences, system_is_light: bool) -> ThemeColors {
    let prefs = prefs.normalized();
    let is_light = match prefs.color_scheme {
        ColorSchemeMode::System => system_is_light,
        ColorSchemeMode::Light => true,
        ColorSchemeMode::Dark => false,
    };
    let base = base_colors(&prefs, is_light);
    let ink = if is_light { 0x111216 } else { 0xFFFFFF };
    let [secondary, muted, faint, border, border_strong, pill] = if is_light {
        [0.80, 0.62, 0.28, 0.12, 0.30, 0.055]
    } else {
        [0.741, 0.522, 0.220, 0.102, 0.251, 0.051]
    };
    ThemeColors {
        is_light,
        canvas: opaque(base.canvas),
        surface: opaque(base.surface),
        recessed: opaque(base.recessed),
        raised: opaque(if is_light {
            base.surface
        } else {
            mix_rgb(base.surface, 0xFFFFFF, 0.03)
        }),
        placeholder: opaque(if is_light {
            mix_rgb(base.recessed, 0xDCE0E8, 0.35)
        } else {
            mix_rgb(base.surface, 0xFFFFFF, 0.025)
        }),
        accent: opaque(base.accent),
        on_accent: opaque(match () {
            _ if base.is_monochrome_default && !is_light => 0x000000,
            _ if luminance(base.accent) > 0.52 => 0x0B0C10,
            _ => 0xFFFFFF,
        }),
        text: opaque(ink),
        text_secondary: with_alpha(ink, secondary),
        text_muted: with_alpha(ink, muted),
        text_faint: with_alpha(ink, faint),
        border: with_alpha(ink, border),
        border_strong: with_alpha(ink, border_strong),
        pill: with_alpha(ink, pill),
        error: opaque(if is_light { 0xDC2626 } else { 0xF87171 }),
        success: opaque(if is_light { 0x059669 } else { 0x34D399 }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_theme_has_the_desktops_colours() {
        let colors = colors(&ThemePreferences::default(), true);
        assert!(
            !colors.is_light,
            "the default is dark whatever the system uses"
        );
        assert_eq!(colors.canvas, 0xFF0D_0D0F);
        assert_eq!(colors.surface, 0xFF17_171A);
        assert_eq!(colors.accent, 0xFFFF_FFFF);
        assert_eq!(colors.on_accent, 0xFF00_0000);
        // The desktop's 0xFFFFFFBD, 0xFFFFFF85 and 0xFFFFFF1A, with the alpha in front.
        assert_eq!(colors.text_secondary, 0xBDFF_FFFF);
        assert_eq!(colors.text_muted, 0x85FF_FFFF);
        assert_eq!(colors.border, 0x1AFF_FFFF);
    }

    #[test]
    fn the_system_scheme_follows_the_system() {
        let prefs = ThemePreferences {
            color_scheme: ColorSchemeMode::System,
            ..Default::default()
        };
        assert!(colors(&prefs, true).is_light);
        assert!(!colors(&prefs, false).is_light);
    }
}
