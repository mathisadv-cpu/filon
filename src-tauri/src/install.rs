//! Téléchargement des mineurs depuis leur dépôt GitHub officiel, avec empreinte SHA-256 imposée.
use crate::catalog::{self, Miner};
use crate::store;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Progression par mineur : (octets reçus, total)
pub static PROGRESS: Mutex<BTreeMap<String, (u64, u64)>> = Mutex::new(BTreeMap::new());

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn file_hash(p: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(p).map_err(explain)?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).map_err(explain)?;
    Ok(hex(&h.finalize()))
}

/// 225 / 226 : Windows Defender a bloqué ou supprimé le fichier.
pub fn explain(e: std::io::Error) -> String {
    match e.raw_os_error() {
        Some(225) | Some(226) => "DEFENDER".into(),
        _ => e.to_string(),
    }
}

/// Ce qui est installé, consigné hors du dossier exclu de l'antivirus.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Installed {
    pub version: String,
    /// empreinte de l'exécutable
    pub exe_sha: String,
    /// versions dont le démarrage a échoué : jamais retentées
    #[serde(default)]
    pub bad: Vec<String>,
}

/// Archive à télécharger.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

fn dir(m: &Miner, version: &str) -> PathBuf {
    store::miners_dir().join(format!("{}-{version}", m.id))
}
fn manifest(id: &str) -> PathBuf {
    store::root().join("empreintes").join(format!("{id}.json"))
}
pub fn installed(m: &Miner) -> Option<Installed> {
    serde_json::from_str(&std::fs::read_to_string(manifest(&m.id)).ok()?).ok()
}
fn save(m: &Miner, i: &Installed) -> Result<(), String> {
    let p = manifest(&m.id);
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    let t = p.with_extension("tmp");
    std::fs::write(&t, serde_json::to_string_pretty(i).unwrap()).map_err(|e| e.to_string())?;
    std::fs::rename(t, p).map_err(|e| e.to_string())
}

fn find(d: &Path, name: &str) -> Option<PathBuf> {
    for e in std::fs::read_dir(d).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(x) = find(&p, name) {
                return Some(x);
            }
        } else if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name)) {
            return Some(p);
        }
    }
    None
}

/// Chemin de l'exécutable, après contrôle qu'il n'a pas été modifié depuis l'installation.
pub fn verified_exe(m: &Miner) -> Result<PathBuf, String> {
    let i = installed(m).ok_or_else(|| format!("{} n'est pas installé.", m.name))?;
    // Présent hier, absent aujourd'hui : l'antivirus l'a supprimé.
    let exe = find(&dir(m, &i.version), &m.exe).ok_or("DEFENDER")?;
    if file_hash(&exe)? != i.exe_sha {
        return Err(format!("{} a été modifié depuis son installation : Filon refuse de le lancer. Réinstalle-le depuis Réglages.", m.name));
    }
    Ok(exe)
}

// ------------------------------------------------------------ versions

/// « v1.98a » > « 1.98 » ; « 0.52.10 » > « 0.52.3 »
pub fn newer(a: &str, b: &str) -> bool {
    fn key(s: &str) -> Vec<(u64, String)> {
        s.trim_start_matches(['v', 'V'])
            .split(['.', '-'])
            .map(|p| {
                let n = p.chars().take_while(|c| c.is_ascii_digit()).count();
                (p[..n].parse().unwrap_or(0), p[n..].to_lowercase())
            })
            .collect()
    }
    let (mut x, mut y) = (key(a), key(b));
    let n = x.len().max(y.len());
    x.resize(n, (0, String::new()));
    y.resize(n, (0, String::new()));
    x > y
}

/// Retrouve l'archive Windows d'une nouvelle version d'après le nom de celle qu'on connaît.
fn asset_pattern(m: &Miner) -> regex::Regex {
    let name = m.url.rsplit('/').next().unwrap_or("");
    let mut p = regex::escape(name);
    for v in [m.version.clone(), m.version.replace('.', "-")] {
        p = p.replace(&regex::escape(&v), r"\d[0-9A-Za-z]*(?:[.\-]\d+[a-z]?)*");
    }
    regex::Regex::new(&format!("^{p}$")).unwrap()
}

pub fn pick_release(m: &Miner, v: &Value) -> Result<Release, String> {
    if v["draft"] == true || v["prerelease"] == true {
        return Err("version de test ignorée".into());
    }
    let tag = v["tag_name"].as_str().ok_or("réponse GitHub inattendue")?;
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    if version.is_empty() || !version.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)) || version.contains("..") {
        return Err("numéro de version inattendu".into());
    }
    let re = asset_pattern(m);
    let a = v["assets"].as_array().into_iter().flatten()
        .find(|a| a["name"].as_str().is_some_and(|n| re.is_match(n)))
        .ok_or("archive Windows introuvable dans la dernière version")?;
    let url = a["browser_download_url"].as_str().unwrap_or("");
    if !url.starts_with(&format!("https://github.com/{}/releases/download/", m.repo)) {
        return Err("adresse de téléchargement inattendue".into());
    }
    let sha = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).filter(|d| d.len() == 64)
        .ok_or("GitHub ne publie pas d'empreinte pour ce fichier")?;
    Ok(Release { version, url: url.into(), sha256: sha.into(), size: a["size"].as_u64().unwrap_or(0) })
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .user_agent("Filon")
        .https_only(true)
        .build()
}

