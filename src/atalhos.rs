//! Macros por atalho global, bloqueio da tecla Windows (modo jogo) e print com o app em foco.
//! O Xiby Shield roda como administrador; com ele em primeiro plano o Windows não entrega
//! PrintScreen/Win+Shift+S à ferramenta de captura, então o gancho de teclado abre ela daqui.
//! Uma thread com fila de mensagens do Windows: RegisterHotKey + gancho de teclado de baixo nível.
//!
//! Texto da macro: digitado como está, com comandos entre chaves:
//!   {enter} {tab} {esc} {apagar} {del} {espaco} {cima} {baixo} {esquerda} {direita}
//!   {home} {end} {f1}..{f12} {ctrl+c} {ctrl+shift+esc} {win+d} {alt+tab} {espera 300}

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOD_ALT,
    MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, SendInput, UnregisterHotKey, VK_CONTROL, VK_LWIN,
    VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HC_ACTION, HHOOK,
    KBDLLHOOKSTRUCT, MSG, PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WM_APP, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Macro {
    pub atalho: String,
    pub texto: String,
}

const MSG_RECARREGAR: u32 = WM_APP + 1;
const MSG_MODO_JOGO: u32 = WM_APP + 2;

static THREAD: AtomicU32 = AtomicU32::new(0);
static MODO_JOGO: AtomicBool = AtomicBool::new(false);
/// janela do Xiby Shield aberta (aí o gancho vigia as teclas de print)
static JANELA: AtomicBool = AtomicBool::new(false);
static MACROS: OnceLock<Mutex<Vec<Macro>>> = OnceLock::new();

fn macros() -> &'static Mutex<Vec<Macro>> {
    MACROS.get_or_init(|| Mutex::new(vec![]))
}

fn arquivo() -> std::path::PathBuf {
    crate::config::pasta_dados().join("macros.json")
}

pub fn carregar() -> Vec<Macro> {
    std::fs::read_to_string(arquivo()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Troca a lista de macros, salva em disco e registra os atalhos de novo.
pub fn definir(lista: Vec<Macro>) {
    if let Ok(s) = serde_json::to_string_pretty(&lista) {
        let _ = std::fs::write(arquivo(), s);
    }
    *macros().lock().unwrap() = lista;
    let t = THREAD.load(Ordering::Relaxed);
    if t != 0 {
        unsafe { PostThreadMessageW(t, MSG_RECARREGAR, 0, 0) };
    }
}

pub fn definir_janela_aberta(aberta: bool) {
    if JANELA.swap(aberta, Ordering::Relaxed) != aberta {
        let t = THREAD.load(Ordering::Relaxed);
        if t != 0 {
            unsafe { PostThreadMessageW(t, MSG_MODO_JOGO, 0, 0) };
        }
    }
}

const TAREFA_RECORTE: &str = "Xiby Shield Recorte";

/// Abre a captura de tela do Windows (a mesma do Win+Shift+S). Vindo do Xiby, que é
/// administrador, o Windows ignora o pedido; por isso quem abre é uma tarefa agendada que
/// roda como usuário comum. Roda numa thread: isto é chamado de dentro do gancho do teclado,
/// que não pode demorar.
pub fn abrir_recorte() {
    std::thread::spawn(|| {
        if crate::sem_admin::garantir(TAREFA_RECORTE, r"C:\Windows\explorer.exe", "ms-screenclip:") {
            crate::sem_admin::rodar(TAREFA_RECORTE);
        }
    });
}

fn janela_em_foco_e_nossa() -> bool {
    unsafe {
        let h = GetForegroundWindow();
        if h.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        pid == std::process::id()
    }
}

fn apertada(vk: u16) -> bool {
    (unsafe { GetAsyncKeyState(vk as i32) } as u16) & 0x8000 != 0
}

pub fn definir_modo_jogo(ligado: bool) {
    MODO_JOGO.store(ligado, Ordering::Relaxed);
    let t = THREAD.load(Ordering::Relaxed);
    if t != 0 {
        unsafe { PostThreadMessageW(t, MSG_MODO_JOGO, 0, 0) };
    }
}

/// "Ctrl+Alt+1" → (modificadores, tecla virtual)
pub fn interpretar_atalho(s: &str) -> Option<(u32, u32)> {
    let mut mods = 0;
    let mut vk = None;
    for parte in s.split('+').map(|p| p.trim().to_lowercase()) {
        match parte.as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "win" => mods |= MOD_WIN,
            t => vk = Some(tecla_virtual(t)?),
        }
    }
    Some((mods, vk?))
}

fn tecla_virtual(t: &str) -> Option<u32> {
    let c: Vec<char> = t.chars().collect();
    if c.len() == 1 && c[0].is_ascii_alphanumeric() {
        return Some(c[0].to_ascii_uppercase() as u32);
    }
    if let Some(n) = t.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x70 + n - 1);
        }
    }
    Some(match t {
        "enter" => 0x0D,
        "tab" => 0x09,
        "esc" => 0x1B,
        "apagar" | "backspace" => 0x08,
        "del" | "delete" => 0x2E,
        "espaco" | "espaço" | "space" => 0x20,
        "cima" | "up" => 0x26,
        "baixo" | "down" => 0x28,
        "esquerda" | "left" => 0x25,
        "direita" | "right" => 0x27,
        "home" => 0x24,
        "end" => 0x23,
        "pgup" => 0x21,
        "pgdn" => 0x22,
        "ins" | "insert" => 0x2D,
        _ => return None,
    })
}

