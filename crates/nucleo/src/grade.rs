//! Disposição dos cards na lousa, numa grade de tamanho fixo (o número de quadrados não muda
//! com a tela; só o tamanho de cada quadrado acompanha a janela). O app salva em layout.json.
//! Ordem dos blocos: Spotify, Jogos, Tarefas e notas, Git.
//!
//! Regras: um card ocupa quadrados inteiros, nunca sai da grade e nunca sobrepõe outro.
//! Mover pra cima de outro só troca os dois se tiverem o mesmo tamanho; redimensionar para
//! na borda ou no vizinho (não empurra ninguém).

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

/// Um tamanho de grade: colunas, linhas, mínimo de cada card e a disposição padrão.
pub struct Grade {
    pub colunas: i32,
    pub linhas: i32,
    minimo: [(i32, i32); TOTAL],
    padrao: [Cx; TOTAL],
}

/// 0 = 16 × 10 (quadrado grande), 1 = 24 × 15 (médio, o padrão), 2 = 32 × 20 (pequeno).
pub const GRADES: [Grade; 3] = [
    Grade {
        colunas: 16,
        linhas: 10,
        minimo: [(4, 2), (3, 2), (5, 3), (3, 2)],
        padrao: [cx(0, 0, 7, 2), cx(0, 6, 7, 4), cx(7, 0, 9, 10), cx(0, 2, 7, 4)],
    },
    Grade {
        colunas: 24,
        linhas: 15,
        minimo: [(6, 2), (4, 3), (8, 4), (4, 3)],
        padrao: [cx(0, 0, 10, 3), cx(0, 9, 10, 6), cx(10, 0, 14, 15), cx(0, 3, 10, 6)],
    },
    Grade {
        colunas: 32,
        linhas: 20,
        minimo: [(8, 3), (6, 4), (10, 5), (6, 4)],
        padrao: [cx(0, 0, 14, 4), cx(0, 12, 14, 8), cx(14, 0, 18, 20), cx(0, 4, 14, 8)],
    },
];

pub const GRADE_PADRAO: usize = 1;

/// Mínimo (largura, altura) de cada card em quadrados.
pub type Minimos = [(i32, i32); TOTAL];

/// Junta o piso da grade com o que a tela pede pro conteúdo caber (lista plana
/// largura, altura, largura, altura..., vinda da interface; muda com o tamanho da janela).
pub fn minimos(g: usize, da_tela: &[i32]) -> Minimos {
    let gr = grade(g);
    let mut m = gr.minimo;
    for (i, c) in m.iter_mut().enumerate() {
        let w = da_tela.get(2 * i).copied().unwrap_or(0);
        let h = da_tela.get(2 * i + 1).copied().unwrap_or(0);
        *c = (c.0.max(w).min(gr.colunas), c.1.max(h).min(gr.linhas));
    }
    m
}

pub fn grade(i: usize) -> &'static Grade {
    &GRADES[i.min(GRADES.len() - 1)]
}

#[derive(Serialize, Deserialize)]
struct Salvo {
    grade: usize,
    caixas: Vec<Cx>,
}

pub fn padrao(g: usize) -> Vec<Cx> {
    grade(g).padrao.to_vec()
}

/// Até a versão com o card de Tarefas separado havia 5 blocos: o 5º (Tarefas) some e o card
/// de notas, que agora tem as tarefas, ocupa o espaço dos dois quando dá.
fn juntar_tarefas(mut v: Vec<Cx>) -> Vec<Cx> {
    if v.len() == TOTAL + 1 {
        let (a, b) = (v[2], v[4]);
        let x0 = a.x.min(b.x);
        let y0 = a.y.min(b.y);
        let uniao = Cx { x: x0, y: y0, w: (a.x + a.w).max(b.x + b.w) - x0, h: (a.y + a.h).max(b.y + b.h) - y0 };
        v.truncate(TOTAL);
        v[2] = uniao;
        if sobrepoe_algum(&v, 2) {
            v[2] = a;
        }
    }
    v
}

