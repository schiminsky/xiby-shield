//! Post-its salvos em %APPDATA%\Xiby Shield\postits.json

use serde::{Deserialize, Serialize};

pub const CORES: [u32; 5] = [0xFFF475, 0xFFB3C7, 0xA7F3A1, 0x9FD8FF, 0xFFCC80];

/// Tamanhos de fonte possíveis (mesma escala da interface)
pub const TAMANHOS: [u8; 5] = [12, 14, 16, 24, 32];

/// Cores do texto (barra de estilo do post-it)
pub const CORES_TEXTO: [u32; 7] = [0x1B1B1B, 0x4A4A4A, 0xFFFFFF, 0xC62828, 0x1565C0, 0x2E7D32, 0x6A1B9A];

#[derive(Serialize, Deserialize, Clone)]
pub struct Nota {
    pub texto: String,
    pub cor: usize,
    #[serde(default)]
    pub estilo: Estilo,
    /// Posição e tamanho na lousa, em px de escala 1 (0 = ainda não posicionado)
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub w: f32,
    #[serde(default)]
    pub h: f32,
    /// Ordem de empilhamento: o maior fica por cima
    #[serde(default)]
    pub z: i32,
}

impl Nota {
    pub fn nova(texto: String, cor: usize, x: f32, y: f32, z: i32) -> Self {
        Nota { texto, cor, estilo: Estilo::default(), x, y, w: 192.0, h: 192.0, z }
    }
}

/// Próximo z livre (pra trazer um post-it pra frente).
pub fn topo(notas: &[Nota]) -> i32 {
    notas.iter().map(|n| n.z).max().unwrap_or(0) + 1
}

/// Estilo do texto do post-it (tamanhos e espaços na escala da interface)
#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(default)]
pub struct Estilo {
    pub cor_texto: usize,
    pub tamanho: u8,
    pub negrito: bool,
    pub italico: bool,
    pub espacamento: u8,
    /// 0 esquerda, 1 centro, 2 direita
    pub alinhamento: u8,
    /// 0 topo, 1 meio, 2 base
    pub vertical: u8,
}

impl Default for Estilo {
    fn default() -> Self {
        Estilo { cor_texto: 0, tamanho: 14, negrito: false, italico: false, espacamento: 0, alinhamento: 0, vertical: 0 }
    }
}

impl Estilo {
    /// Aplica uma escolha do menu. Devolve false se o campo for desconhecido.
    pub fn mudar(&mut self, campo: &str, valor: i32) -> bool {
        let v = valor.max(0);
        match campo {
            "cor-texto" => self.cor_texto = (v as usize).min(CORES_TEXTO.len() - 1),
            "tamanho" => self.tamanho = TAMANHOS.into_iter().find(|t| *t as i32 == v).unwrap_or(14),
            "tamanho-mais" | "tamanho-menos" => {
                let i = TAMANHOS.iter().position(|t| *t == self.tamanho).unwrap_or(1);
                let i = if campo == "tamanho-mais" { (i + 1).min(TAMANHOS.len() - 1) } else { i.saturating_sub(1) };
                self.tamanho = TAMANHOS[i];
            }
            "negrito" => self.negrito = v != 0,
            "italico" => self.italico = v != 0,
            "normal" => {
                self.negrito = false;
                self.italico = false;
            }
            "espacamento" => self.espacamento = [0, 1, 2, 4].into_iter().find(|t| *t as i32 == v).unwrap_or(0),
            "alinhamento" => self.alinhamento = v.min(2) as u8,
            "vertical" => self.vertical = v.min(2) as u8,
            "restaurar" => *self = Estilo::default(),
            _ => return false,
        }
        true
    }
}

fn arquivo() -> std::path::PathBuf {
    crate::config::pasta_dados().join("postits.json")
}

pub fn carregar() -> Vec<Nota> {
    let mut v: Vec<Nota> = std::fs::read_to_string(arquivo())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| vec![Nota::nova(tx!("Bem-vindo ao Xiby Shield! Clique aqui pra editar.", "Welcome to Xiby Shield! Click here to edit.").into(), 0, 0.0, 0.0, 1)]);
    // post-its da versão em fila: lado a lado, como estavam
    for (i, n) in v.iter_mut().enumerate() {
        if n.w <= 0.0 || n.h <= 0.0 {
            n.x = i as f32 * 208.0;
            n.y = 0.0;
            n.w = 192.0;
            n.h = 240.0;
            n.z = i as i32 + 1;
        }
    }
    v
}

pub fn salvar(notas: &[Nota]) {
    if let Ok(s) = serde_json::to_string_pretty(notas) {
        // grava num temporário e troca, pra não corromper se o PC desligar no meio
        let tmp = arquivo().with_extension("tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(tmp, arquivo());
        }
    }
}
