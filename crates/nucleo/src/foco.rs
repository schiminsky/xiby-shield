//! O relógio do Pomodoro: fases, ciclos e o que acontece no fim de cada uma. Só a conta;
//! quem chama mostra na tela, toca o aviso e acende o RGB.

use crate::config::Foco;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fase {
    Parado,
    Trabalho,
    Pausa,
    PausaLonga,
}

/// Os tempos que valem agora (vêm do config, em minutos).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tempos {
    pub trabalho_min: u32,
    pub pausa_min: u32,
    pub pausa_longa_min: u32,
    /// a cada quantos focos vem a pausa longa
    pub ciclos_longa: u32,
}

impl From<&Foco> for Tempos {
    fn from(f: &Foco) -> Self {
        Tempos { trabalho_min: f.trabalho_min, pausa_min: f.pausa_min, pausa_longa_min: f.pausa_longa_min, ciclos_longa: f.ciclos_longa }
    }
}

impl Tempos {
    /// Duração de uma fase em segundos (nunca menos de um minuto).
    pub fn segundos(&self, f: Fase) -> u32 {
        60 * match f {
            Fase::Trabalho | Fase::Parado => self.trabalho_min.max(1),
            Fase::Pausa => self.pausa_min.max(1),
            Fase::PausaLonga => self.pausa_longa_min.max(1),
        }
    }
}

/// O que um segundo a mais fez.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tique {
    /// parado ou pausado: nada mudou
    Nada,
    Contou,
    /// a fase acabou e a próxima já começou (ou parou esperando o play)
    Terminou,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Estado {
    pub fase: Fase,
    /// a fase que vem quando apertar play parado
    pub proxima: Fase,
    pub restante: u32,
    pub total: u32,
    pub rodando: bool,
    /// focos completos (não zera com o botão de zerar)
    pub ciclos: u32,
}

impl Default for Estado {
    fn default() -> Self {
        Self::novo()
    }
}

impl Estado {
    pub const fn novo() -> Self {
        Estado { fase: Fase::Parado, proxima: Fase::Trabalho, restante: 0, total: 0, rodando: false, ciclos: 0 }
    }

    /// Fase de trabalho correndo: é quando a cor de foco fica no RGB.
    pub fn trabalhando(&self) -> bool {
        self.rodando && self.fase == Fase::Trabalho
    }

    /// A fase que a tela mostra: parado, mostra a que vem.
    pub fn fase_mostrada(&self) -> Fase {
        if self.fase == Fase::Parado { self.proxima } else { self.fase }
    }

    /// Os segundos que a tela mostra: parado, a duração da fase que vem.
    pub fn segundos_mostrados(&self, t: &Tempos) -> u32 {
        if self.fase == Fase::Parado { t.segundos(self.proxima) } else { self.restante }
    }

    /// "mm:ss" do relógio.
    pub fn texto(&self, t: &Tempos) -> String {
        let s = self.segundos_mostrados(t);
        format!("{:02}:{:02}", s / 60, s % 60)
    }

    pub fn progresso(&self) -> f32 {
        if self.total > 0 { 1.0 - self.restante as f32 / self.total as f32 } else { 0.0 }
    }

    fn comecar(&mut self, t: &Tempos, fase: Fase) {
        self.fase = fase;
        self.total = t.segundos(fase);
        self.restante = self.total;
        self.rodando = true;
    }

    /// Botão de play: parado, começa a fase que vem; no meio de uma fase, pausa ou continua.
    pub fn play(&mut self, t: &Tempos) {
        if self.fase == Fase::Parado {
            let p = self.proxima;
            self.comecar(t, p);
        } else {
            self.rodando = !self.rodando;
        }
    }