/// Lê o conteúdo do layout.json, em qualquer formato que já existiu, já na grade `g`.
/// Layouts antigos (grade que crescia com os cards, ou de outra grade) são convertidos
/// mantendo as proporções; o que não der pra ler vira a disposição padrão.
pub fn ler(texto: &str, g: usize) -> Vec<Cx> {
    if let Ok(mut s) = serde_json::from_str::<Salvo>(texto) {
        s.caixas = juntar_tarefas(sanear(s.caixas));
        if s.grade == g && s.caixas.len() == TOTAL && valido(&s.caixas, g) {
            return s.caixas;
        }
        if s.caixas.len() == TOTAL {
            let o = grade(s.grade);
            return converter(&s.caixas, o.colunas, o.linhas, g);
        }
    }
    // formato antigo: só a lista de caixas, numa grade do tamanho que os cards ocupavam
    if let Ok(v) = serde_json::from_str::<Vec<Cx>>(texto) {
        let v = juntar_tarefas(sanear(v));
        if v.len() == TOTAL {
            let (c, l) = extensao(&v);
            return converter(&v, c, l, g);
        }
    }
    padrao(g)
}

/// Um layout.json editado à mão pode ter qualquer número: limita cada caixa a algo que
/// nenhuma conta da grade transborda (posição ≥ 0, tamanho ≥ 1, tudo até 1000).
fn sanear(v: Vec<Cx>) -> Vec<Cx> {
    v.into_iter().map(|c| Cx { x: c.x.clamp(0, 1000), y: c.y.clamp(0, 1000), w: c.w.clamp(1, 1000), h: c.h.clamp(1, 1000) }).collect()
}

/// O texto do layout.json pra disposição `v` na grade `g`.
pub fn escrever(v: &[Cx], g: usize) -> Option<String> {
    serde_json::to_string_pretty(&Salvo { grade: g, caixas: v.to_vec() }).ok()
}

/// Colunas e linhas ocupadas pelos cards.
fn extensao(v: &[Cx]) -> (i32, i32) {
    (v.iter().map(|c| c.x + c.w).max().unwrap_or(1).max(1), v.iter().map(|c| c.y + c.h).max().unwrap_or(1).max(1))
}

/// Leva uma disposição de uma grade `oc` × `ol` pra grade `g`, proporcionalmente. As bordas
/// são arredondadas (e não as larguras), então cards encostados continuam encostados.
pub fn converter(v: &[Cx], oc: i32, ol: i32, g: usize) -> Vec<Cx> {
    let gr = grade(g);
    let ex = |a: i32| ((a as f64) * gr.colunas as f64 / oc.max(1) as f64).round() as i32;
    let ey = |a: i32| ((a as f64) * gr.linhas as f64 / ol.max(1) as f64).round() as i32;
    let mut n: Vec<Cx> = v
        .iter()
        .map(|c| {
            let (x0, x1) = (ex(c.x).clamp(0, gr.colunas), ex(c.x + c.w).clamp(0, gr.colunas));
            let (y0, y1) = (ey(c.y).clamp(0, gr.linhas), ey(c.y + c.h).clamp(0, gr.linhas));
            Cx { x: x0, y: y0, w: (x1 - x0).max(1), h: (y1 - y0).max(1) }
        })
        .collect();
    // garante o mínimo de cada card sem invadir ninguém; se não der, volta ao padrão
    for i in 0..n.len() {
        let (mw, mh) = gr.minimo[i];
        for _ in 0..2 {
            if n[i].w < mw {
                let mut t = n.clone();
                t[i].w = mw;
                t[i].x = t[i].x.min(gr.colunas - mw);
                if !sobrepoe_algum(&t, i) {
                    n = t;
                }
            }
            if n[i].h < mh {
                let mut t = n.clone();
                t[i].h = mh;
                t[i].y = t[i].y.min(gr.linhas - mh);
                if !sobrepoe_algum(&t, i) {
                    n = t;
                }
            }
        }
    }
    if valido(&n, g) { n } else { padrao(g) }
}

fn sobrepoe(a: Cx, b: Cx) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

fn sobrepoe_algum(v: &[Cx], i: usize) -> bool {
    v.iter().enumerate().any(|(j, b)| j != i && sobrepoe(v[i], *b))
}

fn dentro(c: Cx, gr: &Grade) -> bool {
    c.x >= 0 && c.y >= 0 && c.x + c.w <= gr.colunas && c.y + c.h <= gr.linhas
}

fn valido(v: &[Cx], g: usize) -> bool {
    let gr = grade(g);
    v.len() == TOTAL
        && v.iter().enumerate().all(|(i, a)| dentro(*a, gr) && a.w >= gr.minimo[i].0 && a.h >= gr.minimo[i].1 && !sobrepoe_algum(v, i))
}

