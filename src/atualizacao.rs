//! Atualização pelo próprio app: procura a release mais nova no GitHub, baixa o .exe,
//! confere o tamanho e o SHA-256 que o GitHub publicou e troca o arquivo que está rodando.
//!
//! A troca:
//! 1. o .exe novo é gravado ao lado (`xiby-shield.novo.exe`) e precisa responder
//!    `--version` com a versão esperada, senão nada muda;
//! 2. o que está rodando vira `xiby-shield.antigo.exe` (o Windows deixa renomear um
//!    programa aberto, mas não sobrescrever) e o novo toma o nome dele;
//! 3. o novo sobe com `--depois-de <pid>` e espera este fechar;
//! 4. o antigo sobe de novo como vigia (`--vigiar`): se o novo cair no primeiro minuto,
//!    ele desfaz a troca e abre a versão de antes.
//!
//! O que decide (versões, release válida, SHA-256) fica em `xiby_nucleo`, com testes.

use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use xiby_nucleo::sha256;
use xiby_nucleo::versao::{self, Release, Versao};

use crate::git::SEM_JANELA;

/// Quanto tempo o vigia espera o novo provar que abre.
const VIGIA: Duration = Duration::from_secs(60);
/// Teto de velocidade do download: conexão rápida demais derruba a internet daqui.
const BYTES_POR_SEGUNDO: f64 = 4.0 * 1024.0 * 1024.0;

pub fn propria() -> Versao {
    Versao::ler(env!("CARGO_PKG_VERSION")).unwrap_or(Versao(0, 0, 0))
}

/// O que `--version` imprime; o atualizador compara com isto antes de trocar.
pub fn assinatura(v: Versao) -> String {
    format!("Xiby Shield {v}")
}

/// `xiby-shield.exe --version`: o app não tem console, então pega o do terminal que o abriu.
pub fn imprimir_versao() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};
    unsafe {
        // saída já redirecionada (o atualizador, um pipe): escreve nela; senão, no terminal pai
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        if h.is_null() || h == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    let mut o = std::io::stdout();
    let _ = writeln!(o, "{}", assinatura(propria()));
    let _ = o.flush();
}

fn ao_lado(exe: &Path, fim: &str) -> PathBuf {
    let base = exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "xiby-shield".into());
    exe.with_file_name(format!("{base}.{fim}.exe"))
}

fn cliente() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent(concat!("xiby-shield/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())
}

/// A release mais nova que dá pra instalar (`Ok(None)`: nenhuma publicada ainda).
pub fn procurar() -> Result<Option<Release>, String> {
    let url = format!("https://api.github.com/repos/{}/releases/latest", versao::REPO);
    let r = cliente()?
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .map_err(|e| e.to_string())?;
    if r.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !r.status().is_success() {
        return Err(tx!("o GitHub respondeu {s}", "GitHub answered {s}", s = r.status()));
    }
    Ok(versao::ler_release(&r.text().map_err(|e| e.to_string())?))
}

/// Baixa o .exe da release (`parte` recebe 0.0..1.0) e confere tamanho e SHA-256.
pub fn baixar(r: &Release, mut parte: impl FnMut(f32)) -> Result<Vec<u8>, String> {
    let mut resp = cliente()?.get(&r.url).send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(tx!("o GitHub respondeu {s}", "GitHub answered {s}", s = resp.status()));
    }
    let errado = || tx!("O que chegou não é o que foi publicado", "What arrived is not what was published");
    let mut b = Vec::with_capacity(r.tamanho as usize);
    let mut buf = vec![0u8; 64 * 1024];
    let (inicio, mut avisado) = (Instant::now(), 0u64);
    loop {
        let n = resp.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        b.extend_from_slice(&buf[..n]);
        if b.len() as u64 > r.tamanho {
            return Err(errado());
        }
        let p = b.len() as u64 * 100 / r.tamanho.max(1);
        if p >= avisado + 2 {
            avisado = p;
            parte(p as f32 / 100.0);
        }
        // segura a velocidade no teto
        let devido = Duration::from_secs_f64(b.len() as f64 / BYTES_POR_SEGUNDO);
        if let Some(falta) = devido.checked_sub(inicio.elapsed()) {
            std::thread::sleep(falta);
        }
    }
    if b.len() as u64 != r.tamanho || sha256::hex(&b) != r.sha256 {
        return Err(errado());
    }
    Ok(b)
}