    /// Fim (ou pulo) de uma fase: depois do foco começa a pausa sozinha; depois da pausa,
    /// para e espera o play pro próximo foco. Só um foco que terminou conta como ciclo.
    pub fn pular(&mut self, t: &Tempos, terminou: bool) {
        match self.fase {
            Fase::Trabalho => {
                if terminou {
                    self.ciclos += 1;
                }
                let longa = terminou && self.ciclos.is_multiple_of(t.ciclos_longa.max(1));
                self.comecar(t, if longa { Fase::PausaLonga } else { Fase::Pausa });
            }
            Fase::Pausa | Fase::PausaLonga | Fase::Parado => {
                *self = Estado { ciclos: self.ciclos, ..Estado::novo() };
            }
        }
    }

    /// Volta a parar no começo de um foco, guardando os ciclos já feitos.
    pub fn zerar(&mut self) {
        *self = Estado { ciclos: self.ciclos, ..Estado::novo() };
    }

    /// Mais um segundo.
    pub fn tique(&mut self, t: &Tempos) -> Tique {
        if !self.rodando || self.fase == Fase::Parado {
            return Tique::Nada;
        }
        self.restante = self.restante.saturating_sub(1);
        if self.restante == 0 {
            self.pular(t, true);
            return Tique::Terminou;
        }
        Tique::Contou
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const T: Tempos = Tempos { trabalho_min: 1, pausa_min: 1, pausa_longa_min: 2, ciclos_longa: 2 };

    fn ate_terminar(e: &mut Estado) {
        for _ in 0..10_000 {
            if e.tique(&T) == Tique::Terminou {
                return;
            }
        }
        panic!("a fase não terminou");
    }

    #[test]
    fn parado_mostra_o_proximo_foco() {
        let e = Estado::novo();
        assert_eq!(e.texto(&T), "01:00");
        assert_eq!(e.fase_mostrada(), Fase::Trabalho);
        assert!(!e.trabalhando());
    }

    #[test]
    fn foco_pausa_e_pausa_longa() {
        let mut e = Estado::novo();
        e.play(&T);
        assert!(e.trabalhando());
        ate_terminar(&mut e);
        assert_eq!((e.fase, e.ciclos), (Fase::Pausa, 1));
        assert!(e.rodando && !e.trabalhando());
        ate_terminar(&mut e);
        // depois da pausa espera o play
        assert_eq!(e.fase, Fase::Parado);
        assert_eq!(e.tique(&T), Tique::Nada);
        e.play(&T);
        ate_terminar(&mut e);
        // segundo foco completo com ciclos_longa = 2
        assert_eq!((e.fase, e.ciclos, e.total), (Fase::PausaLonga, 2, 120));
    }

    #[test]
    fn pular_nao_conta_ciclo() {
        let mut e = Estado::novo();
        e.play(&T);
        e.pular(&T, false);
        assert_eq!((e.fase, e.ciclos), (Fase::Pausa, 0));
    }

    #[test]
    fn pausar_no_meio() {
        let mut e = Estado::novo();
        e.play(&T);
        e.tique(&T);
        e.play(&T);
        assert!(!e.rodando && !e.trabalhando());
        assert_eq!(e.tique(&T), Tique::Nada);
        assert_eq!(e.restante, 59);
        assert!((e.progresso() - 1.0 / 60.0).abs() < 1e-6);
    }

    #[test]
    fn zerar_guarda_ciclos() {
        let mut e = Estado::novo();
        e.play(&T);
        ate_terminar(&mut e);
        e.zerar();
        assert_eq!(e, Estado { ciclos: 1, ..Estado::novo() });
    }

    #[test]
    fn tempos_zerados_viram_um_minuto() {
        let t = Tempos { trabalho_min: 0, pausa_min: 0, pausa_longa_min: 0, ciclos_longa: 0 };
        let mut e = Estado::novo();
        e.play(&t);
        assert_eq!(e.total, 60);
        e.pular(&t, true);
        // ciclos_longa 0 não divide por zero: vale como 1
        assert_eq!(e.fase, Fase::PausaLonga);
    }
}
