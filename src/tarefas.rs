//! Tarefas locais, salvas em %APPDATA%\Xiby Shield\tarefas.json, e as cores das tags em tags.json.
//! Cada tarefa tem coluna (a fazer, fazendo, feito), uma cor opcional e tags.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Tarefa {
    pub texto: String,
    /// de antes das colunas; continua gravado pra quem voltar uma versão
    #[serde(default)]
    pub feita: bool,
    /// 0 = a fazer, 1 = fazendo, 2 = feito
    #[serde(default)]
    pub coluna: u8,
    /// cor base em hex ("RRGGBB"); vazio = sem cor
    #[serde(default)]
    pub cor: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl Tarefa {
    pub fn nova(texto: String) -> Self {
        Tarefa { texto, ..Default::default() }
    }
}

fn arquivo() -> std::path::PathBuf {
    crate::config::pasta_dados().join("tarefas.json")
}

fn arquivo_tags() -> std::path::PathBuf {
    crate::config::pasta_dados().join("tags.json")
}

fn gravar(arq: std::path::PathBuf, s: String) {
    let tmp = arq.with_extension("tmp");
    if std::fs::write(&tmp, s).is_ok() {
        let _ = std::fs::rename(tmp, arq);
    }
}

pub fn carregar() -> Vec<Tarefa> {
    let mut v: Vec<Tarefa> = std::fs::read_to_string(arquivo()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    for t in &mut v {
        // tarefas de antes das colunas: marcada vira "feito"
        if t.feita && t.coluna == 0 {
            t.coluna = 2;
        }
        t.coluna = t.coluna.min(2);
    }
    v
}

pub fn salvar(v: &[Tarefa]) {
    let v: Vec<Tarefa> = v.iter().map(|t| Tarefa { feita: t.coluna == 2, ..t.clone() }).collect();
    if let Ok(s) = serde_json::to_string_pretty(&v) {
        gravar(arquivo(), s);
    }
}

/// Cor escolhida à mão pra cada tag (as outras usam uma sugestão do tema)
pub fn carregar_tags() -> HashMap<String, String> {
    std::fs::read_to_string(arquivo_tags()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn salvar_tags(m: &HashMap<String, String>) {
    if let Ok(s) = serde_json::to_string_pretty(m) {
        gravar(arquivo_tags(), s);
    }
}

pub use xiby_nucleo::texto::{ler_hex, ler_tags};
