//! The app's language. Kotlin writes its texts in English too and looks them up in what
//! [`CrustyCore::language`] gives it, so both apps share one translation.

use std::collections::HashMap;

use crustyfin_core::cache::CacheManager;
use crustyfin_core::i18n;

use crate::{CrustyCore, Result, blocking};

const SETTING: &str = "ui_language";

#[derive(Debug, Clone, uniffi::Record)]
pub struct LanguageChoice {
    pub code: String,
    /// In the language itself.
    pub name: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Language {
    /// The code of the language chosen in the app. `None`: it follows the device.
    pub chosen: Option<String>,
    pub choices: Vec<LanguageChoice>,
    /// The texts of the language in use, by the English. Empty for English.
    pub texts: HashMap<String, String>,
}

fn chosen(cache: &CacheManager) -> Option<i18n::Language> {
    let code = cache.get_setting(SETTING).ok().flatten()?;
    i18n::Language::from_code(&code)
}

/// The language to use on a device set to `device`, a code such as "fr" or "pt".
pub(crate) fn in_use(cache: &CacheManager, device: &str) -> i18n::Language {
    chosen(cache)
        .or_else(|| i18n::Language::from_locale(device))
        .unwrap_or(i18n::Language::English)
}

#[uniffi::export]
impl CrustyCore {
    /// Use the language chosen in the app, or else the device's.
    pub async fn language(&self, device: String) -> Result<Language> {
        let store = self.store.clone();
        blocking(move || {
            let language = in_use(store.cache(), &device);
            if language != i18n::language() {
                store.set_language(language);
            }
            let choice = |l: i18n::Language| LanguageChoice {
                code: l.code().into(),
                name: l.native_name().into(),
            };
            Ok(Language {
                chosen: chosen(store.cache()).map(|l| l.code().into()),
                choices: i18n::Language::ALL.map(choice).into(),
                texts: i18n::strings()
                    .iter()
                    .map(|(en, text)| (en.to_string(), text.to_string()))
                    .collect(),
            })
        })
        .await
    }

    /// Choose a language, or `None` to follow the device. [`Self::language`] then puts it to use.
    pub async fn set_language(&self, code: Option<String>) -> Result<()> {
        let cache = self.store.cache().clone();
        blocking(move || cache.set_setting(SETTING, code.as_deref().unwrap_or_default())).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn the_choice_in_the_app_comes_before_the_devices_language() {
        let secrets = Arc::new(crustyfin_core::secrets::PlainStore);
        let cache = CacheManager::new_in_memory_with_secrets(std::env::temp_dir(), secrets);
        let cache = cache.unwrap();
        assert_eq!(in_use(&cache, "fr"), i18n::Language::French);
        assert_eq!(in_use(&cache, "pt"), i18n::Language::BrazilianPortuguese);
        assert_eq!(in_use(&cache, "de"), i18n::Language::English);
        cache.set_setting(SETTING, "en").unwrap();
        assert_eq!(in_use(&cache, "fr"), i18n::Language::English);
        cache.set_setting(SETTING, "").unwrap();
        assert_eq!(in_use(&cache, "fr"), i18n::Language::French);
    }
}
