//! `git status` de cada repositório da pasta de projetos.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

pub const SEM_JANELA: u32 = 0x0800_0000; // CREATE_NO_WINDOW

pub struct StatusRepo {
    pub nome: String,
    pub branch: String,
    pub pendentes: i32,
    pub frente: i32,
    pub atras: i32,
    pub erro: bool,
}

pub fn listar(pasta: &str) -> Vec<StatusRepo> {
    let Ok(dir) = std::fs::read_dir(pasta) else { return vec![] };
    let mut repos: Vec<StatusRepo> = dir
        .flatten()
        .filter(|e| e.path().join(".git").exists())
        .map(|e| status(&e.path(), e.file_name().to_string_lossy().into_owned()))
        .collect();
    // Primeiro o que tem coisa pendente, depois por nome
    repos.sort_by(|a, b| {
        let pa = a.erro || a.pendentes > 0 || a.frente > 0;
        let pb = b.erro || b.pendentes > 0 || b.frente > 0;
        pb.cmp(&pa).then_with(|| a.nome.to_lowercase().cmp(&b.nome.to_lowercase()))
    });
    repos
}

fn status(caminho: &Path, nome: String) -> StatusRepo {
    let mut r = StatusRepo { nome, branch: String::new(), pendentes: 0, frente: 0, atras: 0, erro: false };
    let saida = Command::new("git")
        .arg("-C")
        .arg(caminho)
        .args(["status", "--porcelain=v2", "--branch"])
        .creation_flags(SEM_JANELA)
        .output();
    let Ok(saida) = saida else {
        r.erro = true;
        r.branch = tx!("git não encontrado", "git not found").into();
        return r;
    };
    if !saida.status.success() {
        r.erro = true;
        r.branch = "erro".into();
        return r;
    }
    for linha in String::from_utf8_lossy(&saida.stdout).lines() {
        if let Some(b) = linha.strip_prefix("# branch.head ") {
            r.branch = b.to_string();
        } else if let Some(ab) = linha.strip_prefix("# branch.ab ") {
            for parte in ab.split_whitespace() {
                if let Some(n) = parte.strip_prefix('+') {
                    r.frente = n.parse().unwrap_or(0);
                } else if let Some(n) = parte.strip_prefix('-') {
                    r.atras = n.parse().unwrap_or(0);
                }
            }
        } else if !linha.starts_with('#') && !linha.is_empty() {
            r.pendentes += 1;
        }
    }
    r
}

// ------------------------------------------------------------------ GitHub

pub struct ItemGh {
    pub titulo: String,
    pub sub: String,
    /// 0 revisão pedida, 1 PR seu, 2 CI falhou, 3 CI rodando
    pub tipo: i32,
    pub url: String,
}

pub struct ResumoGh {
    pub itens: Vec<ItemGh>,
    /// CI do branch atual de cada repositório: nome -> 1 ok, 2 falhou, 3 rodando
    pub ci: std::collections::HashMap<String, i32>,
    pub revisoes: usize,
}

/// "dono/repo" a partir do remoto origin (https, ssh ou alias tipo github.com-pessoal).
fn repo_github(caminho: &Path) -> Option<String> {
    let s = Command::new("git").arg("-C").arg(caminho).args(["remote", "get-url", "origin"]).creation_flags(SEM_JANELA).output().ok()?;
    let url = String::from_utf8_lossy(&s.stdout).trim().to_string();
    let i = url.find("github.com")?;
    let resto = &url[i + "github.com".len()..];
    // pula o resto do host (ex.: "-pessoal") até ":" ou "/"
    let j = resto.find([':', '/'])?;
    let caminho = resto[j + 1..].trim_end_matches('/').trim_end_matches(".git");
    let mut partes = caminho.split('/');
    let (dono, nome) = (partes.next()?, partes.next()?);
    (!dono.is_empty() && !nome.is_empty()).then(|| format!("{dono}/{nome}"))
}

fn gh(http: &reqwest::blocking::Client, token: &str, caminho: &str) -> Result<serde_json::Value, String> {
    let r = http
        .get(format!("https://api.github.com{caminho}"))
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "xiby-shield")
        .send()
        .map_err(|e| e.to_string())?;
    let st = r.status();
    let v: serde_json::Value = serde_json::from_str(&r.text().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if st.as_u16() == 401 {
        return Err(tx!("token do GitHub inválido", "invalid GitHub token"));
    }
    if !st.is_success() {
        return Err(v["message"].as_str().unwrap_or("erro").to_string());
    }
    Ok(v)
}

fn prs(http: &reqwest::blocking::Client, token: &str, busca: &str, tipo: i32) -> Result<Vec<ItemGh>, String> {
    let v = gh(http, token, &format!("/search/issues?per_page=20&q={}", url::form_urlencoded::byte_serialize(busca.as_bytes()).collect::<String>()))?;
    Ok(v["items"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|i| {
            // .../repos/dono/repo
            let repo = i["repository_url"].as_str().unwrap_or_default().rsplit('/').take(2).collect::<Vec<_>>();
            let repo = if repo.len() == 2 { format!("{}/{}", repo[1], repo[0]) } else { String::new() };
            ItemGh {
                titulo: i["title"].as_str().unwrap_or_default().to_string(),
                sub: format!("{repo} #{}", i["number"].as_u64().unwrap_or(0)),
                tipo,
                url: i["html_url"].as_str().unwrap_or_default().to_string(),
            }
        })
        .collect())
}

/// Revisões pedidas, PRs abertos seus e o CI do branch atual de cada repositório local.
pub fn github(token: &str, pasta: &str, repos: &[StatusRepo]) -> Result<ResumoGh, String> {
    let http = reqwest::blocking::Client::builder().timeout(std::time::Duration::from_secs(15)).build().map_err(|e| e.to_string())?;
    let mut itens = prs(&http, token, "is:pr is:open review-requested:@me archived:false", 0)?;
    let revisoes = itens.len();
    itens.extend(prs(&http, token, "is:pr is:open author:@me archived:false", 1)?);
    let mut ci = std::collections::HashMap::new();
    for r in repos.iter().filter(|r| !r.erro && !r.branch.is_empty()) {
        let Some(nome) = repo_github(&Path::new(pasta).join(&r.nome)) else { continue };
        let b: String = url::form_urlencoded::byte_serialize(r.branch.as_bytes()).collect();
        let Ok(v) = gh(&http, token, &format!("/repos/{nome}/actions/runs?per_page=1&branch={b}")) else { continue };
        let Some(run) = v["workflow_runs"].as_array().and_then(|a| a.first()) else { continue };
        let estado = match (run["status"].as_str(), run["conclusion"].as_str()) {
            (Some("completed"), Some("success")) => 1,
            (Some("completed"), Some("failure" | "timed_out" | "startup_failure")) => 2,
            (Some("completed"), _) => 0,
            _ => 3,
        };
        if estado == 2 || estado == 3 {
            itens.push(ItemGh {
                titulo: run["name"].as_str().unwrap_or("CI").to_string(),
                sub: format!("{nome} · {}", r.branch),
                tipo: estado,
                url: run["html_url"].as_str().unwrap_or_default().to_string(),
            });
        }
        ci.insert(r.nome.clone(), estado);
    }
    Ok(ResumoGh { itens, ci, revisoes })
}
