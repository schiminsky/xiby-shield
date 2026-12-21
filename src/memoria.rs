//! Memória por processo e instância única.

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, SetEvent, WaitForSingleObject,
};

/// "Conjunto de trabalho privado" em bytes: é o que o Gerenciador de Tarefas mostra na coluna Memória.
pub fn privada_em_uso(pid: u32) -> Option<u64> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut c: PROCESS_MEMORY_COUNTERS_EX2 = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let ok = K32GetProcessMemoryInfo(h, &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb);
        CloseHandle(h);
        (ok != 0).then_some(c.PrivateWorkingSetSize as u64)
    }
}

/// Todos os processos: (pid, nome em minúsculas, ex. "steam.exe").
pub fn processos() -> Vec<(u32, String)> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let mut v = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return v;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let fim = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            v.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..fim]).to_lowercase()));
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    v
}

/// `xiby-shield.exe --sair`: pede pra cópia que está rodando fechar (serve pra atualizar o
/// app sem precisar do aviso de administrador). Devolve true se havia uma cópia rodando.
pub fn pedir_saida() -> bool {
    let nome: Vec<u16> = "Local\\xiby-shield-sair".encode_utf16().chain([0]).collect();
    unsafe {
        let ev = windows_sys::Win32::System::Threading::OpenEventW(0x0002 /* EVENT_MODIFY_STATE */, 0, nome.as_ptr());
        if ev.is_null() {
            return false;
        }
        SetEvent(ev);
        CloseHandle(ev);
        true
    }
}

/// Fica esperando o pedido de `--sair` numa thread e chama `ao_pedir` quando chegar.
pub fn ouvir_saida(ao_pedir: impl Fn() + Send + 'static) {
    let nome: Vec<u16> = "Local\\xiby-shield-sair".encode_utf16().chain([0]).collect();
    unsafe {
        // o processo é elevado e o pedido vem de um não elevado: a DACL nula deixa qualquer um sinalizar
        let mut sd: windows_sys::Win32::Security::SECURITY_DESCRIPTOR = std::mem::zeroed();
        windows_sys::Win32::Security::InitializeSecurityDescriptor(&mut sd as *mut _ as *mut _, 1);
        windows_sys::Win32::Security::SetSecurityDescriptorDacl(&mut sd as *mut _ as *mut _, 1, std::ptr::null(), 0);
        let sa = windows_sys::Win32::Security::SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<windows_sys::Win32::Security::SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: &mut sd as *mut _ as *mut _,
            bInheritHandle: 0,
        };
        let ev = CreateEventW(&sa, 0, 0, nome.as_ptr());
        if ev.is_null() {
            return;
        }
        let ev = ev as usize;
        std::thread::Builder::new()
            .name("sair".into())
            .stack_size(64 * 1024)
            .spawn(move || {
                if WaitForSingleObject(ev as _, INFINITE) == 0 {
                    ao_pedir();
                }
            })
            .ok();
    }
}

/// Conjunto de trabalho (RAM física em uso, inclusive compartilhada) em bytes.
pub fn conjunto_trabalho(pid: u32) -> Option<u64> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let ok = K32GetProcessMemoryInfo(h, &mut c, c.cb);
        CloseHandle(h);
        (ok != 0).then_some(c.WorkingSetSize as u64)
    }
}

/// Garante uma cópia só do painel. Se já houver outra rodando, pede pra ela mostrar a janela
/// e devolve false (quem chamou deve sair). Se for a primeira, `ao_pedir` é chamado (numa
/// thread própria) cada vez que alguém abrir o .exe de novo.
pub fn instancia_unica(ao_pedir: impl Fn() + Send + 'static) -> bool {
    let nome: Vec<u16> = "Local\\xiby-shield-mostrar".encode_utf16().chain([0]).collect();
    unsafe {
        // DACL nula: um script comum (não elevado) também consegue pedir pra mostrar a janela
        let mut sd: windows_sys::Win32::Security::SECURITY_DESCRIPTOR = std::mem::zeroed();
        windows_sys::Win32::Security::InitializeSecurityDescriptor(&mut sd as *mut _ as *mut _, 1);
        windows_sys::Win32::Security::SetSecurityDescriptorDacl(&mut sd as *mut _ as *mut _, 1, std::ptr::null(), 0);
        let sa = windows_sys::Win32::Security::SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<windows_sys::Win32::Security::SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: &mut sd as *mut _ as *mut _,
            bInheritHandle: 0,
        };
        let ev = CreateEventW(&sa, 0, 0, nome.as_ptr());
        if ev.is_null() {
            return true; // sem o evento, segue sem a proteção
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            SetEvent(ev);
            CloseHandle(ev);
            return false;
        }
        let ev = ev as usize;
        std::thread::Builder::new()
            .name("instancia".into())
            .stack_size(64 * 1024)
            .spawn(move || loop {
                if WaitForSingleObject(ev as _, INFINITE) == 0 {
                    ao_pedir();
                } else {
                    break;
                }
            })
            .ok();
        true
    }
}
