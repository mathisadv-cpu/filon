//! Commandes exposées à l'interface.
use crate::{catalog, defender, hardware, install, market, mining, profit, store};
use serde_json::{json, Value};
use std::sync::Mutex;

static MARKET: Mutex<Option<market::Market>> = Mutex::new(None);
static HARDWARE: Mutex<Option<hardware::Hardware>> = Mutex::new(None);
static REPORTS: Mutex<Vec<install::UpdateReport>> = Mutex::new(vec![]);
static CHECKED: Mutex<u64> = Mutex::new(0);
const REPO: &str = "mathisadv-cpu/filon";
type R<T> = Result<T, String>;

fn current() -> market::Market {
    MARKET.lock().unwrap().get_or_insert_with(market::load_cache).clone()
}

/// Les commandes lentes quittent le fil de l'interface.
async fn bg<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> R<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn init() -> R<Value> {
    bg(|| {
        let hw = HARDWARE.lock().unwrap().get_or_insert_with(hardware::detect).clone();
        // Premier lancement : le matériel détecté devient le matériel choisi.
        let s = store::update(|s| {
            if s.gpu.is_none() {
                s.gpu = hw.gpus.iter().find_map(|g| g.id.clone());
            }
            if s.cpu.is_none() {
                s.cpu = hw.cpu.id.clone();
            }
        })
        .unwrap_or_else(|_| store::load());
        let c = catalog::get();
        json!({
            "version": env!("CARGO_PKG_VERSION"), "hardware": hw, "settings": s,
            "algos": c.algos, "coins": c.coins, "gpus": c.gpus, "cpus": c.cpus,
            "changelog": include_str!("../../CHANGELOG.md"), "folder": store::root(),
        })
    })
    .await
}

fn meta(m: &market::Market) -> Value {
    json!({"at": m.at, "btc": m.btc_usd, "fx": m.fx, "sources": m.sources, "storage": m.storage})
}
#[tauri::command]
async fn market_get() -> R<Value> {
    bg(|| meta(&current())).await
}
#[tauri::command]
async fn market_refresh() -> R<Value> {
    bg(|| {
        let old = current();
        let m = market::fetch(Some(old.clone()));
        // Hors ligne : on garde les derniers cours connus au lieu de tout vider.
        if !m.sources.values().any(|v| v == "ok") || m.btc_usd <= 0.0 {
            return Err("Aucune source ne répond : les derniers cours connus restent affichés.".to_string());
        }
        market::save_cache(&m);
        let v = meta(&m);
        *MARKET.lock().unwrap() = Some(m);
        Ok(v)
    })
    .await?
}
#[tauri::command]
async fn rank(kind: String, id: String) -> R<Vec<profit::Row>> {
    bg(move || {
        let d = catalog::get().device(&kind, &id).ok_or("Matériel inconnu.")?;
        Ok(profit::rank(&kind, d, &current(), &store::load()))
    })
    .await?
}
/// Ce que chaque carte rapporte au mieux, pour comparer tout le catalogue.
#[tauri::command]
async fn best_all(kind: String) -> R<Value> {
    bg(move || {
        let (c, m, s) = (catalog::get(), current(), store::load());
        let l = if kind == "cpu" { &c.cpus } else { &c.gpus };
        let v: Vec<Value> = l
            .iter()
            .filter_map(|d| {
                let r = profit::rank(&kind, d, &m, &s);
                // Un gain sur une pièce invendable n'est pas un gain : on prend la première fiable.
                let b = r.iter().find(|x| x.trust >= 50 && x.minable).or(r.iter().find(|x| x.trust >= 50)).or(r.first())?;
                Some(json!({"id": d.id, "coin": b.coin, "sym": b.sym, "algo_label": b.algo_label, "hr": b.hr, "unit": b.unit,
                    "watts": b.watts, "profit": b.profit, "revenue": b.revenue, "trust": b.trust}))
            })
            .collect();
        json!(v)
    })
    .await
}
#[tauri::command]
async fn coin_detail(id: String) -> R<Value> {
    bg(move || {
        let c = catalog::get().coin(&id).ok_or("Pièce inconnue.")?;
        let m = current();
        let cm = m.coins.get(&id).cloned().unwrap_or_default();
        let algo = c.algo.clone().unwrap_or_default();
        let s = store::load();
        let mut miners = serde_json::Map::new();
        for (k, v) in [("gpu", mining::gpu_vendor(&s)), ("cpu", "cpu".into())] {
            let l: Vec<Value> = if c.hw.iter().any(|h| h == k) {
                profit::miners_ranked(&algo, k, &v, &s).iter().map(|m| json!({"id": m.id, "name": m.name, "fee": m.algos[&algo].fee})).collect()
            } else {
                vec![]
            };
            miners.insert(k.into(), json!(l));
        }
        Ok(json!({"coin": c, "pools": profit::pools(c, &m), "chosen": profit::chosen_pool(c, &m, &s), "miners": miners,
            "usd": cm.usd(), "volume": cm.volume(), "yield": cm.yield_per_hash(), "emission": cm.emission_usd(), "net": cm.net, "price": cm.price}))
    })
    .await?
}

