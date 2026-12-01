//! data.pack: a zip with pack.json (version), data.json and the icons.

use crate::model::Data;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};

/// The pack layout this program understands.
pub const FORMAT: u32 = 1;
/// No file in a pack is anywhere near this; a larger one is damaged or hostile.
const LIMIT: u64 = 16 * 1024 * 1024;
/// The whole pack, today about 6 MB.
const PACK_LIMIT: u64 = 128 * 1024 * 1024;

#[derive(Deserialize, Clone, Debug)]
pub struct Manifest {
    pub format: u32,
    pub version: String,
}

pub struct Pack {
    pub version: String,
    pub data: Data,
    /// PNG bytes by the name items use, decoded only when shown.
    pub icons: HashMap<String, Vec<u8>>,
}

pub fn load(path: &Path) -> Result<Pack, String> {
    from_bytes(&bytes(path)?)
}

pub fn bytes(path: &Path) -> Result<Vec<u8>, String> {
    let cannot = |e: io::Error| format!("Cannot open {}: {e}", path.display());
    let mut bytes = Vec::new();
    File::open(path).map_err(cannot)?.take(PACK_LIMIT + 1).read_to_end(&mut bytes).map_err(cannot)?;
    if bytes.len() as u64 > PACK_LIMIT {
        return Err("That file is too large to be a data pack.".into());
    }
    Ok(bytes)
}

/// Replaces the pack the program reads. The one before stays beside it as data.pack.previous.
pub fn install(bytes: &[u8], path: &Path) -> Result<(), String> {
    let failed = |e: io::Error| {
        format!("The data pack could not be replaced: {e}. Keep Wiki Tracker in a folder you can write to.")
    };
    if path.exists() {
        let mut previous = path.as_os_str().to_owned();
        previous.push(".previous");
        std::fs::copy(path, PathBuf::from(previous)).map_err(failed)?;
    }
    crate::store::replace(path, bytes).map_err(failed)
}

pub fn from_bytes(bytes: &[u8]) -> Result<Pack, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("The data pack is damaged: {e}"))?;
    let mut read = |name: &str| -> Result<Vec<u8>, String> {
        let entry = zip.by_name(name).map_err(|_| format!("The data pack has no {name}."))?;
        let mut bytes = Vec::new();
        entry
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("The data pack is damaged ({name}): {e}"))?;
        if bytes.len() as u64 > LIMIT {
            return Err(format!("{name} in the data pack is too large."));
        }
        Ok(bytes)
    };

    let manifest: Manifest = serde_json::from_slice(&read("pack.json")?)
        .map_err(|e| format!("The data pack description is unreadable: {e}"))?;
    if manifest.format != FORMAT {
        return Err(format!(
            "This data pack uses layout {}, this program reads layout {FORMAT}. Update the program.",
            manifest.format
        ));
    }
    let data: Data = serde_json::from_slice(&read("data.json")?)
        .map_err(|e| format!("The data in the pack is unreadable: {e}"))?;
    check(&data)?;

    let mut icons = HashMap::new();
    let names: HashSet<&str> = data
        .sets
        .iter()
        .flat_map(|s| s.items.iter())
        .map(|i| i.icon.as_str())
        .filter(|n| !n.is_empty())
        .collect();
    for name in names {
        // A missing picture is shown as an empty box, not an error.
        if let Ok(bytes) = read(name) {
            icons.insert(name.to_string(), bytes);
        }
    }
    Ok(Pack { version: manifest.version, data, icons })
}

/// Progress is stored by ID, so IDs must be there and unique.
fn check(data: &Data) -> Result<(), String> {
    if data.sets.is_empty() {
        return Err("The data pack has no collection sets.".into());
    }
    let mut sets = HashSet::new();
    let mut items = HashSet::new();
    for set in &data.sets {
        if !sets.insert(set.id) || i32::try_from(set.id).is_err() {
            return Err(format!("The data pack has a bad set ID: {}.", set.id));
        }
        for item in &set.items {
            if !items.insert(item.id) || i32::try_from(item.id).is_err() {
                return Err(format!("The data pack has a bad item ID: {}.", item.id));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn write(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("wikitracker-test-{}-{name}.pack", std::process::id()));
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        for (entry, text) in files {
            zip.start_file(*entry, SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    const GOOD: &str = r#"{"effects":["Exp"],"default_effects":["Exp"],"guide":[],
        "sets":[{"id":1,"name":"S","tag":null,"effects":[],"items":[{"id":2,"icon":"icons/a.png"}]}]}"#;

    fn error(path: &Path) -> String {
        load(path).err().expect("should be refused")
    }

    #[test]
    fn reads_a_pack_and_tolerates_a_missing_icon() {
        let path = write("good", &[("pack.json", r#"{"format":1,"version":"v1"}"#), ("data.json", GOOD)]);
        let pack = load(&path).unwrap();
        assert_eq!((pack.version.as_str(), pack.data.sets.len(), pack.icons.len()), ("v1", 1, 0));
    }

    #[test]
    fn installing_keeps_the_pack_before() {
        let old = write("install", &[("pack.json", r#"{"format":1,"version":"old"}"#), ("data.json", GOOD)]);
        let new = write("incoming", &[("pack.json", r#"{"format":1,"version":"new"}"#), ("data.json", GOOD)]);
        install(&bytes(&new).unwrap(), &old).unwrap();
        assert_eq!(load(&old).unwrap().version, "new");
        let mut previous = old.clone().into_os_string();
        previous.push(".previous");
        assert_eq!(load(Path::new(&previous)).unwrap().version, "old");
        assert!(install(b"x", &old.join("no").join("folder.pack")).unwrap_err().contains("write to"));
    }

    #[test]
    fn refuses_damaged_and_unknown_packs() {
        let newer = write("newer", &[("pack.json", r#"{"format":2,"version":"v"}"#), ("data.json", GOOD)]);
        assert!(error(&newer).contains("Update the program"));
        let empty = write("empty", &[("pack.json", r#"{"format":1,"version":"v"}"#)]);
        assert!(error(&empty).contains("no data.json"));
        let twice = GOOD.replace("\"items\":[", "\"items\":[{\"id\":2},");
        let twice = write("twice", &[("pack.json", r#"{"format":1,"version":"v"}"#), ("data.json", &twice)]);
        assert!(error(&twice).contains("bad item ID"));
        let junk = std::env::temp_dir().join(format!("wikitracker-test-{}-junk.pack", std::process::id()));
        std::fs::write(&junk, "not a zip").unwrap();
        assert!(error(&junk).contains("damaged"));
        assert!(error(Path::new("no-such.pack")).contains("Cannot open"));
    }
}
