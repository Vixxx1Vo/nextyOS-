use std::{env, fs, path::{Path, PathBuf}};

#[derive(Debug, Clone)]
pub struct Catalog {
    language: String,
    entries: Vec<(String, String)>,
}

impl Catalog {
    pub fn load(language: &str, directory: impl AsRef<Path>) -> Result<Self, String> {
        let language = match language { "en" | "zh" | "ru" | "de" => language, _ => "en" };
        let path = directory.as_ref().join(format!("{language}.toml"));
        let source = fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let mut entries = Vec::new();
        let mut declared_language = None;
        for (line_no, raw) in source.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') { continue; }
            let (key, value) = line.split_once('=')
                .ok_or_else(|| format!("{}:{}: expected key = \"value\"", path.display(), line_no + 1))?;
            let key = key.trim();
            let value = value.trim();
            if key.is_empty() || !value.starts_with('"') || !value.ends_with('"') || value.len() < 2 {
                return Err(format!("{}:{}: unsupported TOML value", path.display(), line_no + 1));
            }
            let decoded = value[1..value.len()-1].replace("\\n", "\n").replace("\\\"", "\"").replace("\\\\", "\\");
            if key == "language" { declared_language = Some(decoded); }
            else { entries.push((key.to_owned(), decoded)); }
        }
        Ok(Self { language: declared_language.unwrap_or_else(|| language.to_owned()), entries })
    }

    pub fn language(&self) -> &str { &self.language }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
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
        .unwrap_or_else(|_| Catalog { language: "English".into(), entries: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats_dynamic_paths_without_translation() {
        let c = Catalog { language: "Русский".into(), entries: vec![("failed".into(), "Не удалось открыть {path}".into())] };
        assert_eq!(c.format("failed", &[("path", "/dev/accel/accel0")]), "Не удалось открыть /dev/accel/accel0");
    }
}