/// Prix, volume et réseau de tout le catalogue, pour trier la liste des pièces.
#[tauri::command]
async fn coins_market() -> R<Value> {
    bg(|| {
        let m = current();
        let o: serde_json::Map<String, Value> = m
            .coins
            .iter()
            .filter(|(_, c)| !c.price.is_empty() || !c.net.is_empty())
            .map(|(k, c)| (k.clone(), json!({"usd": c.usd(), "vol": c.volume(), "emission": c.emission_usd(),
                "nethash": market::median(c.net.iter().map(|n| n.nethash).collect())})))
            .collect();
        Value::Object(o)
    })
    .await
}

#[tauri::command]
fn set_prefs(kwh: f64, currency: String, worker: String, auto_update: bool) -> R<store::Settings> {
    if !(0.0..=5.0).contains(&kwh) {
        return Err("Le prix du kWh doit être compris entre 0 et 5.".into());
    }
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
        return Err("Devise inconnue.".into());
    }
    store::update(|s| {
        s.kwh = kwh;
        s.currency = currency;
        s.worker = worker.chars().filter(|c| c.is_ascii_alphanumeric() || "-_".contains(*c)).take(24).collect();
        s.auto_update = auto_update;
    })
}
#[tauri::command]
fn set_device(kind: String, id: String) -> R<store::Settings> {
    catalog::get().device(&kind, &id).ok_or("Matériel inconnu.")?;
    store::update(|s| if kind == "cpu" { s.cpu = Some(id) } else { s.gpu = Some(id) })
}
#[tauri::command]
fn set_wallet(coin: String, address: String) -> R<store::Settings> {
    let c = catalog::get().coin(&coin).ok_or("Pièce inconnue.")?;
    let a = address.trim().to_string();
    if !a.is_empty() {
        mining::valid_wallet(c, &a)?;
    }
    store::update(|s| {
        if a.is_empty() {
            s.wallets.remove(&coin);
        } else {
            s.wallets.insert(coin, a);
        }
    })
}
#[tauri::command]
fn set_pool(coin: String, pool: String, host: Option<String>, fee: Option<f64>, min: Option<f64>) -> R<store::Settings> {
    if pool == "custom" {
        let h = host.unwrap_or_default().trim().trim_start_matches("stratum+tcp://").to_string();
        mining::valid_host(&h)?;
        let fee = fee.unwrap_or(1.0);
        if !(0.0..=50.0).contains(&fee) {
            return Err("Les frais du pool doivent être compris entre 0 et 50 %.".into());
        }
        return store::update(|s| {
            s.custom_pools.insert(coin.clone(), store::CustomPool { host: h, fee, min });
            s.pools.insert(coin, pool);
        });
    }
    store::update(|s| {
        if pool == "auto" {
            s.pools.remove(&coin);
        } else {
            s.pools.insert(coin, pool);
        }
    })
}
#[tauri::command]
fn set_measure(kind: String, id: String, algo: String, hr: f64, watts: f64) -> R<store::Settings> {
    if !hr.is_finite() || !watts.is_finite() || hr < 0.0 || !(0.0..=3000.0).contains(&watts) {
        return Err("Hashrate ou consommation incorrects.".into());
    }
    if !catalog::get().algos.contains_key(&algo) {
        return Err("Algorithme inconnu.".into());
    }
    store::update(|s| {
        let m = s.measures.entry(format!("{kind}:{id}")).or_default();
        if hr == 0.0 {
            m.remove(&algo);
        } else {
            m.insert(algo, store::Measure { hr, w: watts, kind: "manuel".into(), miner: None, at: store::now() });
        }
    })
}

#[tauri::command]
async fn mine_start(kind: String, coin: String, miner: Option<String>) -> R<()> {
    bg(move || mining::start(&kind, &coin, miner.as_deref(), &current())).await?
}
#[tauri::command]
async fn mine_stop(kind: String) -> R<()> {
    bg(move || mining::stop(&kind)).await
}
#[tauri::command]
async fn mine_status() -> R<Vec<mining::SessionView>> {
    bg(mining::status).await
}
#[tauri::command]
fn bench_list(kind: String) -> Vec<String> {
    mining::benchable(&kind, &mining::gpu_vendor(&store::load()))
}
#[tauri::command]
fn bench_start(jobs: Vec<(String, String)>, secs: u64) -> R<()> {
    if jobs.is_empty() {
        return Err("Choisis au moins un algorithme.".into());
    }
    mining::bench_start(jobs, secs.clamp(8, 120))
}
#[tauri::command]
fn bench_stop() {
    mining::bench_stop()
}
#[tauri::command]
fn bench_state() -> mining::BenchState {
    mining::bench_state()
}