pub fn latest_json(repo: &str) -> Result<Value, String> {
    agent().get(&format!("https://api.github.com/repos/{repo}/releases/latest")).call()
        .map_err(|e| match e {
            ureq::Error::Status(403 | 429, _) => "GitHub limite les requêtes, nouvel essai plus tard".to_string(),
            ureq::Error::Status(404, _) => "aucune version publiée".into(),
            ureq::Error::Status(c, _) => format!("GitHub répond {c}"),
            ureq::Error::Transport(_) => "GitHub est injoignable".into(),
        })?
        .into_json().map_err(|e| e.to_string())
}

fn pinned(m: &Miner) -> Release {
    Release { version: m.version.clone(), url: m.url.clone(), sha256: m.sha256.clone(), size: m.size }
}

pub fn download(id: &str, name: &str, r: &Release) -> Result<Vec<u8>, String> {
    PROGRESS.lock().unwrap().insert(id.into(), (0, r.size));
    let res = (|| {
        let resp = agent().get(&r.url).call().map_err(|e| format!("Téléchargement impossible : {e}"))?;
        let mut data = Vec::with_capacity(r.size as usize);
        let mut rd = resp.into_reader().take(r.size + 1);
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let n = rd.read(&mut buf).map_err(|e| format!("Téléchargement interrompu : {e}"))?;
            if n == 0 {
                break;
            }
            data.extend_from_slice(&buf[..n]);
            PROGRESS.lock().unwrap().insert(id.into(), (data.len() as u64, r.size));
        }
        if hex(&Sha256::digest(&data)) != r.sha256 {
            return Err(format!("L'empreinte SHA-256 de {name} ne correspond pas : fichier rejeté, rien n'a été installé."));
        }
        Ok(data)
    })();
    PROGRESS.lock().unwrap().remove(id);
    res
}

/// Extrait l'archive dans son propre dossier et rend l'empreinte de l'exécutable.
fn extract(m: &Miner, version: &str, data: Vec<u8>) -> Result<String, String> {
    let d = dir(m, version);
    if d.exists() {
        std::fs::remove_dir_all(&d).map_err(explain)?;
    }
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|e| e.to_string())?;
    let mut exe_hash = None;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        // enclosed_name écarte les chemins qui sortiraient du dossier.
        let Some(rel) = f.enclosed_name() else { continue };
        let out = d.join(rel);
        if f.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut b = vec![];
        f.read_to_end(&mut b).map_err(|e| e.to_string())?;
        if out.file_name().is_some_and(|n| n.eq_ignore_ascii_case(&m.exe)) {
            exe_hash = Some(hex(&Sha256::digest(&b)));
        }
        std::fs::File::create(&out).and_then(|mut o| o.write_all(&b)).map_err(explain)?;
    }
    let h = exe_hash.ok_or("Exécutable introuvable dans l'archive.")?;
    // Defender supprime parfois le fichier juste après l'écriture.
    std::thread::sleep(Duration::from_millis(400));
    let exe = find(&d, &m.exe).ok_or("DEFENDER")?;
    if file_hash(&exe)? != h {
        return Err("DEFENDER".into());
    }
    Ok(h)
}

/// La nouvelle version doit au moins démarrer avant de remplacer l'ancienne.
fn smoke(m: &Miner, version: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let exe = find(&dir(m, version), &m.exe).ok_or("DEFENDER")?;
    let mut c = std::process::Command::new(&exe)
        .arg("--help")
        .current_dir(exe.parent().unwrap())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(explain)?;
    for _ in 0..100 {
        match c.try_wait() {
            // Un code NTSTATUS d'erreur (0xC…) signale un plantage ou une DLL absente.
            Ok(Some(s)) if (s.code().unwrap_or(0) as u32) >= 0xC000_0000 => return Err("la nouvelle version plante au démarrage".into()),
            Ok(Some(_)) => return Ok(()),
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.to_string()),
        }
    }
    let _ = c.kill();
    let _ = c.wait();
    Ok(())
}

static INSTALLING: Mutex<()> = Mutex::new(());

fn deploy(m: &Miner, r: &Release, bad: Vec<String>) -> Result<(), String> {
    let data = download(&m.id, &m.name, r)?;
    let h = extract(m, &r.version, data)?;
    smoke(m, &r.version)?;
    save(m, &Installed { version: r.version.clone(), exe_sha: h, bad })
}

