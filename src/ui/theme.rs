#![allow(dead_code)]

use chrono::{DateTime, Local};
use gpui::{BoxShadow, Div, Hsla, Pixels, Styled, div, point, px, rgb, rgba};

pub mod colors {
    use super::*;

    pub fn canvas() -> Hsla {
        rgb(0x0D0D0F).into()
    }

    pub fn surface() -> Hsla {
        rgb(0x17171A).into()
    }

    pub fn modal_wizard() -> Hsla {
        rgb(0x121215).into()
    }

    pub fn modal_dashboard() -> Hsla {
        rgb(0x0F0F14).into()
    }

    pub fn modal_dashboard_header() -> Hsla {
        rgb(0x14141C).into()
    }

    pub fn modal_edit_images() -> Hsla {
        rgb(0x101014).into()
    }

    pub fn modal_media_info() -> Hsla {
        rgb(0x121216).into()
    }

    pub fn search_input_bg() -> Hsla {
        rgb(0x121214).into()
    }

    pub fn footer_hint_bg() -> Hsla {
        rgb(0x101012).into()
    }

    pub fn details_card_bg() -> Hsla {
        rgba(0x141416D9).into()
    }

    pub fn cast_card_bg() -> Hsla {
        rgb(0x141417).into()
    }

    pub fn nav_pill_bg() -> Hsla {
        rgba(0x0F0F13CC).into()
    }

    pub fn nav_header_bg() -> Hsla {
        rgba(0x0D0D0F66).into()
    }

    pub fn overlay_backdrop() -> Hsla {
        rgba(0x000000DB).into()
    }

    pub fn overlay_heavy() -> Hsla {
        rgba(0x000000E6).into()
    }

    pub fn card_placeholder() -> Hsla {
        rgb(0x18181D).into()
    }

    pub fn white() -> Hsla {
        rgb(0xFFFFFF).into()
    }

    pub fn black() -> Hsla {
        rgb(0x000000).into()
    }

    pub fn emerald() -> Hsla {
        rgb(0x10B981).into()
    }

    pub fn emerald_light() -> Hsla {
        rgb(0x34D399).into()
    }

    pub fn cyan() -> Hsla {
        rgb(0x06B6D4).into()
    }

    pub fn cyan_light() -> Hsla {
        rgb(0x22D3EE).into()
    }

    pub fn amber() -> Hsla {
        rgb(0xF59E0B).into()
    }

    pub fn amber_light() -> Hsla {
        rgb(0xFBBF24).into()
    }

    pub fn rose() -> Hsla {
        rgb(0xF43F5E).into()
    }

    pub fn red() -> Hsla {
        rgb(0xEF4444).into()
    }

    pub fn red_light() -> Hsla {
        rgb(0xF87171).into()
    }

    pub fn indigo_pill() -> Hsla {
        rgb(0x5C5BF5).into()
    }

    pub fn cream_badge() -> Hsla {
        rgb(0xEDE4D3).into()
    }

    pub fn blue_light() -> Hsla {
        rgb(0x60A5FA).into()
    }

    pub fn purple_light() -> Hsla {
        rgb(0xC084FC).into()
    }

    pub fn text_primary() -> Hsla {
        rgb(0xFFFFFF).into()
    }

    pub fn text_secondary() -> Hsla {
        rgba(0xFFFFFFBD).into()
    }

    pub fn text_muted() -> Hsla {
        rgba(0xFFFFFF85).into()
    }

    pub fn text_subtle() -> Hsla {
        rgba(0xFFFFFF5C).into()
    }

    pub fn text_faint() -> Hsla {
        rgba(0xFFFFFF38).into()
    }

    pub fn border_subtle() -> Hsla {
        rgba(0xFFFFFF1A).into()
    }

    pub fn border_faint() -> Hsla {
        rgba(0xFFFFFF12).into()
    }

    pub fn border_medium() -> Hsla {
        rgba(0xFFFFFF29).into()
    }

    pub fn border_strong() -> Hsla {
        rgba(0xFFFFFF40).into()
    }

    pub fn pill_surface() -> Hsla {
        rgba(0xFFFFFF0D).into()
    }

    pub fn pill_hover() -> Hsla {
        rgba(0xFFFFFF1A).into()
    }

    pub fn emerald_tint() -> Hsla {
        rgba(0x10B9811F).into()
    }

