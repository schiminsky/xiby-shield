//! Ícone na bandeja do Windows, estado de visibilidade e economia de memória quando escondido.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// true quando a janela está aberta e não minimizada: as threads leem isso pra decidir se trabalham.
pub static VISIVEL: AtomicBool = AtomicBool::new(true);

pub fn visivel() -> bool {
    VISIVEL.load(Ordering::Relaxed)
}

thread_local! {
    static ICONE: RefCell<Option<TrayIcon>> = const { RefCell::new(None) };
}

/// Ícone 32x32 RGBA (recursos/gerar.py desenha o escudo).
const ICONE_32: &[u8] = include_bytes!("../recursos/icone32.rgba");

pub enum Acao {
    Alternar,
    Abrir,
    Print,
    RestaurarLayout,
    Sair,
}

/// Cria o ícone. `agir` é chamado no laço de eventos do Slint.
pub fn criar(agir: impl Fn(Acao) + Send + Sync + Clone + 'static) {
    let abrir = MenuItem::new(tx!("Abrir Xiby Shield", "Open Xiby Shield"), true, None);
    let print = MenuItem::new(tx!("Tirar print", "Take screenshot"), true, None);
    let restaurar = MenuItem::new(tx!("Restaurar layout", "Reset layout"), true, None);
    let sair = MenuItem::new(tx!("Sair", "Quit"), true, None);
    let menu = Menu::new();
    let _ = menu.append_items(&[&abrir, &print, &restaurar, &PredefinedMenuItem::separator(), &sair]);
    let (id_abrir, id_print, id_restaurar, id_sair) =
        (abrir.id().clone(), print.id().clone(), restaurar.id().clone(), sair.id().clone());

    let a = agir.clone();
    TrayIconEvent::set_event_handler(Some(move |ev| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
            let a = a.clone();
            let _ = slint::invoke_from_event_loop(move || a(Acao::Alternar));
        }
    }));
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |ev: MenuEvent| {
        let acao = if ev.id == id_abrir {
            Acao::Abrir
        } else if ev.id == id_print {
            Acao::Print
        } else if ev.id == id_restaurar {
            Acao::RestaurarLayout
        } else if ev.id == id_sair {
            Acao::Sair
        } else {
            return;
        };
        let a = agir.clone();
        let _ = slint::invoke_from_event_loop(move || a(acao));
    })));

    let icone = Icon::from_rgba(ICONE_32.to_vec(), 32, 32).expect("ícone");
    let tray = TrayIconBuilder::new()
        .with_icon(icone)
        .with_tooltip("Xiby Shield")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .expect("bandeja");
    ICONE.with(|i| *i.borrow_mut() = Some(tray));
}

/// Precisa ser chamado na thread da UI.
pub fn dica(texto: &str) {
    ICONE.with(|i| {
        if let Some(t) = i.borrow_mut().as_mut() {
            let _ = t.set_tooltip(Some(texto));
        }
    });
}

/// Devolve ao Windows as páginas de memória que o processo não está usando.
pub fn enxugar_memoria() {
    use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        K32EmptyWorkingSet(GetCurrentProcess());
    }
}
