//! Données de marché en direct : plusieurs sources publiques, croisées par la médiane.
use crate::{catalog, store};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

/// Une source décrit un réseau : pièces émises par jour et par unité de hashrate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetObs {
    pub src: String,
    pub nethash: f64,
    pub reward: f64,
    pub block_time: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceObs {
    pub src: String,
    pub usd: f64,
    #[serde(default)]
    pub vol: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CoinMarket {
    pub net: Vec<NetObs>,
    pub price: Vec<PriceObs>,
    /// hashrate en direct par identifiant de pool
    #[serde(default)]
    pub pool_hr: BTreeMap<String, f64>,
    #[serde(default)]
    pub pool_min: BTreeMap<String, f64>,
    #[serde(default)]
    pub pool_fee: BTreeMap<String, f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Storage {
    /// USD par To et par jour
    pub usd_tb_day: f64,
    pub coin_tb_day: f64,
    pub price: f64,
    pub network_tb: f64,
    pub note: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Market {
    pub at: u64,
    pub btc_usd: f64,
    /// 1 USD = x devise
    pub fx: BTreeMap<String, f64>,
    pub coins: BTreeMap<String, CoinMarket>,
    pub storage: BTreeMap<String, Storage>,
    /// état de chaque source : "ok" ou message d'erreur
    pub sources: BTreeMap<String, String>,
    #[serde(default)]
    pub slow_at: u64,
}

pub fn median(mut v: Vec<f64>) -> Option<f64> {
    v.retain(|x| x.is_finite() && *x > 0.0);
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

impl CoinMarket {
    /// Pièces gagnées par jour pour 1 unité de hashrate.
    pub fn yield_per_hash(&self) -> Option<f64> {
        median(self.yields())
    }
    pub fn yields(&self) -> Vec<f64> {
        self.net
            .iter()
            .filter(|o| o.nethash > 0.0 && o.block_time > 0.0 && o.reward > 0.0)
            .map(|o| 86400.0 / o.block_time * o.reward / o.nethash)
            .collect()
    }
    /// Prix médian, en écartant les carnets sans échange quand un carnet actif existe.
    pub fn usd(&self) -> Option<f64> {
        let live: Vec<f64> = self.price.iter().filter(|p| p.vol >= 100.0).map(|p| p.usd).collect();
        median(live).or_else(|| median(self.price.iter().map(|p| p.usd).collect()))
    }
    pub fn volume(&self) -> f64 {
        self.price.iter().map(|p| p.vol).fold(0.0, f64::max)
    }
    pub fn emission_usd(&self) -> Option<f64> {
        let e = median(self.net.iter().map(|o| 86400.0 / o.block_time.max(0.1) * o.reward).collect())?;
        Some(e * self.usd()?)
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("Filon/", env!("CARGO_PKG_VERSION")))
        .build()
}
fn get(a: &ureq::Agent, url: &str) -> Result<Value, String> {
    a.get(url).call().map_err(|e| match e {
        ureq::Error::Status(c, _) => format!("HTTP {c}"),
        ureq::Error::Transport(t) => format!("réseau : {}", t.kind()),
    })?.into_json::<Value>().map_err(|e| format!("réponse illisible : {e}"))
}

/// Nombre écrit en JSON comme nombre ou comme texte.
fn f(v: &Value) -> f64 {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).unwrap_or(0.0)
}

fn wtm_obs(v: &Value, btc: f64) -> (NetObs, PriceObs) {
    let pick = |a: &str, b: &str| {
        let x = f(&v[a]);
        if x > 0.0 { x } else { f(&v[b]) }
    };
    (
        NetObs {
            src: "WhatToMine".into(),
            nethash: f(&v["nethash"]),
            reward: pick("block_reward24", "block_reward"),
            block_time: f(&v["block_time"]),
        },
        PriceObs {
            src: "WhatToMine".into(),
            usd: pick("exchange_rate24", "exchange_rate") * btc,
            vol: f(&v["exchange_rate_vol"]) * btc,
        },
    )
}

/// Temps de bloc déduit de la difficulté (convention Bitcoin ×2^32, ou difficulté brute).
pub fn derive_block_time(diff: f64, nethash: f64) -> Option<f64> {
    if diff <= 0.0 || nethash <= 0.0 {
        return None;
    }
    let ok = |t: f64| (5.0..3600.0).contains(&t).then_some(t);
    ok(diff * 4294967296.0 / nethash).or_else(|| ok(diff / nethash))
}

/// Récompense Chia : 2 XCH par bloc, divisée par deux tous les 5 045 760 blocs jusqu'à 0,125.
pub fn chia_reward(height: f64) -> f64 {
    (2.0 / 2f64.powi((height / 5_045_760.0).floor() as i32)).max(0.125)
}

enum Part {
    Json(&'static str, Result<Value, String>),
    Coin(String, Result<Value, String>),
    Pool2(String, Result<Value, String>),
}

pub fn fetch(prev: Option<Market>) -> Market {
    let cat = catalog::get();
    let a = agent();
    let now = store::now();
    let mut m = Market { at: now, ..Default::default() };
    let prev = prev.unwrap_or_default();

    let cg_ids: Vec<&str> = {
        let mut v: Vec<&str> = cat.coins.iter().filter_map(|c| c.ids.cg.as_deref()).collect();
        v.sort();
        v.dedup();
        v
    };
    let cg = format!(
        "https://api.coingecko.com/api/v3/simple/price?vs_currencies=usd&include_24hr_vol=true&ids=bitcoin,{}",
        cg_ids.join(",")
    );
    let main: Vec<(&'static str, String)> = vec![
        ("btc", "https://api.coinpaprika.com/v1/tickers/btc-bitcoin".into()),
        ("Taux de change", "https://api.frankfurter.dev/v1/latest?base=USD".into()),
        ("WhatToMine GPU", "https://whattomine.com/coins.json".into()),
        ("WhatToMine CPU", "https://whattomine.com/cpu.json".into()),
        ("WhatToMine ASIC", "https://whattomine.com/asic.json".into()),
        ("HeroMiners", "https://herominers.com/api/pools".into()),
        ("VeinPool", "https://veinpool.fr/api/pools".into()),
        ("rplant", "https://pool.rplant.xyz/api/currencies".into()),
        ("Vipor", "https://master.vipor.net/api/pools".into()),
        ("CoinGecko", cg),
        ("NonKYC", "https://api.nonkyc.io/api/v2/tickers".into()),
        ("SupportXMR", "https://www.supportxmr.com/api/pool/stats".into()),
        ("MoneroOcean", "https://api.moneroocean.stream/pool/stats".into()),
        ("SpaceFarmers", "https://spacefarmers.io/api/pool/stats".into()),
        ("Signum", "https://europe3.signum.network/api?requestType=getMiningInfo".into()),
    ];
    let parts: Mutex<Vec<Part>> = Mutex::new(vec![]);
    std::thread::scope(|s| {
        for (n, u) in &main {
            let (a, parts) = (&a, &parts);
            s.spawn(move || {
                let r = get(a, u);
                parts.lock().unwrap().push(Part::Json(n, r));
            });
        }
        for c in &cat.coins {
            if let Some(t) = c.ids.tm.clone() {
                let (a, parts) = (&a, &parts);
                let id = c.id.clone();
                s.spawn(move || {
                    let r = get(a, &format!("https://{t}.2miners.com/api/stats"));
                    parts.lock().unwrap().push(Part::Pool2(id, r));
                });
            }
        }
    });
    let mut parts = parts.into_inner().unwrap();

    // Le BTC et les taux d'abord : tout le reste en dépend.
    let mut json: BTreeMap<&str, Value> = BTreeMap::new();
    let mut two = vec![];
    for p in parts.drain(..) {
        match p {
            Part::Json(n, r) => {
                m.sources.insert(n.into(), r.as_ref().err().cloned().unwrap_or("ok".into()));
                if let Ok(v) = r {
                    json.insert(n, v);
                }
            }
            Part::Pool2(id, r) => two.push((id, r)),
            Part::Coin(..) => {}
        }
    }
    let nul = Value::Null;
    let j = |k: &str| json.get(k).unwrap_or(&nul);
    m.btc_usd = median(vec![f(&j("btc")["quotes"]["USD"]["price"]), f(&j("CoinGecko")["bitcoin"]["usd"])])
        .unwrap_or(prev.btc_usd);
    m.sources.remove("btc");
    m.sources.insert("Bitcoin".into(), if m.btc_usd > 0.0 { "ok" } else { "indisponible" }.into());
    m.fx.insert("USD".into(), 1.0);
    match j("Taux de change")["rates"].as_object() {
        Some(r) => {
            for (k, v) in r {
                m.fx.insert(k.clone(), f(v));
            }
        }
        None => m.fx.extend(prev.fx.clone()),
    }
    let btc = m.btc_usd;

    // WhatToMine, par identifiant numérique.
    let mut wtm: BTreeMap<u32, Value> = BTreeMap::new();
    for k in ["WhatToMine GPU", "WhatToMine CPU", "WhatToMine ASIC"] {
        if let Some(o) = j(k)["coins"].as_object() {
            for v in o.values() {
                // Les lignes « Nicehash » vendent de la puissance, ce ne sont pas des réseaux.
                if f(&v["block_time"]) == 1.0 && f(&v["block_reward"]) == 1.0 {
                    continue;
                }
                wtm.insert(v["id"].as_u64().unwrap_or(0) as u32, v.clone());
            }
        }
    }
    // Pièces absentes des listes : appel unitaire, une fois par heure au plus.
    let missing: Vec<(&catalog::Coin, u32)> = cat
        .coins
        .iter()
        .filter_map(|c| c.ids.wtm.map(|i| (c, i)))
        .filter(|(c, i)| {
            !wtm.contains_key(i) && c.algo.is_some() && c.hw.iter().any(|h| h == "gpu" || h == "cpu")
        })
        .collect();
    let reuse = now.saturating_sub(prev.slow_at) < 3600;
    m.slow_at = if reuse { prev.slow_at } else { now };
    if reuse {
        for (c, _) in &missing {
            if let Some(p) = prev.coins.get(&c.id) {
                let e = m.coins.entry(c.id.clone()).or_default();
                e.net.extend(p.net.iter().filter(|o| o.src == "WhatToMine").cloned());
                e.price.extend(p.price.iter().filter(|o| o.src == "WhatToMine").cloned());
            }
        }
    } else {
        let q = Mutex::new(missing.iter());
        let got: Mutex<Vec<Part>> = Mutex::new(vec![]);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| loop {
                    let Some((c, i)) = q.lock().unwrap().next().map(|x| (x.0, x.1)) else { break };
                    let r = get(&a, &format!("https://whattomine.com/coins/{i}.json"));
                    got.lock().unwrap().push(Part::Coin(c.id.clone(), r));
                });
            }
        });
        for p in got.into_inner().unwrap() {
            if let Part::Coin(id, Ok(v)) = p {
                if v["status"] == "Active" {
                    let (n, p) = wtm_obs(&v, btc);
                    let e = m.coins.entry(id).or_default();
                    e.net.push(n);
                    e.price.push(p);
                }
            }
        }
    }

    let hero: BTreeMap<&str, &Value> = arr(&j("HeroMiners")["pools"]).filter_map(|p| Some((p["id"].as_str()?, p))).collect();
    let vein: BTreeMap<&str, &Value> = arr(&j("VeinPool")["pools"]).filter_map(|p| Some((p["id"].as_str()?, p))).collect();
    let vipor: BTreeMap<&str, &Value> = arr(&j("Vipor")["pools"]).filter_map(|p| Some((p["id"].as_str()?, p))).collect();
    let nk: BTreeMap<&str, &Value> = arr(j("NonKYC"))
        .filter(|t| t["target_currency"] == "USDT")
        .filter_map(|p| Some((p["base_currency"].as_str()?, p)))
        .collect();

    for c in &cat.coins {
        let e = m.coins.entry(c.id.clone()).or_default();
        if let Some(v) = c.ids.wtm.and_then(|i| wtm.get(&i)) {
            let (n, p) = wtm_obs(v, btc);
            e.net.push(n);
            e.price.push(p);
        }
        if let Some(p) = c.ids.hero.as_deref().and_then(|i| hero.get(i)) {
            let u = f(&p["coinUnits"]).max(1.0);
            let bt = [f(&p["blockTimeTarget"]), f(&p["blockTimeActual"])].into_iter().find(|x| *x > 0.0).unwrap_or(0.0);
            e.net.push(NetObs {
                src: "HeroMiners".into(),
                nethash: f(&p["networkHashrate"]),
                reward: [f(&p["averageReward"]), f(&p["lastblockReward"])].into_iter().find(|x| *x > 0.0).unwrap_or(0.0) / u,
                block_time: bt,
            });
            e.price.push(PriceObs { src: "HeroMiners".into(), usd: f(&p["priceUsd"]), vol: 0.0 });
            e.pool_hr.insert("hero".into(), f(&p["poolHashrate"]));
            put(&mut e.pool_min, "hero", f(&p["minPayout"]) / u);
            put(&mut e.pool_fee, "hero", f(&p["feePercent"]));
        }
        if let Some(p) = c.ids.vein.as_deref().and_then(|i| vein.get(i)) {
            let r = [f(&p["blockReward"]), c.reward.unwrap_or(0.0)].into_iter().find(|x| *x > 0.0).unwrap_or(0.0);
            // Le temps de bloc n'est pas dans l'API : on ne garde l'observation que si le catalogue le connaît.
            if let Some(bt) = c.block_time {
                e.net.push(NetObs { src: "VeinPool".into(), nethash: f(&p["networkStats"]["networkHashrate"]), reward: r, block_time: bt });
            }
            e.pool_hr.insert("vein".into(), f(&p["poolStats"]["poolHashrate"]));
            put(&mut e.pool_min, "vein", f(&p["paymentProcessing"]["minimumPayment"]));
            put(&mut e.pool_fee, "vein", f(&p["poolFeePercent"]));
        }
        if let Some(p) = c.ids.rplant.as_deref().map(|i| &j("rplant")[i]).filter(|p| p.is_object()) {
            let nh = f(&p["network_hashrate"]);
            if let Some(bt) = derive_block_time(f(&p["difficulty"]), nh) {
                e.net.push(NetObs { src: "rplant".into(), nethash: nh, reward: f(&p["reward"]), block_time: bt });
            }
            e.pool_hr.insert("rplant".into(), f(&p["hashrate"]));
            put(&mut e.pool_min, "rplant", f(&p["minimumPayment"]));
        }
        if let Some(p) = c.ids.vipor.as_deref().and_then(|i| vipor.get(i)) {
            e.pool_hr.insert("vipor".into(), f(&p["poolStats"]["poolHashrate"]));
            put(&mut e.pool_min, "vipor", f(&p["paymentProcessing"]["minimumPayment"]));
        }
        if let Some(p) = c.ids.cg.as_deref().map(|i| &j("CoinGecko")[i]).filter(|p| p.is_object()) {
            e.price.push(PriceObs { src: "CoinGecko".into(), usd: f(&p["usd"]), vol: f(&p["usd_24h_vol"]) });
        }
        if let Some(p) = c.ids.nonkyc.as_deref().and_then(|i| nk.get(i)) {
            e.price.push(PriceObs { src: "NonKYC".into(), usd: f(&p["last_price"]), vol: f(&p["usd_volume_est"]) });
        }
        if c.id == "monero" {
            e.pool_hr.insert("supportxmr".into(), f(&j("SupportXMR")["pool_statistics"]["hashRate"]));
            e.pool_hr.insert("moneroocean".into(), f(&j("MoneroOcean")["pool_statistics"]["hashRate"]));
        }
        e.price.retain(|p| p.usd > 0.0 && p.usd.is_finite());
        e.net.retain(|o| o.nethash > 0.0 && o.reward > 0.0 && o.block_time > 0.0);
    }
    for (id, r) in two {
        if let (Ok(v), Some(e)) = (r, m.coins.get_mut(&id)) {
            e.pool_hr.insert("2miners".into(), f(&v["hashrate"]));
        }
    }

    // Stockage
    let price = |id: &str, m: &Market| m.coins.get(id).and_then(|c| c.usd()).unwrap_or(0.0);
    let x = &j("SpaceFarmers")["data"]["xch"];
    let tib = f(&x["netspaceTiB"]);
    if tib > 0.0 {
        let p = median(vec![f(&x["usdt"]), price("chia", &m)]).unwrap_or(0.0);
        let rw = chia_reward(f(&x["peakHeight"]));
        let net = tib * 1.099511627776;
        let k = 4608.0 * rw / net;
        m.storage.insert("chia".into(), Storage {
            coin_tb_day: k, usd_tb_day: k * p, price: p, network_tb: net,
            note: format!("Récompense actuelle : {rw} XCH par bloc, 4 608 blocs par jour."),
        });
    }
    let g = j("Signum");
    let bt = f(&g["baseTarget"]);
    if bt > 0.0 {
        let p = price("signa", &m);
        let net = 18_325_193_796.0 / bt * 1.099511627776;
        let k = 360.0 * f(&g["lastBlockReward"]) / net;
        let commit = f(&g["averageCommitmentNQT"]) / 1e8;
        m.storage.insert("signa".into(), Storage {
            coin_tb_day: k, usd_tb_day: k * p, price: p, network_tb: net,
            note: format!("Suppose un engagement moyen d'environ {commit:.0} SIGNA par Tio ({:.0} $ immobilisés). Sans mise, le gain peut être divisé par 8.", commit * p),
        });
    }
    // Une source tombée ne doit pas effacer ce qu'on savait.
    for (k, v) in prev.storage {
        m.storage.entry(k).or_insert(v);
    }
    m
}

