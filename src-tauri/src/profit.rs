//! Classement des pièces pour un matériel donné.
use crate::catalog::{self, Coin, Device, Pool};
use crate::market::Market;
use crate::store::Settings;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct PoolView {
    #[serde(flatten)]
    pub p: Pool,
    pub live_hr: Option<f64>,
    pub most_used: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub coin: String,
    pub sym: String,
    pub name: String,
    pub algo: String,
    pub algo_label: String,
    pub unit: String,
    pub hr: f64,
    pub lo: f64,
    pub hi: f64,
    pub watts: f64,
    /// mesure | manuel | public | estime
    pub hr_kind: String,
    pub hr_src: Vec<String>,
    pub coins_day: f64,
    pub price: f64,
    pub revenue: f64,
    pub cost: f64,
    pub profit: f64,
    pub volume: f64,
    /// 0 à 100
    pub trust: u32,
    pub warnings: Vec<String>,
    pub sources: Vec<String>,
    pub fees: f64,
    pub pool: Option<PoolView>,
    /// jours pour atteindre le paiement minimum
    pub payout_days: Option<f64>,
    pub miner: Option<String>,
    pub minable: bool,
}

pub fn pools(coin: &Coin, m: &Market) -> Vec<PoolView> {
    let cm = m.coins.get(&coin.id);
    let mut v: Vec<PoolView> = coin
        .pools
        .iter()
        .map(|p| {
            let mut p = p.clone();
            if let Some(c) = cm {
                if let Some(x) = c.pool_min.get(&p.id) {
                    p.min = Some(*x);
                }
                if let Some(x) = c.pool_fee.get(&p.id) {
                    p.fee = Some(*x);
                }
            }
            let live_hr = cm.and_then(|c| c.pool_hr.get(&p.id)).copied().filter(|x| *x > 0.0).or(p.snap);
            PoolView { p, live_hr, most_used: false }
        })
        .collect();
    v.sort_by(|a, b| {
        b.live_hr.unwrap_or(0.0).partial_cmp(&a.live_hr.unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal)
    });
    if let Some(f) = v.first_mut() {
        f.most_used = f.live_hr.is_some();
    }
    v
}

/// Pool retenu : choix de l'utilisateur, sinon le plus utilisé parmi ceux qu'on sait joindre.
pub fn chosen_pool(coin: &Coin, m: &Market, s: &Settings) -> Option<PoolView> {
    let all = pools(coin, m);
    if let Some(id) = s.pools.get(&coin.id) {
        if id == "custom" {
            if let Some(c) = s.custom_pools.get(&coin.id) {
                return Some(PoolView {
                    p: Pool { id: "custom".into(), name: "Pool personnalisé".into(), fee: Some(c.fee), min: c.min, host: Some(c.host.clone()), ..Default::default() },
                    live_hr: None,
                    most_used: false,
                });
            }
        } else if let Some(p) = all.iter().find(|p| &p.p.id == id && p.p.host.is_some()) {
            return Some(p.clone());
        }
    }
    all.iter().find(|p| p.p.host.is_some()).or(all.first()).cloned()
}

/// Le mineur le plus rapide au benchmark passe devant les autres.
fn prefer(l: &mut [&catalog::Miner], own: Option<&crate::store::Measure>) {
    if let Some(n) = own.and_then(|o| o.miner.as_ref()) {
        l.sort_by_key(|m| &m.name != n);
    }
}
pub fn miners_ranked(algo: &str, kind: &str, vendor: &str, s: &Settings) -> Vec<&'static catalog::Miner> {
    let mut l = catalog::get().miners_for(algo, kind, vendor);
    let dev = if kind == "cpu" { &s.cpu } else { &s.gpu };
    prefer(&mut l, dev.as_ref().and_then(|d| s.measures.get(&format!("{kind}:{d}"))).and_then(|m| m.get(algo)));
    l
}

