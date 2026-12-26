//! Temas de cor: escuro (padrão), claro, verde e rosa.
//!
//! Regras usadas pra não cansar a vista:
//! - nada de preto nem branco puros: fundo escuro em cinza bem escuro, claro em "papel" quente;
//! - destaques dessaturados (tons pastel) no escuro, que não "vibram" sobre o fundo;
//! - nos temas verde e rosa a cor fica nos neutros (fundo e cinzas levemente tingidos), e a
//!   cor forte só nos detalhes (barra, botão ativo, seleção);
//! - texto principal perto de 87% de brilho; texto normal sempre acima de 4,5:1 (WCAG AA).
//!
//! Post-its e texto dos post-its são índices: cada tema desenha o mesmo índice no tom dele.

use slint::Color;

pub struct Paleta {
    #[allow(dead_code)]
    pub nome: &'static str,
    pub claro: bool,
    pub fundo: u32,
    pub card: u32,
    pub borda: u32,
    pub texto: u32,
    pub fraco: u32,
    pub verde: u32,
    pub amarelo: u32,
    pub vermelho: u32,
    pub azul: u32,
    /// cor de seleção e de interação (contorno, alça, item escolhido)
    pub destaque: u32,
    pub realce: u32,
    pub botao: u32,
    pub botao_hover: u32,
    pub botao_ok: u32,
    pub flutuante: u32,
    pub gaveta: u32,
    pub desligado: u32,
    /// fase de foco do Pomodoro
    pub foco: u32,
    pub sombra: u32, // RRGGBBAA
    /// papel dos post-its: amarelo, rosa, verde, azul, laranja
    pub papeis: [u32; 5],
    /// texto dos post-its: principal, suave, inverso, vermelho, azul, verde, roxo
    pub textos: [u32; 7],
}

pub const TEMAS: [Paleta; 4] = [
    Paleta {
        nome: "escuro",
        claro: false,
        fundo: 0x121417,
        card: 0x1A1D21,
        borda: 0x2A2E34,
        texto: 0xE2E5E9,
        fraco: 0x959CA6,
        verde: 0x86C79B,
        amarelo: 0xDDBB7C,
        vermelho: 0xEE8A85,
        azul: 0x8AB4E8,
        destaque: 0x8AB4E8,
        realce: 0x23272D,
        botao: 0x262A30,
        botao_hover: 0x30353C,
        botao_ok: 0x2B4A38,
        flutuante: 0x1F2328,
        gaveta: 0x1D2025,
        desligado: 0x1C1F23,
        foco: 0xE8A27A,
        sombra: 0x00000099,
        papeis: [0x5E5238, 0x58404A, 0x3B5244, 0x34485C, 0x5E4532],
        textos: [0xEDE6D6, 0xBDB6A8, 0x1B1B1B, 0xF0A6A0, 0xA8C8F0, 0xA6D8B0, 0xCDB0E8],
    },
    Paleta {
        nome: "claro",
        claro: true,
        fundo: 0xF3F1EC,
        card: 0xFBFAF7,
        borda: 0xE1DED6,
        texto: 0x2B2D31,
        fraco: 0x5F6268,
        verde: 0x3F7D58,
        amarelo: 0x9A6A24,
        vermelho: 0xB3473F,
        azul: 0x3D6FA3,
        destaque: 0x3D6FA3,
        realce: 0xECE9E2,
        botao: 0xECE9E2,
        botao_hover: 0xE2DED5,
        botao_ok: 0xD3E6D9,
        flutuante: 0xFDFCFA,
        gaveta: 0xF6F4EF,
        desligado: 0xEFEDE8,
        foco: 0xC0683A,
        sombra: 0x00000040,
        papeis: [0xF4E3B5, 0xEED7DF, 0xD4EADF, 0xD5E3F0, 0xF2DCC4],
        textos: [0x2B2A26, 0x5E5A52, 0xFFFFFF, 0xA33A33, 0x2D5A8C, 0x2F6B45, 0x6A3F8E],
    },
    Paleta {
        nome: "verde",
        claro: false,
        fundo: 0x111814,
        card: 0x18211C,
        borda: 0x26332C,
        texto: 0xDFE8E2,
        fraco: 0x91A398,
        verde: 0x8FCBA6,
        amarelo: 0xD8C080,
        vermelho: 0xE59A8E,
        azul: 0x93BFD8,
        destaque: 0x8FCBA6,
        realce: 0x1F2B25,
        botao: 0x223029,
        botao_hover: 0x2B3B33,
        botao_ok: 0x2D4A3A,
        flutuante: 0x1C2620,
        gaveta: 0x1A241E,
        desligado: 0x1A221D,
        foco: 0xE0A57E,
        sombra: 0x00000099,
        // o post-it "verde" puxa pro azul-petróleo pra não sumir no fundo verde
        papeis: [0x53503A, 0x4A3F45, 0x34474A, 0x333F52, 0x54432F],
        textos: [0xE9E5D8, 0xB8B8A8, 0x151A17, 0xF0A69C, 0xA8C8E8, 0xB0DDB9, 0xCDB4E4],
    },
    Paleta {
        nome: "rosa",
        claro: false,
        fundo: 0x181316,
        card: 0x211A1F,
        borda: 0x33282F,
        texto: 0xECE2E7,
        fraco: 0xA6949E,
        verde: 0x9CC9A8,
        amarelo: 0xDDB984,
        vermelho: 0xEE8F8C,
        azul: 0xA9B9E6,
        destaque: 0xE2A6C2,
        realce: 0x2A2127,
        botao: 0x2E242A,
        botao_hover: 0x3A2E35,
        botao_ok: 0x4A2E3D,
        flutuante: 0x261E23,
        gaveta: 0x241C21,
        desligado: 0x221B20,
        foco: 0xE6A585,
        sombra: 0x00000099,
        // o post-it "rosa" puxa pro lilás pra não sumir no fundo rosa
        papeis: [0x57473A, 0x463A55, 0x3A4A40, 0x3A3A52, 0x5A4434],
        textos: [0xEFE4E8, 0xC0B0B8, 0x1A1418, 0xF2A8A4, 0xB0C0F0, 0xA8D8B4, 0xE0B4D8],
    },
];

