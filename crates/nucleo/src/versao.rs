//! Versões e releases do GitHub: o que o atualizador precisa decidir antes de baixar qualquer coisa.

use std::fmt;

/// Repositório das releases.
pub const REPO: &str = "schiminsky/xiby-shield";
/// O .exe solto publicado em cada release (além do .zip).
pub const ARQUIVO: &str = "xiby-shield.exe";
/// Maior .exe que o atualizador aceita baixar.
pub const MAIOR: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Versao(pub u32, pub u32, pub u32);

impl Versao {
    /// "v0.2.0", "0.2.0" ou "0.2" (= 0.2.0). Pré-versões ("0.2.0-beta") não valem.
    pub fn ler(s: &str) -> Option<Versao> {
        let s = s.trim();
        let s = s.strip_prefix('v').unwrap_or(s);
        let mut p = s.split('.');
        let mut n = || -> Option<u32> {
            match p.next() {
                None => Some(0),
                Some(t) if !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) => t.parse().ok(),
                Some(_) => None,
            }
        };
        let v = Versao(n()?, n()?, n()?);
        (p.next().is_none() && !s.is_empty()).then_some(v)
    }
}

impl fmt::Display for Versao {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Uma release publicada que tem o .exe pra baixar.
#[derive(Clone, PartialEq, Debug)]
pub struct Release {
    pub versao: Versao,
    pub url: String,
    pub tamanho: u64,
    /// SHA-256 do .exe que o GitHub calculou (hexadecimal minúsculo)
    pub sha256: String,
    pub pagina: String,
    pub notas: String,
}

impl Release {
    pub fn mais_nova_que(&self, v: Versao) -> bool {
        self.versao > v
    }
}

/// Lê a resposta de `GET /repos/{REPO}/releases/latest`. `None` quando não é uma release
/// que dá pra instalar: rascunho, pré-versão, sem o .exe, sem o resumo SHA-256 do GitHub ou
/// com o .exe fora do endereço de downloads deste repositório.
pub fn ler_release(json: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    if v["draft"].as_bool().unwrap_or(false) || v["prerelease"].as_bool().unwrap_or(false) {
        return None;
    }
    let versao = Versao::ler(v["tag_name"].as_str()?)?;
    let a = v["assets"].as_array()?.iter().find(|a| a["name"].as_str() == Some(ARQUIVO))?;
    let url = a["browser_download_url"].as_str()?.to_string();
    let tamanho = a["size"].as_u64().filter(|&t| t > 0 && t <= MAIOR)?;
    let sha256 = a["digest"].as_str()?.to_ascii_lowercase().strip_prefix("sha256:")?.to_string();
    let ok_sha = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    let ok_url = url.starts_with(&format!("https://github.com/{REPO}/releases/download/"));
    (ok_sha && ok_url).then(|| Release {
        versao,
        url,
        tamanho,
        sha256,
        pagina: v["html_url"].as_str().unwrap_or_default().to_string(),
        notas: v["body"].as_str().unwrap_or_default().trim().to_string(),
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::{Value, json};

    fn release() -> Value {
        json!({
            "tag_name": "v0.2.0", "draft": false, "prerelease": false,
            "html_url": "https://github.com/schiminsky/xiby-shield/releases/tag/v0.2.0",
            "body": "  Novidades\n",
            "assets": [
                { "name": "xiby-shield-v0.2.0-windows-x64.zip", "size": 9, "digest": "sha256:00", "browser_download_url": "https://x" },
                { "name": "xiby-shield.exe", "size": 4_000_000,
                  "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
                  "browser_download_url": "https://github.com/schiminsky/xiby-shield/releases/download/v0.2.0/xiby-shield.exe" }
            ]
        })
    }

    fn com(muda: impl Fn(&mut Value)) -> Option<Release> {
        let mut v = release();
        muda(&mut v);
        ler_release(&v.to_string())
    }

    #[test]
    fn versoes() {
        assert_eq!(Versao::ler("v0.2.0"), Some(Versao(0, 2, 0)));
        assert_eq!(Versao::ler("1.10"), Some(Versao(1, 10, 0)));
        assert_eq!(Versao::ler(" 3 "), Some(Versao(3, 0, 0)));
        for ruim in ["", "v", "1.2.3.4", "0.2.0-beta", "1..2", "a.b.c", "-1.0.0", "1.2.x", "99999999999.0.0"] {
            assert_eq!(Versao::ler(ruim), None, "{ruim:?}");
        }
        assert!(Versao(0, 10, 0) > Versao(0, 9, 9));
        assert!(Versao(1, 0, 0) > Versao(0, 99, 99));
        assert_eq!(Versao(0, 2, 1).to_string(), "0.2.1");
    }

    #[test]
    fn uma_release() {
        let r = com(|_| {}).unwrap();
        assert_eq!(r.versao, Versao(0, 2, 0));
        assert_eq!(r.tamanho, 4_000_000);
        assert_eq!(r.sha256, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(r.notas, "Novidades");
        assert!(r.mais_nova_que(Versao(0, 1, 0)));
        assert!(!r.mais_nova_que(Versao(0, 2, 0)));
    }

    #[test]
    fn nao_e_release_que_se_instala() {
        assert_eq!(com(|v| v["draft"] = true.into()), None);
        assert_eq!(com(|v| v["prerelease"] = true.into()), None);
        assert_eq!(com(|v| v["tag_name"] = "nightly".into()), None);
        assert_eq!(com(|v| v["assets"] = json!([])), None);
        assert_eq!(com(|v| v["assets"][1]["digest"] = Value::Null), None);
        assert_eq!(com(|v| v["assets"][1]["digest"] = "sha256:12".into()), None);
        assert_eq!(com(|v| v["assets"][1]["digest"] = "md5:ba7816bf8f01cfea414140de5dae2223".into()), None);
        assert_eq!(com(|v| v["assets"][1]["size"] = 0.into()), None);
        assert_eq!(com(|v| v["assets"][1]["size"] = (MAIOR + 1).into()), None);
        assert_eq!(com(|v| v["assets"][1]["browser_download_url"] = "https://exemplo.com/xiby-shield.exe".into()), None);
        assert_eq!(com(|v| v["assets"][1]["browser_download_url"] = "http://github.com/schiminsky/xiby-shield/releases/download/v0.2.0/xiby-shield.exe".into()), None);
        for lixo in ["", "{", "[]", "null", "{\"message\": \"Not Found\"}"] {
            assert_eq!(ler_release(lixo), None, "{lixo:?}");
        }
    }
}
