//! Ajustes de hardware do teclado e do mouse numa thread própria.

use crate::razer::{PID_MOUSE, PID_TECLADO, Razer};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

pub enum Comando {
    Ler,
    Dpi(u16),
    Polling(u16),
    ModoJogo(bool),
}

pub struct Estado {
    pub mouse_ok: bool,
    pub teclado_ok: bool,
    pub dpi: u16,
    pub polling: u16,
    pub modo_jogo: bool,
    pub texto: String,
}

pub fn iniciar(avisar: impl Fn(Estado) + Send + 'static) -> Sender<Comando> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("hardware".into())
        .stack_size(256 * 1024)
        .spawn(move || laco(rx, avisar))
        .expect("thread hardware");
    let _ = tx.send(Comando::Ler);
    tx
}

fn laco(rx: Receiver<Comando>, avisar: impl Fn(Estado)) {
    let mut mouse: Option<Razer> = None;
    let mut teclado: Option<Razer> = None;
    let mut modo_jogo = false;

    loop {
        let cmd = match rx.recv_timeout(Duration::from_secs(60)) {
            Ok(c) => c,
            // sem dispositivo: tenta de novo de tempos em tempos (cabo trocado de porta etc.)
            Err(RecvTimeoutError::Timeout) if mouse.is_none() || teclado.is_none() => Comando::Ler,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        };
        if mouse.is_none() || teclado.is_none() {
            if let Ok(api) = hidapi::HidApi::new() {
                if mouse.is_none() {
                    mouse = Razer::abrir(&api, PID_MOUSE, 0).ok();
                }
                if teclado.is_none() {
                    teclado = Razer::abrir(&api, PID_TECLADO, 2).ok();
                }
            }
        }

        let mut texto = String::new();
        let (r_mouse, r_teclado) = match cmd {
            Comando::Ler => (None, None),
            Comando::Dpi(d) => (mouse.as_ref().map(|m| m.definir_dpi(d)), None),
            Comando::Polling(hz) => (mouse.as_ref().map(|m| m.definir_polling(hz)), None),
            Comando::ModoJogo(ligado) => {
                modo_jogo = ligado;
                (None, teclado.as_ref().map(|t| t.definir_modo_jogo(ligado)))
            }
        };
        if let Some(Err(e)) = r_mouse {
            texto = format!("mouse: {e}");
            mouse = None; // reabre na próxima
        }
        if let Some(Err(e)) = r_teclado {
            texto = tx!("teclado: {e}", "keyboard: {e}");
            teclado = None;
        }

        // sempre devolve o que o hardware diz de verdade
        let (dpi, polling) = mouse
            .as_ref()
            .map(|m| (m.ler_dpi().map(|d| d.0).unwrap_or(0), m.ler_polling().unwrap_or(0)))
            .unwrap_or((0, 0));
        if let Some(t) = &teclado {
            if let Ok(v) = t.ler_modo_jogo() {
                modo_jogo = v;
            }
        }
        // o bloqueio da tecla Windows segue o LED do teclado (que fica gravado nele)
        crate::atalhos::definir_modo_jogo(modo_jogo);
        avisar(Estado { mouse_ok: mouse.is_some(), teclado_ok: teclado.is_some(), dpi, polling, modo_jogo, texto });
    }
}