    pub fn emerald_border() -> Hsla {
        rgba(0x10B9814D).into()
    }

    pub fn red_tint() -> Hsla {
        rgba(0xEF44441F).into()
    }

    pub fn red_border() -> Hsla {
        rgba(0xEF44444D).into()
    }

    pub fn amber_tint() -> Hsla {
        rgba(0xF59E0B1F).into()
    }

    pub fn amber_border() -> Hsla {
        rgba(0xF59E0B4D).into()
    }

    pub fn blue_tint() -> Hsla {
        rgba(0x3B82F61F).into()
    }

    pub fn blue_border() -> Hsla {
        rgba(0x3B82F64D).into()
    }

    pub fn rose_tint() -> Hsla {
        rgba(0xF43F5E24).into()
    }

    pub fn rose_border() -> Hsla {
        rgba(0xF43F5E59).into()
    }
}

pub mod radii {
    use super::*;
    pub fn wizard() -> Pixels {
        px(28.)
    }
    pub fn details_card() -> Pixels {
        px(22.)
    }
    pub fn media_card() -> Pixels {
        px(20.)
    }
    pub fn modal() -> Pixels {
        px(16.)
    }
    pub fn control() -> Pixels {
        px(12.)
    }
    pub fn small() -> Pixels {
        px(8.)
    }
    pub fn pill() -> Pixels {
        px(9999.)
    }
}

pub const FONT_SANS: &str = "Outfit";
pub const FONT_MONO: &str = "JetBrains Mono";

pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

pub fn lerp_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let mut c_a = a;
    let c_b = b;
    c_a.h = lerp_f32(c_a.h, c_b.h, t);
    c_a.s = lerp_f32(c_a.s, c_b.s, t);
    c_a.l = lerp_f32(c_a.l, c_b.l, t);
    c_a.a = lerp_f32(c_a.a, c_b.a, t);
    c_a
}

/// Builds a layered outer luminous glow shadow scaled smoothly by `t` (`0.0..=1.0`).
pub fn hover_glow(color: Hsla, t: f32, intensity: f32) -> Vec<BoxShadow> {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.01 {
        return Vec::new();
    }
    let mut outer = color;
    outer.a = (0.14 * intensity * t).clamp(0.0, 0.45);
    let mut inner = color;
    inner.a = (0.24 * intensity * t).clamp(0.0, 0.55);
    vec![
        BoxShadow {
            color: outer,
            offset: point(px(0.), px(2.0 * t)),
            blur_radius: px(16.0 * t),
            spread_radius: px(1.5 * t),
        },
        BoxShadow {
            color: inner,
            offset: point(px(0.), px(0.)),
            blur_radius: px(6.0 * t),
            spread_radius: px(0.5 * t),
        },
    ]
}

/// Floating background + border + glow layer placed inside a fixed-size `relative()` button
/// so hover expansion never alters layout box bounds or shifts neighboring elements.
pub fn hover_pill_layer(
    hover_t: f32,
    grow_px: f32,
    radius: Pixels,
    bg: Hsla,
    border: Hsla,
    glow_color: Hsla,
    glow_intensity: f32,
) -> Div {
    let grow = lerp_f32(0.0, grow_px, hover_t);
    div()
        .absolute()
        .top(px(-grow))
        .bottom(px(-grow))
        .left(px(-grow))
        .right(px(-grow))
        .rounded(radius)
        .bg(bg)
        .border_1()
        .border_color(border)
        .shadow(hover_glow(glow_color, hover_t, glow_intensity))
}

#[derive(Debug, Clone, Copy)]
pub struct DisplayMetrics {
    pub vw: f32,
    pub vh: f32,
    pub scale: f32,
    pub page_pad_x: f32,
    pub section_gap: f32,
    pub nav_height: f32,
    pub nav_pill_h: f32,
    pub hero_height: f32,
    pub details_hero_height: f32,
    pub cw_card_w: f32,
    pub cw_card_h: f32,
    pub rec_card_w: f32,
    pub rec_card_h: f32,
    pub poster_cols: u16,
    pub poster_card_h: f32,
    pub wide_cols: u16,
    pub wide_card_h: f32,
    pub btn_h: f32,
    pub btn_px: f32,
    pub circle_btn: f32,
    pub section_title_px: f32,
    pub card_title_px: f32,
    pub card_sub_px: f32,
}

