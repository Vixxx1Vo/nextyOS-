use std::{collections::BTreeMap, env, fs, path::{Path, PathBuf}};

#[derive(Debug, Clone)]
pub struct Catalog {
    language: String,
    entries: BTreeMap<String, String>,
}

fn decode_basic_string(value: &str) -> Result<String, String> {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() < 2 || chars[0] != '"' || chars[chars.len() - 1] != '"' {
        return Err("expected a TOML basic string".into());
    }
    let mut out = String::new();
    let mut i = 1;
    while i + 1 < chars.len() {
        let ch = chars[i];
        if ch == '"' { return Err("unescaped quote in TOML string".into()); }
        if ch != '\\' {
            if ch.is_control() { return Err("unescaped control character in TOML string".into()); }
            out.push(ch);
            i += 1;
            continue;
        }
        i += 1;
        if i + 1 > chars.len() { return Err("incomplete TOML escape".into()); }
        match chars[i] {
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            'b' => out.push('\u{0008}'),
            't' => out.push('\t'),
            'n' => out.push('\n'),
            'f' => out.push('\u{000C}'),
            'r' => out.push('\r'),
            'u' | 'U' => {
                let digits = if chars[i] == 'u' { 4 } else { 8 };
                if i + digits >= chars.len() { return Err("short Unicode escape".into()); }
                let mut scalar = 0u32;
                for ch in &chars[i + 1..=i + digits] {
                    scalar = scalar.checked_mul(16).ok_or("Unicode escape overflow")?;
                    scalar += ch.to_digit(16).ok_or("invalid Unicode escape")?;
                }
                out.push(char::from_u32(scalar).ok_or("invalid Unicode scalar")?);
                i += digits;
            }
            _ => return Err(format!("unsupported TOML escape: \\{}", chars[i])),
        }
        i += 1;
    }
    Ok(out)
}

fn parse_document(source: &str) -> Result<BTreeMap<String, String>, String> {
    let mut entries = BTreeMap::new();
    for (line_no, raw) in source.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') { continue; }
        let Some((key, raw_value)) = line.split_once('=') else {
            return Err(format!("line {}: expected key = value", line_no + 1));
        };
        let key = key.trim();
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            return Err(format!("line {}: invalid bare TOML key", line_no + 1));
        }
        let value = raw_value.trim();
        let mut quoted = false;
        let mut escaped = false;
        let mut end = None;
        for (index, ch) in value.char_indices() {
            if escaped { escaped = false; continue; }
            if ch == '\\' && quoted { escaped = true; continue; }
            if ch == '"' { quoted = !quoted; if !quoted { end = Some(index + 1); } }
            if ch == '#' && !quoted { break; }
        }
        let end = end.ok_or_else(|| format!("line {}: expected a quoted TOML string", line_no + 1))?;
        let trailing = value[end..].trim();
        if !trailing.is_empty() && !trailing.starts_with('#') {
            return Err(format!("line {}: unexpected characters after TOML string", line_no + 1));
        }
        let decoded = decode_basic_string(&value[..end])
            .map_err(|e| format!("line {}: {e}", line_no + 1))?;
        if entries.insert(key.to_owned(), decoded).is_some() {
            return Err(format!("line {}: duplicate TOML key {key}", line_no + 1));
        }
    }
    Ok(entries)
}

impl Catalog {
    pub fn load(language: &str, directory: impl AsRef<Path>) -> Result<Self, String> {
        let language = match language { "en" | "zh" | "ru" | "de" => language, _ => "en" };
        let path = directory.as_ref().join(format!("{language}.toml"));
        let source = fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let mut entries = parse_document(&source)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let declared_language = entries.remove("language").unwrap_or_else(|| language.to_owned());
        Ok(Self { language: declared_language, entries })
    }

    pub fn language(&self) -> &str { &self.language }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    pub fn format(&self, key: &str, values: &[(&str, &str)]) -> String {
        let mut result = self.get(key).unwrap_or(key).to_owned();
        for (name, value) in values {
            result = result.replace(&format!("{{{name}}}"), value);
        }
        result
    }
}

pub fn system_catalog() -> Catalog {
    let language = env::var("NEXTYOS_LANG")
        .ok()
        .or_else(|| fs::read_to_string("/etc/nextyos/language").ok().map(|s| s.trim().to_owned()))
        .unwrap_or_else(|| "en".to_owned());
    let dir = env::var_os("NEXTYOS_LOCALES").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/etc/nextyos/locales"));
    Catalog::load(&language, dir).or_else(|_| Catalog::load("en", "/etc/nextyos/locales"))
        .unwrap_or_else(|_| Catalog { language: "English".into(), entries: BTreeMap::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_dynamic_paths_without_translation() {
        let mut entries = BTreeMap::new();
        entries.insert("failed".into(), "Не удалось открыть {path}".into());
        let c = Catalog { language: "Русский".into(), entries };
        assert_eq!(c.format("failed", &[("path", "/dev/accel/accel0")]), "Не удалось открыть /dev/accel/accel0");
    }

    #[test]
    fn parses_all_shipped_locale_files() {
        let files = [
            include_str!("../../../locales/en.toml"),
            include_str!("../../../locales/zh.toml"),
            include_str!("../../../locales/ru.toml"),
            include_str!("../../../locales/de.toml"),
        ];
        for file in files {
            let parsed = parse_document(file).unwrap();
            assert!(parsed.contains_key("language"));
            assert!(parsed.contains_key("boot_ready"));
        }
    }

    #[test]
    fn handles_toml_escapes_and_comments() {
        let parsed = parse_document("language = \"English\" # default\nline = \"first\\nsecond\\u263A\"\n").unwrap();
        assert_eq!(parsed.get("line").unwrap(), "first\nsecond☺");
    }

    #[test]
    fn rejects_duplicate_keys() {
        assert!(parse_document("a = \"one\"\na = \"two\"\n").is_err());
    }
}
