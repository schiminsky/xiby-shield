//! Saídas de som do Windows: listar e trocar a padrão (a mesma troca do ícone de som da
//! barra de tarefas). Vale pro PC inteiro: jogos, Discord, o Spotify do Xiby...
//!
//! A troca usa a IPolicyConfig, interface interna do Windows (sem documentação oficial, mas
//! estável desde o Vista e usada por várias ferramentas). Tudo roda numa thread própria com
//! COM inicializado.

use std::ffi::c_void;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, ERole, IMMDeviceEnumerator, MMDeviceEnumerator, eCommunications, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::core::{GUID, HRESULT, IUnknown, Interface, PCWSTR, PWSTR};

#[derive(Clone, PartialEq, Debug)]
pub struct Aparelho {
    pub id: String,
    pub nome: String,
    pub padrao: bool,
}

fn com() {
    // pode já estar inicializado nesta thread: o erro "já iniciado" não importa
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn texto(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
    s
}

/// Saídas de som ligadas, marcando a que é a padrão agora.
pub fn listar() -> Vec<Aparelho> {
    com();
    let mut v = Vec::new();
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return v };
        let padrao = en.GetDefaultAudioEndpoint(eRender, eConsole).ok().and_then(|d| d.GetId().ok()).map(texto).unwrap_or_default();
        let Ok(col) = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return v };
        let n = col.GetCount().unwrap_or(0);
        for i in 0..n {
            let Ok(d) = col.Item(i) else { continue };
            let Ok(id) = d.GetId().map(texto) else { continue };
            let nome = d
                .OpenPropertyStore(STGM_READ)
                .ok()
                .and_then(|ps| ps.GetValue(&PKEY_Device_FriendlyName).ok())
                .and_then(|pv| PropVariantToStringAlloc(&pv).ok())
                .map(texto)
                .unwrap_or_default();
            v.push(Aparelho { padrao: id == padrao, id, nome });
        }
    }
    v
}

const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

/// Torna `id` a saída padrão do Windows (pra tudo: mídia, jogos e chamadas).
pub fn definir_padrao(id: &str) -> bool {
    com();
    unsafe {
        let Ok(unk) = CoCreateInstance::<_, IUnknown>(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL) else { return false };
        let mut p: *mut c_void = std::ptr::null_mut();
        if unk.query(&IID_POLICY_CONFIG, &mut p).is_err() || p.is_null() {
            return false;
        }
        // IPolicyConfig: depois dos 3 do IUnknown vêm 10 métodos; SetDefaultEndpoint é o 14º (índice 13)
        let vt = *(p as *const *const usize);
        let definir: extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT = std::mem::transmute(*vt.add(13));
        let soltar: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vt.add(2));
        let w: Vec<u16> = id.encode_utf16().chain([0]).collect();
        let mut ok = true;
        for papel in [eConsole, eMultimedia, eCommunications] {
            ok &= definir(p, PCWSTR(w.as_ptr()), papel).is_ok();
        }
        soltar(p);
        ok
    }
}

/// Tipo pro ícone: 0 monitor/caixa, 1 fone, 2 streaming (Steam/Moonlight).
pub fn tipo(nome: &str) -> i32 {
    let n = nome.to_lowercase();
    if n.contains("steam") || n.contains("moonlight") || n.contains("stream") {
        2
    } else if n.contains("fone") || n.contains("headset") || n.contains("headphone") {
        1
    } else {
        0
    }
}
