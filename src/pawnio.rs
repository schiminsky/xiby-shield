//! Driver PawnIO: carrega módulos assinados (.bin) e executa as funções deles.
//! Usado pela CPU (IntelMSR.bin: temperatura e consumo) e pelo SMBus das memórias (SmbusI801.bin).
//! Precisa rodar como administrador.

use std::ffi::{CStr, c_void};
use std::sync::OnceLock;
use std::time::Instant;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadAffinityMask};

type Handle = *mut c_void;
type FnOpen = unsafe extern "system" fn(*mut Handle) -> i32;
type FnLoad = unsafe extern "system" fn(Handle, *const u8, usize) -> i32;
type FnExec = unsafe extern "system" fn(Handle, *const u8, *const u64, usize, *mut u64, usize, *mut usize) -> i32;
type FnClose = unsafe extern "system" fn(Handle) -> i32;

struct Lib {
    open: FnOpen,
    load: FnLoad,
    exec: FnExec,
    close: FnClose,
}

fn lib() -> Result<&'static Lib, String> {
    static LIB: OnceLock<Result<Lib, String>> = OnceLock::new();
    LIB.get_or_init(|| unsafe {
        let caminho: Vec<u16> = r"C:\Program Files\PawnIO\PawnIOLib.dll".encode_utf16().chain([0]).collect();
        let dll = LoadLibraryW(caminho.as_ptr());
        if dll.is_null() {
            return Err("PawnIO não está instalado (PawnIOLib.dll não encontrada).".into());
        }
        let f = |nome: &[u8]| GetProcAddress(dll, nome.as_ptr());
        match (f(b"pawnio_open\0"), f(b"pawnio_load\0"), f(b"pawnio_execute\0"), f(b"pawnio_close\0")) {
            (Some(o), Some(l), Some(e), Some(c)) => Ok(Lib {
                open: std::mem::transmute::<_, FnOpen>(o),
                load: std::mem::transmute::<_, FnLoad>(l),
                exec: std::mem::transmute::<_, FnExec>(e),
                close: std::mem::transmute::<_, FnClose>(c),
            }),
            _ => Err("PawnIOLib.dll sem as funções esperadas.".into()),
        }
    })
    .as_ref()
    .map_err(|e| e.clone())
}

/// Um módulo carregado no driver (cada módulo tem o seu próprio handle).
pub struct Modulo {
    h: Handle,
}

// O handle é usado por uma thread de cada vez (quem tem o módulo).
unsafe impl Send for Modulo {}

impl Modulo {
    pub fn abrir(blob: &[u8], nome: &str) -> Result<Self, String> {
        let l = lib()?;
        unsafe {
            let mut h: Handle = std::ptr::null_mut();
            let hr = (l.open)(&mut h);
            if hr < 0 {
                return Err(tx!("Não abriu o PawnIO (0x{hr:08X}). O Xiby Shield está rodando como administrador?", "Couldn't open PawnIO (0x{hr:08X}). Is Xiby Shield running as administrator?"));
            }
            let hr = (l.load)(h, blob.as_ptr(), blob.len());
            if hr < 0 {
                (l.close)(h);
                return Err(tx!("O PawnIO recusou o módulo {nome} (0x{hr:08X}).", "PawnIO refused the {nome} module (0x{hr:08X})."));
            }
            Ok(Modulo { h })
        }
    }

    /// Executa uma função do módulo. Devolve quantos valores vieram na saída.
    pub fn executar(&self, funcao: &CStr, entrada: &[u64], saida: &mut [u64]) -> Result<usize, i32> {
        let l = lib().map_err(|_| -1)?;
        let mut lidos = 0usize;
        let hr = unsafe {
            (l.exec)(
                self.h,
                funcao.as_ptr() as *const u8,
                entrada.as_ptr(),
                entrada.len(),
                saida.as_mut_ptr(),
                saida.len(),
                &mut lidos,
            )
        };
        if hr < 0 { Err(hr) } else { Ok(lidos) }
    }
}