/// Grava, testa e troca o .exe, e sobe a versão nova. Deu certo: este processo só precisa
/// fechar (a nova espera por isso).
pub fn instalar(bytes: &[u8], r: &Release) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (novo, antigo) = (ao_lado(&exe, "novo"), ao_lado(&exe, "antigo"));
    let sem_permissao = |e: std::io::Error| tx!("O Xiby Shield não consegue trocar o próprio arquivo: {e}", "Xiby Shield cannot replace its own file: {e}");
    let gravar = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&novo)?;
        f.write_all(bytes)?;
        f.sync_all()
    };
    gravar().map_err(sem_permissao)?;
    let diz = Command::new(&novo).arg("--version").creation_flags(SEM_JANELA).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    if diz.as_deref() != Some(assinatura(r.versao).as_str()) {
        let _ = std::fs::remove_file(&novo);
        return Err(tx!("A versão nova não abre neste computador", "The new version does not start on this computer"));
    }
    // sobra de uma troca anterior
    let _ = std::fs::remove_file(&antigo);
    std::fs::rename(&exe, &antigo).map_err(sem_permissao)?;
    let desfazer = || {
        let _ = std::fs::rename(&exe, &novo);
        let _ = std::fs::rename(&antigo, &exe);
    };
    if let Err(e) = std::fs::rename(&novo, &exe) {
        let _ = std::fs::rename(&antigo, &exe);
        return Err(sem_permissao(e));
    }
    let filho = match Command::new(&exe).args(["--depois-de", &std::process::id().to_string()]).spawn() {
        Ok(f) => f,
        Err(e) => {
            desfazer();
            return Err(e.to_string());
        }
    };
    // o vigia é o próprio .exe antigo: se o novo cair logo, ele volta tudo
    let _ = Command::new(&antigo).arg("--vigiar").arg(filho.id().to_string()).arg(&exe).creation_flags(SEM_JANELA).spawn();
    Ok(())
}

fn esperar_processo(pid: u32, ate: Duration) -> Option<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            // já fechou (ou nunca existiu): nada a esperar
            return Some(0);
        }
        let fim = WaitForSingleObject(h, ate.as_millis().min(u32::MAX as u128 - 1) as u32);
        let mut codigo = 0u32;
        let saiu = fim == WAIT_OBJECT_0 && GetExitCodeProcess(h, &mut codigo) != 0;
        CloseHandle(h);
        saiu.then_some(codigo)
    }
}

/// `--depois-de <pid>`: a versão nova espera a antiga fechar antes de abrir a janela, e
/// depois de um tempo apaga o .exe antigo (o vigia já terá terminado).
pub fn depois_de(pid: u32) {
    let _ = esperar_processo(pid, Duration::from_secs(30));
    if let Ok(exe) = std::env::current_exe() {
        let antigo = ao_lado(&exe, "antigo");
        std::thread::spawn(move || {
            std::thread::sleep(VIGIA + Duration::from_secs(10));
            for _ in 0..30 {
                if std::fs::remove_file(&antigo).is_ok() || !antigo.exists() {
                    break;
                }
                std::thread::sleep(Duration::from_secs(10));
            }
        });
    }
}

/// `--vigiar <pid> <exe>`: roda a partir do .exe antigo. Se a versão nova fechar com erro
/// antes de um minuto, guarda ela como `.ruim.exe`, põe a antiga de volta e a abre.
pub fn vigiar(pid: u32, exe: &Path) {
    // fechou com 0 = o usuário fechou; não fechou = está de pé
    let Some(codigo) = esperar_processo(pid, VIGIA) else { return };
    if codigo == 0 {
        return;
    }
    let Ok(eu) = std::env::current_exe() else { return };
    let ruim = ao_lado(exe, "ruim");
    let _ = std::fs::remove_file(&ruim);
    if std::fs::rename(exe, &ruim).is_ok() && std::fs::rename(&eu, exe).is_ok() {
        let _ = Command::new(exe).spawn();
    }
}
