//! WSL: quanto a VM está usando, liberar o cache, desligar e desligar sozinho quando fica parada.
//!
//! A VM do WSL aparece no Windows como o processo `vmmemWSL`. O tamanho dele é a RAM que o
//! WSL está segurando, e o tempo de CPU dele diz se tem alguma coisa rodando lá dentro.

use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

const SEM_JANELA: u32 = 0x0800_0000;

/// Abaixo disso (% de um núcleo, na média do intervalo) a VM conta como parada.
const CPU_PARADA: f64 = 2.0;

#[derive(Clone, Copy)]
pub enum Comando {
    Liberar,
    Desligar,
    Ligar,
    /// Novo tempo (min) pro desligamento automático; 0 = nunca
    Tempo(u64),
}

#[derive(Clone, Default)]
pub struct Estado {
    pub ligado: bool,
    pub usado_mb: u64,
    pub limite_mb: u64,
    pub texto: String,
    /// CPU da VM (% de um núcleo)
    pub cpu: f32,
    /// Quanto falta pro desligamento automático ("12m"), ou "—"
    pub desliga_em: String,
    /// Os maiores processos dentro do Linux (nome, MB), só com a janela de detalhes aberta
    pub procs: Option<Vec<(String, u64)>>,
}

/// A janela de detalhes do WSL está aberta: vale a pena listar os processos lá dentro.
static DETALHE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn detalhe_aberto(v: bool) {
    DETALHE.store(v, std::sync::atomic::Ordering::Relaxed);
}

/// Os 5 processos que mais usam memória dentro do WSL.
fn processos() -> Vec<(String, u64)> {
    let saida = Command::new("wsl.exe")
        .args(["-e", "sh", "-c", "ps -eo rss=,comm= --sort=-rss | head -5"])
        .creation_flags(SEM_JANELA)
        .output();
    let Ok(o) = saida else { return vec![] };
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| {
            let mut p = l.split_whitespace();
            let kb: u64 = p.next()?.parse().ok()?;
            let nome = p.collect::<Vec<_>>().join(" ");
            (!nome.is_empty()).then_some((nome, kb / 1024))
        })
        .collect()
}

struct Amostra {
    vm: Option<u32>,
    terminais: usize,
}

/// Procura a VM e conta quantos `wsl.exe` estão abertos (terminal ou comando rodando).
fn amostrar() -> Amostra {
    let mut a = Amostra { vm: None, terminais: 0 };
    for (pid, nome) in crate::memoria::processos() {
        if nome == "vmmemwsl" || nome == "vmmem" {
            a.vm = Some(pid);
        } else if nome == "wsl.exe" {
            a.terminais += 1;
        }
    }
    a
}

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// (memória em MB, tempo de CPU em unidades de 100 ns)
fn ler_vm(pid: u32) -> Option<(u64, u64)> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let mem = (K32GetProcessMemoryInfo(h, &mut c, c.cb) != 0).then_some(c.WorkingSetSize as u64 >> 20);
        let (mut a, mut b, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) =
            (std::mem::zeroed(), std::mem::zeroed(), std::mem::zeroed(), std::mem::zeroed());
        let cpu = (GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u) != 0).then(|| ft(k) + ft(u));
        CloseHandle(h);
        Some((mem?, cpu.unwrap_or(0)))
    }
}

/// Limite de memória do `.wslconfig` (`memory=6GB`). Sem ele, o WSL usa metade da RAM.
fn limite_mb() -> u64 {
    let arq = std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join(".wslconfig"));
    let txt = arq.and_then(|a| std::fs::read_to_string(a).ok()).unwrap_or_default();
    for l in txt.lines() {
        let l = l.trim().to_lowercase().replace(' ', "");
        if let Some(v) = l.strip_prefix("memory=") {
            let num: String = v.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            let n: f64 = num.parse().unwrap_or(0.0);
            let mb = if v.contains("gb") { n * 1024.0 } else if v.contains("mb") { n } else { n / 1_048_576.0 };
            if mb > 0.0 {
                return mb as u64;
            }
        }
    }
    let mut m: windows_sys::Win32::System::SystemInformation::MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of_val(&m) as u32;
    unsafe { windows_sys::Win32::System::SystemInformation::GlobalMemoryStatusEx(&mut m) };
    (m.ullTotalPhys >> 20) / 2
}

fn wsl(args: &[&str]) -> bool {
    Command::new("wsl.exe").args(args).creation_flags(SEM_JANELA).status().map(|s| s.success()).unwrap_or(false)
}

fn liberar() -> bool {
    // joga fora o cache de arquivos do Linux e compacta a memória; com autoMemoryReclaim
    // o Windows recebe essa RAM de volta logo em seguida
    wsl(&["-u", "root", "-e", "sh", "-c", "sync; echo 3 > /proc/sys/vm/drop_caches; echo 1 > /proc/sys/vm/compact_memory"])
}

fn desligar() -> bool {
    wsl(&["--shutdown"])
}

fn tempo(min: u64) -> String {
    if min >= 60 { format!("{}h{:02}", min / 60, min % 60) } else { format!("{min} min") }
}

