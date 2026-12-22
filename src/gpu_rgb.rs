//! Barramento I2C da placa de vídeo NVIDIA via NvAPI (mesmo caminho do i2c_smbus_nvapi do OpenRGB).
//! O chip de LED da ASUS TUF RTX 3050 fica em 0x67 na porta 1. Não precisa de administrador.

use crate::ene::{Barramento, Ene};
use std::ffi::c_void;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

pub const ENDERECO_ENE: u8 = 0x67;

#[repr(C)]
struct I2cInfoV3 {
    version: u32,
    display_mask: u32,
    is_ddc_port: u8,
    i2c_dev_address: u8,
    i2c_reg_address: *mut u8,
    reg_addr_size: u32,
    data: *mut u8,
    size: u32,
    i2c_speed: u32,
    i2c_speed_khz: u32,
    port_id: u8,
    is_port_id_set: u32,
}

type Handle = *mut c_void;
type FnQuery = unsafe extern "C" fn(u32) -> *const c_void;
type FnInit = unsafe extern "C" fn() -> i32;
type FnEnum = unsafe extern "C" fn(*mut [Handle; 64], *mut u32) -> i32;
type FnI2c = unsafe extern "C" fn(Handle, *mut I2cInfoV3, *mut u32) -> i32;

pub struct I2cNvidia {
    gpu: Handle,
    escrever: FnI2c,
    ler: FnI2c,
}

unsafe impl Send for I2cNvidia {}

impl I2cNvidia {
    pub fn abrir() -> Result<Self, String> {
        unsafe {
            let caminho: Vec<u16> = "nvapi64.dll".encode_utf16().chain([0]).collect();
            let dll = LoadLibraryW(caminho.as_ptr());
            if dll.is_null() {
                return Err(tx!("nvapi64.dll não encontrada (driver NVIDIA)", "nvapi64.dll not found (NVIDIA driver)").into());
            }
            let q = GetProcAddress(dll, b"nvapi_QueryInterface\0".as_ptr()).ok_or(tx!("nvapi_QueryInterface ausente", "nvapi_QueryInterface missing"))?;
            let q: FnQuery = std::mem::transmute(q);
            let pega = |id: u32| {
                let p = q(id);
                if p.is_null() { Err(tx!("NvAPI sem a função 0x{id:08X}", "NvAPI is missing function 0x{id:08X}")) } else { Ok(p) }
            };
            let init: FnInit = std::mem::transmute(pega(0x0150E828)?);
            let enumerar: FnEnum = std::mem::transmute(pega(0xE5AC921F)?);
            let escrever: FnI2c = std::mem::transmute(pega(0x283AC65A)?);
            let ler: FnI2c = std::mem::transmute(pega(0x4D7B0709)?);
            if init() != 0 {
                return Err(tx!("NvAPI_Initialize falhou", "NvAPI_Initialize failed").into());
            }
            let mut gpus: [Handle; 64] = [std::ptr::null_mut(); 64];
            let mut n = 0u32;
            if enumerar(&mut gpus, &mut n) != 0 || n == 0 {
                return Err(tx!("nenhuma GPU NVIDIA", "no NVIDIA GPU").into());
            }
            Ok(I2cNvidia { gpu: gpus[0], escrever, ler })
        }
    }

    fn xfer(&self, escrever: bool, dev: u8, comando: u8, dados: &mut [u8]) -> bool {
        let mut reg = comando;
        let mut info = I2cInfoV3 {
            version: std::mem::size_of::<I2cInfoV3>() as u32 | (3 << 16),
            display_mask: 0,
            is_ddc_port: 0,
            i2c_dev_address: dev << 1,
            i2c_reg_address: &mut reg,
            reg_addr_size: 1,
            data: dados.as_mut_ptr(),
            size: dados.len() as u32,
            i2c_speed: 0xFFFF,
            i2c_speed_khz: 0,
            port_id: 1,
            is_port_id_set: 1,
        };
        let mut desconhecido = 0u32;
        let r = unsafe {
            if escrever {
                (self.escrever)(self.gpu, &mut info, &mut desconhecido)
            } else {
                (self.ler)(self.gpu, &mut info, &mut desconhecido)
            }
        };
        r == 0
    }
}

impl Barramento for I2cNvidia {
    fn ler_byte_dado(&self, dev: u8, comando: u8) -> Option<u8> {
        let mut b = [0u8];
        self.xfer(false, dev, comando, &mut b).then_some(b[0])
    }
    fn escrever_byte_dado(&self, dev: u8, comando: u8, valor: u8) -> bool {
        self.xfer(true, dev, comando, &mut [valor])
    }
    fn escrever_word(&self, dev: u8, comando: u8, valor: u16) -> bool {
        let mut w = valor.to_le_bytes();
        self.xfer(true, dev, comando, &mut w)
    }
    fn escrever_bloco(&self, dev: u8, comando: u8, dados: &[u8]) -> bool {
        // bloco SMBus: o primeiro byte é o tamanho
        let mut buf = Vec::with_capacity(dados.len() + 1);
        buf.push(dados.len() as u8);
        buf.extend_from_slice(dados);
        self.xfer(true, dev, comando, &mut buf)
    }
}

/// Placa de vídeo pronta pra receber cores.
pub struct GpuEne {
    pub bus: I2cNvidia,
    pub chip: Ene,
}

impl GpuEne {
    pub fn abrir() -> Result<Self, String> {
        let bus = I2cNvidia::abrir()?;
        let chip = Ene::abrir(&bus, ENDERECO_ENE).ok_or(tx!("o chip de LED não respondeu em 0x67", "the LED chip didn't answer at 0x67"))?;
        Ok(GpuEne { bus, chip })
    }

    pub fn aplicar(&self, modo: u8, cor: (u8, u8, u8), velocidade: u8, gravar: bool) -> Result<(), String> {
        self.chip.aplicar(&self.bus, modo, cor, velocidade, gravar)
    }
}
