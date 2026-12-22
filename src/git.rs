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