pub fn iniciar() {
    *macros().lock().unwrap() = carregar();
    // deixa a tarefa do recorte pronta, pra o primeiro print não demorar
    std::thread::spawn(|| crate::sem_admin::garantir(TAREFA_RECORTE, r"C:\Windows\explorer.exe", "ms-screenclip:"));
    std::thread::Builder::new()
        .name("atalhos".into())
        .stack_size(256 * 1024)
        .spawn(laco)
        .expect("thread atalhos");
}

fn registrar() {
    // ids 1..=n; desregistra uma faixa folgada antes
    for id in 1..=64 {
        unsafe { UnregisterHotKey(std::ptr::null_mut(), id) };
    }
    for (i, m) in macros().lock().unwrap().iter().enumerate().take(64) {
        if let Some((mods, vk)) = interpretar_atalho(&m.atalho) {
            unsafe { RegisterHotKey(std::ptr::null_mut(), i as i32 + 1, mods | MOD_NOREPEAT, vk) };
        }
    }
}

const VK_SNAPSHOT: u32 = 0x2C;
const VK_S: u32 = 0x53;

unsafe extern "system" fn gancho(codigo: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if codigo == HC_ACTION as i32 {
        let k = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
        let msg = w as u32;
        let desce = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let sobe = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        let win = k.vkCode == VK_LWIN as u32 || k.vkCode == VK_RWIN as u32;

        if JANELA.load(Ordering::Relaxed) && (desce || sobe) && janela_em_foco_e_nossa() {
            // PrintScreen: abre o recorte quando a tecla sobe (o Windows só manda o "sobe" às vezes)
            if k.vkCode == VK_SNAPSHOT {
                if sobe {
                    abrir_recorte();
                }
                return 1;
            }
            // Win+Shift+S
            if k.vkCode == VK_S && (apertada(VK_LWIN) || apertada(VK_RWIN)) && apertada(VK_SHIFT) {
                if desce {
                    // tecla neutra: senão, ao soltar o Win, o Windows abriria o menu Iniciar
                    enviar(&[tecla(0xE8, false), tecla(0xE8, true)]);
                    abrir_recorte();
                }
                return 1;
            }
        }
        if win && MODO_JOGO.load(Ordering::Relaxed) {
            return 1; // engole a tecla Windows
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), codigo, w, l) }
}

fn laco() {
    unsafe {
        THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
        registrar();
        let mut hook: HHOOK = std::ptr::null_mut();
        let mut msg: MSG = std::mem::zeroed();
        // garante que a fila exista antes de alguém postar
        loop {
            // gancho só existe com o modo jogo ligado ou a janela aberta
            // (com o app escondido nenhuma tecla passa por ele)
            let quer = MODO_JOGO.load(Ordering::Relaxed) || JANELA.load(Ordering::Relaxed);
            if quer && hook.is_null() {
                hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(gancho), std::ptr::null_mut(), 0);
            } else if !quer && !hook.is_null() {
                UnhookWindowsHookEx(hook);
                hook = std::ptr::null_mut();
            }
            if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                break;
            }
            match msg.message {
                WM_HOTKEY => {
                    let i = msg.wParam as usize;
                    if let Some(m) = macros().lock().unwrap().get(i.wrapping_sub(1)).cloned() {
                        std::thread::spawn(move || executar(&m.texto));
                    }
                }
                MSG_RECARREGAR => registrar(),
                MSG_MODO_JOGO => {}
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

fn tecla(vk: u16, solta: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if solta { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn unicode(c: u16, solta: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0,
                wScan: c,
                dwFlags: KEYEVENTF_UNICODE | if solta { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn enviar(v: &[INPUT]) {
    if !v.is_empty() {
        unsafe { SendInput(v.len() as u32, v.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    }
}

/// Executa o texto da macro. Espera soltar as teclas do atalho, senão o Ctrl/Alt
/// ainda apertado se misturaria com o que vai ser digitado.
pub fn executar(texto: &str) {
    for _ in 0..100 {
        let apertada = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
            .iter()
            .any(|&k| unsafe { GetAsyncKeyState(k as i32) } as u16 & 0x8000 != 0);
        if !apertada {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut resto = texto;
    while !resto.is_empty() {
        if let Some(ini) = resto.find('{') {
            digitar(&resto[..ini]);
            let Some(fim) = resto[ini..].find('}') else {
                digitar(&resto[ini..]);
                break;
            };
            comando(&resto[ini + 1..ini + fim]);
            resto = &resto[ini + fim + 1..];
        } else {
            digitar(resto);
            break;
        }
    }
}

fn digitar(s: &str) {
    let mut v = vec![];
    for c in s.encode_utf16() {
        if c == '\n' as u16 {
            v.push(tecla(0x0D, false));
            v.push(tecla(0x0D, true));
        } else if c != '\r' as u16 {
            v.push(unicode(c, false));
            v.push(unicode(c, true));
        }
    }
    enviar(&v);
}

fn comando(c: &str) {
    let c = c.trim().to_lowercase();
    if let Some(ms) = c.strip_prefix("espera").map(str::trim).and_then(|n| n.parse::<u64>().ok()) {
        std::thread::sleep(Duration::from_millis(ms.min(10_000)));
        return;
    }
    let mut mods = vec![];
    let mut principal = None;
    for parte in c.split('+').map(str::trim) {
        match parte {
            "ctrl" => mods.push(VK_CONTROL),
            "alt" => mods.push(VK_MENU),
            "shift" => mods.push(VK_SHIFT),
            "win" => mods.push(VK_LWIN),
            t => principal = tecla_virtual(t).map(|v| v as u16),
        }
    }
    let Some(p) = principal else { return };
    let mut v: Vec<INPUT> = mods.iter().map(|&m| tecla(m, false)).collect();
    v.push(tecla(p, false));
    v.push(tecla(p, true));
    v.extend(mods.iter().rev().map(|&m| tecla(m, true)));
    enviar(&v);
}
