//! Catalogue embarqué : pièces, algorithmes, cartes, processeurs et mineurs.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Algo {
    pub label: String,
    pub unit: String,
    pub hw: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Hash {
    pub hr: f64,
    #[serde(default)]
    pub w: f64,
    #[serde(default)]
    pub lo: f64,
    #[serde(default)]
    pub hi: f64,
    #[serde(default)]
    pub src: Vec<String>,
    #[serde(default)]
    pub est: bool,
    #[serde(default)]
    pub n: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub vendor: String,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub vram: Option<f64>,
    #[serde(default)]
    pub threads: Option<u32>,
    #[serde(default)]
    pub released: Option<String>,
    pub h: BTreeMap<String, Hash>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Pool {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub fee: Option<f64>,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub sep: Option<String>,
    /// hashrate relevé à la main le 24/12/2026, pour un pool sans API ouverte
    #[serde(default)]
    pub snap: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Ids {
    pub wtm: Option<u32>,
    pub hero: Option<String>,
    pub vein: Option<String>,
    pub rplant: Option<String>,
    pub vipor: Option<String>,
    pub tm: Option<String>,
    pub cg: Option<String>,
    pub nonkyc: Option<String>,
    pub mps: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Coin {
    pub id: String,
    pub sym: String,
    pub name: String,
    pub algo: Option<String>,
    #[serde(rename = "algoLabel")]
    pub algo_label: String,
    pub hw: Vec<String>,
    #[serde(default)]
    pub ids: Ids,
    #[serde(default)]
    pub pools: Vec<Pool>,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub pers: Option<String>,
    #[serde(default)]
    pub reward: Option<f64>,
    #[serde(default, rename = "blockTime")]
    pub block_time: Option<f64>,
    #[serde(default)]
    pub storage: Option<serde_json::Value>,
    #[serde(default)]
    pub how: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinerAlgo {
    pub name: String,
    pub fee: f64,
    pub hw: Vec<String>,
    #[serde(default)]
    pub bench: u8,
    #[serde(default)]
    pub extra: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Miner {
    pub id: String,
    pub name: String,
    pub version: String,
    pub repo: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub exe: String,
    pub tested: u8,
    pub api: String,
    pub user: String,
    pub mine: Vec<String>,
    pub bench: Vec<String>,
    pub common: Vec<String>,
    pub cpu: Vec<String>,
    pub gpu: Vec<String>,
    pub algos: HashMap<String, MinerAlgo>,
}

pub struct Catalog {
    pub algos: BTreeMap<String, Algo>,
    pub coins: Vec<Coin>,
    pub gpus: Vec<Device>,
    pub cpus: Vec<Device>,
    pub miners: Vec<Miner>,
}

impl Catalog {
    pub fn coin(&self, id: &str) -> Option<&Coin> {
        self.coins.iter().find(|c| c.id == id)
    }
    pub fn miner(&self, id: &str) -> Option<&Miner> {
        self.miners.iter().find(|m| m.id == id)
    }
    pub fn device(&self, kind: &str, id: &str) -> Option<&Device> {
        let l = if kind == "cpu" { &self.cpus } else { &self.gpus };
        l.iter().find(|d| d.id == id)
    }
    /// Mineurs capables de traiter `algo` sur ce matériel, dans l'ordre de préférence.
    pub fn miners_for(&self, algo: &str, kind: &str, vendor: &str) -> Vec<&Miner> {
        let key = if kind == "cpu" { "cpu" } else { vendor };
        let mut v: Vec<&Miner> = self
            .miners
            .iter()
            .filter(|m| m.algos.get(algo).is_some_and(|a| a.hw.iter().any(|h| h == key)))
            .collect();
        // Sur RandomX, XMRig est la référence libre et la plus légère.
        if kind == "cpu" {
            v.sort_by_key(|m| if m.id == "xmrig" { 0 } else { 1 });
        }
        v
    }
}

pub fn get() -> &'static Catalog {
    static C: OnceLock<Catalog> = OnceLock::new();
    C.get_or_init(|| Catalog {
        algos: serde_json::from_str(include_str!("../data/algos.json")).expect("algos.json"),
        coins: serde_json::from_str(include_str!("../data/coins.json")).expect("coins.json"),
        gpus: serde_json::from_str(include_str!("../data/gpus.json")).expect("gpus.json"),
        cpus: serde_json::from_str(include_str!("../data/cpus.json")).expect("cpus.json"),
        miners: serde_json::from_str(include_str!("../data/miners.json")).expect("miners.json"),
    })
}