impl DisplayMetrics {
    pub fn s(&self, base_px: f32) -> f32 {
        (base_px * self.scale).round()
    }

    pub fn compute(
        vw: f32,
        vh: f32,
        ui_scale: crate::backend::models::UiScaleMode,
    ) -> Self {
        let scale = ui_scale.factor(vw).clamp(0.80, 1.45);

        let page_pad_x = (32.0 * scale).clamp(20.0, 56.0);
        let section_gap = (28.0 * scale).round();
        let nav_height = (68.0 * scale).round();
        let nav_pill_h = (34.0 * scale).round();

        // Hero banner fills most of the viewport while keeping the first slider peeking clearly
        let hero_peek = (205.0 * scale).clamp(155.0, 290.0);
        let hero_height = (vh - hero_peek).max(460.0).round();

        let details_peek = (172.0 * scale).clamp(135.0, 240.0);
        let details_hero_height = (vh - details_peek).max(480.0).round();

        // Continue Watching and poster grids scale proportionally so changing resolution scale
        // visibly adjusts card count, size, typography, and spacing.
        let usable_w = (vw - page_pad_x * 2.0).max(720.0);
        let cw_gap = (18.0 * scale).round();
        let cw_visible = (usable_w / (385.0 * scale)).clamp(2.2, 5.4);
        let cw_card_w = ((usable_w - cw_gap * (cw_visible - 1.0)) / cw_visible)
            .clamp(250.0, 620.0)
            .round();
        let cw_card_h = (cw_card_w * 9.0 / 16.0).round();

        let target_poster_w = (225.0 * scale).clamp(160.0, 360.0);
        let poster_cols = (usable_w / target_poster_w)
            .floor()
            .clamp(3.0, 8.0) as u16;
        let poster_gap = (18.0 * scale).round();
        let grid_col_w = ((usable_w - poster_gap * (poster_cols as f32 - 1.0))
            / poster_cols as f32)
            .max(120.0);
        let poster_card_h = (grid_col_w * 1.5).round();

        let rec_visible = (poster_cols as f32 - 0.35).max(2.6);
        let rec_card_w = ((usable_w - poster_gap * (rec_visible.floor())) / rec_visible)
            .clamp(165.0, 390.0)
            .round();
        let rec_card_h = (rec_card_w * 1.5).round();

        let wide_cols = (usable_w / (345.0 * scale).clamp(240.0, 520.0))
            .floor()
            .clamp(2.0, 6.0) as u16;
        let wide_col_w =
            ((usable_w - poster_gap * (wide_cols as f32 - 1.0)) / wide_cols as f32).max(180.0);
        let wide_card_h = (wide_col_w * (9.0 / 16.0)).round();

        Self {
            vw,
            vh,
            scale,
            page_pad_x: page_pad_x.round(),
            section_gap,
            nav_height,
            nav_pill_h,
            hero_height,
            details_hero_height,
            cw_card_w,
            cw_card_h,
            rec_card_w,
            rec_card_h,
            poster_cols,
            poster_card_h,
            wide_cols,
            wide_card_h,
            btn_h: (40.0 * scale).round(),
            btn_px: (24.0 * scale).round(),
            circle_btn: (40.0 * scale).round(),
            section_title_px: (20.0 * scale).round(),
            card_title_px: (14.0 * scale).round(),
            card_sub_px: (11.5 * scale).round(),
        }
    }
}

pub fn format_runtime_hm(duration_minutes: i64) -> String {
    if duration_minutes <= 0 {
        return String::new();
    }
    let hours = duration_minutes / 60;
    let mins = duration_minutes % 60;
    if hours > 0 {
        format!("{}h {}m", hours, mins)
    } else {
        format!("{}m", mins)
    }
}

pub fn format_duration_colon(total_seconds: i64) -> String {
    if total_seconds <= 0 {
        return "0:00".to_string();
    }
    let hours = total_seconds / 3600;
    let mins = (total_seconds % 3600) / 60;
    let secs = total_seconds % 60;
    if hours > 0 {
        format!("{}:{:02}:{:02}", hours, mins, secs)
    } else {
        format!("{}:{:02}", mins, secs)
    }
}

