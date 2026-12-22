//! Comandos da Razer (DPI, polling rate, modo jogo e efeitos de luz) pelo protocolo HID
//! documentado no openrazer: relatório de 90 bytes, CRC = XOR dos bytes 2..88.

use hidapi::{HidApi, HidDevice};
use std::time::Duration;

pub const VID_RAZER: u16 = 0x1532;
pub const PID_MOUSE: u16 = 0x0098; // DeathAdder Essential V2 (2021)
pub const PID_TECLADO: u16 = 0x025E; // Cynosa Chroma V2

const NOSTORE: u8 = 0x00;
const VARSTORE: u8 = 0x01;
const GAME_LED: u8 = 0x08;
const LOGO_LED: u8 = 0x04;
const BACKLIGHT_LED: u8 = 0x05;
// ID de transação que cada aparelho espera (openrazer)
const TX_PADRAO: u8 = 0xFF;
const TX_LUZ_TECLADO: u8 = 0x1F;
const TX_LUZ_MOUSE: u8 = 0x3F;

/// Um comando de cada vez em todos os aparelhos (o card de hardware e a iluminação
/// rodam em threads diferentes; feature reports intercalados trocariam as respostas).
static TRAVA: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Efeitos de luz de hardware (os IDs são os do protocolo "extended matrix").
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Efeito {
    Desligado,
    Fixo,
    Respirar,
    Ciclo,
    Onda,
    Reativo,
    Estrelas,
}

pub struct Razer {
    dev: HidDevice,
    pid: u16,
}

impl Razer {
    /// Abre a interface de controle (a mesma que o OpenRGB usa): mouse MI_00, teclado MI_02.
    pub fn abrir(api: &HidApi, pid: u16, interface: i32) -> Result<Self, String> {
        let mut erros = vec![];
        for info in api.device_list().filter(|d| d.vendor_id() == VID_RAZER && d.product_id() == pid && d.interface_number() == interface) {
            match info.open_device(api) {
                Ok(dev) => {
                    let r = Razer { dev, pid };
                    // só aceita a coleção que responde a comandos (lê a versão do firmware)
                    if r.comando(0x00, 0x81, 0x02, &[]).is_ok() {
                        return Ok(r);
                    }
                }
                Err(e) => erros.push(e.to_string()),
            }
        }
        Err(if erros.is_empty() { tx!("dispositivo não encontrado", "device not found").into() } else { erros.join("; ") })
    }

    fn comando(&self, classe: u8, id: u8, tamanho: u8, args: &[u8]) -> Result<[u8; 80], String> {
        self.comando_tx(TX_PADRAO, classe, id, tamanho, args)
    }

