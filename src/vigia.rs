//! Contramedidas pro Xiby não ficar travado nem sumir sem deixar pista.
//!
//! - A interface bate a cada segundo (`bater`, num timer do Slint). Uma thread vigia: se a
//!   interface ficar 20 s sem bater, grava no log onde ela estava e reabre o app.
//! - Cada atualização que as threads mandam pra interface (`em_ui`) marca de onde veio
//!   (arquivo:linha). Se travar ali, o log diz exatamente qual foi.
//! - Uma pane em qualquer thread vai pro log antes de o processo fechar, e o app reabre.
//! - Reabrir tem trava: se já reabriu sozinho nos últimos 3 minutos, não reabre de novo
//!   (um defeito que trava logo ao abrir não vira um loop).
//!
//! Pausas do PC (suspensão) não contam como travamento: a vigia conta segundos que ela
//! mesma viu passar, não horário de relógio.

use std::panic::Location;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

/// Segundos sem bater até reabrir.
const LIMITE: u32 = 20;
/// Não reabre sozinho de novo dentro deste tempo.
const ENTRE_REINICIOS: Duration = Duration::from_secs(180);

static BATIDAS: AtomicU64 = AtomicU64::new(0);
static ETAPA: AtomicPtr<Location<'static>> = AtomicPtr::new(null_mut());

/// Chamado pela interface a cada segundo.
pub fn bater() {
    BATIDAS.fetch_add(1, Ordering::Relaxed);
}

/// Marca que a interface está rodando o código de `onde` (até o fim do escopo).
pub struct Etapa;

pub fn entrar(onde: &'static Location<'static>) -> Etapa {
    ETAPA.store(onde as *const Location<'static> as *mut Location<'static>, Ordering::Relaxed);
    Etapa
}

impl Drop for Etapa {
    fn drop(&mut self) {
        ETAPA.store(null_mut(), Ordering::Relaxed);
    }
}

fn etapa() -> String {
    let p = ETAPA.load(Ordering::Relaxed);
    if p.is_null() {
        "fora das atualizações vindas das threads (clique, timer ou desenho da tela)".into()
    } else {
        let l = unsafe { &*p };
        format!("atualização de {}:{}", l.file(), l.line())
    }
}

/// Liga a vigia e o registro de panes. `mostrada` diz se a janela estava aberta (pra
/// reabrir do mesmo jeito: com a janela ou só na bandeja).
pub fn iniciar(mostrada: fn() -> bool) {
    let padrao = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        crate::spotify::log(&format!("pane: {info}"));
        padrao(info);
        reabrir("pane", mostrada());
    }));
    let _ = std::thread::Builder::new().name("vigia".into()).stack_size(64 * 1024).spawn(move || {
        let mut ultima = BATIDAS.load(Ordering::Relaxed);
        let mut parada = 0u32;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let agora = BATIDAS.load(Ordering::Relaxed);
            // só começa a contar depois da primeira batida (a abertura pode demorar)
            if agora == 0 {
                continue;
            }
            if agora != ultima {
                if parada >= 5 {
                    crate::spotify::log(&format!("vigia: a interface voltou depois de {parada} s"));
                }
                ultima = agora;
                parada = 0;
                continue;
            }
            parada += 1;
            if parada == 5 {
                crate::spotify::log(&format!("vigia: interface sem responder há 5 s · {}", etapa()));
            }
            if parada == LIMITE {
                crate::spotify::log(&format!("vigia: interface travada há {LIMITE} s · {}", etapa()));
                reabrir("travou", mostrada());
            }
        }
    });
}

/// Sobe uma cópia nova (que espera esta fechar) e encerra esta na hora. Não reabre se já
/// reabriu há pouco.
fn reabrir(motivo: &str, com_janela: bool) {
    let marca = crate::config::pasta_dados().join("reinicio.txt");
    let recente = std::fs::metadata(&marca)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|d| d < ENTRE_REINICIOS);
    if recente {
        crate::spotify::log(&format!("vigia: {motivo}, mas já reabriu há menos de 3 min; não reabre de novo"));
        return;
    }
    let _ = std::fs::write(&marca, motivo);
    let Ok(exe) = std::env::current_exe() else { return };
    let mut c = std::process::Command::new(exe);
    c.args(["--depois-de", &std::process::id().to_string()]);
    if !com_janela {
        c.arg("--bandeja");
    }
    if c.spawn().is_ok() {
        crate::spotify::log(&format!("vigia: {motivo}; reabrindo"));
        // a interface está presa: sair do jeito normal esperaria por ela
        unsafe {
            use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
            TerminateProcess(GetCurrentProcess(), 1);
        }
    }
}
