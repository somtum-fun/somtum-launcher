//! settings.json: the same file and keys as the Python launcher (and keys this one doesn't know are kept).

use serde_json::{Map, Value};

use crate::config::{root, settings_file};

#[derive(Default, Clone)]
pub struct Settings(pub Map<String, Value>);

impl Settings {
    pub fn load() -> Self {
        std::fs::read(settings_file())
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| match v {
                Value::Object(m) => Some(Settings(m)),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(root())?;
        let path = settings_file();
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&self.0).unwrap_or_else(|_| "{}".into()))?;
        std::fs::rename(tmp, path)
    }

    /// A string setting (None when missing, empty or not a string).
    pub fn str(&self, key: &str) -> Option<String> {
        match self.0.get(key) {
            Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        }
    }

    /// A setting that is on when it is truthy, as Python saw it.
    pub fn flag(&self, key: &str) -> bool {
        match self.0.get(key) {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_f64() != Some(0.0),
            Some(Value::String(s)) => !s.is_empty(),
            Some(Value::Array(a)) => !a.is_empty(),
            Some(Value::Object(o)) => !o.is_empty(),
        }
    }

    /// The zip URL a legacy build was last unpacked from.
    pub fn legacy_installed(&self, build: &str) -> Option<String> {
        self.0.get("legacy_installed")?.get(build)?.as_str().map(String::from)
    }

    pub fn set_legacy_installed(&mut self, build: &str, url: &str) {
        let entry = self.0.entry("legacy_installed").or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        entry.as_object_mut().unwrap().insert(build.to_string(), Value::String(url.to_string()));
    }
}

/// Sets a few settings (None removes one), keeping the rest as they are on disk.
pub fn change(values: &[(&str, Option<Value>)]) -> std::io::Result<()> {
    let mut settings = Settings::load();
    for (key, value) in values {
        match value {
            None => {
                settings.0.remove(*key);
            }
            Some(v) => {
                settings.0.insert(key.to_string(), v.clone());
            }
        }
    }
    settings.save()
}

pub fn set_str(key: &str, value: &str) -> std::io::Result<()> {
    change(&[(key, Some(Value::String(value.to_string())))])
}