    /// Manda um comando e devolve os 80 bytes de argumentos da resposta.
    fn comando_tx(&self, tx: u8, classe: u8, id: u8, tamanho: u8, args: &[u8]) -> Result<[u8; 80], String> {
        let _trava = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
        // byte 0 = ID do relatório (0); depois vem o relatório Razer de 90 bytes
        let mut req = [0u8; 91];
        req[2] = tx;
        req[6] = tamanho;
        req[7] = classe;
        req[8] = id;
        req[9..9 + args.len()].copy_from_slice(args);
        req[89] = req[3..89].iter().fold(0, |a, b| a ^ b);
        self.dev.send_feature_report(&req).map_err(|e| e.to_string())?;

        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(3));
            let mut resp = [0u8; 91];
            self.dev.get_feature_report(&mut resp).map_err(|e| e.to_string())?;
            match resp[1] {
                0x02 if resp[7] == classe && resp[8] == id => {
                    let mut out = [0u8; 80];
                    out.copy_from_slice(&resp[9..89]);
                    return Ok(out);
                }
                0x01 | 0x00 => continue, // ocupado / ainda sem resposta
                0x05 => return Err(tx!("comando não suportado", "command not supported").into()),
                s => return Err(format!("status 0x{s:02X}")),
            }
        }
        Err(tx!("sem resposta", "no response").into())
    }

    pub fn ler_dpi(&self) -> Result<(u16, u16), String> {
        let a = self.comando(0x04, 0x85, 0x07, &[NOSTORE])?;
        Ok((u16::from_be_bytes([a[1], a[2]]), u16::from_be_bytes([a[3], a[4]])))
    }

    /// DPI gravado no mouse (VARSTORE, igual ao openrazer). 100 a 6400 no DeathAdder Essential V2.
    pub fn definir_dpi(&self, dpi: u16) -> Result<(), String> {
        let d = dpi.clamp(100, 6400).to_be_bytes();
        self.comando(0x04, 0x05, 0x07, &[VARSTORE, d[0], d[1], d[0], d[1], 0, 0]).map(|_| ())
    }

    pub fn ler_polling(&self) -> Result<u16, String> {
        let a = self.comando(0x00, 0x85, 0x01, &[])?;
        Ok(match a[0] {
            0x01 => 1000,
            0x02 => 500,
            0x08 => 125,
            _ => 0,
        })
    }

    pub fn definir_polling(&self, hz: u16) -> Result<(), String> {
        let v = match hz {
            1000 => 0x01,
            125 => 0x08,
            _ => 0x02,
        };
        self.comando(0x00, 0x05, 0x01, &[v]).map(|_| ())
    }

    pub fn ler_modo_jogo(&self) -> Result<bool, String> {
        let a = self.comando(0x03, 0x80, 0x03, &[VARSTORE, GAME_LED])?;
        Ok(a[2] != 0)
    }

    /// Acende/apaga o LED de modo jogo do teclado (o bloqueio da tecla Windows é feito pelo painel).
    pub fn definir_modo_jogo(&self, ligado: bool) -> Result<(), String> {
        self.comando(0x03, 0x00, 0x03, &[VARSTORE, GAME_LED, ligado as u8]).map(|_| ())
    }

    // ------------------------------------------------------------ luz

    fn luz(&self) -> (u8, u8) {
        if self.pid == PID_TECLADO { (TX_LUZ_TECLADO, BACKLIGHT_LED) } else { (TX_LUZ_MOUSE, LOGO_LED) }
    }

    /// Efeito de hardware gravado no aparelho (VARSTORE). `velocidade` 0..=100 (100 = mais rápido).
    pub fn definir_efeito(&self, efeito: Efeito, (r, g, b): (u8, u8, u8), velocidade: u8) -> Result<(), String> {
        let (tx, led) = self.luz();
        let v = velocidade.min(100) as u16;
        // [VARSTORE, LED, efeito, ...] na classe 0x0F, comando 0x02
        let args: Vec<u8> = match efeito {
            Efeito::Desligado => vec![VARSTORE, led, 0x00, 0, 0, 0],
            Efeito::Fixo => vec![VARSTORE, led, 0x01, 0, 0, 0x01, r, g, b],
            Efeito::Respirar => vec![VARSTORE, led, 0x02, 0x01, 0, 0x01, r, g, b],
            Efeito::Ciclo => vec![VARSTORE, led, 0x03, 0, 0, 0],
            // direção 1, velocidade 0x28 (padrão do openrazer)
            Efeito::Onda => vec![VARSTORE, led, 0x04, 0x01, 0x28, 0],
            // reativo: 1 (curto) .. 4 (longo)
            Efeito::Reativo => vec![VARSTORE, led, 0x05, 0, (4 - (v * 3 + 50) / 100) as u8, 0x01, r, g, b],
            // estrelas: 1 (rápido) .. 3 (lento)
            Efeito::Estrelas => vec![VARSTORE, led, 0x07, 0, (3 - (v * 2 + 50) / 100) as u8, 0x01, r, g, b],
        };
        self.comando_tx(tx, 0x0F, 0x02, args.len() as u8, &args).map(|_| ())
    }

    /// Brilho do LED, 0..=100.
    pub fn definir_brilho(&self, brilho: u8) -> Result<(), String> {
        let (tx, led) = self.luz();
        let b = (brilho.min(100) as u16 * 255 / 100) as u8;
        self.comando_tx(tx, 0x0F, 0x04, 0x03, &[VARSTORE, led, b]).map(|_| ())
    }
}
