//! Modo jogo: quando um jogo da Steam abre, fecha os apps escolhidos;
//! quando o jogo fecha, reabre esses apps como o usuário normal (pelo explorer).

use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::git::SEM_JANELA;

pub struct Estado {
    pub nome: String,
    pub minutos: u64,
    /// nomes amigáveis dos apps que o modo jogo fechou
    pub fechados: Vec<String>,
}

fn caminho_do_exe(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut tam = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut tam) != 0;
        CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..tam as usize]))
    }
}

fn nome_do_jogo(appid: u32) -> String {
    crate::steam::listar().into_iter().find(|j| j.appid == appid).map(|j| j.nome).unwrap_or_else(|| tx!("Jogo", "Game"))
}

/// Fecha (pedindo com educação, sem /F) cada exe da lista e guarda onde ele estava pra reabrir.
fn fechar(exes: &[String]) -> Vec<(String, String)> {
    let procs = crate::memoria::processos();
    let mut fechados = vec![];
    for exe in exes {
        let exe = exe.to_lowercase();
        let Some((pid, _)) = procs.iter().find(|(_, n)| *n == exe) else { continue };
        let Some(caminho) = caminho_do_exe(*pid) else { continue };
        let _ = Command::new("taskkill").args(["/IM", &exe]).creation_flags(SEM_JANELA).status();
        crate::spotify::log(&format!("modo jogo: fechou {exe}"));
        fechados.push((exe, caminho));
    }
    fechados
}

/// O Xiby roda como administrador; abrir pelo explorer faz o app subir como o usuário normal.
fn reabrir(fechados: &[(String, String)]) {
    for (exe, caminho) in fechados {
        let _ = Command::new("explorer.exe").arg(caminho).creation_flags(SEM_JANELA).spawn();
        crate::spotify::log(&format!("modo jogo: reabriu {exe}"));
    }
}

/// Os apps que o modo jogo fechou ficam também em jogo-fechados.json: se o Xiby reiniciar no
/// meio do jogo (travou, atualizou, foi fechado), a cópia nova ainda sabe o que reabrir.
fn arquivo_fechados() -> std::path::PathBuf {
    crate::config::pasta_dados().join("jogo-fechados.json")
}

fn carregar_fechados() -> Vec<(String, String)> {
    std::fs::read_to_string(arquivo_fechados()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn salvar_fechados(v: &[(String, String)]) {
    if v.is_empty() {
        let _ = std::fs::write(arquivo_fechados(), "[]");
    } else if let Ok(s) = serde_json::to_string(v) {
        let _ = std::fs::write(arquivo_fechados(), s);
    }
}

pub fn iniciar(fechar_lista: Arc<Mutex<Vec<String>>>, ao_mudar: impl Fn(Estado) + Send + 'static) {
    std::thread::Builder::new()
        .name("jogo".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut ativo = false;
            let mut nome = String::new();
            let mut inicio = Instant::now();
            let mut sem_jogo: Option<Instant> = None;
            let mut fechados: Vec<(String, String)> = vec![];
            // de uma execução anterior que fechou apps e não chegou a reabrir
            let mut pendentes = carregar_fechados();
            loop {
                std::thread::sleep(Duration::from_secs(3));
                let appid = crate::steam::jogando();
                if appid == 0 && !ativo && !pendentes.is_empty() {
                    // o jogo já fechou enquanto o Xiby estava fora: reabre agora
                    crate::spotify::log("modo jogo: reabrindo o que ficou fechado da última vez");
                    reabrir(&pendentes);
                    pendentes.clear();
                    salvar_fechados(&[]);
                }
                if appid != 0 && !ativo {
                    ativo = true;
                    sem_jogo = None;
                    nome = nome_do_jogo(appid);
                    inicio = Instant::now();
                    crate::spotify::log(&format!("modo jogo: {nome} abriu"));
                    let lista = fechar_lista.lock().map(|l| l.clone()).unwrap_or_default();
                    fechados = fechar(&lista);
                    // o que a execução anterior já tinha fechado continua na lista pra reabrir
                    for p in pendentes.drain(..) {
                        if !fechados.iter().any(|(e, _)| *e == p.0) {
                            fechados.push(p);
                        }
                    }
                    salvar_fechados(&fechados);
                }
                if !ativo {
                    continue;
                }
                if appid == 0 {
                    // alguns segundos de folga: a Steam zera o RunningAppID por um instante ao trocar de processo
                    let t = *sem_jogo.get_or_insert_with(Instant::now);
                    if t.elapsed() > Duration::from_secs(8) {
                        ativo = false;
                        crate::spotify::log(&format!("modo jogo: {nome} fechou"));
                        reabrir(&fechados);
                        fechados.clear();
                        salvar_fechados(&[]);
                        ao_mudar(Estado { nome: String::new(), minutos: 0, fechados: vec![] });
                    }
                    continue;
                }
                sem_jogo = None;
                ao_mudar(Estado {
                    nome: nome.clone(),
                    minutos: inicio.elapsed().as_secs() / 60,
                    fechados: fechados.iter().map(|(e, _)| e.trim_end_matches(".exe").to_string()).collect(),
                });
            }
        })
        .ok();
}
