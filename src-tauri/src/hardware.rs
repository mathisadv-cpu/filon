//! Détection du matériel et rapprochement avec le catalogue.
use crate::catalog;
use regex::Regex;
use serde::Serialize;
use winreg::enums::*;
use winreg::RegKey;

#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub name: String,
    pub vendor: String,
    /// Identifiant du catalogue, si la carte est connue
    pub id: Option<String>,
    pub vram: Option<f64>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Drive {
    pub mount: String,
    pub kind: String,
    pub total_tb: f64,
    pub free_tb: f64,
}
#[derive(Debug, Clone, Serialize)]
pub struct Hardware {
    pub gpus: Vec<Found>,
    pub cpu: Found,
    pub threads: usize,
    pub ram_gb: f64,
    pub drives: Vec<Drive>,
}

pub fn gpu_key(name: &str) -> String {
    let n = name.to_lowercase();
    let n = Regex::new(r"\((r|tm)\)|™|®").unwrap().replace_all(&n, " ").to_string();
    let n = Regex::new(r"\b(nvidia|amd|intel|geforce|radeon|graphics|laptop gpu|series|go|gb)\b")
        .unwrap()
        .replace_all(&n, " ")
        .to_string();
    Regex::new(r"[^a-z0-9]+").unwrap().replace_all(&n, "-").trim_matches('-').to_string()
}

pub fn match_gpu(name: &str, vram: Option<f64>) -> Option<String> {
    let c = catalog::get();
    let k = gpu_key(name);
    if k.is_empty() {
        return None;
    }
    let has = |id: &str| c.gpus.iter().any(|g| g.id == id);
    // Une carte mobile n'a pas les hashrates de sa version de bureau.
    if name.to_lowercase().contains("laptop") {
        let id = format!("{k}-laptop");
        return has(&id).then_some(id);
    }
    if let Some(v) = vram {
        let id = format!("{k}-{}gb", v.round() as i64);
        if has(&id) {
            return Some(id);
        }
    }
    if has(&k) {
        return Some(k);
    }
    let pre = format!("{k}-");
    let mut l: Vec<&str> = c
        .gpus
        .iter()
        .map(|g| g.id.as_str())
        .filter(|i| i.starts_with(&pre) && i[pre.len()..].ends_with("gb"))
        .collect();
    l.sort();
    l.last().map(|s| s.to_string())
}

pub fn cpu_key(name: &str) -> String {
    let n = name.to_lowercase();
    let n = Regex::new(r"\((r|tm)\)").unwrap().replace_all(&n, "").to_string();
    let n = Regex::new(r"@.*|\s(w/|with) radeon.*").unwrap().replace_all(&n, "").to_string();
    let n = Regex::new(r"\b(amd|intel|cpu|processor|\d+-core|\d+th gen)\b")
        .unwrap()
        .replace_all(&n, " ")
        .to_string();
    let n = if n.contains("ultra") { n } else { n.replace("core", " ") };
    Regex::new(r"[^a-z0-9]+").unwrap().replace_all(&n, "-").trim_matches('-').to_string()
}

pub fn match_cpu(name: &str) -> Option<String> {
    let k = cpu_key(name);
    let c = catalog::get();
    c.cpus.iter().find(|d| d.id == k || cpu_key(&d.name) == k).map(|d| d.id.clone())
}

fn gpus() -> Vec<Found> {
    let mut out: Vec<Found> = vec![];
    let base = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(base) else { return out };
    for s in k.enum_keys().flatten() {
        let Ok(d) = k.open_subkey(&s) else { continue };
        let dev: String = d.get_value("MatchingDeviceId").unwrap_or_default();
        let dev = dev.to_lowercase();
        // Uniquement de vraies cartes PCI : pas les écrans virtuels.
        let vendor = if dev.contains("ven_10de") {
            "nvidia"
        } else if dev.contains("ven_1002") {
            "amd"
        } else if dev.contains("ven_8086") {
            "intel"
        } else {
            continue;
        };
        let name: String = d.get_value("DriverDesc").unwrap_or_default();
        let vram = d
            .get_value::<u64, _>("HardwareInformation.qwMemorySize")
            .ok()
            .map(|b| b as f64 / 1073741824.0);
        out.push(Found { id: match_gpu(&name, vram), name, vendor: vendor.into(), vram });
    }
    out.sort_by(|a, b| {
        b.id.is_some()
            .cmp(&a.id.is_some())
            .then(b.vram.partial_cmp(&a.vram).unwrap_or(std::cmp::Ordering::Equal))
    });
    // Une même carte peut laisser d'anciennes entrées de pilote.
    out.dedup_by(|a, b| a.name == b.name);
    out
}

pub fn detect() -> Hardware {
    use sysinfo::{DiskKind, Disks, System};
    let mut sys = System::new();
    sys.refresh_memory();
    sys.refresh_cpu_all();
    let name = sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
    let vendor = if name.contains("AMD") { "amd" } else { "intel" };
    let drives = Disks::new_with_refreshed_list()
        .iter()
        .filter(|d| !d.is_removable() && d.total_space() > 20_000_000_000)
        .map(|d| Drive {
            mount: d.mount_point().to_string_lossy().to_string(),
            kind: match d.kind() {
                DiskKind::HDD => "HDD",
                DiskKind::SSD => "SSD",
                _ => "Disque",
            }
            .into(),
            total_tb: d.total_space() as f64 / 1e12,
            free_tb: d.available_space() as f64 / 1e12,
        })
        .collect();
    Hardware {
        gpus: gpus(),
        cpu: Found { id: match_cpu(&name), name, vendor: vendor.into(), vram: None },
        threads: sys.cpus().len(),
        ram_gb: sys.total_memory() as f64 / 1073741824.0,
        drives,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rapproche_les_cartes() {
        assert_eq!(match_gpu("AMD Radeon RX 9070 XT", Some(16.0)).as_deref(), Some("rx-9070-xt"));
        assert_eq!(match_gpu("NVIDIA GeForce RTX 4060 Ti", Some(8.0)).as_deref(), Some("rtx-4060-ti-8gb"));
        assert_eq!(match_gpu("NVIDIA GeForce RTX 4060 Ti", Some(16.0)).as_deref(), Some("rtx-4060-ti-16gb"));
        assert_eq!(match_gpu("NVIDIA GeForce RTX 4090", Some(24.0)).as_deref(), Some("rtx-4090"));
        assert_eq!(match_gpu("NVIDIA GeForce RTX 3060 Laptop GPU", Some(6.0)).as_deref(), Some("rtx-3060-laptop"));
        assert_eq!(match_gpu("NVIDIA GeForce RTX 4090 Laptop GPU", Some(16.0)), None);
        assert!(match_gpu("Intel(R) Arc(TM) B580 Graphics", Some(12.0)).is_some());
        assert_eq!(match_gpu("Microsoft Basic Display Adapter", None), None);
    }
    #[test]
    fn rapproche_les_processeurs() {
        assert_eq!(match_cpu("AMD Ryzen 9 5950X 16-Core Processor            ").as_deref(), Some("ryzen-9-5950x"));
        assert!(match_cpu("13th Gen Intel(R) Core(TM) i7-13700K").is_some());
        assert!(match_cpu("Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz").is_some());
    }
}
