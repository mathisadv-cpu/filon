//! Exclusion Windows Defender, limitée au dossier des mineurs et toujours validée par l'utilisateur (UAC).
use crate::store;
use std::os::windows::process::CommandExt;
use std::process::Command;
const NO_WINDOW: u32 = 0x0800_0000;

fn quote(p: &str) -> String {
    format!("'{}'", p.replace('\'', "''"))
}

fn marker() -> std::path::PathBuf {
    store::root().join("exclusion-defender.txt")
}

/// Interroge Defender ; sans droits administrateur, Windows masque souvent la réponse :
/// on se fie alors à la dernière modification réussie faite par Filon.
pub fn is_excluded() -> Option<bool> {
    ask().or_else(|| {
        let dir = store::miners_dir().to_string_lossy().to_string();
        std::fs::read_to_string(marker()).ok().map(|t| t.trim() == dir)
    })
}

fn ask() -> Option<bool> {
    let exe = std::path::PathBuf::from(std::env::var("ProgramFiles").ok()?)
        .join(r"Windows Defender\MpCmdRun.exe");
    let o = Command::new(exe)
        .args(["-CheckExclusion", "-path"])
        .arg(store::miners_dir())
        .creation_flags(NO_WINDOW)
        .output()
        .ok()?;
    let t = String::from_utf8_lossy(&o.stdout).to_lowercase();
    if t.contains("is not excluded") {
        Some(false)
    } else if t.contains("is excluded") {
        Some(true)
    } else {
        None
    }
}

pub fn set(add: bool) -> Result<bool, String> {
    let dir = store::miners_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let verb = if add { "Add-MpPreference" } else { "Remove-MpPreference" };
    let inner = format!(
        "try {{ {verb} -ExclusionPath {} -ErrorAction Stop; exit 0 }} catch {{ exit 1 }}",
        quote(&dir.to_string_lossy())
    );
    let utf16: Vec<u8> = inner.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let outer = format!(
        "try {{ $p = Start-Process powershell.exe -Verb RunAs -WindowStyle Hidden -Wait -PassThru -ArgumentList '-NoProfile','-EncodedCommand','{}'; exit $p.ExitCode }} catch {{ exit 2 }}",
        b64(&utf16)
    );
    let st = Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", &outer])
        .creation_flags(NO_WINDOW)
        .status()
        .map_err(|e| e.to_string())?;
    match st.code() {
        Some(0) => {
            let v = if add { dir.to_string_lossy().to_string() } else { String::new() };
            let _ = std::fs::write(marker(), v);
            Ok(add)
        }
        Some(2) => Err("Demande administrateur refusée : rien n'a été modifié.".into()),
        _ => Err("Defender a refusé la modification (antivirus tiers ou stratégie d'entreprise ?).".into()),
    }
}

fn b64(d: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                o.push(T[(n >> (18 - 6 * i) & 63) as usize] as char)
            } else {
                o.push('=')
            }
        }
    }
    o
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64() {
        assert_eq!(super::b64(b"Man"), "TWFu");
        assert_eq!(super::b64(b"Ma"), "TWE=");
        assert_eq!(super::b64(b"M"), "TQ==");
        assert_eq!(super::quote("C:\\l'or"), "'C:\\l''or'");
    }
}