pub fn rank(kind: &str, dev: &Device, m: &Market, s: &Settings) -> Vec<Row> {
    let cat = catalog::get();
    let mine = s.measures.get(&format!("{kind}:{}", dev.id));
    let mut out = vec![];
    for coin in &cat.coins {
        let Some(algo) = coin.algo.as_deref() else { continue };
        if !coin.hw.iter().any(|h| h == kind) && !(kind == "gpu" && dev.h.contains_key(algo)) {
            continue;
        }
        let own = mine.and_then(|x| x.get(algo));
        let public = dev.h.get(algo);
        let (hr, w, lo, hi, hk, hs) = match (own, public) {
            (Some(o), p) => {
                let w = if o.w > 0.0 { o.w } else { p.map(|p| p.w).unwrap_or(0.0) };
                (o.hr, w, o.hr, o.hr, o.kind.clone(), vec![o.miner.clone().unwrap_or("saisi à la main".into())])
            }
            (None, Some(p)) => (p.hr, p.w, p.lo, p.hi, if p.est { "estime".into() } else { "public".to_string() }, p.src.clone()),
            _ => continue,
        };
        if hr <= 0.0 {
            continue;
        }
        let Some(cm) = m.coins.get(&coin.id) else { continue };
        let (Some(y), Some(price)) = (cm.yield_per_hash(), cm.usd()) else { continue };
        let pool = chosen_pool(coin, m, s);
        let mut miners = cat.miners_for(algo, kind, &dev.vendor);
        prefer(&mut miners, own);
        let mfee = miners.first().map(|x| x.algos[algo].fee).unwrap_or(1.0);
        let pfee = pool.as_ref().and_then(|p| p.p.fee).unwrap_or(1.0);
        let keep = (1.0 - mfee / 100.0) * (1.0 - pfee / 100.0);
        let coins_day = hr * y * keep;
        let revenue = coins_day * price;
        // Consommation inconnue : valeur prudente plutôt que zéro.
        let mut watts = if w > 0.0 { w } else { default_watts(kind, dev) };
        if kind == "cpu" && hk != "mesure" && hk != "manuel" {
            // Serveurs à deux processeurs : la mesure couvre les deux, la fiche technique un seul.
            watts = watts.max(dev.threads.unwrap_or(0) as f64 * 1.4);
        }
        let cost_local = watts * 24.0 / 1000.0 * s.kwh;
        let cost = cost_local / m.fx.get(&s.currency).copied().filter(|x| *x > 0.0).unwrap_or(1.0);

        // --- fiabilité ---
        let mut trust: i32 = 100;
        let mut warn = vec![];
        let ys = cm.yields();
        let spread = |v: &[f64]| {
            let mx = v.iter().cloned().fold(0.0, f64::max);
            let mn = v.iter().cloned().fold(f64::MAX, f64::min);
            if v.len() > 1 && mn > 0.0 { mx / mn } else { 1.0 }
        };
        if ys.len() < 2 {
            trust -= 12;
        }
        if spread(&ys) > 1.5 {
            trust -= 20;
            warn.push(format!("Les sources ne s'accordent pas sur le réseau (écart ×{:.1}).", spread(&ys)));
        }
        let ps: Vec<f64> = cm.price.iter().map(|p| p.usd).collect();
        if ps.len() < 2 {
            trust -= 10;
        }
        if spread(&ps) > 1.25 {
            trust -= 15;
            warn.push(format!("Le prix varie selon les places de marché (écart ×{:.1}).", spread(&ps)));
        }
        let vol = cm.volume();
        if vol < 500.0 {
            trust -= 30;
            warn.push(format!("Presque aucun échange ({vol:.0} $ en 24 h) : tu risques de ne pas pouvoir vendre."));
        } else if cm.emission_usd().is_some_and(|e| e > vol) {
            trust -= 15;
            warn.push("Il se mine plus de pièces par jour qu'il ne s'en échange : pression à la baisse sur le prix.".into());
        }
        match hk.as_str() {
            "estime" => {
                trust -= 25;
                warn.push("Hashrate estimé d'après des cartes voisines : lance un benchmark pour confirmer.".into());
            }
            "public" if hi / lo.max(1e-30) > 1.4 => {
                trust -= 10;
                warn.push("Les hashrates publiés varient beaucoup pour ce matériel.".into());
            }
            "public" if hs.len() < 2 => trust -= 6,
            _ => {}
        }
        if let (Some(o), Some(p)) = (own, public) {
            if o.kind == "mesure" && o.hr < p.hr * 0.6 {
                if kind == "cpu" && algo.starts_with("random") {
                    warn.push("RandomX perd une bonne part de sa vitesse quand le mineur n'a pas les droits administrateur. Filon ne les demande pas.".into());
                }
                warn.push(format!("Ta mesure n'atteint que {:.0} % du hashrate publié : le pilote, les réglages de la carte ou un autre mineur peuvent l'expliquer.", 100.0 * o.hr / p.hr));
            }
        }
        let payout_days = pool.as_ref().and_then(|p| p.p.min).filter(|x| *x > 0.0 && coins_day > 0.0).map(|x| x / coins_day);
        if payout_days.is_some_and(|d| d > 60.0) {
            warn.push(format!("Il faudrait environ {:.0} jours pour atteindre le paiement minimum.", payout_days.unwrap()));
        }
        let mut sources: Vec<String> = cm.net.iter().map(|o| o.src.clone()).chain(cm.price.iter().map(|p| p.src.clone())).collect();
        sources.sort();
        sources.dedup();
        out.push(Row {
            coin: coin.id.clone(),
            sym: coin.sym.clone(),
            name: coin.name.clone(),
            algo: algo.into(),
            algo_label: cat.algos[algo].label.clone(),
            unit: cat.algos[algo].unit.clone(),
            hr, lo, hi, watts,
            hr_kind: hk,
            hr_src: hs,
            coins_day, price, revenue, cost,
            profit: revenue - cost,
            volume: vol,
            trust: trust.clamp(5, 100) as u32,
            warnings: warn,
            sources,
            fees: 100.0 * (1.0 - keep),
            minable: !miners.is_empty() && pool.as_ref().is_some_and(|p| p.p.host.is_some()),
            miner: miners.first().map(|x| x.name.clone()),
            pool,
            payout_days,
        });
    }
    out.sort_by(|a, b| b.profit.partial_cmp(&a.profit).unwrap_or(std::cmp::Ordering::Equal));
    out
}

