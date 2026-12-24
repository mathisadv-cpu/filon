//! Lancement des mineurs, lecture de leurs statistiques et benchmarks.
use crate::catalog::{self, Coin, Miner, MinerAlgo};
use crate::store::{self, Measure};
use crate::{install, market, profit};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::*;

const NO_WINDOW: u32 = 0x0800_0000;
const BELOW_NORMAL: u32 = 0x0000_4000;

/// Job Object Windows : fermer la poignée tue le mineur et tous ses processus enfants,
/// même si Filon plante.
struct Job(HANDLE);
unsafe impl Send for Job {}
impl Job {
    fn new() -> Result<Job, String> {
        unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return Err("Impossible de créer le groupe de processus.".into());
            }
            let j = Job(h);
            let mut i: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                &i as *const _ as *const _,
                std::mem::size_of_val(&i) as u32,
            );
            if ok == 0 { Err("Impossible de régler le groupe de processus.".into()) } else { Ok(j) }
        }
    }
    fn add(&self, c: &Child) -> bool {
        unsafe { AssignProcessToJobObject(self.0, c.as_raw_handle() as HANDLE) != 0 }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            TerminateJobObject(self.0, 0);
            CloseHandle(self.0);
        }
    }
}

struct Proc {
    child: Child,
    _job: Job,
    port: u16,
    log: PathBuf,
    exe: PathBuf,
}
impl Proc {
    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Stats {
    pub hr: f64,
    pub watts: f64,
    pub accepted: u64,
    pub rejected: u64,
    pub temp: f64,
}

struct Session {
    p: Proc,
    coin: String,
    miner: String,
    pool: String,
    algo: String,
    since: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionView {
    pub slot: String,
    pub coin: String,
    pub miner: String,
    pub pool: String,
    pub algo: String,
    pub since: u64,
    pub alive: bool,
    pub stats: Option<Stats>,
    pub log: Vec<String>,
}

static SESSIONS: Mutex<BTreeMap<String, Session>> = Mutex::new(BTreeMap::new());

fn free_port() -> Result<u16, String> {
    TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map(|a| a.port()).map_err(|e| e.to_string())
}

fn fill(args: &[String], v: &[(&str, &str)]) -> Vec<String> {
    args.iter()
        .map(|a| {
            // Une seule passe : une valeur ne peut pas elle-même contenir un champ à remplacer.
            let mut out = String::new();
            let mut rest = a.as_str();
            'l: while let Some(i) = rest.find('{') {
                out.push_str(&rest[..i]);
                for (k, val) in v {
                    if rest[i + 1..].starts_with(k) && rest[i + 1 + k.len()..].starts_with('}') {
                        out.push_str(val);
                        rest = &rest[i + k.len() + 2..];
                        continue 'l;
                    }
                }
                out.push('{');
                rest = &rest[i + 1..];
            }
            out + rest
        })
        .collect()
}

fn spawn(m: &Miner, args: &[String], port: u16, tag: &str) -> Result<Proc, String> {
    let exe = install::verified_exe(m)?;
    let logs = store::logs_dir();
    std::fs::create_dir_all(&logs).map_err(|e| e.to_string())?;
    let log = logs.join(format!("{tag}.log"));
    // XMRig et SRBMiner n'écrivent rien dans une sortie redirigée : ils ont leur propre journal.
    let own = logs.join(format!("{tag}-mineur.log"));
    let _ = std::fs::remove_file(&own);
    let args = fill(args, &[("log", &own.to_string_lossy())]);
    let out = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let job = Job::new()?;
    let mut child = Command::new(&exe)
        .args(args)
        .current_dir(exe.parent().unwrap())
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .creation_flags(NO_WINDOW | BELOW_NORMAL)
        .spawn()
        .map_err(install::explain)?;
    if !job.add(&child) {
        let _ = child.kill();
        return Err("Impossible de surveiller le mineur : lancement annulé.".into());
    }
    Ok(Proc { child, _job: job, port, log, exe })
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// Statistiques unifiées, quel que soit le mineur.
pub fn parse_stats(api: &str, v: &Value) -> Option<Stats> {
    let mut s = Stats::default();
    match api {
        "bz" => {
            let p = v["pools"].get(0)?;
            s.hr = num(&p["hashrate"]);
            s.watts = num(&p["power"]);
            s.accepted = num(&p["valid_solutions"]) as u64;
            s.rejected = num(&p["rejected_solutions"]) as u64;
            s.temp = v["devices"].as_array().map(|d| d.iter().map(|x| num(&x["core_temp"])).fold(0.0, f64::max)).unwrap_or(0.0);
        }
        "srb" => {
            let a = v["algorithms"].get(0)?;
            // La somme instantanée des fils ou des cartes, plus réactive que la moyenne sur 1 min.
            let sum = |k: &str| {
                a["hashrate"][k]
                    .as_object()
                    .map(|o| {
                        if let Some(t) = o.get("total") { num(t) } else { o.values().map(num).sum() }
                    })
                    .unwrap_or(0.0)
            };
            s.hr = [sum("gpu"), sum("cpu"), num(&a["hashrate"]["1min"])].into_iter().find(|x| *x > 0.0).unwrap_or(0.0);
            s.accepted = num(&a["shares"]["accepted"]) as u64;
            s.rejected = num(&a["shares"]["rejected"]) as u64;
            for d in v["gpu_devices"].as_array().into_iter().flatten() {
                s.watts += num(&d["asic_power"]);
                s.temp = s.temp.max(num(&d["temperature"]));
            }
        }
        "xmrig" => {
            let t = v["hashrate"]["total"].as_array()?;
            s.hr = t.iter().map(num).find(|x| *x > 0.0).unwrap_or(0.0);
            s.accepted = num(&v["connection"]["accepted"]) as u64;
            s.rejected = num(&v["connection"]["rejected"]) as u64;
        }
        "lol" => {
            let a = v["Algorithms"].get(0)?;
            s.hr = num(&a["Total_Performance"]) * num(&a["Performance_Factor"]).max(1.0);
            s.accepted = num(&a["Total_Accepted"]) as u64;
            s.rejected = num(&a["Total_Rejected"]) as u64;
            for w in v["Workers"].as_array().into_iter().flatten() {
                s.watts += num(&w["Power"]);
                s.temp = s.temp.max(num(&w["Core_Temp"]));
            }
        }
        "rigel" => {
            s.hr = v["hashrate"].as_object()?.values().map(num).next().unwrap_or(0.0);
            if let Some(x) = v["solution_stat"].as_object().and_then(|o| o.values().next()) {
                s.accepted = num(&x["accepted"]) as u64;
                s.rejected = num(&x["rejected"]) as u64;
            }
            s.watts = num(&v["power_usage"]);
        }
        "onezero" => {
            let a = v["algos"].get(0)?;
            s.hr = num(&a["total_hashrate"]);
            s.accepted = num(&a["total_accepted_shares"]) as u64;
            s.rejected = num(&a["total_rejected_shares"]) as u64;
            for d in v["devices"].as_array().into_iter().flatten() {
                s.watts += num(&d["power"]);
            }
        }
        _ => return None,
    }
    Some(s)
}

fn query(api: &str, port: u16) -> Option<Stats> {
    let path = match api {
        "bz" => "status",
        "xmrig" => "2/summary",
        _ => "",
    };
    let a = ureq::AgentBuilder::new().timeout(Duration::from_millis(1500)).build();
    let try_ = |p: &str| a.get(&format!("http://127.0.0.1:{port}/{p}")).call().ok()?.into_json::<Value>().ok();
    let v = try_(path).or_else(|| if api == "xmrig" { try_("") } else { None })?;
    parse_stats(api, &v)
}

fn tail(p: &PathBuf, n: usize) -> Vec<String> {
    let mut b = std::fs::read(p).unwrap_or_default();
    if let Some(t) = p.file_stem() {
        b.extend(std::fs::read(p.with_file_name(format!("{}-mineur.log", t.to_string_lossy()))).unwrap_or_default());
    }
    let b = &b[b.len().saturating_sub(16_000)..];
    let t = String::from_utf8_lossy(b);
    let ansi = regex::Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").unwrap();
    let l: Vec<String> = t.lines().map(|l| ansi.replace_all(l, "").trim_end().to_string()).filter(|l| !l.is_empty()).collect();
    l[l.len().saturating_sub(n)..].to_vec()
}

pub fn valid_wallet(coin: &Coin, w: &str) -> Result<(), String> {
    let w = w.trim();
    if w.is_empty() {
        return Err(format!("Ajoute d'abord ton adresse {}.", coin.sym));
    }
    // Aucun espace ni guillemet : l'adresse part dans une ligne de commande.
    if w.len() > 250 || w.starts_with('-') || !w.chars().all(|c| c.is_ascii_alphanumeric() || ":._-+@/".contains(c)) {
        return Err("Cette adresse contient des caractères inattendus.".into());
    }
    if let Some(r) = &coin.wallet {
        let base = w.split('.').next().unwrap_or(w);
        if let Ok(re) = regex::Regex::new(r) {
            if !re.is_match(w) && !re.is_match(base) {
                return Err(format!("Cette adresse ne ressemble pas à une adresse {} ({}).", coin.name, coin.sym));
            }
        }
    }
    Ok(())
}

pub fn valid_host(h: &str) -> Result<(), String> {
    let re = regex::Regex::new(r"^[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?:(\d{1,5})$").unwrap();
    let ok = re.captures(h).and_then(|c| c[2].parse::<u16>().ok()).is_some_and(|p| p > 0);
    if ok { Ok(()) } else { Err("Adresse de pool attendue sous la forme hôte:port, par exemple pool.exemple.com:3333.".into()) }
}

fn build(m: &Miner, a: &MinerAlgo, kind: &str, tpl: &[String], coin: Option<&Coin>, vals: &[(&str, &str)]) -> Vec<String> {
    let mut v: Vec<(&str, &str)> = vec![("algo", a.name.as_str())];
    v.extend_from_slice(vals);
    v.push(("pers", coin.and_then(|c| c.pers.as_deref()).unwrap_or("auto")));
    let mut args = fill(tpl, &v);
    args.extend(fill(&a.extra, &v));
    args.extend(fill(&m.common, &v));
    args.extend(if kind == "cpu" { m.cpu.clone() } else { m.gpu.clone() });
    args
}

pub fn start(kind: &str, coin_id: &str, miner_id: Option<&str>, mk: &market::Market) -> Result<(), String> {
    if BENCH.lock().unwrap().running {
        return Err("Un benchmark est en cours : attends sa fin ou arrête-le.".into());
    }
    let cat = catalog::get();
    let s = store::load();
    let coin = cat.coin(coin_id).ok_or("Pièce inconnue.")?;
    let algo = coin.algo.as_deref().ok_or("Algorithme inconnu.")?;
    let vendor = if kind == "cpu" { "cpu".into() } else { gpu_vendor(&s) };
    let wallet = s.wallets.get(coin_id).cloned().unwrap_or_default();
    let wallet = wallet.trim().to_string();
    valid_wallet(coin, &wallet)?;
    let pool = profit::chosen_pool(coin, mk, &s).ok_or("Aucun pool connu pour cette pièce : ajoute un pool personnalisé.")?;
    let host = pool.p.host.clone().ok_or("L'adresse de ce pool n'est pas connue : choisis-en un autre ou ajoute un pool personnalisé.")?;
    valid_host(&host)?;
    let list = profit::miners_ranked(algo, kind, &vendor, &s);
    let m = match miner_id {
        Some(id) => list.iter().find(|m| m.id == id).copied(),
        None => list.first().copied(),
    }
    .ok_or("Aucun mineur intégré ne gère cet algorithme sur ton matériel.")?;
    let a = &m.algos[algo];
    let port = free_port()?;
    let worker: String = s.worker.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(24).collect();
    let worker = if worker.is_empty() { "filon".to_string() } else { worker };
    let sep = pool.p.sep.clone().unwrap_or(".".into());
    let user = if m.user.contains("{worker}") { format!("{wallet}{sep}{worker}") } else { wallet.clone() };
    let args = build(m, a, kind, &m.mine, Some(coin), &[
        ("host", &host), ("user", &user), ("worker", &worker), ("pass", "x"), ("api", &port.to_string()),
    ]);
    install::install(m, false)?;
    stop(kind);
    let p = spawn(m, &args, port, &format!("minage-{kind}"))?;
    SESSIONS.lock().unwrap().insert(kind.into(), Session {
        p, coin: coin_id.into(), miner: m.id.clone(), pool: format!("{} ({host})", pool.p.name), algo: algo.into(), since: store::now(),
    });
    Ok(())
}

/// Un mineur lancé depuis ce dossier est-il en marche ?
pub fn in_use(dir: &std::path::Path) -> bool {
    SESSIONS.lock().unwrap().values().any(|s| s.p.exe.starts_with(dir)) || BENCH.lock().unwrap().running
}

pub fn stop(kind: &str) {
    SESSIONS.lock().unwrap().remove(kind);
}
pub fn stop_all() {
    BENCH_STOP.store(true, Ordering::SeqCst);
    SESSIONS.lock().unwrap().clear();
}

pub fn status() -> Vec<SessionView> {
    let snap: Vec<(String, String, String, String, String, u64, bool, u16, PathBuf)> = {
        let mut g = SESSIONS.lock().unwrap();
        g.iter_mut()
            .map(|(k, s)| (k.clone(), s.coin.clone(), s.miner.clone(), s.pool.clone(), s.algo.clone(), s.since, s.p.alive(), s.p.port, s.p.log.clone()))
            .collect()
    };
    // Les requêtes HTTP se font hors du verrou.
    snap.into_iter()
        .map(|(slot, coin, miner, pool, algo, since, alive, port, log)| SessionView {
            stats: catalog::get().miner(&miner).filter(|_| alive).and_then(|m| query(&m.api, port)),
            log: tail(&log, 60),
            slot, coin, miner, pool, algo, since, alive,
        })
        .collect()
}

// ---------------------------------------------------------------- benchmarks

#[derive(Debug, Clone, Serialize, Default)]
pub struct BenchResult {
    pub kind: String,
    pub algo: String,
    pub miner: String,
    pub hr: f64,
    pub watts: f64,
    pub error: Option<String>,
}
#[derive(Debug, Clone, Serialize, Default)]
pub struct BenchState {
    pub running: bool,
    pub step: usize,
    pub total: usize,
    pub current: String,
    pub phase: String,
    pub live_hr: f64,
    pub results: Vec<BenchResult>,
}
static BENCH: Mutex<BenchState> = Mutex::new(BenchState {
    running: false, step: 0, total: 0, current: String::new(), phase: String::new(), live_hr: 0.0, results: Vec::new(),
});
static BENCH_STOP: AtomicBool = AtomicBool::new(false);

pub fn bench_state() -> BenchState {
    BENCH.lock().unwrap().clone()
}
pub fn bench_stop() {
    BENCH_STOP.store(true, Ordering::SeqCst);
}

pub fn gpu_vendor(s: &store::Settings) -> String {
    s.gpu
        .as_deref()
        .and_then(|g| catalog::get().device("gpu", g))
        .map(|d| d.vendor.clone())
        .unwrap_or("amd".into())
}

/// Algorithmes mesurables hors ligne sur ce matériel, limités à ceux qui servent à une pièce.
pub fn benchable(kind: &str, vendor: &str) -> Vec<String> {
    let c = catalog::get();
    let mut v: Vec<String> = c
        .algos
        .keys()
        .filter(|a| c.miners_for(a, kind, vendor).iter().any(|m| m.algos[*a].bench == 1))
        .filter(|a| c.coins.iter().any(|x| x.algo.as_deref() == Some(a.as_str())))
        .cloned()
        .collect();
    v.sort();
    v
}

/// Dialecte stratum attendu par famille d'algorithmes, avec une hauteur de bloc réaliste :
/// la taille du DAG, donc le hashrate, en dépend.
#[derive(Clone, Copy, PartialEq)]
enum Proto {
    Btc,
    ProgPow { height: u64, epoch: u64 },
    Eth { height: u64, epoch: u64 },
    /// EthereumStratum/1.0.0
    Nice { height: u64, epoch: u64 },
    Ergo { height: u64 },
}
fn proto(algo: &str) -> Proto {
    match algo {
        "kawpow" => Proto::ProgPow { height: 4_300_000, epoch: 7500 },
        "firopow" => Proto::ProgPow { height: 1_200_000, epoch: 1300 },
        "evrprogpow" => Proto::ProgPow { height: 1_600_000, epoch: 12000 },
        "meowpow" => Proto::ProgPow { height: 1_500_000, epoch: 7500 },
        "phihash" => Proto::ProgPow { height: 700_000, epoch: 7500 },
        "progpowz" => Proto::Eth { height: 3_300_000, epoch: 30000 },
        "etchash" => Proto::Nice { height: 23_000_000, epoch: 60000 },
        "ethash" => Proto::Nice { height: 22_500_000, epoch: 30000 },
        "autolykos2" => Proto::Ergo { height: 1_500_000 },
        _ => Proto::Btc,
    }
}
fn seed_hash(n: u64) -> String {
    use sha3::{Digest, Keccak256};
    let mut s = [0u8; 32];
    for _ in 0..n {
        s = Keccak256::digest(s).into();
    }
    s.iter().map(|b| format!("{b:02x}")).collect()
}

/// Faux pool local : donne du travail aux mineurs sans mode benchmark. Aucune connexion extérieure
/// et aucun portefeuille ; la difficulté est trop haute pour qu'une part soit envoyée.
const TARGET: &str = "00000000000000ffffffffffffffffffffffffffffffffffffffffffffffffff";
struct Mock {
    port: u16,
    stop: std::sync::Arc<AtomicBool>,
}
impl Mock {
    fn new(algo: &str) -> Result<Mock, String> {
        let proto = proto(algo);
        let l = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let port = l.local_addr().map_err(|e| e.to_string())?.port();
        l.set_nonblocking(true).map_err(|e| e.to_string())?;
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        std::thread::spawn(move || {
            while !s2.load(Ordering::SeqCst) {
                match l.accept() {
                    Ok((c, _)) => {
                        let _ = c.set_nonblocking(false);
                        std::thread::spawn(move || {
                            let _ = Mock::serve(c, proto);
                        });
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(50)),
                }
            }
        });
        Ok(Mock { port, stop })
    }
    fn serve(c: TcpStream, proto: Proto) -> std::io::Result<()> {
        let mut w = c.try_clone()?;
        let mut tx = move |v: Value| writeln!(w, "{v}");
        for l in BufReader::new(c).lines() {
            let Ok(m) = serde_json::from_str::<Value>(&l?) else { continue };
            let id = m["id"].clone();
            match m["method"].as_str().unwrap_or("") {
                "login" => {
                    let blob = format!("1010{}00000000{}01", "ab".repeat(37), "cd".repeat(32));
                    tx(serde_json::json!({"id": id, "jsonrpc": "2.0", "error": null, "result": {"id": "1", "status": "OK",
                        "job": {"id": "1", "job_id": "1", "blob": blob, "target": "01000000", "height": 3000000, "seed_hash": "11".repeat(32)}}}))?;
                }
                "eth_submitLogin" | "eth_getWork" | "mining.authorize" if matches!(proto, Proto::Eth { .. }) => {
                    let Proto::Eth { height, epoch } = proto else { continue };
                    let job = serde_json::json!([format!("0x{}", "ab".repeat(32)), format!("0x{}", seed_hash(height / epoch)), format!("0x{TARGET}"), format!("0x{height:x}")]);
                    if m["method"] == "eth_getWork" {
                        tx(serde_json::json!({"id": id, "jsonrpc": "2.0", "result": job}))?;
                    } else {
                        tx(serde_json::json!({"id": id, "jsonrpc": "2.0", "result": true}))?;
                        tx(serde_json::json!({"id": 0, "jsonrpc": "2.0", "result": job}))?;
                    }
                }
                "mining.subscribe" if matches!(proto, Proto::ProgPow { .. }) => {
                    tx(serde_json::json!({"id": id, "error": null, "result": [null, "0001"]}))?
                }
                "mining.subscribe" if matches!(proto, Proto::Nice { .. }) => {
                    tx(serde_json::json!({"id": id, "error": null, "result": [["mining.notify", "1", "EthereumStratum/1.0.0"], "0001"]}))?
                }
                "mining.authorize" if proto != Proto::Btc => {
                    tx(serde_json::json!({"id": id, "error": null, "result": true}))?;
                    if let Proto::ProgPow { height, epoch } = proto {
                        tx(serde_json::json!({"id": null, "method": "mining.set_target", "params": [TARGET]}))?;
                        tx(serde_json::json!({"id": null, "method": "mining.notify", "params": ["1", "ab".repeat(32), seed_hash(height / epoch), TARGET, true, height, "1b00ffff"]}))?;
                    } else if let Proto::Nice { height, epoch } = proto {
                        tx(serde_json::json!({"id": null, "method": "mining.set_difficulty", "params": [1000]}))?;
                        tx(serde_json::json!({"id": null, "method": "mining.notify", "params": ["1", seed_hash(height / epoch), "ab".repeat(32), true]}))?;
                    } else if let Proto::Ergo { height } = proto {
                        tx(serde_json::json!({"id": null, "method": "mining.set_difficulty", "params": [1]}))?;
                        tx(serde_json::json!({"id": null, "method": "mining.notify", "params": ["1", height, "ab".repeat(32), "", "", "00000004", format!("1{}", "0".repeat(60)), "", true]}))?;
                    }
                }
                "mining.subscribe" => {
                    tx(serde_json::json!({"id": id, "error": null, "result": [[["mining.set_difficulty", "1"], ["mining.notify", "1"]], "00000001", 4]}))?
                }
                "mining.authorize" => {
                    tx(serde_json::json!({"id": id, "error": null, "result": true}))?;
                    tx(serde_json::json!({"id": null, "method": "mining.set_difficulty", "params": [1000000]}))?;
                    let cb1 = format!("0100000001{}ffffffff20", "00".repeat(32));
                    let cb2 = format!("ffffffff0100f2052a010000001976a914{}88ac00000000", "11".repeat(20));
                    tx(serde_json::json!({"id": null, "method": "mining.notify", "params": ["1", "ab".repeat(32), cb1, cb2, [], "20000000", "1c00ffff", "694c0000", true]}))?;
                }
                _ if !id.is_null() => tx(serde_json::json!({"id": id, "error": null, "result": true}))?,
                _ => {}
            }
        }
        Ok(())
    }
}
impl Drop for Mock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Le hashrate a-t-il fini de monter ? Compare le dernier tiers des relevés au précédent.
fn stable(v: &[f64]) -> bool {
    let n = v.len() / 3;
    if n < 2 {
        return false;
    }
    let (a, b) = (market::median(v[n..2 * n].to_vec()), market::median(v[2 * n..].to_vec()));
    matches!((a, b), (Some(a), Some(b)) if (b / a - 1.0).abs() < 0.04)
}

/// Mesure un algorithme : attente du premier hashrate, puis `secs` secondes de relevés.
pub fn bench_one(kind: &str, algo: &str, m: &Miner, secs: u64) -> Result<Stats, String> {
    let a = &m.algos[algo];
    install::install(m, false)?;
    let mock = if m.bench.iter().any(|x| x.contains("{mock}")) { Some(Mock::new(algo)?) } else { None };
    let port = free_port()?;
    let coin = catalog::get().coins.iter().find(|c| c.algo.as_deref() == Some(algo) && c.pers.is_some());
    let mock_port = mock.as_ref().map(|x| x.port).unwrap_or(0).to_string();
    let args = build(m, a, kind, &m.bench, coin, &[("api", &port.to_string()), ("mock", &mock_port)]);
    let mut p = spawn(m, &args, port, &format!("bench-{kind}-{algo}-{}", m.id))?;
    let t0 = Instant::now();
    let mut first: Option<Instant> = None;
    let mut hr = vec![];
    let mut w = vec![];
    // Construire un DAG de plusieurs Go peut prendre plus d'une minute.
    let warm = Duration::from_secs(100);
    loop {
        std::thread::sleep(Duration::from_millis(1000));
        if BENCH_STOP.load(Ordering::SeqCst) {
            return Err("arrêté".into());
        }
        if !p.alive() {
            let l = tail(&p.log, 200);
            let why = l.iter().rev().find(|x| {
                let x = x.to_lowercase();
                x.contains("error") || x.contains("fail") || x.contains("not supported") || x.contains("not enough") || x.contains("invalid")
            });
            return Err(format!("{} s'est arrêté : {}", m.name, why.or(l.last()).cloned().unwrap_or("sans message".into())));
        }
        if let Some(s) = query(&m.api, port) {
            if s.hr > 0.0 {
                let f = *first.get_or_insert_with(Instant::now);
                let mut b = BENCH.lock().unwrap();
                b.live_hr = s.hr;
                b.phase = "mesure".into();
                drop(b);
                // Les 6 premières secondes de chauffe sont écartées.
                if f.elapsed() > Duration::from_secs(6) {
                    hr.push(s.hr);
                    if s.watts > 0.0 {
                        w.push(s.watts);
                    }
                }
                let el = f.elapsed();
                if el > Duration::from_secs(6 + secs) && (stable(&hr) || el > Duration::from_secs(6 + secs + 45)) {
                    break;
                }
            }
        }
        // Certains mineurs restent ouverts à 0 H/s après une erreur fatale du pilote : inutile d'attendre.
        if first.is_none() && t0.elapsed() > Duration::from_secs(12) {
            let fatal = tail(&p.log, 200).into_iter().find(|l| {
                let l = l.to_lowercase();
                l.contains("error in loading kernels") || l.contains("kernel build error") || l.contains("health check failed")
                    || (t0.elapsed() > Duration::from_secs(35) && regex::Regex::new(r"\|\s*\w+ error\s+\|").unwrap().is_match(&l))
            });
            if let Some(l) = fatal {
                return Err(format!("{} ne fonctionne pas avec cette carte ou ce pilote : {}", m.name, l.trim()));
            }
        }
        if first.is_none() && t0.elapsed() > warm {
            return Err(format!("{} n'a produit aucun hashrate en {} s.", m.name, warm.as_secs()));
        }
        if t0.elapsed() > warm + Duration::from_secs(secs + 60) {
            break;
        }
    }
    // Seule la fin de la mesure compte : le début contient encore la montée en régime.
    let hr = hr.split_off(hr.len() / 2);
    let h = market::median(hr).ok_or("Aucune mesure exploitable.")?;
    Ok(Stats { hr: h, watts: market::median(w).unwrap_or(0.0), ..Default::default() })
}

pub fn bench_start(jobs: Vec<(String, String)>, secs: u64) -> Result<(), String> {
    if !SESSIONS.lock().unwrap().is_empty() {
        return Err("Arrête le minage avant de mesurer : les deux se gêneraient et fausseraient le résultat.".into());
    }
    {
        let mut b = BENCH.lock().unwrap();
        if b.running {
            return Err("Un benchmark est déjà en cours.".into());
        }
        *b = BenchState { running: true, total: jobs.len(), phase: "préparation".into(), ..Default::default() };
    }
    BENCH_STOP.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        let s = store::load();
        let c = catalog::get();
        for (i, (kind, algo)) in jobs.iter().enumerate() {
            if BENCH_STOP.load(Ordering::SeqCst) {
                break;
            }
            let vendor = if kind == "cpu" { "cpu".into() } else { gpu_vendor(&s) };
            {
                let mut b = BENCH.lock().unwrap();
                b.step = i + 1;
                b.current = algo.clone();
                b.phase = "démarrage".into();
                b.live_hr = 0.0;
            }
            let mut res = BenchResult { kind: kind.clone(), algo: algo.clone(), error: Some("Aucun mineur ne sait mesurer cet algorithme hors ligne.".into()), ..Default::default() };
            let mut best_fee = 0.0;
            // Tous les mineurs compatibles passent : on garde le plus rapide sur cette machine.
            let mut errs: Vec<String> = vec![];
            for m in c.miners_for(algo, kind, &vendor).into_iter().filter(|m| m.algos[algo.as_str()].bench == 1) {
                if BENCH_STOP.load(Ordering::SeqCst) {
                    break;
                }
                BENCH.lock().unwrap().phase = format!("démarrage de {}", m.name);
                match bench_one(kind, algo, m, secs) {
                    // Frais déduits, pour comparer ce qui arrive vraiment au portefeuille.
                    Ok(st) if st.hr * (1.0 - m.algos[algo.as_str()].fee / 100.0) > res.hr * (1.0 - best_fee / 100.0) => {
                        res.miner = m.name.clone();
                        res.hr = st.hr;
                        res.watts = st.watts;
                        best_fee = m.algos[algo.as_str()].fee;
                    }
                    Ok(_) => {}
                    Err(e) => errs.push(e),
                }
            }
            if res.hr > 0.0 {
                res.error = None;
            } else if !errs.is_empty() {
                res.error = Some(errs.join(" · "));
            }
            if res.error.is_none() {
                let dev = if kind == "cpu" { s.cpu.clone() } else { s.gpu.clone() }.unwrap_or("inconnu".into());
                let me = Measure { hr: res.hr, w: res.watts, kind: "mesure".into(), miner: Some(res.miner.clone()), at: store::now() };
                let _ = store::update(|s| {
                    s.measures.entry(format!("{kind}:{dev}")).or_default().insert(algo.clone(), me);
                });
            }
            if !BENCH_STOP.load(Ordering::SeqCst) || res.error.is_none() {
                BENCH.lock().unwrap().results.push(res);
            }
        }
        let mut b = BENCH.lock().unwrap();
        b.running = false;
        b.phase = if BENCH_STOP.load(Ordering::SeqCst) { "arrêté" } else { "terminé" }.into();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn remplit_les_modeles_en_une_passe() {
        let r = fill(&["{user}@{host}".into(), "{inconnu}".into()], &[("user", "{host}"), ("host", "h:1")]);
        assert_eq!(r, vec!["{host}@h:1", "{inconnu}"]);
    }
    #[test]
    fn valide_adresses_et_hotes() {
        let prl = catalog::get().coin("pearl").unwrap();
        assert!(valid_wallet(prl, "").is_err());
        assert!(valid_wallet(prl, "0x1234").is_err());
        assert!(valid_wallet(prl, &format!("prl1p{}", "q".repeat(58))).is_ok());
        assert!(valid_wallet(prl, "prl1p --config x").is_err());
        assert!(valid_wallet(prl, "--config=x").is_err());
        assert!(valid_host("veinpool.fr:3740").is_ok());
        for bad in ["veinpool.fr", "a b:1", "-x:1", "h:99999", "h:0", "http://x:1"] {
            assert!(valid_host(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn lit_les_api() {
        let bz = json!({"pools":[{"hashrate":1.357e14,"power":316.0,"valid_solutions":16,"rejected_solutions":0}],"devices":[]});
        assert_eq!(parse_stats("bz", &bz).unwrap().watts, 316.0);
        let srb = json!({"algorithms":[{"hashrate":{"1min":10.0,"cpu":{"thread0":4.0,"thread1":5.0},"gpu":{}},"shares":{"accepted":3,"rejected":1}}],"gpu_devices":[]});
        let s = parse_stats("srb", &srb).unwrap();
        assert_eq!((s.hr, s.accepted, s.rejected), (9.0, 3, 1));
        let x = json!({"hashrate":{"total":[null,6700.0,null]},"connection":{"accepted":2,"rejected":0}});
        assert_eq!(parse_stats("xmrig", &x).unwrap().hr, 6700.0);
        let l = json!({"Algorithms":[{"Total_Performance":60.0,"Performance_Factor":1000000.0,"Total_Accepted":1,"Total_Rejected":0}],"Workers":[{"Power":100.0,"Core_Temp":50}]});
        assert_eq!(parse_stats("lol", &l).unwrap().hr, 6e7);
        assert!(parse_stats("bz", &json!({})).is_none());
    }
    #[test]
    fn graine_du_dag() {
        // Première époque d'Ethereum : keccak256 de 32 octets nuls
        assert_eq!(seed_hash(1), "290decd9548b62a8d60345a988386fc84ba6bc95484008f6362f93160ef3e563");
        assert_eq!(TARGET.len(), 64);
    }
    #[test]
    fn attend_un_hashrate_stable() {
        assert!(!stable(&[1.0, 2.0, 4.0, 8.0, 16.0, 32.0]));
        assert!(stable(&[5.0, 9.0, 10.0, 10.1, 10.0, 10.1]));
        assert!(!stable(&[10.0, 10.0]));
    }
    #[test]
    fn le_job_tue_les_enfants() {
        // cmd lance ping : fermer le job doit tuer les deux.
        let job = Job::new().unwrap();
        let mut c = Command::new("cmd").args(["/c", "ping -n 30 127.0.0.1 >nul"]).creation_flags(NO_WINDOW).spawn().unwrap();
        assert!(job.add(&c));
        std::thread::sleep(Duration::from_millis(300));
        assert!(c.try_wait().unwrap().is_none());
        drop(job);
        // L'arrêt est asynchrone ; sans le job, ping durerait 30 s.
        let t = Instant::now();
        while c.try_wait().unwrap().is_none() {
            assert!(t.elapsed() < Duration::from_secs(10), "le processus a survécu au job");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