impl Drop for Modulo {
    fn drop(&mut self) {
        if let Ok(l) = lib() {
            unsafe {
                (l.close)(self.h);
            }
        }
    }
}

// ---------------------------------------------------------------- CPU Intel

const MODULO_INTEL_MSR: &[u8] = include_bytes!("../modulos/IntelMSR.bin");

const MSR_THERM_STATUS: u64 = 0x19C;
const MSR_TEMPERATURE_TARGET: u64 = 0x1A2;
const MSR_PACKAGE_THERM_STATUS: u64 = 0x1B1;
const MSR_RAPL_POWER_UNIT: u64 = 0x606;
const MSR_PKG_ENERGY_STATUS: u64 = 0x611;

pub struct LeituraCpu {
    pub pacote: i32,
    pub nucleo_max: i32,
    pub watts: Option<f32>,
    /// Temperatura de cada processador lógico (na ordem do Windows); 0 = não leu
    pub nucleos: Vec<i32>,
}

pub struct CpuIntel {
    m: Modulo,
    tjmax: i32,
    unidade_energia: f64,
    ultima_energia: Option<(u32, Instant)>,
    nucleos: usize,
}

impl CpuIntel {
    pub fn abrir() -> Result<Self, String> {
        let m = Modulo::abrir(MODULO_INTEL_MSR, "IntelMSR")?;
        let mut cpu = CpuIntel {
            m,
            tjmax: 100,
            unidade_energia: 0.0,
            ultima_energia: None,
            nucleos: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(64),
        };
        if let Some(v) = cpu.ler_msr(MSR_TEMPERATURE_TARGET) {
            let t = ((v >> 16) & 0xFF) as i32;
            if t > 0 {
                cpu.tjmax = t;
            }
        }
        if let Some(v) = cpu.ler_msr(MSR_RAPL_POWER_UNIT) {
            let esu = (v >> 8) & 0x1F;
            cpu.unidade_energia = 1.0 / (1u64 << esu) as f64;
        }
        Ok(cpu)
    }

    fn ler_msr(&self, msr: u64) -> Option<u64> {
        let mut saida = [0u64; 1];
        self.m.executar(c"ioctl_read_msr", &[msr], &mut saida).ok().map(|_| saida[0])
    }

    pub fn tjmax(&self) -> i32 {
        self.tjmax
    }

    pub fn ler(&mut self) -> LeituraCpu {
        let pacote = self
            .ler_msr(MSR_PACKAGE_THERM_STATUS)
            .map(|v| self.tjmax - ((v >> 16) & 0x7F) as i32)
            .unwrap_or(0);

        // Temperatura por núcleo: o MSR é por núcleo, então troca a afinidade da thread.
        let mut nucleo_max = 0;
        let mut nucleos = vec![0; self.nucleos];
        unsafe {
            let th = GetCurrentThread();
            for i in 0..self.nucleos {
                if SetThreadAffinityMask(th, 1usize << i) == 0 {
                    continue;
                }
                if let Some(v) = self.ler_msr(MSR_THERM_STATUS) {
                    if v & (1 << 31) != 0 {
                        let t = self.tjmax - ((v >> 16) & 0x7F) as i32;
                        nucleos[i] = t;
                        nucleo_max = nucleo_max.max(t);
                    }
                }
            }
            SetThreadAffinityMask(th, usize::MAX >> (usize::BITS as usize - self.nucleos));
        }

        // Consumo do pacote via RAPL
        let mut watts = None;
        if self.unidade_energia > 0.0 {
            if let Some(v) = self.ler_msr(MSR_PKG_ENERGY_STATUS) {
                let agora = Instant::now();
                let e = v as u32;
                if let Some((anterior, t0)) = self.ultima_energia {
                    let dt = agora.duration_since(t0).as_secs_f64();
                    if dt > 0.05 {
                        let delta = e.wrapping_sub(anterior) as f64 * self.unidade_energia;
                        watts = Some((delta / dt) as f32);
                    }
                }
                self.ultima_energia = Some((e, agora));
            }
        }

        LeituraCpu { pacote, nucleo_max, watts, nucleos }
    }
}