fn put(m: &mut BTreeMap<String, f64>, k: &str, v: f64) {
    if v > 0.0 {
        m.insert(k.into(), v);
    }
}
fn arr(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().map(|a| a.iter()).unwrap_or_default()
}

fn cache_path() -> std::path::PathBuf {
    store::root().join("marche.json")
}
pub fn load_cache() -> Market {
    std::fs::read_to_string(cache_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        // Premier lancement hors ligne : photo du marché embarquée, datée dans l'interface.
        .unwrap_or_else(|| serde_json::from_str(include_str!("../data/snapshot.json")).unwrap_or_default())
}
pub fn save_cache(m: &Market) {
    let _ = std::fs::create_dir_all(store::root());
    if let Ok(s) = serde_json::to_string(m) {
        let _ = std::fs::write(cache_path(), s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mediane() {
        assert_eq!(median(vec![3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(vec![0.0, f64::NAN]), None);
        assert_eq!(median(vec![1.0, 3.0]), Some(2.0));
    }
    #[test]
    fn halving_chia() {
        assert_eq!(chia_reward(9_759_502.0), 1.0);
        assert_eq!(chia_reward(10_091_520.0), 0.5);
        assert_eq!(chia_reward(5e7), 0.125);
    }
    #[test]
    fn temps_de_bloc() {
        // SCASH (difficulté Bitcoin) et C64 (difficulté brute), relevés sur rplant
        assert!((derive_block_time(0.64800166, 3806563.0).unwrap() - 731.0).abs() < 2.0);
        assert!((derive_block_time(32415857.0, 108053.0).unwrap() - 300.0).abs() < 1.0);
        assert!(derive_block_time(78429.93, 1.893e9).is_none());
    }
    #[test]
    fn ignore_les_carnets_morts() {
        let c = CoinMarket {
            price: vec![
                PriceObs { src: "a".into(), usd: 1.0, vol: 50_000.0 },
                PriceObs { src: "b".into(), usd: 9.0, vol: 0.0 },
            ],
            ..Default::default()
        };
        assert_eq!(c.usd(), Some(1.0));
    }
}