/// Installe le mineur s'il manque : la dernière version, sinon celle vérifiée par Filon.
pub fn install(m: &Miner, force: bool) -> Result<(), String> {
    let _g = INSTALLING.lock().unwrap_or_else(|e| e.into_inner());
    if !force && verified_exe(m).is_ok() {
        return Ok(());
    }
    if force && installed(m).is_some_and(|i| crate::mining::in_use(&dir(m, &i.version))) {
        return Err(format!("{} est en marche : arrête le minage ou le benchmark avant de le réinstaller.", m.name));
    }
    let bad = installed(m).map(|i| i.bad).unwrap_or_default();
    if store::load().auto_update {
        if let Ok(r) = latest_json(&m.repo).and_then(|v| pick_release(m, &v)) {
            if newer(&r.version, &m.version) && !bad.contains(&r.version) && deploy(m, &r, bad.clone()).is_ok() {
                return Ok(());
            }
        }
    }
    deploy(m, &pinned(m), bad)
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct UpdateReport {
    pub miner: String,
    pub from: String,
    pub to: String,
    pub error: Option<String>,
}

/// Met à jour les mineurs installés. Chaque version a son dossier : un mineur en marche n'est
/// jamais touché, la nouvelle version servira au lancement suivant.
pub fn update_all() -> Vec<UpdateReport> {
    let mut out = vec![];
    for m in &catalog::get().miners {
        let _g = INSTALLING.lock().unwrap_or_else(|e| e.into_inner());
        let Some(cur) = installed(m) else { continue };
        let mut rep = UpdateReport { miner: m.name.clone(), from: cur.version.clone(), to: cur.version.clone(), error: None };
        match latest_json(&m.repo).and_then(|v| pick_release(m, &v)) {
            Ok(r) if newer(&r.version, &cur.version) && !cur.bad.contains(&r.version) => {
                rep.to = r.version.clone();
                if let Err(e) = deploy(m, &r, cur.bad.clone()) {
                    // Seul un plantage condamne une version ; une coupure réseau se retente.
                    if e.contains("plante") {
                        let mut c = cur.clone();
                        c.bad.push(r.version.clone());
                        let _ = save(m, &c);
                        let _ = std::fs::remove_dir_all(dir(m, &r.version));
                    }
                    rep.error = Some(e);
                }
            }
            Ok(_) => {}
            Err(e) => rep.error = Some(e),
        }
        clean(m);
        out.push(rep);
    }
    out
}

/// Retire les anciennes versions ; Windows refuse d'effacer celle qui tourne, elle partira plus tard.
fn clean(m: &Miner) {
    let Some(cur) = installed(m) else { return };
    let pre = format!("{}-", m.id);
    let keep = format!("{pre}{}", cur.version);
    if find(&dir(m, &cur.version), &m.exe).is_none() {
        return;
    }
    for e in std::fs::read_dir(store::miners_dir()).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with(&pre) && n != keep && !crate::mining::in_use(&e.path()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compare_les_versions() {
        assert!(newer("0.52.10", "0.52.3"));
        assert!(newer("1.98a", "1.98"));
        assert!(newer("v4.0.1", "4.0.0"));
        assert!(!newer("4.0.0", "v4.0.0"));
        assert!(!newer("3.9.9", "4.0.0"));
    }
    #[test]
    fn retrouve_l_archive_de_la_version_suivante() {
        for (id, name) in [
            ("srbminer", "SRBMiner-Multi-4-0-1-win64.zip"),
            ("xmrig", "xmrig-6.28.0-windows-x64.zip"),
            ("bzminer", "bzminer_v102.00_windows.zip"),
            ("lolminer", "lolMiner_v1.99_Win64.zip"),
            ("wildrig", "wildrig-multi-windows-0.53.0.zip"),
            ("rigel", "rigel-1.24.0-win.zip"),
            ("onezero", "onezerominer-win64-1.9.0.zip"),
        ] {
            let m = catalog::get().miner(id).unwrap();
            let re = asset_pattern(m);
            assert!(re.is_match(name), "{re}");
            assert!(re.is_match(m.url.rsplit('/').next().unwrap()));
        }
        let x = asset_pattern(catalog::get().miner("xmrig").unwrap());
        assert!(!x.is_match("xmrig-6.28.0-windows-gcc-x64.zip") && !x.is_match("xmrig-6.28.0-windows-arm64.zip"));
        let l = asset_pattern(catalog::get().miner("lolminer").unwrap());
        assert!(!l.is_match("lolMiner_v1.98a_Win64_cln.zip"));
    }
    #[test]
    fn refuse_une_version_douteuse() {
        let m = catalog::get().miner("xmrig").unwrap();
        let mk = |url: &str, dg: Value, tag: &str| json!({"tag_name": tag, "assets": [{"name": "xmrig-6.28.0-windows-x64.zip", "browser_download_url": url, "digest": dg, "size": 5}]});
        let good = "https://github.com/xmrig/xmrig/releases/download/v6.28.0/xmrig-6.28.0-windows-x64.zip";
        let dg = json!(format!("sha256:{}", "a".repeat(64)));
        assert_eq!(pick_release(m, &mk(good, dg.clone(), "v6.28.0")).unwrap().version, "6.28.0");
        assert!(pick_release(m, &mk("https://evil.example/x.zip", dg.clone(), "v6.28.0")).is_err());
        assert!(pick_release(m, &mk(good, Value::Null, "v6.28.0")).is_err());
        assert!(pick_release(m, &mk(good, dg, "../../x")).is_err());
    }
}
