//! Chip de LED ENE (ASUS Aura) usado nas memórias XPG e na placa de vídeo ASUS.
//! Protocolo igual ao do OpenRGB (ENESMBusController): o registrador de 16 bits vai, com os
//! bytes trocados, num "word" pro comando 0x00; o valor sai no 0x81, entra no 0x01, e blocos no 0x03.

pub trait Barramento {
    fn ler_byte_dado(&self, dev: u8, comando: u8) -> Option<u8>;
    fn escrever_byte_dado(&self, dev: u8, comando: u8, valor: u8) -> bool;
    fn escrever_word(&self, dev: u8, comando: u8, valor: u16) -> bool;
    fn escrever_bloco(&self, dev: u8, comando: u8, dados: &[u8]) -> bool;
}

pub const REG_DEVICE_NAME: u16 = 0x1000;
pub const REG_CONFIG_TABLE: u16 = 0x1C00;
const REG_COLORS_EFFECT_V1: u16 = 0x8010;
const REG_DIRECT: u16 = 0x8020;
const REG_MODE: u16 = 0x8021;
const REG_SPEED: u16 = 0x8022;
const REG_APPLY: u16 = 0x80A0;
pub const REG_SLOT_INDEX: u16 = 0x80F8;
pub const REG_I2C_ADDRESS: u16 = 0x80F9;
const REG_COLORS_EFFECT_V2: u16 = 0x8160;
const APLICAR: u8 = 0x01;
const SALVAR: u8 = 0xAA;
const BLOCO_MAX: usize = 30;

fn ponteiro(reg: u16) -> u16 {
    // ((reg << 8) & 0xFF00) | ((reg >> 8) & 0x00FF)
    reg.swap_bytes()
}

pub fn reg_ler(bus: &impl Barramento, dev: u8, reg: u16) -> Option<u8> {
    if !bus.escrever_word(dev, 0x00, ponteiro(reg)) {
        return None;
    }
    bus.ler_byte_dado(dev, 0x81)
}

pub fn reg_escrever(bus: &impl Barramento, dev: u8, reg: u16, valor: u8) -> bool {
    bus.escrever_word(dev, 0x00, ponteiro(reg)) && bus.escrever_byte_dado(dev, 0x01, valor)
}

fn reg_escrever_bloco(bus: &impl Barramento, dev: u8, reg: u16, dados: &[u8]) -> bool {
    if !bus.escrever_word(dev, 0x00, ponteiro(reg)) {
        return false;
    }
    // plano B do OpenRGB quando o bloco falha: byte a byte
    bus.escrever_bloco(dev, 0x03, dados) || dados.iter().all(|b| bus.escrever_byte_dado(dev, 0x01, *b))
}

/// Teste do OpenRGB: os registradores 0xA0..0xAF de um ENE devolvem 0..15.
pub fn parece_ene(bus: &impl Barramento, dev: u8) -> bool {
    (0xA0u8..0xB0).all(|i| bus.ler_byte_dado(dev, i) == Some(i - 0xA0))
}

/// Um chip ENE num endereço de um barramento.
pub struct Ene {
    pub dev: u8,
    pub versao: String,
    pub leds: usize,
    reg_cores: u16,
}

impl Ene {
    pub fn abrir(bus: &impl Barramento, dev: u8) -> Option<Ene> {
        if !parece_ene(bus, dev) {
            return None;
        }
        let nome: Vec<u8> = (0..16).map(|i| reg_ler(bus, dev, REG_DEVICE_NAME + i).unwrap_or(0)).collect();
        let versao = String::from_utf8_lossy(&nome).trim_end_matches('\0').to_string();
        if versao.starts_with("Micron") {
            return None; // o OpenRGB também ignora os Micron
        }
        let config: Vec<u8> = (0..4).map(|i| reg_ler(bus, dev, REG_CONFIG_TABLE + i).unwrap_or(0)).collect();
        // tabela do construtor do ENESMBusController
        let v2 = matches!(
            versao.as_str(),
            "AUDA0-E6K5-0101"
                | "AUMA0-E6K5-0104"
                | "AUMA0-E6K5-0105"
                | "AUMA0-E6K5-0106"
                | "AUMA0-E6K5-0107"
                | "AUMA0-E6K5-1110"
                | "AUMA0-E6K5-1111"
                | "AUMA0-E6K5-1107"
                | "AUMA0-E6K5-0008"
                | "AUMA0-E6K5-1113"
                | "AUMA0-E6K5-1114"
        );
        let conta_no_3 = matches!(
            versao.as_str(),
            "AUMA0-E6K5-0107" | "AUMA0-E6K5-1110" | "AUMA0-E6K5-1111" | "AUMA0-E6K5-1107" | "AUMA0-E6K5-0008" | "AUMA0-E6K5-1113" | "AUMA0-E6K5-1114"
        );
        let leds = config[if conta_no_3 { 3 } else { 2 }] as usize;
        Some(Ene { dev, versao, leds, reg_cores: if v2 { REG_COLORS_EFFECT_V2 } else { REG_COLORS_EFFECT_V1 } })
    }

    /// Mesma sequência do OpenRGB: SetDirect(0) → SetMode → SetAllColorsEffect → (SaveMode).
    /// `velocidade` 0..=100 (100 = mais rápido); o chip usa 4 (lento) .. 0 (rápido).
    pub fn aplicar(&self, bus: &impl Barramento, modo: u8, (r, g, b): (u8, u8, u8), velocidade: u8, gravar: bool) -> Result<(), String> {
        let d = self.dev;
        let n = self.leds.clamp(1, 40);
        let cores: Vec<u8> = (0..n).flat_map(|_| [r, b, g]).collect(); // o ENE usa R, B, G
        let vel = 4 - ((velocidade.min(100) as u16 * 4 + 50) / 100) as u8;
        let mut ok = reg_escrever(bus, d, REG_DIRECT, 0)
            && reg_escrever(bus, d, REG_APPLY, APLICAR)
            && reg_escrever(bus, d, REG_MODE, modo)
            && reg_escrever(bus, d, REG_SPEED, vel)
            && reg_escrever(bus, d, REG_APPLY, APLICAR);
        for (i, pedaco) in cores.chunks(BLOCO_MAX).enumerate() {
            ok = ok && reg_escrever_bloco(bus, d, self.reg_cores + (i * BLOCO_MAX) as u16, pedaco);
        }
        ok = ok && reg_escrever(bus, d, REG_APPLY, APLICAR);
        if !ok {
            return Err(tx!("o chip de LED recusou a escrita", "the LED chip refused the write").into());
        }
        if gravar {
            reg_escrever(bus, d, REG_APPLY, SALVAR);
        }
        Ok(())
    }
}