/// Lê o WSL a cada poucos segundos (mais devagar com a janela escondida), aplica os comandos
/// e desliga a VM depois de `desligar_min` minutos parada e sem terminal aberto.
pub fn iniciar(desligar_min: u64, rx: std::sync::mpsc::Receiver<Comando>, ao_mudar: impl Fn(Estado) + Send + 'static) {
    std::thread::Builder::new()
        .name("wsl".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut desligar_min = desligar_min;
            let limite = limite_mb();
            let mut ultima_cpu: Option<(u32, u64, Instant)> = None;
            let mut parada_desde: Option<Instant> = None;
            let mut aviso: Option<(String, Instant)> = None;
            let mut ultimos_procs = Instant::now() - Duration::from_secs(60);
            loop {
                let a = amostrar();
                let mut est = Estado { ligado: a.vm.is_some(), limite_mb: limite, desliga_em: "—".into(), ..Default::default() };
                let mut cpu_pct = None;
                if let Some(pid) = a.vm {
                    if let Some((mb, cpu)) = ler_vm(pid) {
                        est.usado_mb = mb;
                        if let Some((p, c0, t0)) = ultima_cpu {
                            let dt = t0.elapsed().as_secs_f64();
                            if p == pid && dt > 0.5 {
                                cpu_pct = Some(cpu.saturating_sub(c0) as f64 / 1e7 / dt * 100.0);
                            }
                        }
                        ultima_cpu = Some((pid, cpu, Instant::now()));
                    }
                } else {
                    ultima_cpu = None;
                }

                // relógio do desligamento automático
                let parada = a.vm.is_some() && a.terminais == 0 && cpu_pct.is_some_and(|c| c < CPU_PARADA);
                if !parada {
                    parada_desde = None;
                } else if parada_desde.is_none() {
                    parada_desde = Some(Instant::now());
                }
                if desligar_min > 0 {
                    if let Some(t) = parada_desde {
                        if t.elapsed() >= Duration::from_secs(desligar_min * 60) {
                            desligar();
                            aviso = Some((tx!("desligado após {} parado", "shut down after {} idle", tempo(desligar_min)), Instant::now()));
                            parada_desde = None;
                            ultima_cpu = None;
                            continue;
                        }
                    }
                }

                est.texto = if let Some((t, _)) = aviso.as_ref().filter(|(_, q)| q.elapsed() < Duration::from_secs(60)) {
                    t.clone()
                } else if !est.ligado {
                    tx!("desligado", "off").into()
                } else if a.terminais > 0 {
                    tx!("terminal aberto", "terminal open").into()
                } else if cpu_pct.is_some_and(|c| c >= CPU_PARADA) {
                    "trabalhando".into()
                } else if desligar_min == 0 {
                    "parado".into()
                } else {
                    let passou = parada_desde.map(|t| t.elapsed().as_secs() / 60).unwrap_or(0);
                    tx!("desliga em {}", "shuts down in {}", tempo(desligar_min.saturating_sub(passou).max(1)))
                };
                est.cpu = cpu_pct.unwrap_or(0.0) as f32;
                if desligar_min > 0 {
                    if let Some(t) = parada_desde {
                        let passou = t.elapsed().as_secs() / 60;
                        est.desliga_em = format!("{}m", desligar_min.saturating_sub(passou).max(1));
                    }
                }
                if est.ligado && DETALHE.load(std::sync::atomic::Ordering::Relaxed) && ultimos_procs.elapsed() > Duration::from_secs(5) {
                    est.procs = Some(processos());
                    ultimos_procs = Instant::now();
                }
                ao_mudar(est);

                // espera o próximo ciclo, mas atende um comando na hora
                let espera = if crate::bandeja::visivel() { Duration::from_secs(3) } else { Duration::from_secs(30) };
                if let Ok(c) = rx.recv_timeout(espera) {
                    if let Comando::Tempo(m) = c {
                        desligar_min = m;
                        parada_desde = None;
                        continue;
                    }
                    if let Comando::Ligar = c {
                        // sobe a VM com um comando que termina na hora; ela fica ligada até ficar parada
                        let ok = wsl(&["-e", "true"]);
                        aviso = Some((if ok { tx!("ligado", "on") } else { tx!("não consegui ligar", "couldn't start it") }.into(), Instant::now()));
                        parada_desde = None;
                        ultima_cpu = None;
                        continue;
                    }
                    if amostrar().vm.is_none() {
                        aviso = Some((tx!("já está desligado", "it's already off").into(), Instant::now()));
                        continue;
                    }
                    let ok = match c {
                        Comando::Liberar => liberar(),
                        Comando::Desligar => desligar(),
                        Comando::Tempo(_) | Comando::Ligar => true,
                    };
                    let t = match (c, ok) {
                        (Comando::Tempo(_), _) | (Comando::Ligar, _) => String::new(),
                        (Comando::Liberar, true) => tx!("cache liberado", "cache freed"),
                        (Comando::Liberar, false) => tx!("não consegui liberar", "couldn't free it"),
                        (Comando::Desligar, true) => tx!("desligado", "off"),
                        (Comando::Desligar, false) => tx!("não consegui desligar", "couldn't shut it down"),
                    };
                    aviso = Some((t.into(), Instant::now()));
                    parada_desde = None;
                    ultima_cpu = None;
                }
            }
        })
        .expect("thread wsl");
}
