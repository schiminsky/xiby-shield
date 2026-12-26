//! Iluminação por peça, direto no hardware (sem OpenRGB):
//! - memórias XPG: chip ENE no SMBus da placa-mãe (PawnIO + SmbusI801.bin)
//! - placa de vídeo ASUS: chip ENE no I2C da GPU (NvAPI)
//! - teclado Cynosa V2 e mouse DeathAdder: protocolo HID da Razer
//! Tudo numa thread própria.

use crate::ene::Ene;
use crate::gpu_rgb::GpuEne;
use crate::razer::{self, Efeito as EfeitoRazer, Razer};
use crate::smbus::{self, Smbus};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Peca {
    Ram1,
    Ram2,
    Gpu,
    Teclado,
    Mouse,
}

pub const PECAS: [Peca; 5] = [Peca::Ram1, Peca::Ram2, Peca::Gpu, Peca::Teclado, Peca::Mouse];

impl Peca {
    pub fn nome(self) -> String {
        match self {
            Peca::Ram1 => tx!("Memória 1", "Memory 1"),
            Peca::Ram2 => tx!("Memória 2", "Memory 2"),
            Peca::Gpu => tx!("Placa de vídeo", "Graphics card"),
            Peca::Teclado => tx!("Teclado", "Keyboard"),
            Peca::Mouse => tx!("Mouse", "Mouse"),
        }
    }
    pub fn indice(self) -> usize {
        PECAS.iter().position(|p| *p == self).unwrap()
    }
}

#[derive(Clone, Copy)]
enum Modo {
    /// número do modo no chip ENE
    Ene(u8),
    Razer(EfeitoRazer),
}

pub struct Efeito {
    pub nome: &'static str,
    modo: Modo,
    pub usa_cor: bool,
    pub usa_velocidade: bool,
}

const fn ene_ef(nome: &'static str, modo: u8, usa_cor: bool, usa_velocidade: bool) -> Efeito {
    Efeito { nome, modo: Modo::Ene(modo), usa_cor, usa_velocidade }
}
const fn rz(nome: &'static str, e: EfeitoRazer, usa_cor: bool, usa_velocidade: bool) -> Efeito {
    Efeito { nome, modo: Modo::Razer(e), usa_cor, usa_velocidade }
}

// números dos modos do ENE (mesmos do OpenRGB)
const EF_RAM: &[Efeito] = &[
    ene_ef("Fixo", 1, true, false),
    ene_ef("Respirar", 2, true, true),
    ene_ef("Piscar", 3, true, true),
    ene_ef("Ciclo de cores", 4, false, true),
    ene_ef("Arco-íris", 5, false, true),
    ene_ef("Perseguição", 9, true, true),
    ene_ef("Rastro", 7, true, true),
    ene_ef("Cintilar", 13, false, true),
    ene_ef("Desligado", 0, false, false),
];
const EF_GPU: &[Efeito] = &[
    ene_ef("Fixo", 1, true, false),
    ene_ef("Respirar", 2, true, true),
    ene_ef("Piscar", 3, true, true),
    ene_ef("Ciclo de cores", 4, false, true),
    ene_ef("Arco-íris", 5, false, true),
    ene_ef("Desligado", 0, false, false),
];
const EF_TECLADO: &[Efeito] = &[
    rz("Fixo", EfeitoRazer::Fixo, true, false),
    rz("Respirar", EfeitoRazer::Respirar, true, false),
    rz("Ciclo de cores", EfeitoRazer::Ciclo, false, false),
    rz("Onda", EfeitoRazer::Onda, false, false),
    rz("Reativo", EfeitoRazer::Reativo, true, true),
    rz("Estrelas", EfeitoRazer::Estrelas, true, true),
    rz("Desligado", EfeitoRazer::Desligado, false, false),
];
// o DeathAdder Essential V2 só acende em verde: muda o efeito e a intensidade
const EF_MOUSE: &[Efeito] = &[
    rz("Fixo", EfeitoRazer::Fixo, false, false),
    rz("Respirar", EfeitoRazer::Respirar, false, false),
    rz("Desligado", EfeitoRazer::Desligado, false, false),
];

pub fn efeitos(p: Peca) -> &'static [Efeito] {
    match p {
        Peca::Ram1 | Peca::Ram2 => EF_RAM,
        Peca::Gpu => EF_GPU,
        Peca::Teclado => EF_TECLADO,
        Peca::Mouse => EF_MOUSE,
    }
}