/// O card `id` cabe em `c` (pra pintar a sombra de azul ou vermelho enquanto arrasta).
pub fn cabe(v: &[Cx], id: usize, c: Cx, g: usize, m: &Minimos) -> bool {
    let gr = grade(g);
    if id >= v.len() || !dentro(c, gr) || c.w < m[id].0 || c.h < m[id].1 {
        return false;
    }
    // mover pra cima de um card do mesmo tamanho troca os dois de lugar
    let outros: Vec<usize> = (0..v.len()).filter(|&j| j != id && sobrepoe(c, v[j])).collect();
    match outros.as_slice() {
        [] => true,
        [j] => c.w == v[id].w && c.h == v[id].h && v[*j].w == c.w && v[*j].h == c.h && (v[*j].x, v[*j].y) == (c.x, c.y),
        _ => false,
    }
}

/// Solta o card `id` em (gx, gy). Fora da grade é puxado pra dentro; em cima de outro do
/// mesmo tamanho, troca de lugar com ele; em cima de qualquer outra coisa, fica onde estava.
pub fn mover(v: &mut [Cx], id: usize, gx: i32, gy: i32, g: usize) {
    let gr = grade(g);
    let a = v[id];
    let novo = Cx { x: gx.clamp(0, gr.colunas - a.w), y: gy.clamp(0, gr.linhas - a.h), ..a };
    if novo == a {
        return;
    }
    let outros: Vec<usize> = (0..v.len()).filter(|&j| j != id && sobrepoe(novo, v[j])).collect();
    match outros.as_slice() {
        [] => v[id] = novo,
        [j] if v[*j].w == a.w && v[*j].h == a.h && (v[*j].x, v[*j].y) == (novo.x, novo.y) => {
            v[*j].x = a.x;
            v[*j].y = a.y;
            v[id] = novo;
        }
        _ => {}
    }
}

/// Muda o tamanho do card `id` pra `gw` × `gh`, respeitando o mínimo, a borda da grade e
/// os vizinhos: cresce só até encostar (não empurra nada).
pub fn redimensionar(v: &mut [Cx], id: usize, gw: i32, gh: i32, g: usize, m: &Minimos) {
    let gr = grade(g);
    let (mw, mh) = m[id];
    let a = v[id];
    let mut t = v.to_vec();
    let mut w = gw.clamp(mw, (gr.colunas - a.x).max(mw));
    while w > a.w {
        t[id] = Cx { w, ..a };
        if !sobrepoe_algum(&t, id) {
            break;
        }
        w -= 1;
    }
    let mut h = gh.clamp(mh, (gr.linhas - a.y).max(mh));
    while h > a.h {
        t[id] = Cx { w, h, ..a };
        if !sobrepoe_algum(&t, id) {
            break;
        }
        h -= 1;
    }
    t[id] = Cx { w, h, ..a };
    if !sobrepoe_algum(&t, id) && dentro(t[id], gr) {
        v[id] = t[id];
    }
}