fn default_watts(kind: &str, d: &Device) -> f64 {
    if kind == "gpu" {
        return crate::market::median(d.h.values().map(|h| h.w).collect()).unwrap_or(200.0);
    }
    // Processeur : la médiane de ses mesures, sinon une approximation par fil d'exécution.
    crate::market::median(d.h.values().map(|h| h.w).collect())
        .unwrap_or_else(|| {
            let t = d.threads.unwrap_or(12) as f64;
            (t * 5.0).min(100.0 + t * 1.8).max(45.0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::*;
    use crate::store::{CustomPool, Measure};

    fn market() -> Market {
        let mut m = Market { btc_usd: 48000.0, ..Default::default() };
        m.fx.insert("USD".into(), 1.0);
        m.fx.insert("EUR".into(), 0.5);
        m.coins.insert("pearl".into(), CoinMarket {
            net: vec![NetObs { src: "t".into(), nethash: 1e20, reward: 2000.0, block_time: 200.0 }],
            price: vec![PriceObs { src: "t".into(), usd: 1.5, vol: 1e6 }],
            ..Default::default()
        });
        m
    }
    fn s() -> Settings {
        Settings { kwh: 0.10, currency: "USD".into(), ..Default::default() }
    }

    #[test]
    fn calcul_exact() {
        let d = catalog::get().device("gpu", "rx-9070-xt").unwrap();
        let mut st = s();
        st.custom_pools.insert("pearl".into(), CustomPool { host: "a:1".into(), fee: 0.0, min: Some(10.0) });
        st.pools.insert("pearl".into(), "custom".into());
        st.measures.entry("gpu:rx-9070-xt".into()).or_default().insert(
            "pearlhash".into(),
            Measure { hr: 1e14, w: 300.0, kind: "mesure".into(), miner: None, at: 0 },
        );
        let r = &rank("gpu", d, &market(), &st)[0];
        // 432 blocs × 2000 × 1e14/1e20 = 0,864 pièce ; 2 % de frais mineur
        assert!((r.coins_day - 0.864 * 0.98).abs() < 1e-9);
        assert!((r.cost - 0.72).abs() < 1e-9);
        assert!((r.profit - (0.864 * 0.98 * 1.5 - 0.72)).abs() < 1e-9);
        assert!((r.payout_days.unwrap() - 10.0 / (0.864 * 0.98)).abs() < 1e-6);
        assert_eq!(r.hr_kind, "mesure");
    }
    #[test]
    fn cout_converti_depuis_l_euro() {
        let d = catalog::get().device("gpu", "rx-9070-xt").unwrap();
        let mut st = s();
        st.currency = "EUR".into();
        let e = rank("gpu", d, &market(), &st)[0].cost;
        let u = rank("gpu", d, &market(), &s())[0].cost;
        assert!((e - u * 2.0).abs() < 1e-9);
    }
    #[test]
    fn catalogue_coherent() {
        let c = catalog::get();
        let mut bad = 0;
        for coin in &c.coins {
            if let Some(a) = &coin.algo {
                assert!(c.algos.contains_key(a), "{} -> {a}", coin.id);
            }
            if let Some(r) = &coin.wallet {
                if let Err(e) = regex::Regex::new(r) {
                    println!("REGEX {} {r} {}", coin.id, e.to_string().lines().last().unwrap_or(""));
                    bad += 1;
                }
            }
        }
        assert_eq!(bad, 0);
        for m in &c.miners {
            assert_eq!(m.sha256.len(), 64);
            assert!(m.url.starts_with("https://github.com/"));
            for a in m.algos.keys() {
                assert!(c.algos.contains_key(a), "{} -> {a}", m.id);
            }
        }
        for d in c.gpus.iter().chain(&c.cpus) {
            for (a, h) in &d.h {
                assert!(c.algos.contains_key(a) && h.hr > 0.0 && h.lo <= h.hi, "{} {a}", d.id);
            }
        }
        let mut ids: Vec<_> = c.coins.iter().map(|x| &x.id).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(n, ids.len());
    }
}