#[tauri::command]
async fn miners() -> R<Value> {
    bg(miners_state).await
}
fn miners_state() -> Value {
    let l: Vec<Value> = catalog::get()
        .miners
        .iter()
        .map(|m| {
            let i = install::installed(m);
            let state = match install::verified_exe(m) {
                Ok(_) => "ok".to_string(),
                Err(e) => if i.is_some() { e } else { "absent".into() },
            };
            json!({"id": m.id, "name": m.name, "version": i.map(|i| i.version), "repo": m.repo, "size": m.size, "state": state, "tested": m.tested, "algos": m.algos.len()})
        })
        .collect();
    json!({"list": l, "progress": *install::PROGRESS.lock().unwrap(), "reports": *REPORTS.lock().unwrap(), "checked": *CHECKED.lock().unwrap()})
}
#[tauri::command]
fn downloads() -> Value {
    json!(*install::PROGRESS.lock().unwrap())
}
#[tauri::command]
async fn miner_install(id: String) -> R<()> {
    bg(move || install::install(catalog::get().miner(&id).ok_or("Mineur inconnu.")?, true)).await?
}
fn update_miners() {
    let r = install::update_all();
    *REPORTS.lock().unwrap() = r;
    *CHECKED.lock().unwrap() = store::now();
}
#[tauri::command]
async fn miners_update() -> R<()> {
    bg(update_miners).await
}

#[tauri::command]
async fn defender_state() -> R<Option<bool>> {
    bg(defender::is_excluded).await
}
#[tauri::command]
async fn defender_set(add: bool) -> R<bool> {
    bg(move || defender::set(add)).await?
}

/// Nouvelle version de Filon : numéro et notes, affichés avant toute installation.
#[tauri::command]
async fn app_check() -> R<Value> {
    bg(|| {
        let v = install::latest_json(REPO)?;
        let tag = v["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
        Ok(json!({"new": install::newer(&tag, env!("CARGO_PKG_VERSION")), "version": tag, "notes": v["body"]}))
    })
    .await?
}
#[tauri::command]
async fn app_update(app: tauri::AppHandle) -> R<()> {
    bg(move || {
        let v = install::latest_json(REPO)?;
        let a = v["assets"].as_array().into_iter().flatten().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with("-setup.exe"))).ok_or("Installateur introuvable.")?;
        let url = a["browser_download_url"].as_str().unwrap_or("").to_string();
        let sha = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).ok_or("Empreinte absente.")?.to_string();
        if !url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) {
            return Err("Adresse inattendue.".to_string());
        }
        let r = install::Release { version: String::new(), url, sha256: sha, size: a["size"].as_u64().unwrap_or(0) };
        let data = install::download("filon", "Filon", &r)?;
        let p = std::env::temp_dir().join("filon-setup.exe");
        std::fs::write(&p, data).map_err(|e| e.to_string())?;
        mining::stop_all();
        std::process::Command::new(p).spawn().map_err(|e| e.to_string())?;
        app.exit(0);
        Ok(())
    })
    .await?
}

#[tauri::command]
fn open(target: String) -> R<()> {
    let arg = if target == "dossier" {
        store::root().to_string_lossy().to_string()
    } else if target.starts_with("https://") && target.chars().all(|c| c.is_ascii_alphanumeric() || ":/._-?=&%#~+".contains(c)) {
        target
    } else {
        return Err("Lien refusé.".into());
    };
    std::process::Command::new("explorer.exe").arg(arg).spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            init, market_get, market_refresh, rank, best_all, coin_detail, coins_market, set_prefs, set_device, set_wallet, set_pool,
            set_measure, mine_start, mine_stop, mine_status, bench_list, bench_start, bench_stop, bench_state, miners, downloads,
            miner_install, miners_update, defender_state, defender_set, app_check, app_update, open
        ])
        .setup(|_| {
            // Au démarrage puis toutes les 12 h : mise à jour des mineurs installés.
            std::thread::spawn(|| loop {
                std::thread::sleep(std::time::Duration::from_secs(8));
                if store::load().auto_update && !mining::bench_state().running {
                    update_miners();
                }
                std::thread::sleep(std::time::Duration::from_secs(12 * 3600));
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("démarrage de Filon")
        .run(|_, e| {
            if let tauri::RunEvent::Exit = e {
                mining::stop_all();
            }
        });
}