/// Faz cada card ter pelo menos o mínimo (a janela diminuiu, a grade mudou...). Cresce pra
/// direita e pra baixo; encostado na borda, recua; se esbarrar num vizinho, tenta o outro lado.
/// Devolve se mudou alguma coisa.
pub fn garantir(v: &mut [Cx], g: usize, m: &Minimos) -> bool {
    let gr = grade(g);
    let mut mudou = false;
    for id in 0..v.len().min(TOTAL) {
        let (mw, mh) = m[id];
        let a = v[id];
        if a.w >= mw && a.h >= mh {
            continue;
        }
        let (w, h) = (a.w.max(mw), a.h.max(mh));
        // posições candidatas: no lugar, recuando até encostar no que já ocupava
        let mut feito = false;
        'busca: for dy in 0..=(h - a.h) {
            for dx in 0..=(w - a.w) {
                let c = Cx { x: (a.x - dx).clamp(0, (gr.colunas - w).max(0)), y: (a.y - dy).clamp(0, (gr.linhas - h).max(0)), w, h };
                let mut t = v.to_vec();
                t[id] = c;
                if dentro(c, gr) && !sobrepoe_algum(&t, id) {
                    v[id] = c;
                    feito = true;
                    break 'busca;
                }
            }
        }
        mudou |= feito;
    }
    mudou
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn padroes_validos() {
        for g in 0..GRADES.len() {
            assert!(valido(&padrao(g), g), "grade {g}");
        }
    }

    #[test]
    fn nao_sai_da_grade() {
        let mut v = padrao(1);
        mover(&mut v, 0, 100, 100, 1);
        assert!(valido(&v, 1));
    }

    #[test]
    fn redimensionar_para_no_vizinho() {
        let mut v = padrao(1);
        // Spotify (10 de largura) encostado nas notas: não cresce pra direita
        let m = minimos(1, &[]);
        redimensionar(&mut v, 0, 15, 3, 1, &m);
        assert_eq!(v[0].w, 10);
        assert_eq!(v[2], padrao(1)[2]);
        // mas diminui e volta
        redimensionar(&mut v, 0, 8, 2, 1, &m);
        assert_eq!((v[0].w, v[0].h), (8, 2));
        assert!(valido(&v, 1));
    }

    #[test]
    fn troca_mesmo_tamanho() {
        let mut v = padrao(1);
        // Jogos e Git têm 10 × 6
        let (j, gi) = (v[1], v[3]);
        mover(&mut v, 1, gi.x, gi.y, 1);
        assert_eq!((v[1].x, v[1].y), (gi.x, gi.y));
        assert_eq!((v[3].x, v[3].y), (j.x, j.y));
    }

    #[test]
    fn minimo_da_tela() {
        let mut v = padrao(1);
        // a tela pede Spotify com 12 × 4: não deixa diminuir abaixo disso
        let m = minimos(1, &[12, 4]);
        assert_eq!(m[0], (12, 4));
        redimensionar(&mut v, 0, 6, 2, 1, &m);
        assert_eq!((v[0].w, v[0].h), (10, 3));
        assert!(!cabe(&v, 0, Cx { w: 8, h: 2, ..v[0] }, 1, &m));
    }

    #[test]
    fn garantir_cresce_sem_sobrepor() {
        let mut v = padrao(1);
        v[2] = cx(16, 0, 8, 15); // notas estreitas na borda direita, espaço livre à esquerda
        let m = minimos(1, &[0, 0, 0, 0, 12, 4]);
        assert!(garantir(&mut v, 1, &m));
        assert_eq!(v[2], cx(12, 0, 12, 15));
        assert!(valido(&v, 1));
    }

    #[test]
    fn junta_card_de_tarefas() {
        // Post-its (10,0,9,15) e Tarefas (19,0,5,15) viram um card só de 14 de largura
        let antigo = vec![cx(0, 0, 10, 3), cx(0, 9, 10, 6), cx(10, 0, 9, 15), cx(0, 3, 10, 6), cx(19, 0, 5, 15)];
        let v = juntar_tarefas(antigo);
        assert_eq!(v.len(), TOTAL);
        assert_eq!(v[2], cx(10, 0, 14, 15));
    }

    #[test]
    fn le_e_escreve() {
        let mut v = padrao(1);
        mover(&mut v, 0, 0, 0, 1);
        let t = escrever(&v, 1).unwrap();
        assert_eq!(ler(&t, 1), v);
        // salvo numa grade, lido em outra: converte e continua válido
        for g in 0..GRADES.len() {
            assert!(valido(&ler(&t, g), g));
        }
    }

    #[test]
    fn arquivo_estragado_vira_padrao() {
        for t in ["", "{", "null", "[]", "{\"grade\": 9, \"caixas\": []}", "[{\"x\":-5,\"y\":0,\"w\":0,\"h\":0}]", "\u{feff}{}"] {
            for g in 0..GRADES.len() {
                let v = ler(t, g);
                assert!(valido(&v, g), "{t:?} na grade {g}");
            }
        }
    }

    #[test]
    fn caixas_absurdas_nao_quebram() {
        // um layout.json editado à mão com números fora de qualquer grade
        let t = r#"{"grade":1,"caixas":[{"x":-100,"y":9999,"w":-3,"h":0},{"x":0,"y":0,"w":500,"h":500},{"x":3,"y":3,"w":1,"h":1},{"x":2147483000,"y":0,"w":2147483000,"h":2}]}"#;
        for g in 0..GRADES.len() {
            assert!(valido(&ler(t, g), g));
        }
    }

    #[test]
    fn converte_layout_antigo() {
        let antigo = juntar_tarefas(vec![cx(0, 0, 16, 6), cx(16, 0, 28, 6), cx(0, 6, 34, 12), cx(34, 6, 10, 12), cx(44, 0, 8, 18)]);
        for g in 0..GRADES.len() {
            let n = converter(&antigo, 52, 18, g);
            assert!(valido(&n, g), "grade {g}: {n:?}");
        }
    }
}
