//! SMBus do chipset Intel (onde ficam as memórias) via PawnIO + módulo assinado SmbusI801.bin.
//! Mesmo protocolo do OpenRGB (i2c_smbus_pawnio): entrada [endereço, leitura?, comando, tipo, dados...].

use crate::ene::Barramento;
use crate::pawnio::Modulo;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{CreateMutexA, ReleaseMutex, WaitForSingleObject};

const MODULO_SMBUS_I801: &[u8] = include_bytes!("../modulos/SmbusI801.bin");

const LEITURA: u64 = 1;
const ESCRITA: u64 = 0;
const TIPO_BYTE: u64 = 1;
const TIPO_BYTE_DADO: u64 = 2;
const TIPO_WORD_DADO: u64 = 3;
const TIPO_BLOCO: u64 = 5;

pub struct Smbus {
    m: Modulo,
    /// mutex global que todo programa de RGB/sensores usa antes de mexer no SMBus
    trava: HANDLE,
}

unsafe impl Send for Smbus {}

impl Smbus {
    pub fn abrir() -> Result<Self, String> {
        let m = Modulo::abrir(MODULO_SMBUS_I801, "SmbusI801")?;
        let trava = unsafe { CreateMutexA(std::ptr::null(), 0, c"Global\\Access_SMBUS.HTP.Method".as_ptr() as *const u8) };
        Ok(Smbus { m, trava })
    }

    /// `dados` segue o i2c_smbus_data do Linux (byte, word ou bloco com o tamanho no 1º byte).
    fn xfer(&self, endereco: u8, leitura: bool, comando: u8, tipo: u64, dados: &mut [u8; 40]) -> bool {
        let mut entrada = [0u64; 9];
        entrada[0] = endereco as u64;
        entrada[1] = if leitura { LEITURA } else { ESCRITA };
        entrada[2] = comando as u64;
        entrada[3] = tipo;
        for (i, pedaco) in dados.chunks(8).enumerate() {
            entrada[4 + i] = u64::from_le_bytes(pedaco.try_into().unwrap());
        }
        let mut saida = [0u64; 5];

        let travou = !self.trava.is_null() && {
            let r = unsafe { WaitForSingleObject(self.trava, 2000) };
            r == WAIT_OBJECT_0 || r == WAIT_ABANDONED
        };
        let r = self.m.executar(c"ioctl_smbus_xfer", &entrada, &mut saida);
        if travou {
            unsafe { ReleaseMutex(self.trava) };
        }
        if r.is_err() {
            return false;
        }
        if leitura {
            for (i, v) in saida.iter().enumerate() {
                dados[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
            }
        }
        true
    }

    /// Lê um byte sem comando (usado pra ver se há algo num endereço).
    pub fn ler_byte(&self, endereco: u8) -> Option<u8> {
        let mut d = [0u8; 40];
        self.xfer(endereco, true, 0, TIPO_BYTE, &mut d).then_some(d[0])
    }
}

impl Barramento for Smbus {
    fn ler_byte_dado(&self, dev: u8, comando: u8) -> Option<u8> {
        let mut d = [0u8; 40];
        self.xfer(dev, true, comando, TIPO_BYTE_DADO, &mut d).then_some(d[0])
    }
    fn escrever_byte_dado(&self, dev: u8, comando: u8, valor: u8) -> bool {
        let mut d = [0u8; 40];
        d[0] = valor;
        self.xfer(dev, false, comando, TIPO_BYTE_DADO, &mut d)
    }
    fn escrever_word(&self, dev: u8, comando: u8, valor: u16) -> bool {
        let mut d = [0u8; 40];
        d[..2].copy_from_slice(&valor.to_le_bytes());
        self.xfer(dev, false, comando, TIPO_WORD_DADO, &mut d)
    }
    fn escrever_bloco(&self, dev: u8, comando: u8, dados: &[u8]) -> bool {
        let n = dados.len().min(32);
        let mut d = [0u8; 40];
        d[0] = n as u8;
        d[1..1 + n].copy_from_slice(&dados[..n]);
        self.xfer(dev, false, comando, TIPO_BLOCO, &mut d)
    }
}

impl Drop for Smbus {
    fn drop(&mut self) {
        if !self.trava.is_null() {
            unsafe { CloseHandle(self.trava) };
        }
    }
}

/// Endereços onde os chips ENE das memórias podem ficar (mesma lista do OpenRGB).
pub const ENDERECOS_RAM: [u8; 16] = [0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x4F, 0x66, 0x67, 0x39, 0x3A, 0x3B, 0x3C, 0x3D];

/// Depois de ligar o PC todos os pentes ENE respondem em 0x77. Igual ao OpenRGB: para cada
/// pente ainda em 0x77, acha o próximo endereço livre da lista e manda o pente pra lá.
pub fn remapear_memorias(bus: &Smbus) -> usize {
    let mut idx = 0usize;
    let mut movidos = 0;
    for slot in 0..8u8 {
        if bus.ler_byte(0x77).is_none() {
            break; // ninguém mais em 0x77
        }
        // próximo endereço livre
        while idx < ENDERECOS_RAM.len() && bus.ler_byte(ENDERECOS_RAM[idx]).is_some() {
            idx += 1;
        }
        if idx >= ENDERECOS_RAM.len() {
            break;
        }
        crate::ene::reg_escrever(bus, 0x77, crate::ene::REG_SLOT_INDEX, slot);
        crate::ene::reg_escrever(bus, 0x77, crate::ene::REG_I2C_ADDRESS, ENDERECOS_RAM[idx] << 1);
        movidos += 1;
        idx += 1;
    }
    movidos
}
