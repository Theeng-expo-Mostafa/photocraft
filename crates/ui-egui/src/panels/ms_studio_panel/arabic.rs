//! Arabic typography helpers for egui: open-source Arabic UI font fallback discovery
//! (`CRAFT_FONT_STORE`, executable-relative `fonts/`, and OS fallbacks) and lightweight
//! zero-dependency Arabic contextual glyph shaping + BiDi visual line reordering.

#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

/// Preferred open-source Arabic UI font filenames in priority order.
#[cfg(not(target_arch = "wasm32"))]
const PREFERRED_ARABIC_FONTS: &[&str] = &[
    "IBMPlexSansArabic-Regular.ttf",
    "IBMPlexSansArabic-Medium.ttf",
    "IBMPlexSansArabic-Bold.ttf",
    "Tajawal-Regular.ttf",
    "Cairo-Regular.ttf",
    "NotoSansArabic-Regular.ttf",
    "Amiri-Regular.ttf",
];

/// Discovers and caches an open-source Arabic UI fallback font once per process.
/// Searches `CRAFT_FONT_STORE`, sibling `fonts/` directories next to the executable,
/// and standard system fallback paths. Returns `None` on WASM or when no font exists.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn ui_arabic_font_bytes() -> Option<(&'static str, Vec<u8>)> {
    static FONT_CACHE: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    let bytes = FONT_CACHE.get_or_init(discover_arabic_font_bytes).as_ref()?;
    Some(("MSStudioArabic", bytes.clone()))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn ui_arabic_font_bytes() -> Option<(&'static str, Vec<u8>)> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn discover_arabic_font_bytes() -> Option<Vec<u8>> {
    for dir in candidate_font_dirs() {
        if let Some(bytes) = load_preferred_font_from_dir(&dir) {
            return Some(bytes);
        }
    }
    for path in system_fallback_paths() {
        if let Ok(bytes) = std::fs::read(&path)
            && is_valid_font_blob(&bytes)
        {
            log::info!("MS Studio Panel loaded Arabic UI fallback font from {}", path.display());
            return Some(bytes);
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn candidate_font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(store) = std::env::var("CRAFT_FONT_STORE") {
        let store_path = PathBuf::from(store);
        dirs.push(store_path.clone());
        dirs.push(store_path.join("custom"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        dirs.push(parent.join("fonts"));
        dirs.push(parent.join("fonts").join("custom"));
        dirs.push(parent.join("studio").join("fonts"));
        dirs.push(parent.join("studio").join("fonts").join("custom"));
        if let Some(grand) = parent.parent() {
            dirs.push(grand.join("fonts"));
            dirs.push(grand.join("fonts").join("custom"));
        }
    }
    dirs
}

#[cfg(not(target_arch = "wasm32"))]
fn load_preferred_font_from_dir(dir: &Path) -> Option<Vec<u8>> {
    if !dir.is_dir() {
        return None;
    }
    for name in PREFERRED_ARABIC_FONTS {
        let candidate = dir.join(name);
        if let Ok(bytes) = std::fs::read(&candidate)
            && is_valid_font_blob(&bytes)
        {
            log::info!("MS Studio Panel loaded Arabic UI font from {}", candidate.display());
            return Some(bytes);
        }
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        let is_font = lower.ends_with(".ttf") || lower.ends_with(".otf");
        if is_font
            && (lower.contains("arabic") || lower.contains("cairo") || lower.contains("tajawal") || lower.contains("amiri"))
            && let Ok(bytes) = std::fs::read(&path)
            && is_valid_font_blob(&bytes)
        {
            log::info!("MS Studio Panel loaded Arabic UI font from {}", path.display());
            return Some(bytes);
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn system_fallback_paths() -> Vec<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        vec![PathBuf::from(r"C:\Windows\Fonts\segoeui.ttf"), PathBuf::from(r"C:\Windows\Fonts\tahoma.ttf"), PathBuf::from(r"C:\Windows\Fonts\arial.ttf")]
    }
    #[cfg(target_os = "macos")]
    {
        vec![PathBuf::from("/System/Library/Fonts/Supplemental/GeezaPro.ttc"), PathBuf::from("/System/Library/Fonts/Supplemental/Arial.ttf")]
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        vec![
            PathBuf::from("/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf"),
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansArabic-Regular.otf"),
            PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
        ]
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn is_valid_font_blob(bytes: &[u8]) -> bool {
    if bytes.len() < 12 {
        return false;
    }
    matches!(&bytes[0..4], b"\x00\x01\x00\x00" | b"OTTO" | b"true" | b"ttcf")
}

/// Shapes Arabic letters into Unicode Presentation Forms-B (connected contextual glyphs +
/// Lam-Alef ligatures) and reorders mixed RTL/LTR lines for clean visual rendering in egui.
pub(crate) fn shape_arabic(input: &str) -> String {
    if !input.chars().any(is_arabic_char) {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len() + 16);
    for (idx, line) in input.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(&shape_line(line));
    }
    out
}

fn shape_line(line: &str) -> String {
    if !line.chars().any(is_arabic_char) {
        return line.to_owned();
    }
    let shaped_chars = shape_contextual_forms(line);
    reorder_rtl_line(&shaped_chars)
}

#[derive(Clone, Copy)]
struct ArabicForms {
    isolated: char,
    final_form: char,
    initial: Option<char>,
    medial: Option<char>,
}

impl ArabicForms {
    const fn dual(isolated: char, final_form: char, initial: char, medial: char) -> Self {
        Self { isolated, final_form, initial: Some(initial), medial: Some(medial) }
    }

    const fn right_only(isolated: char, final_form: char) -> Self {
        Self { isolated, final_form, initial: None, medial: None }
    }

    const fn connects_left(self) -> bool {
        self.initial.is_some()
    }
}

fn lookup_forms(ch: char) -> Option<ArabicForms> {
    use ArabicForms as F;
    Some(match ch {
        '\u{0621}' => F::right_only('\u{FE80}', '\u{FE80}'),                   // Hamza
        '\u{0622}' => F::right_only('\u{FE81}', '\u{FE82}'),                   // Alef Madda
        '\u{0623}' => F::right_only('\u{FE83}', '\u{FE84}'),                   // Alef Hamza Above
        '\u{0624}' => F::right_only('\u{FE85}', '\u{FE86}'),                   // Waw Hamza
        '\u{0625}' => F::right_only('\u{FE87}', '\u{FE88}'),                   // Alef Hamza Below
        '\u{0626}' => F::dual('\u{FE89}', '\u{FE8A}', '\u{FE8B}', '\u{FE8C}'), // Yeh Hamza
        '\u{0627}' => F::right_only('\u{FE8D}', '\u{FE8E}'),                   // Alef
        '\u{0628}' => F::dual('\u{FE8F}', '\u{FE90}', '\u{FE91}', '\u{FE92}'), // Beh
        '\u{0629}' => F::right_only('\u{FE93}', '\u{FE94}'),                   // Teh Marbuta
        '\u{062A}' => F::dual('\u{FE95}', '\u{FE96}', '\u{FE97}', '\u{FE98}'), // Teh
        '\u{062B}' => F::dual('\u{FE99}', '\u{FE9A}', '\u{FE9B}', '\u{FE9C}'), // Theh
        '\u{062C}' => F::dual('\u{FE9D}', '\u{FE9E}', '\u{FE9F}', '\u{FEA0}'), // Jeem
        '\u{062D}' => F::dual('\u{FEA1}', '\u{FEA2}', '\u{FEA3}', '\u{FEA4}'), // Hah
        '\u{062E}' => F::dual('\u{FEA5}', '\u{FEA6}', '\u{FEA7}', '\u{FEA8}'), // Khah
        '\u{062F}' => F::right_only('\u{FEA9}', '\u{FEAA}'),                   // Dal
        '\u{0630}' => F::right_only('\u{FEAB}', '\u{FEAC}'),                   // Thal
        '\u{0631}' => F::right_only('\u{FEAD}', '\u{FEAE}'),                   // Reh
        '\u{0632}' => F::right_only('\u{FEAF}', '\u{FEB0}'),                   // Zain
        '\u{0633}' => F::dual('\u{FEB1}', '\u{FEB2}', '\u{FEB3}', '\u{FEB4}'), // Seen
        '\u{0634}' => F::dual('\u{FEB5}', '\u{FEB6}', '\u{FEB7}', '\u{FEB8}'), // Sheen
        '\u{0635}' => F::dual('\u{FEB9}', '\u{FEBA}', '\u{FEBB}', '\u{FEBC}'), // Sad
        '\u{0636}' => F::dual('\u{FEBD}', '\u{FEBE}', '\u{FEBF}', '\u{FEC0}'), // Dad
        '\u{0637}' => F::dual('\u{FEC1}', '\u{FEC2}', '\u{FEC3}', '\u{FEC4}'), // Tah
        '\u{0638}' => F::dual('\u{FEC5}', '\u{FEC6}', '\u{FEC7}', '\u{FEC8}'), // Zah
        '\u{0639}' => F::dual('\u{FEC9}', '\u{FECA}', '\u{FECB}', '\u{FECC}'), // Ain
        '\u{063A}' => F::dual('\u{FECD}', '\u{FECE}', '\u{FECF}', '\u{FED0}'), // Ghain
        '\u{0640}' => F::dual('\u{0640}', '\u{0640}', '\u{0640}', '\u{0640}'), // Tatweel
        '\u{0641}' => F::dual('\u{FED1}', '\u{FED2}', '\u{FED3}', '\u{FED4}'), // Feh
        '\u{0642}' => F::dual('\u{FED5}', '\u{FED6}', '\u{FED7}', '\u{FED8}'), // Qaf
        '\u{0643}' => F::dual('\u{FED9}', '\u{FEDA}', '\u{FEDB}', '\u{FEDC}'), // Kaf
        '\u{0644}' => F::dual('\u{FEDD}', '\u{FEDE}', '\u{FEDF}', '\u{FEE0}'), // Lam
        '\u{0645}' => F::dual('\u{FEE1}', '\u{FEE2}', '\u{FEE3}', '\u{FEE4}'), // Meem
        '\u{0646}' => F::dual('\u{FEE5}', '\u{FEE6}', '\u{FEE7}', '\u{FEE8}'), // Noon
        '\u{0647}' => F::dual('\u{FEE9}', '\u{FEEA}', '\u{FEEB}', '\u{FEEC}'), // Heh
        '\u{0648}' => F::right_only('\u{FEED}', '\u{FEEE}'),                   // Waw
        '\u{0649}' => F::right_only('\u{FEEF}', '\u{FEF0}'),                   // Alef Maksura
        '\u{064A}' => F::dual('\u{FEF1}', '\u{FEF2}', '\u{FEF3}', '\u{FEF4}'), // Yeh
        '\u{067E}' => F::dual('\u{FB56}', '\u{FB57}', '\u{FB58}', '\u{FB59}'), // Peh
        '\u{0686}' => F::dual('\u{FB7A}', '\u{FB7B}', '\u{FB7C}', '\u{FB7D}'), // Tcheh
        '\u{0698}' => F::right_only('\u{FB8A}', '\u{FB8B}'),                   // Jeh
        '\u{06A9}' => F::dual('\u{FB8E}', '\u{FB8F}', '\u{FB90}', '\u{FB91}'), // Keheh
        '\u{06AF}' => F::dual('\u{FB92}', '\u{FB93}', '\u{FB94}', '\u{FB95}'), // Gaf
        '\u{06CC}' => F::dual('\u{FBFC}', '\u{FBFD}', '\u{FBFE}', '\u{FBFF}'), // Farsi Yeh
        _ => return None,
    })
}

fn lam_alef_ligature(alef: char, prev_connects: bool) -> Option<char> {
    Some(match (alef, prev_connects) {
        ('\u{0622}', false) => '\u{FEF5}',
        ('\u{0622}', true) => '\u{FEF6}',
        ('\u{0623}', false) => '\u{FEF7}',
        ('\u{0623}', true) => '\u{FEF8}',
        ('\u{0625}', false) => '\u{FEF9}',
        ('\u{0625}', true) => '\u{FEFA}',
        ('\u{0627}', false) => '\u{FEFB}',
        ('\u{0627}', true) => '\u{FEFC}',
        _ => return None,
    })
}

fn is_arabic_diacritic(ch: char) -> bool {
    matches!(ch, '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{06D6}'..='\u{06ED}')
}

fn is_arabic_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{0600}'..='\u{06FF}'
            | '\u{0750}'..='\u{077F}'
            | '\u{08A0}'..='\u{08FF}'
            | '\u{FB50}'..='\u{FDFF}'
            | '\u{FE70}'..='\u{FEFF}'
    )
}

fn prev_non_diacritic(chars: &[char], idx: usize) -> Option<char> {
    let mut cursor = idx;
    while cursor > 0 {
        cursor -= 1;
        if !is_arabic_diacritic(chars[cursor]) {
            return Some(chars[cursor]);
        }
    }
    None
}

fn next_non_diacritic_index(chars: &[char], idx: usize) -> Option<usize> {
    let mut cursor = idx + 1;
    while cursor < chars.len() {
        if !is_arabic_diacritic(chars[cursor]) {
            return Some(cursor);
        }
        cursor += 1;
    }
    None
}

fn shape_contextual_forms(line: &str) -> Vec<char> {
    let chars: Vec<char> = line.chars().collect();
    let mut shaped = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\u{0644}'
            && let Some(next_idx) = next_non_diacritic_index(&chars, i)
            && let Some(lig) = lam_alef_ligature(chars[next_idx], prev_non_diacritic(&chars, i).and_then(lookup_forms).is_some_and(ArabicForms::connects_left))
        {
            shaped.push(lig);
            i = next_idx + 1;
            continue;
        }
        if let Some(forms) = lookup_forms(ch) {
            let connect_prev = prev_non_diacritic(&chars, i).and_then(lookup_forms).is_some_and(ArabicForms::connects_left);
            let connect_next = next_non_diacritic_index(&chars, i).is_some_and(|n| lookup_forms(chars[n]).is_some());
            let glyph = match (connect_prev, connect_next, forms.initial, forms.medial) {
                (true, true, _, Some(medial)) => medial,
                (true, _, _, _) => forms.final_form,
                (false, true, Some(initial), _) => initial,
                _ => forms.isolated,
            };
            shaped.push(glyph);
        } else {
            shaped.push(ch);
        }
        i += 1;
    }
    shaped
}

fn is_ltr_token_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '.' | ':' | '/' | '_' | '-' | '#' | '@' | '+' | '=')
}

fn mirror_bracket(ch: char) -> char {
    match ch {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        _ => ch,
    }
}

/// Visual RTL line reordering that keeps embedded Latin/URL/number tokens readable LTR
/// while reversing Arabic/neutral spans for egui's left-to-right glyph painter.
fn reorder_rtl_line(chars: &[char]) -> String {
    let mut runs: Vec<(bool, Vec<char>)> = Vec::new();
    let mut idx = 0;
    while idx < chars.len() {
        if chars[idx].is_ascii_alphanumeric() {
            let start = idx;
            while idx < chars.len() && is_ltr_token_char(chars[idx]) {
                idx += 1;
            }
            // Trim trailing punctuation that belongs to surrounding Arabic prose.
            while idx > start + 1 && matches!(chars[idx - 1], '.' | ':' | '-' | '+') {
                idx -= 1;
            }
            runs.push((false, chars[start..idx].to_vec()));
        } else {
            let start = idx;
            while idx < chars.len() && !chars[idx].is_ascii_alphanumeric() {
                idx += 1;
            }
            let rtl_chunk: Vec<char> = chars[start..idx].iter().rev().map(|&c| mirror_bracket(c)).collect();
            runs.push((true, rtl_chunk));
        }
    }
    let mut out = String::with_capacity(chars.len() * 3);
    for (_, run) in runs.into_iter().rev() {
        for ch in run {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_passes_through_unchanged() {
        let s = "MS Studio Panel - http://127.0.0.1:8080";
        assert_eq!(shape_arabic(s), s);
    }

    #[test]
    fn shapes_lam_alef_ligature_and_connected_forms() {
        let shaped = shape_arabic("مرحبا لا");
        assert!(shaped.contains('\u{FEFB}'), "expected isolated Lam-Alef ligature in {shaped:?}");
        assert!(shaped.contains('\u{FEE3}'), "expected initial Meem in {shaped:?}");
    }

    #[test]
    fn preserves_embedded_url_order_in_rtl_line() {
        let shaped = shape_arabic("اتصال 127.0.0.1:8080 جاهز");
        assert!(shaped.contains("127.0.0.1:8080"), "expected URL kept LTR in {shaped:?}");
    }
}