pub const PADRAO: usize = crate::config::TEMA_PADRAO;

static ATUAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(PADRAO);

/// Tema em uso agora
pub fn atual() -> &'static Paleta {
    paleta(indice())
}

pub fn indice() -> usize {
    ATUAL.load(std::sync::atomic::Ordering::Relaxed)
}

/// Cor `base` (escolhida pelo usuário ou sugerida) no tom do tema atual:
/// fundo pra etiqueta ou cartão e a cor da letra por cima dele.
pub fn tingir(base: u32) -> (u32, u32) {
    tingir_em(atual(), base)
}

fn tingir_em(p: &Paleta, base: u32) -> (u32, u32) {
    if p.claro {
        (misturar(base, 0xFFFFFF, 0.72), misturar(base, 0x000000, 0.55))
    } else {
        (misturar(base, p.card, 0.72), misturar(base, 0xFFFFFF, 0.35))
    }
}

/// Cor base de uma tag: a escolhida à mão, se tiver; se não, uma sugestão do tema
/// (sempre a mesma pro mesmo nome).
pub fn cor_da_tag(nome: &str, escolhidas: &std::collections::HashMap<String, String>) -> u32 {
    if let Some(v) = escolhidas.get(&nome.to_lowercase()).and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok()) {
        return v;
    }
    let s = sugestoes(indice());
    if s.is_empty() {
        return 0x9DA5B4;
    }
    let h = nome.to_lowercase().bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    s[h as usize % s.len()].0
}

/// Cor do tema atual pra montar dados no Rust (gráficos, partes da memória)
pub fn cor_de(v: u32) -> Color {
    cor(v)
}

pub fn paleta(i: usize) -> &'static Paleta {
    &TEMAS[i.min(TEMAS.len() - 1)]
}

