//! Disposição dos cards na lousa (grade de 32 px), salva em layout.json.
//! Ordem dos blocos: Spotify, Jogos, Post-its, Git (periféricos ficam na barra lateral).
//! CPU, GPU, Memória, WSL, RAM por app e Switch ficam fixos na barra lateral.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Cx {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

const fn cx(x: i32, y: i32, w: i32, h: i32) -> Cx {
    Cx { x, y, w, h }
}

pub const TOTAL: usize = 4;

/// Tamanho mínimo (em células) de cada bloco, pra o conteúdo não sumir.
const MINIMO: [(i32, i32); TOTAL] = [(16, 6), (12, 4), (8, 6), (9, 6)];

pub fn padrao() -> Vec<Cx> {
    vec![
        cx(0, 0, 22, 7),    // Spotify
        cx(0, 15, 22, 13),  // Jogos
        cx(22, 0, 23, 28),  // Post-its
        cx(0, 7, 22, 8),    // Git
    ]
}

fn arquivo() -> std::path::PathBuf {
    crate::config::pasta_dados().join("layout.json")
}

pub fn carregar() -> Vec<Cx> {
    let v: Vec<Cx> = std::fs::read_to_string(arquivo()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    if v.len() == TOTAL && valido(&v) { v } else { padrao() }
}

pub fn salvar(v: &[Cx]) {
    if let Ok(s) = serde_json::to_string_pretty(v) {
        let _ = std::fs::write(arquivo(), s);
    }
}

pub fn restaurar() -> Vec<Cx> {
    let _ = std::fs::remove_file(arquivo());
    padrao()
}

/// Colunas e linhas ocupadas (pra rolagem da lousa).
pub fn extensao(v: &[Cx]) -> (i32, i32) {
    (v.iter().map(|c| c.x + c.w).max().unwrap_or(1), v.iter().map(|c| c.y + c.h).max().unwrap_or(1))
}

fn sobrepoe(a: Cx, b: Cx) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

fn valido(v: &[Cx]) -> bool {
    v.iter().enumerate().all(|(i, a)| {
        a.x >= 0 && a.y >= 0 && a.w >= MINIMO[i].0 && a.h >= MINIMO[i].1
            && v.iter().enumerate().all(|(j, b)| i == j || !sobrepoe(*a, *b))
    })
}

/// Solta o bloco `id` em (gx, gy). Se cair sobre outro bloco, troca de lugar com o que ficou
/// mais coberto (como trocar dois post-its). Se a troca não couber, fica onde estava.
pub fn mover(v: &mut [Cx], id: usize, gx: i32, gy: i32) {
    let antigo = v[id];
    let novo = Cx { x: gx.max(0), y: gy.max(0), ..antigo };
    if novo == antigo {
        return;
    }
    // o bloco que ficou mais coberto é o alvo da troca
    let area = |b: Cx| {
        let w = (novo.x + novo.w).min(b.x + b.w) - novo.x.max(b.x);
        let h = (novo.y + novo.h).min(b.y + b.h) - novo.y.max(b.y);
        if w > 0 && h > 0 { w * h } else { 0 }
    };
    let alvo = (0..v.len()).filter(|&j| j != id).max_by_key(|&j| area(v[j])).filter(|&j| area(v[j]) > 0);
    match alvo {
        None => v[id] = novo,
        Some(j) => {
            let mut t = v.to_vec();
            t[id] = Cx { x: v[j].x, y: v[j].y, ..antigo };
            t[j] = Cx { x: antigo.x, y: antigo.y, ..v[j] };
            if valido(&t) {
                v.copy_from_slice(&t);
            }
        }
    }
}

/// Muda o tamanho do bloco `id`. A borda funciona como divisa: os vizinhos encostados
/// do lado que cresce encolhem junto (e crescem quando o bloco diminui).
pub fn redimensionar(v: &mut [Cx], id: usize, gw: i32, gh: i32) {
    let (mw, mh) = MINIMO[id];
    // largura: vizinhos encostados à direita
    let a = v[id];
    let d = gw.max(mw) - a.w;
    if d != 0 {
        aplicar_divisa(v, id, d, true);
    }
    let a = v[id];
    let d = gh.max(mh) - a.h;
    if d != 0 {
        aplicar_divisa(v, id, d, false);
    }
}

fn aplicar_divisa(v: &mut [Cx], id: usize, delta: i32, largura: bool) {
    let a = v[id];
    let vizinhos: Vec<usize> = (0..v.len())
        .filter(|&j| {
            j != id
                && if largura {
                    v[j].x == a.x + a.w && v[j].y < a.y + a.h && a.y < v[j].y + v[j].h
                } else {
                    v[j].y == a.y + a.h && v[j].x < a.x + a.w && a.x < v[j].x + v[j].w
                }
        })
        .collect();
    // quanto os vizinhos aguentam encolher
    let mut d = delta;
    if d > 0 {
        for &j in &vizinhos {
            let folga = if largura { v[j].w - MINIMO[j].0 } else { v[j].h - MINIMO[j].1 };
            d = d.min(folga.max(0));
        }
    }
    // 1ª tentativa: mexe a divisa (bloco e vizinhos juntos)
    let mut t = v.to_vec();
    if largura {
        t[id].w += d;
    } else {
        t[id].h += d;
    }
    for &j in &vizinhos {
        if largura {
            t[j].x += d;
            t[j].w -= d;
        } else {
            t[j].y += d;
            t[j].h -= d;
        }
    }
    if d != 0 && valido(&t) {
        v.copy_from_slice(&t);
        return;
    }
    // 2ª: só o bloco, o máximo que couber sem invadir ninguém
    let passo = if delta > 0 { -1 } else { 1 };
    let mut dd = delta;
    while dd != 0 {
        let mut t = v.to_vec();
        if largura {
            t[id].w += dd;
        } else {
            t[id].h += dd;
        }
        if valido(&t) {
            v.copy_from_slice(&t);
            return;
        }
        dd += passo;
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn padrao_e_valido() {
        assert!(valido(&padrao()));
    }

    #[test]
    fn soltar_em_vazio_move() {
        let mut v = padrao();
        mover(&mut v, 2, 50, 0); // Iluminação pra área livre à direita
        assert_eq!((v[2].x, v[2].y), (50, 0));
    }

    #[test]
    fn soltar_em_cima_troca() {
        // Spotify e Jogos têm a mesma largura: dá pra trocar se as alturas couberem
        let mut v = vec![cx(0, 0, 10, 5), cx(10, 0, 10, 5), cx(0, 5, 20, 5), cx(20, 0, 5, 10)];
        let (a, b) = (v[0], v[1]);
        mover(&mut v, 0, b.x + 1, b.y);
        assert_eq!((v[0].x, v[0].y), (b.x, b.y));
        assert_eq!((v[1].x, v[1].y), (a.x, a.y));
        assert!(valido(&v));
    }

    #[test]
    fn divisa_empurra_vizinho() {
        let mut v = padrao();
        let (cpu, gpu) = (v[0], v[2]); // Spotify e Post-its, lado a lado
        redimensionar(&mut v, 0, cpu.w + 2, cpu.h); // Spotify cresce 2, Post-its encolhe 2
        assert_eq!(v[0].w, cpu.w + 2);
        assert_eq!((v[2].x, v[2].w), (gpu.x + 2, gpu.w - 2));
        assert!(valido(&v));
    }

    #[test]
    fn divisa_respeita_minimo() {
        let mut v = padrao();
        redimensionar(&mut v, 0, 40, 7); // tentaria esmagar os Post-its
        assert!(v[2].w >= MINIMO[2].0);
        assert!(valido(&v));
    }

    #[test]
    fn diminuir_devolve_espaco_ao_vizinho() {
        let mut v = padrao();
        redimensionar(&mut v, 0, 16, 7);
        // com Git e Jogos embaixo, o Post-its não pode avançar: só o Spotify encolhe
        assert_eq!(v[0].w, 16);
        assert!(valido(&v));
    }
}
