//! Réglages, portefeuilles et mesures, rangés dans %USERPROFILE%\Filon.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

pub fn root() -> PathBuf {
    if let Ok(p) = std::env::var("FILON_HOME") {
        return PathBuf::from(p);
    }
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into())).join("Filon")
}
pub fn miners_dir() -> PathBuf {
    root().join("mineurs")
}
pub fn logs_dir() -> PathBuf {
    root().join("journaux")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Measure {
    pub hr: f64,
    #[serde(default)]
    pub w: f64,
    /// "mesure" (benchmark) ou "manuel"
    pub kind: String,
    #[serde(default)]
    pub miner: Option<String>,
    #[serde(default)]
    pub at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CustomPool {
    pub host: String,
    #[serde(default)]
    pub fee: f64,
    #[serde(default)]
    pub min: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub kwh: f64,
    pub currency: String,
    pub worker: String,
    pub gpu: Option<String>,
    pub cpu: Option<String>,
    /// adresse par identifiant de pièce
    pub wallets: BTreeMap<String, String>,
    /// pool choisi par pièce ("custom" pour l'adresse personnalisée)
    pub pools: BTreeMap<String, String>,
    pub custom_pools: BTreeMap<String, CustomPool>,
    /// "gpu:<id>" ou "cpu:<id>" -> algo -> mesure
    pub measures: BTreeMap<String, BTreeMap<String, Measure>>,
    /// met à jour les mineurs depuis leur GitHub officiel
    pub auto_update: bool,
    pub last_seen_version: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            kwh: 0.20,
            currency: "EUR".into(),
            worker: "filon".into(),
            gpu: None,
            cpu: None,
            wallets: BTreeMap::new(),
            pools: BTreeMap::new(),
            custom_pools: BTreeMap::new(),
            measures: BTreeMap::new(),
            auto_update: true,
            last_seen_version: String::new(),
        }
    }
}

static LOCK: Mutex<()> = Mutex::new(());

fn read() -> Settings {
    let p = root().join("reglages.json");
    match std::fs::read_to_string(&p) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_else(|_| {
            // Fichier abîmé : on le garde de côté au lieu de l'écraser.
            let _ = std::fs::copy(&p, root().join("reglages.abime.json"));
            Settings::default()
        }),
        Err(_) => Settings::default(),
    }
}

pub fn load() -> Settings {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    read()
}

/// Lecture, modification et écriture atomique sous verrou.
pub fn update(f: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = read();
    f(&mut s);
    let dir = root();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("reglages.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join("reglages.json")).map_err(|e| e.to_string())?;
    Ok(s)
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
