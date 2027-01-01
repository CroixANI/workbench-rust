//! `config.json` in the data folder: settings the user may also edit by hand.
//! Today it holds the stage list (`stages`, see `stages.rs`) and the Azure
//! DevOps connection (`azure`, see `azure.rs`).

use serde_json::{json, Value};
use std::fs;
use std::io;
use std::path::Path;

/// The whole file; an empty object when it is missing or unreadable.
pub fn read(home: &Path) -> Value {
    fs::read_to_string(home.join("config.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// Replace one top-level key and keep everything else as it is.
pub fn set(home: &Path, key: &str, value: Value) -> io::Result<()> {
    let mut config = read(home);
    config[key] = value;
    let text = serde_json::to_string_pretty(&config).map_err(io::Error::other)?;
    fs::write(home.join("config.json"), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_a_key_keeps_the_others() {
        let home = std::env::temp_dir().join(format!("workbench-config-{}", crate::util::random_hex(1)));
        fs::create_dir_all(&home).unwrap();
        assert_eq!(read(&home), json!({}));
        fs::write(home.join("config.json"), r#"{"stages": [{"id": "research"}]}"#).unwrap();
        set(&home, "azure", json!({ "project": "P" })).unwrap();
        let config = read(&home);
        assert_eq!(config["stages"][0]["id"], "research");
        assert_eq!(config["azure"]["project"], "P");
        fs::remove_dir_all(&home).unwrap();
    }
}
