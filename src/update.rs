//! Mises à jour depuis les versions publiées sur GitHub.
use crate::api::{Api, Res};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const LATEST: &str = "https://api.github.com/repos/mathisadv-cpu/anirust/releases/latest";
pub const RELEASES: &str = "https://github.com/mathisadv-cpu/anirust/releases";
const ASSET: &str = "AniRust-Setup.exe";

#[derive(Clone)]
pub struct Release {
    pub version: String,
    url: String,
    sha256: String,
}

#[derive(Clone)]
pub struct Ready {
    pub version: String,
    path: PathBuf,
    sha256: String,
}

/// Vrai si l'application a été posée par l'installateur (et non lancée depuis un dossier quelconque).
pub fn installed() -> bool {
    std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("unins000.exe").exists())).unwrap_or(false)
}

fn parse(v: &serde_json::Value, current: &str) -> Res<Option<Release>> {
    let tag = v["tag_name"].as_str().unwrap_or_default().trim_start_matches('v');
    let newest = semver::Version::parse(tag).map_err(|_| "Numéro de version illisible.")?;
    if newest <= semver::Version::parse(current).map_err(|e| e.to_string())? {
        return Ok(None);
    }
    let asset = v["assets"].as_array().and_then(|a| a.iter().find(|a| a["name"] == ASSET)).ok_or("La nouvelle version n'a pas d'installateur.")?;
    let sha256 = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).ok_or("La nouvelle version n'a pas d'empreinte de contrôle.")?;
    let url = asset["browser_download_url"].as_str().filter(|u| u.starts_with("https://github.com/mathisadv-cpu/anirust/")).ok_or("Adresse de téléchargement inattendue.")?;
    Ok(Some(Release { version: newest.to_string(), url: url.into(), sha256: sha256.into() }))
}

pub fn check(api: &Api) -> Res<Option<Release>> {
    let mut res = api.agent.get(LATEST).header("Accept", "application/vnd.github+json").call().map_err(|_| "GitHub est injoignable.")?;
    match res.status().as_u16() {
        200 => {}
        404 => return Ok(None),
        c => return Err(format!("GitHub a répondu par une erreur ({c}).")),
    }
    let text = res.body_mut().read_to_string().map_err(|_| "Réponse de GitHub interrompue.")?;
    parse(&serde_json::from_str(&text).map_err(|_| "Réponse de GitHub illisible.")?, env!("CARGO_PKG_VERSION"))
}

fn matches(path: &Path, sha256: &str) -> bool {
    fs::read(path).is_ok_and(|b| Sha256::digest(&b).iter().map(|x| format!("{x:02x}")).collect::<String>().eq_ignore_ascii_case(sha256))
}

pub fn download(api: &Api, rel: &Release, dir: &Path) -> Res<Ready> {
    let path = dir.join(format!("AniRust-Setup-{}.exe", rel.version));
    if !matches(&path, &rel.sha256) {
        // Un seul installateur est gardé.
        let _ = fs::remove_dir_all(dir);
        let mut res = api
            .agent
            .get(&rel.url)
            .config()
            .timeout_global(Some(Duration::from_secs(600)))
            .build()
            .call()
            .map_err(|_| "Téléchargement de la mise à jour impossible.")?;
        if res.status().as_u16() != 200 {
            return Err("Téléchargement de la mise à jour impossible.".into());
        }
        let bytes = res.body_mut().with_config().limit(200 << 20).read_to_vec().map_err(|_| "Téléchargement interrompu.")?;
        crate::store::write_atomic(&path, &bytes).map_err(|e| format!("Mise à jour non enregistrée : {e}"))?;
        if !matches(&path, &rel.sha256) {
            let _ = fs::remove_file(&path);
            return Err("Le fichier téléchargé ne correspond pas à la version publiée : il a été supprimé.".into());
        }
    }
    Ok(Ready { version: rel.version.clone(), path, sha256: rel.sha256.clone() })
}

/// Lance l'installateur en silence ; il attend la fermeture de l'application.
pub fn install(ready: &Ready, relaunch: bool) -> Res<()> {
    if !matches(&ready.path, &ready.sha256) {
        return Err("Le fichier de mise à jour a changé, il ne sera pas lancé.".into());
    }
    let mut cmd = Command::new(&ready.path);
    cmd.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"]);
    if relaunch {
        cmd.arg("/RELAUNCH");
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("Mise à jour impossible : {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_newer_verified_releases() {
        let rel = |tag: &str, digest: &str, url: &str| json!({"tag_name": tag, "assets": [{"name": ASSET, "digest": digest, "browser_download_url": url}]});
        let url = "https://github.com/mathisadv-cpu/anirust/releases/download/x/AniRust-Setup.exe";
        assert_eq!(parse(&rel("v1.10.0", "sha256:ab", url), "1.9.0").unwrap().unwrap().version, "1.10.0");
        assert!(parse(&rel("v1.9.0", "sha256:ab", url), "1.9.0").unwrap().is_none());
        assert!(parse(&rel("v1.8.0", "sha256:ab", url), "1.9.0").unwrap().is_none());
        assert!(parse(&rel("v2.0.0", "", url), "1.9.0").is_err());
        assert!(parse(&rel("v2.0.0", "sha256:ab", "https://exemple.test/x.exe"), "1.9.0").is_err());
    }
}