fn cor(v: u32) -> Color {
    Color::from_rgb_u8((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn cor_alfa(v: u32) -> Color {
    Color::from_argb_u8(v as u8, (v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8)
}

/// Joga o tema na interface (troca na hora, sem reiniciar).
pub fn aplicar(ui: &crate::Painel, i: usize) {
    use slint::{ComponentHandle, ModelRc, VecModel};
    let p = paleta(i);
    ATUAL.store(i.min(TEMAS.len() - 1), std::sync::atomic::Ordering::Relaxed);
    let t = ui.global::<crate::Tema>();
    t.set_claro(p.claro);
    t.set_fundo(cor(p.fundo));
    t.set_card(cor(p.card));
    t.set_borda(cor(p.borda));
    t.set_texto(cor(p.texto));
    t.set_fraco(cor(p.fraco));
    t.set_verde(cor(p.verde));
    t.set_amarelo(cor(p.amarelo));
    t.set_vermelho(cor(p.vermelho));
    t.set_azul(cor(p.azul));
    t.set_destaque(cor(p.destaque));
    t.set_realce(cor(p.realce));
    t.set_botao(cor(p.botao));
    t.set_botao_hover(cor(p.botao_hover));
    t.set_botao_ok(cor(p.botao_ok));
    t.set_flutuante(cor(p.flutuante));
    t.set_gaveta(cor(p.gaveta));
    t.set_desligado(cor(p.desligado));
    t.set_foco(cor(p.foco));
    t.set_sombra(cor_alfa(p.sombra));
    t.set_papeis(ModelRc::new(VecModel::from(p.papeis.iter().map(|v| cor(*v)).collect::<Vec<_>>())));
    t.set_textos(ModelRc::new(VecModel::from(p.textos.iter().map(|v| cor(*v)).collect::<Vec<_>>())));
    // widgets do Slint (caixa de marcar, campo, rolagem) acompanham claro/escuro
    ui.invoke_tema_mudou();
}

// ------------------------------------------------------------------ sugestões de cor

/// Tons base das sugestões (tags, cores de tarefa). Cada tema clareia ou escurece pra combinar,
/// e qualquer uma parecida demais com as cores do próprio tema sai da lista.
const MATIZES: [u32; 12] = [
    0xE06C75, 0xE5A05C, 0xE5C07B, 0xA8C66C, 0x5FB58A, 0x56B6C2, 0x61AFEF, 0x7E8CE0, 0xA87FE0, 0xC678DD, 0xE07FB4, 0x9DA5B4,
];

/// sRGB → OKLab (pra medir parecença do jeito que o olho vê)
fn oklab(v: u32) -> [f32; 3] {
    let lin = |c: u32| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin((v >> 16) & 0xFF), lin((v >> 8) & 0xFF), lin(v & 0xFF));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806985134 * g + 0.1073979884 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

/// Croma (quanto de cor) e matiz (ângulo, em graus) no OKLab
fn croma_matiz(v: u32) -> (f32, f32) {
    let [_, a, b] = oklab(v);
    ((a * a + b * b).sqrt(), b.atan2(a).to_degrees())
}

fn distancia(a: u32, b: u32) -> f32 {
    let (x, y) = (oklab(a), oklab(b));
    ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt()
}

/// Mistura `v` com `alvo` (0 = v, 1 = alvo)
fn misturar(v: u32, alvo: u32, f: f32) -> u32 {
    let c = |s: u32| {
        let (a, b) = (((v >> s) & 0xFF) as f32, ((alvo >> s) & 0xFF) as f32);
        ((a + (b - a) * f).round() as u32) << s
    };
    c(16) | c(8) | c(0)
}

/// Cores sugeridas pra tags e tarefas no tema `i`: a cor base, o fundo da etiqueta e a letra.
/// Ficam de fora as que se confundem com o fundo, os cards, as bordas, o destaque e os botões do
/// tema. O usuário ainda pode escolher qualquer cor pelo hex; isso só vale pras sugestões.
pub fn sugestoes(i: usize) -> Vec<(u32, u32, u32)> {
    let p = paleta(i);
    let superficies = [p.fundo, p.card, p.borda, p.realce, p.botao, p.flutuante];
    // cores do tema que têm cor de verdade (destaque, botão ativo, fundo tingido do verde/rosa)
    let coloridas: Vec<f32> = [p.destaque, p.botao_ok, p.fundo, p.card]
        .iter()
        .map(|&v| croma_matiz(v))
        .filter(|&(c, _)| c > 0.012)
        .map(|(_, h)| h)
        .collect();
    MATIZES
        .iter()
        .filter_map(|&m| {
            let (c, h) = croma_matiz(m);
            // mesmo matiz de uma cor do tema: se mistura com ele
            let mesmo_tom = c > 0.03
                && coloridas.iter().any(|&t| {
                    let d = (h - t).abs() % 360.0;
                    d.min(360.0 - d) < 22.0
                });
            if mesmo_tom {
                return None;
            }
            // etiqueta: no escuro, tom apagado do matiz sobre o card; no claro, tom bem claro
            let (fundo, letra) = tingir_em(p, m);
            // e a etiqueta tem que aparecer sobre o card (não sumir no fundo)
            let aparece = superficies.iter().all(|&t| distancia(fundo, t) > 0.025);
            aparece.then_some((m, fundo, letra))
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn luminancia(v: u32) -> f64 {
        let lin = |c: u32| {
            let c = c as f64 / 255.0;
            if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin((v >> 16) & 0xFF) + 0.7152 * lin((v >> 8) & 0xFF) + 0.0722 * lin(v & 0xFF)
    }

    fn contraste(a: u32, b: u32) -> f64 {
        let (x, y) = (luminancia(a), luminancia(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn texto_legivel_em_todos() {
        for p in &TEMAS {
            for fundo in [p.fundo, p.card, p.realce, p.botao] {
                assert!(contraste(p.texto, fundo) >= 7.0, "{} texto", p.nome);
                assert!(contraste(p.fraco, fundo) >= 4.5, "{} fraco {:06X}", p.nome, fundo);
            }
            // e não é o máximo: nada de preto contra branco puro
            assert!(contraste(p.texto, p.fundo) < 17.0, "{} forte demais", p.nome);
        }
    }

    #[test]
    fn texto_do_postit_legivel() {
        for p in &TEMAS {
            for papel in p.papeis {
                // principal e suave sempre legíveis; o "inverso" é escolha do usuário
                assert!(contraste(p.textos[0], papel) >= 4.5, "{} papel {papel:06X}", p.nome);
                assert!(contraste(p.textos[1], papel) >= 3.0, "{} suave {papel:06X}", p.nome);
            }
        }
    }

    #[test]
    fn sugestoes_sem_cor_do_tema() {
        for i in 0..TEMAS.len() {
            let s = sugestoes(i);
            assert!(s.len() >= 7, "tema {i} ficou com {} sugestões", s.len());
            for (_, fundo, letra) in s {
                assert!(contraste(letra, fundo) >= 4.5, "tema {i}: {letra:06X} em {fundo:06X}");
            }
        }
        // no tema verde o verde do destaque sai; no rosa, o rosa
        assert!(!sugestoes(2).iter().any(|&(b, _, _)| b == 0x5FB58A));
        assert!(!sugestoes(3).iter().any(|&(b, _, _)| b == 0xE07FB4));
    }
}
