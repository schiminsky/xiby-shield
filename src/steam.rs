//! Jogos da Steam: lista os instalados, abre direto e mantém a Steam o mais leve possível.
//!
//! - A lista vem dos `appmanifest_*.acf` de cada biblioteca (libraryfolders.vdf).
//! - As capas são as `header.jpg` que a própria Steam guarda em appcache\librarycache.
//! - "Jogando" vem do registro (HKCU\Software\Valve\Steam\RunningAppID).
//! - O Xiby roda como administrador, mas a Steam não pode: ela é aberta por uma tarefa agendada
//!   comum (sem elevação) com `-silent`, que deixa só o ícone na bandeja, sem a janela.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const SEM_JANELA: u32 = 0x0800_0000;
const TAREFA: &str = "Xiby Shield Steam";

/// Apps que não são jogos (redistribuíveis, runtimes).
const IGNORAR: &[u32] = &[228980, 1070560, 1391110, 1628350, 1493710, 1826330, 2180100];

#[derive(Clone, PartialEq)]
pub struct Jogo {
    pub appid: u32,
    pub nome: String,
    pub ultimo: u64,
    pub capa: Option<PathBuf>,
}

#[derive(Clone, Copy)]
pub enum Comando {
    Jogar(u32),
    AbrirSteam,
    FecharSteam,
    FecharAoSair(bool),
}

pub struct Estado {
    pub jogos: Option<Vec<Jogo>>,
    pub aberta: bool,
    pub jogando: u32,
    pub texto: String,
}

// ------------------------------------------------------------------ registro

fn reg_hkcu(valor: &str, tipo_dword: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
    let chave: Vec<u16> = "Software\\Valve\\Steam".encode_utf16().chain([0]).collect();
    let nome: Vec<u16> = valor.encode_utf16().chain([0]).collect();
    let mut buf = vec![0u8; 1024];
    let mut tam = buf.len() as u32;
    let flags = if tipo_dword { RRF_RT_REG_DWORD } else { RRF_RT_REG_SZ };
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, chave.as_ptr(), nome.as_ptr(), flags, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut tam)
    };
    (r == 0).then(|| {
        buf.truncate(tam as usize);
        buf
    })
}

pub fn pasta() -> PathBuf {
    reg_hkcu("SteamPath", false)
        .map(|b| {
            let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
            PathBuf::from(String::from_utf16_lossy(&u).replace('/', "\\"))
        })
        .filter(|p| p.join("steam.exe").exists())
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)\Steam"))
}

pub fn jogando() -> u32 {
    reg_hkcu("RunningAppID", true).filter(|b| b.len() >= 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).unwrap_or(0)
}

// ------------------------------------------------------------------ lista de jogos

/// Pares "chave" "valor" de um arquivo .vdf/.acf (só o necessário, sem aninhamento).
fn pares(txt: &str) -> Vec<(String, String)> {
    txt.lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split('"').collect();
            // linha `"chave"		"valor"` vira ["", chave, tabs, valor, ""]
            (p.len() >= 5).then(|| (p[1].to_lowercase(), p[3].replace("\\\\", "\\")))
        })
        .collect()
}

fn capa(cache: &Path, appid: u32) -> Option<PathBuf> {
    fn achar(d: &Path, prof: u32) -> Option<PathBuf> {
        let mut subs = Vec::new();
        for e in std::fs::read_dir(d).ok()?.flatten() {
            let p = e.path();
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n == "header.jpg" || n == "library_header.jpg" {
                return Some(p);
            }
            if p.is_dir() && prof < 2 {
                subs.push(p);
            }
        }
        subs.iter().find_map(|s| achar(s, prof + 1))
    }
    achar(&cache.join(appid.to_string()), 0)
}

pub fn listar() -> Vec<Jogo> {
    let raiz = pasta();
    let vdf = std::fs::read_to_string(raiz.join("steamapps").join("libraryfolders.vdf")).unwrap_or_default();
    let mut libs: Vec<PathBuf> = pares(&vdf).into_iter().filter(|(k, _)| k == "path").map(|(_, v)| PathBuf::from(v)).collect();
    if libs.is_empty() {
        libs.push(raiz.clone());
    }
    let cache = raiz.join("appcache").join("librarycache");
    let mut jogos = Vec::new();
    for lib in libs {
        let Ok(dir) = std::fs::read_dir(lib.join("steamapps")) else { continue };
        for e in dir.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if !(n.starts_with("appmanifest_") && n.ends_with(".acf")) {
                continue;
            }
            let txt = std::fs::read_to_string(e.path()).unwrap_or_default();
            let kv = pares(&txt);
            let get = |k: &str| kv.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone()).unwrap_or_default();
            let appid: u32 = get("appid").parse().unwrap_or(0);
            let nome = get("name");
            let baixando = get("stateflags").parse::<u32>().unwrap_or(4) & 4 == 0;
            if appid == 0 || IGNORAR.contains(&appid) || nome.contains("Redistributable") || nome.starts_with("Proton") || baixando {
                continue;
            }
            jogos.push(Jogo { appid, nome: nome.replace('™', "").replace('®', ""), ultimo: get("lastplayed").parse().unwrap_or(0), capa: capa(&cache, appid) });
        }
    }
    jogos.sort_by(|a, b| b.ultimo.cmp(&a.ultimo).then(a.nome.cmp(&b.nome)));
    jogos
}

