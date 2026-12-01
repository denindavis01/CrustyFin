use anyhow::Result;
use gpui::{AssetSource, SharedString};
use rust_embed::RustEmbed;
use std::borrow::Cow;

#[derive(RustEmbed)]
#[folder = "assets"]
pub struct EmbeddedAssets;

impl AssetSource for EmbeddedAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }
        Ok(Self::get(path).map(|f| f.data))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let prefix = if path.is_empty() || path.ends_with('/') {
            path.to_string()
        } else {
            format!("{path}/")
        };
        Ok(Self::iter()
            .filter(|entry| entry.starts_with(&prefix))
            .map(SharedString::from)
            .collect())
    }
}

pub fn load_bundled_fonts(cx: &mut gpui::App) {
    let font_paths = [
        "fonts/Outfit-400.ttf",
        "fonts/Outfit-500.ttf",
        "fonts/Outfit-600.ttf",
        "fonts/Outfit-700.ttf",
        "fonts/Outfit-800.ttf",
        "fonts/Outfit-900.ttf",
        "fonts/JetBrainsMono-400.ttf",
        "fonts/JetBrainsMono-500.ttf",
        "fonts/JetBrainsMono-700.ttf",
        "fonts/JetBrainsMono-800.ttf",
    ];
    let mut fonts = Vec::new();
    for path in font_paths {
        if let Some(file) = EmbeddedAssets::get(path) {
            fonts.push(file.data);
        } else {
            log::warn!("Missing embedded font: {}", path);
        }
    }
    if !fonts.is_empty() {
        if let Err(err) = cx.text_system().add_fonts(fonts) {
            log::warn!("Failed to register bundled fonts: {err:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::EmbeddedAssets;
    use crate::ui::icons::IconName;

    #[test]
    fn embeds_player_skip_icons() {
        assert!(EmbeddedAssets::get(IconName::Rewind10.asset_path()).is_some());
        assert!(EmbeddedAssets::get(IconName::Forward10.asset_path()).is_some());
    }
}
