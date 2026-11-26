#![allow(dead_code)]

use chrono::{DateTime, Local};
use gpui::{Hsla, Pixels, px, rgba, rgb};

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