// ------------------------------------------------------------------ abrir e fechar

fn url(u: &str) {
    // o explorer abre o link como o usuário comum (a Steam não deve rodar como administrador)
    let _ = Command::new("explorer.exe").arg(u).creation_flags(SEM_JANELA).spawn();
}

fn abrir_silenciosa() -> bool {
    let exe = pasta().join("steam.exe");
    crate::sem_admin::garantir(TAREFA, &exe.to_string_lossy(), "-silent") && crate::sem_admin::rodar(TAREFA)
}

/// (aberta, MB) — soma da memória privada da Steam e do navegador interno dela.
fn uso() -> (bool, u64) {
    let mut aberta = false;
    let mut b = 0u64;
    for (pid, nome) in crate::memoria::processos() {
        if nome == "steam.exe" {
            aberta = true;
        }
        if nome == "steam.exe" || nome == "steamwebhelper.exe" || nome == "steamservice.exe" {
            b += crate::memoria::privada_em_uso(pid).unwrap_or(0);
        }
    }
    (aberta, b >> 20)
}

pub fn iniciar(fechar_ao_sair: bool, rx: std::sync::mpsc::Receiver<Comando>, ao_mudar: impl Fn(Estado) + Send + 'static) {
    std::thread::Builder::new()
        .name("steam".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut fechar_ao_sair = fechar_ao_sair;
            let mut lista: Vec<Jogo> = Vec::new();
            let mut ultima_lista = Instant::now() - Duration::from_secs(3600);
            // a Steam foi aberta pelo Xiby pra um jogo: fecha quando o jogo acabar
            let mut abriu_pra_jogo = false;
            let mut jogou = false;
            let mut sem_jogo_desde: Option<Instant> = None;
            let mut aviso: Option<(String, Instant)> = None;
            let mut nomes: std::collections::HashMap<u32, String> = Default::default();
            loop {
                let mut novos = None;
                if ultima_lista.elapsed() > Duration::from_secs(60) {
                    let l = listar();
                    if l != lista {
                        nomes = l.iter().map(|j| (j.appid, j.nome.clone())).collect();
                        lista = l.clone();
                        novos = Some(l);
                    }
                    ultima_lista = Instant::now();
                }
                let (aberta, mb) = uso();
                let jogo = if aberta { jogando() } else { 0 };
                if jogo != 0 {
                    jogou = true;
                    sem_jogo_desde = None;
                } else if aberta && abriu_pra_jogo && jogou {
                    let t = *sem_jogo_desde.get_or_insert_with(Instant::now);
                    if fechar_ao_sair && t.elapsed() > Duration::from_secs(30) {
                        url("steam://exit");
                        aviso = Some((tx!("Steam fechada depois do jogo", "Steam closed after the game").into(), Instant::now()));
                        abriu_pra_jogo = false;
                        jogou = false;
                        sem_jogo_desde = None;
                    }
                }
                if !aberta {
                    abriu_pra_jogo = false;
                    jogou = false;
                }
                let texto = match aviso.as_ref().filter(|(_, q)| q.elapsed() < Duration::from_secs(20)) {
                    Some((t, _)) => t.clone(),
                    None if jogo != 0 => tx!("jogando {}", "playing {}", nomes.get(&jogo).cloned().unwrap_or_else(|| jogo.to_string())),
                    None if aberta => tx!("Steam aberta · {mb} MB", "Steam open · {mb} MB"),
                    None => tx!("Steam fechada", "Steam closed").into(),
                };
                ao_mudar(Estado { jogos: novos, aberta, jogando: jogo, texto });

                let espera = if crate::bandeja::visivel() { Duration::from_secs(3) } else { Duration::from_secs(15) };
                if let Ok(c) = rx.recv_timeout(espera) {
                    match c {
                        Comando::Jogar(id) => {
                            if !uso().0 {
                                if abrir_silenciosa() {
                                    abriu_pra_jogo = true;
                                    // espera a Steam subir antes de mandar o jogo
                                    for _ in 0..40 {
                                        std::thread::sleep(Duration::from_millis(500));
                                        if uso().0 {
                                            break;
                                        }
                                    }
                                    std::thread::sleep(Duration::from_secs(3));
                                } else {
                                    aviso = Some((tx!("não consegui abrir a Steam", "couldn't open Steam").into(), Instant::now()));
                                    continue;
                                }
                            }
                            url(&format!("steam://rungameid/{id}"));
                            aviso = Some((tx!("abrindo {}", "opening {}", nomes.get(&id).cloned().unwrap_or_default()), Instant::now()));
                        }
                        Comando::AbrirSteam => url("steam://open/main"),
                        Comando::FecharSteam => {
                            url("steam://exit");
                            abriu_pra_jogo = false;
                            jogou = false;
                        }
                        Comando::FecharAoSair(v) => fechar_ao_sair = v,
                    }
                    ultima_lista = Instant::now() - Duration::from_secs(55);
                }
            }
        })
        .expect("thread steam");
}

/// Capa reduzida pro tamanho do quadradinho (menos RAM que a imagem inteira).
pub fn carregar_capa(p: &Path) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    let img = image::ImageReader::open(p).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let img = img.thumbnail(460, 215).to_rgba8();
    Some(slint::SharedPixelBuffer::clone_from_slice(img.as_raw(), img.width(), img.height()))
}