pub fn tem_brilho(p: Peca) -> bool {
    matches!(p, Peca::Teclado | Peca::Mouse)
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Ajuste {
    pub peca: Peca,
    pub efeito: usize,
    pub cor: (u8, u8, u8),
    /// 0..=100
    pub brilho: u8,
    /// 0..=100 (100 = mais rápido)
    pub velocidade: u8,
}

impl Ajuste {
    pub fn padrao(peca: Peca) -> Self {
        Ajuste { peca, efeito: 0, cor: (0, 255, 0), brilho: 100, velocidade: 50 }
    }
}

pub enum Comando {
    /// procura as peças de novo
    Conectar,
    Ajustar(Ajuste),
    Todas((u8, u8, u8)),
    /// Cor fixa em todas as peças sem gravar (modo foco); Restaurar volta ao que estava salvo
    Temporaria((u8, u8, u8)),
    Restaurar,
}

pub enum Evento {
    Status { pecas_ok: [bool; 5], texto: String },
}

// ---------------------------------------------------------------- estado salvo
fn arquivo() -> std::path::PathBuf {
    crate::config::pasta_dados().join("iluminacao.json")
}

pub fn carregar_ajustes() -> Vec<Ajuste> {
    let salvos: Vec<Ajuste> =
        std::fs::read_to_string(arquivo()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    PECAS
        .iter()
        .map(|p| {
            let mut a = salvos.iter().find(|a| a.peca == *p).copied().unwrap_or_else(|| Ajuste::padrao(*p));
            a.efeito = a.efeito.min(efeitos(*p).len() - 1);
            a
        })
        .collect()
}

fn salvar_ajustes(a: &[Ajuste]) {
    if let Ok(s) = serde_json::to_string_pretty(a) {
        let _ = std::fs::write(arquivo(), s);
    }
}

// ---------------------------------------------------------------- peças

struct Pecas {
    smbus: Option<Smbus>,
    /// chips das memórias, em ordem de endereço (Memória 1 = menor endereço)
    rams: Vec<Ene>,
    gpu: Option<GpuEne>,
    teclado: Option<Razer>,
    mouse: Option<Razer>,
    erro_smbus: String,
}

impl Pecas {
    fn detectar() -> Pecas {
        let (smbus, erro_smbus) = match Smbus::abrir() {
            Ok(b) => (Some(b), String::new()),
            Err(e) => (None, e),
        };
        let mut rams = vec![];
        if let Some(b) = &smbus {
            smbus::remapear_memorias(b);
            for addr in smbus::ENDERECOS_RAM {
                if let Some(e) = Ene::abrir(b, addr) {
                    if e.leds > 0 {
                        rams.push(e);
                    }
                }
            }
            rams.sort_by_key(|e| e.dev);
        }
        let (teclado, mouse) = match hidapi::HidApi::new() {
            Ok(api) => (Razer::abrir(&api, razer::PID_TECLADO, 2).ok(), Razer::abrir(&api, razer::PID_MOUSE, 0).ok()),
            Err(_) => (None, None),
        };
        Pecas { smbus, rams, gpu: GpuEne::abrir().ok(), teclado, mouse, erro_smbus }
    }

    fn ok(&self) -> [bool; 5] {
        [!self.rams.is_empty(), self.rams.len() > 1, self.gpu.is_some(), self.teclado.is_some(), self.mouse.is_some()]
    }

    /// `gravar`: salva no chip das memórias/placa de vídeo (só quando você muda algo,
    /// não a cada vez que o app abre).
    fn aplicar(&self, a: &Ajuste, gravar: bool) -> Result<(), String> {
        let lista = efeitos(a.peca);
        let ef = &lista[a.efeito.min(lista.len() - 1)];
        match (a.peca, ef.modo) {
            (Peca::Ram1 | Peca::Ram2, Modo::Ene(m)) => {
                let i = if a.peca == Peca::Ram1 { 0 } else { 1 };
                match (&self.smbus, self.rams.get(i)) {
                    (Some(b), Some(chip)) => chip.aplicar(b, m, a.cor, a.velocidade, gravar),
                    (None, _) => Err(tx!("barramento das memórias: {}", "memory bus: {}", self.erro_smbus)),
                    _ => Err(tx!("pente não encontrado", "memory stick not found").into()),
                }
            }
            (Peca::Gpu, Modo::Ene(m)) => match &self.gpu {
                Some(g) => g.aplicar(m, a.cor, a.velocidade, gravar),
                None => Err(tx!("placa de vídeo não encontrada", "graphics card not found").into()),
            },
            (Peca::Teclado | Peca::Mouse, Modo::Razer(e)) => {
                let r = if a.peca == Peca::Teclado { &self.teclado } else { &self.mouse };
                let Some(r) = r else { return Err(tx!("não encontrado", "not found").into()) };
                // o mouse só tem LED verde
                let cor = if a.peca == Peca::Mouse { (0, 255, 0) } else { a.cor };
                r.definir_efeito(e, cor, a.velocidade)?;
                if e != EfeitoRazer::Desligado {
                    r.definir_brilho(a.brilho)?;
                }
                Ok(())
            }
            _ => Err(tx!("efeito inválido", "invalid effect").into()),
        }
    }
}

// ---------------------------------------------------------------- thread
pub fn iniciar(avisar: impl Fn(Evento) + Send + 'static) -> Sender<Comando> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("rgb".into())
        .stack_size(512 * 1024)
        .spawn(move || laco(rx, avisar))
        .expect("thread rgb");
    tx
}

fn resumo(ok: [bool; 5]) -> String {
    let n = ok.iter().filter(|b| **b).count();
    if n == 5 { tx!("5 de 5 peças prontas", "5 of 5 devices ready").into() } else { tx!("{n} de 5 peças encontradas", "{n} of 5 devices found") }
}

fn laco(rx: Receiver<Comando>, avisar: impl Fn(Evento)) {
    let mut pecas = Pecas::detectar();
    let mut ajustes = carregar_ajustes();

    // ao abrir: devolve a cada peça o que estava escolhido (sem gravar na memória do chip)
    let mut erro = String::new();
    for a in &ajustes {
        if let Err(e) = pecas.aplicar(a, false) {
            erro = format!("{}: {e}", a.peca.nome());
        }
    }
    let ok = pecas.ok();
    avisar(Evento::Status { pecas_ok: ok, texto: if erro.is_empty() { resumo(ok) } else { erro } });

    loop {
        let primeiro = match rx.recv_timeout(Duration::from_secs(60)) {
            Ok(c) => c,
            // alguma peça faltando (cabo trocado de porta etc.): procura de novo de tempos em tempos
            Err(RecvTimeoutError::Timeout) if pecas.ok().iter().any(|b| !b) => Comando::Conectar,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        };
        // junta o que chegou junto (ex.: arrastando o brilho) e fica com o último de cada peça
        let mut cmds = vec![primeiro];
        std::thread::sleep(Duration::from_millis(30));
        while let Ok(c) = rx.try_recv() {
            cmds.push(c);
        }
        let mut pendentes: Vec<Ajuste> = vec![];
        let mut redetectar = false;
        // (ajuste, gravar?): a cor temporária do foco não vai pro iluminacao.json
        let mut temporarios: Vec<Ajuste> = vec![];
        for c in cmds {
            match c {
                Comando::Conectar => redetectar = true,
                Comando::Ajustar(a) => {
                    pendentes.retain(|p| p.peca != a.peca);
                    pendentes.push(a);
                }
                Comando::Todas(cor) => {
                    for a in ajustes.iter_mut().filter(|a| a.peca != Peca::Mouse) {
                        a.efeito = 0;
                        a.cor = cor;
                    }
                    pendentes = ajustes.iter().filter(|a| a.peca != Peca::Mouse).copied().collect();
                }
                Comando::Temporaria(cor) => {
                    temporarios = ajustes
                        .iter()
                        .filter(|a| a.peca != Peca::Mouse)
                        .map(|a| Ajuste { efeito: 0, cor, ..*a })
                        .collect();
                }
                Comando::Restaurar => temporarios = ajustes.clone(),
            }
        }
        if redetectar {
            // fecha os handles antigos antes de abrir de novo
            drop(pecas);
            pecas = Pecas::detectar();
        }

        let mut erro = String::new();
        for a in &pendentes {
            match pecas.aplicar(a, true) {
                Ok(()) => ajustes[a.peca.indice()] = *a,
                Err(e) => erro = format!("{}: {e}", a.peca.nome()),
            }
        }
        if !pendentes.is_empty() {
            salvar_ajustes(&ajustes);
        }
        for a in &temporarios {
            if let Err(e) = pecas.aplicar(a, false) {
                erro = format!("{}: {e}", a.peca.nome());
            }
        }
        let ok = pecas.ok();
        avisar(Evento::Status { pecas_ok: ok, texto: if erro.is_empty() { resumo(ok) } else { erro } });
    }
}

/// Resumo pro `--diag`: o que foi encontrado em cada barramento (sem mudar nenhuma cor).
pub fn diagnostico() -> String {
    let p = Pecas::detectar();
    let mut s = String::new();
    s += &format!("SMBus: {}\n", if p.smbus.is_some() { "ok".to_string() } else { p.erro_smbus.clone() });
    for e in &p.rams {
        s += &format!("  memória em 0x{:02X}: {} ({} LEDs)\n", e.dev, e.versao, e.leds);
    }
    match &p.gpu {
        Some(g) => s += &format!("Placa de vídeo: {} ({} LEDs)\n", g.chip.versao, g.chip.leds),
        None => s += "Placa de vídeo: não encontrada\n",
    }
    s += &format!("Teclado: {}\nMouse: {}\n", p.teclado.is_some(), p.mouse.is_some());
    s
}
