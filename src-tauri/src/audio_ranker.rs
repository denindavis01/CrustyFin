use crate::models::{MediaItem, MediaStreamTrack};

pub fn normalize_language_code(raw: &str) -> String {
    let lower = raw.trim().to_lowercase();
    match lower.as_str() {
        "en" | "eng" | "english" => "eng".to_string(),
        "ja" | "jpn" | "japanese" => "jpn".to_string(),
        "fr" | "fre" | "fra" | "french" => "fre".to_string(),
        "es" | "spa" | "spanish" => "spa".to_string(),
        "de" | "ger" | "deu" | "german" => "ger".to_string(),
        "it" | "ita" | "italian" => "ita".to_string(),
        "ko" | "kor" | "korean" => "kor".to_string(),
        "zh" | "zho" | "chi" | "chinese" => "chi".to_string(),
        "ru" | "rus" | "russian" => "rus".to_string(),
        "ml" | "mal" | "malayalam" => "mal".to_string(),
        "hi" | "hin" | "hindi" => "hin".to_string(),
        "ta" | "tam" | "tamil" => "tam".to_string(),
        "te" | "tel" | "telugu" => "tel".to_string(),
        "fa" | "fas" | "per" | "persian" => "per".to_string(),
        "ar" | "ara" | "arabic" => "ara".to_string(),
        _ => lower,
    }
}

pub fn detect_native_language_codes(item: &MediaItem) -> Vec<String> {
    let mut codes = Vec::new();
    let locations = item.production_locations.as_deref().unwrap_or(&[]);
    for loc in locations {
        let loc_l = loc.to_lowercase();
        if loc_l.contains("japan") {
            codes.push("jpn".to_string());
        } else if loc_l.contains("france") {
            codes.push("fre".to_string());
        } else if loc_l.contains("germany") {
            codes.push("ger".to_string());
        } else if loc_l.contains("spain") || loc_l.contains("mexico") {
            codes.push("spa".to_string());
        } else if loc_l.contains("korea") {
            codes.push("kor".to_string());
        } else if loc_l.contains("china") || loc_l.contains("hong kong") || loc_l.contains("taiwan") {
            codes.push("chi".to_string());
        } else if loc_l.contains("iran") {
            codes.push("per".to_string());
        } else if loc_l.contains("india") {
            codes.push("hin".to_string());
            codes.push("mal".to_string());
            codes.push("tam".to_string());
        } else if loc_l.contains("united states") || loc_l.contains("united kingdom") || loc_l.contains("canada") || loc_l.contains("australia") {
            codes.push("eng".to_string());
        }
    }

    if codes.is_empty() {
        codes.push("eng".to_string());
    }
    codes
}

pub fn score_audio_track(
    track: &MediaStreamTrack,
    preferred_lang: &str,
    native_codes: &[String],
) -> i32 {
    let mut score = 0;
    let track_lang = track.language.as_deref().map(normalize_language_code).unwrap_or_default();
    let pref_norm = normalize_language_code(preferred_lang);

    // 1. Language matching
    if pref_norm == "original" {
        if native_codes.iter().any(|c| *c == track_lang) {
            score += 1000;
        }
    } else if pref_norm != "any" && !pref_norm.is_empty() && track_lang == pref_norm {
        score += 1200;
    }

    // 2. Channel count (surround sound priority)
    let channels = track.channels.unwrap_or(2);
    if channels >= 8 {
        score += 300; // 7.1
    } else if channels >= 6 {
        score += 200; // 5.1
    } else if channels >= 2 {
        score += 50;  // Stereo
    }

    // 3. Codec fidelity
    let codec_l = track.codec.to_lowercase();
    if codec_l.contains("truehd") || codec_l.contains("dts-hd") || codec_l.contains("flac") {
        score += 150;
    } else if codec_l.contains("eac3") || codec_l.contains("atmos") {
        score += 100;
    } else if codec_l.contains("ac3") || codec_l.contains("dts") {
        score += 80;
    } else if codec_l.contains("aac") {
        score += 60;
    }

    // 4. Default flag bonus
    if track.is_default.unwrap_or(false) {
        score += 20;
    }

    // Penalty for commentary
    let title_l = track.display_title.as_deref().unwrap_or("").to_lowercase();
    if title_l.contains("commentary") || title_l.contains("description") {
        score -= 800;
    }

    score
}

pub fn select_preferred_audio_track(
    tracks: &[MediaStreamTrack],
    preferred_lang: &str,
    native_codes: &[String],
) -> Option<i32> {
    let audio_tracks: Vec<&MediaStreamTrack> = tracks
        .iter()
        .filter(|t| t.stream_type.eq_ignore_ascii_case("Audio"))
        .collect();

    if audio_tracks.is_empty() {
        return None;
    }

    let mut best_track = audio_tracks[0];
    let mut best_score = score_audio_track(best_track, preferred_lang, native_codes);

    for &t in audio_tracks.iter().skip(1) {
        let s = score_audio_track(t, preferred_lang, native_codes);
        if s > best_score {
            best_score = s;
            best_track = t;
        }
    }

    Some(best_track.index)
}

pub fn select_preferred_subtitle_track(
    tracks: &[MediaStreamTrack],
    mode: &str,
    preferred_lang: &str,
    selected_audio_lang: Option<&str>,
) -> Option<i32> {
    if mode == "off" {
        return None;
    }

    let sub_tracks: Vec<&MediaStreamTrack> = tracks
        .iter()
        .filter(|t| t.stream_type.eq_ignore_ascii_case("Subtitle"))
        .collect();

    if sub_tracks.is_empty() {
        return None;
    }

    let pref_norm = normalize_language_code(preferred_lang);
    let audio_lang_norm = selected_audio_lang.map(normalize_language_code);

    // If mode is forced, look for forced subtitle matching preferred language
    if mode == "forced" {
        for t in &sub_tracks {
            let t_lang = t.language.as_deref().map(normalize_language_code).unwrap_or_default();
            if t.is_forced.unwrap_or(false) && (t_lang == pref_norm || pref_norm == "any") {
                return Some(t.index);
            }
        }
        return None;
    }

    // Mode is "always": prefer non-forced subtitles in preferred language
    for t in &sub_tracks {
        let t_lang = t.language.as_deref().map(normalize_language_code).unwrap_or_default();
        if !t.is_forced.unwrap_or(false) && t_lang == pref_norm {
            return Some(t.index);
        }
    }

    // Fallback: any subtitle in preferred language
    for t in &sub_tracks {
        let t_lang = t.language.as_deref().map(normalize_language_code).unwrap_or_default();
        if t_lang == pref_norm {
            return Some(t.index);
        }
    }

    // If audio is in a foreign language and user prefers English/native, pick first default sub
    if let Some(alang) = audio_lang_norm {
        if alang != pref_norm {
            for t in &sub_tracks {
                if t.is_default.unwrap_or(false) {
                    return Some(t.index);
                }
            }
            return Some(sub_tracks[0].index);
        }
    }

    None
}