pub fn format_end_time(remaining_seconds: i64) -> String {
    if remaining_seconds <= 0 {
        return String::new();
    }
    let end = Local::now() + chrono::Duration::seconds(remaining_seconds);
    end.format("Ends at %-I:%M %P").to_string()
}

pub fn format_ticks_hms(ticks: i64) -> String {
    let total_secs = (ticks / 10_000_000).max(0);
    format_duration_colon(total_secs)
}

pub fn format_bytes(bytes: Option<i64>) -> String {
    let Some(b) = bytes else {
        return "Unknown".to_string();
    };
    if b <= 0 {
        return "0 B".to_string();
    }
    let gb = b as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 1.0 {
        return format!("{:.2} GB", gb);
    }
    let mb = b as f64 / (1024.0 * 1024.0);
    if mb >= 1.0 {
        return format!("{:.1} MB", mb);
    }
    let kb = b as f64 / 1024.0;
    format!("{:.0} KB", kb)
}

pub fn format_kbps(bitrate: Option<i64>) -> String {
    let Some(bps) = bitrate else {
        return "—".to_string();
    };
    if bps <= 0 {
        return "—".to_string();
    }
    let mbps = bps as f64 / 1_000_000.0;
    if mbps >= 1.0 {
        format!("{:.1} Mbps", mbps)
    } else {
        format!("{} kbps", bps / 1000)
    }
}

pub fn format_relative_iso(iso: &str) -> String {
    let Ok(dt) = DateTime::parse_from_rfc3339(iso) else {
        return iso.to_string();
    };
    let local: DateTime<Local> = dt.with_timezone(&Local);
    let diff = Local::now().signed_duration_since(local);
    if diff.num_seconds() < 60 {
        "Just now".to_string()
    } else if diff.num_minutes() < 60 {
        format!("{}m ago", diff.num_minutes())
    } else if diff.num_hours() < 24 {
        format!("{}h ago", diff.num_hours())
    } else if diff.num_days() < 30 {
        format!("{}d ago", diff.num_days())
    } else {
        local.format("%b %d, %Y").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::models::UiScaleMode;

    #[test]
    fn display_metrics_scales_hero_cards_and_targets_across_presets() {
        let m_compact = DisplayMetrics::compute(1920.0, 1080.0, UiScaleMode::Compact);
        let m_std = DisplayMetrics::compute(1920.0, 1080.0, UiScaleMode::Standard);
        let m_large = DisplayMetrics::compute(1920.0, 1080.0, UiScaleMode::Large);
        let m_xl = DisplayMetrics::compute(1920.0, 1080.0, UiScaleMode::ExtraLarge);
        let desktop_900 = DisplayMetrics::compute(1440.0, 900.0, UiScaleMode::Auto);

        assert!(desktop_900.hero_height > 660.0 && desktop_900.hero_height < 740.0);
        assert!(m_std.rec_card_w >= 210.0);
        assert!(m_std.cw_card_w >= 340.0);

        // Each UI scale step produces a clear monotonic progression across UI metrics
        assert!(m_compact.btn_h < m_std.btn_h);
        assert!(m_std.btn_h < m_large.btn_h);
        assert!(m_large.btn_h < m_xl.btn_h);
        assert!(m_compact.nav_pill_h < m_std.nav_pill_h && m_std.nav_pill_h < m_xl.nav_pill_h);
        assert!(m_compact.card_title_px < m_std.card_title_px && m_std.card_title_px < m_xl.card_title_px);
        assert!(m_compact.cw_card_w < m_std.cw_card_w && m_std.cw_card_w < m_xl.cw_card_w);
        assert!(m_compact.poster_cols > m_xl.poster_cols);
    }

    #[test]
    fn hover_glow_scales_smoothly_and_is_empty_at_rest() {
        assert!(hover_glow(colors::white(), 0.0, 1.0).is_empty());
        assert!(hover_glow(colors::white(), 0.005, 1.0).is_empty());

        let mid = hover_glow(colors::white(), 0.5, 1.0);
        let full = hover_glow(colors::white(), 1.0, 1.0);
        assert_eq!(mid.len(), 2);
        assert_eq!(full.len(), 2);
        assert!(f32::from(full[0].blur_radius) > f32::from(mid[0].blur_radius));
        assert!(full[0].color.a > mid[0].color.a);
    }
}
