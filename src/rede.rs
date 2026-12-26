//! Rede: velocidade de download/upload, latência e quedas de conexão.
//! A velocidade vem dos contadores das placas de rede (sysinfo); a latência é o tempo pra
//! abrir uma conexão TCP com um servidor público. Duas falhas seguidas contam como queda.

use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant, SystemTime};

pub struct Queda {
    /// quando começou (hora local "HH:MM")
    pub inicio: String,
    /// em segundos; None enquanto ainda está fora
    pub duracao: Option<u64>,
}

pub struct Estado {
    /// bytes por segundo
    pub baixando: u64,
    pub enviando: u64,
    /// ms; None = sem resposta
    pub latencia: Option<u32>,
    pub online: bool,
    /// as mais recentes primeiro (até 20)
    pub quedas: Vec<String>,
    pub quedas_hoje: u32,
}

fn hora() -> String {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!("{:02}:{:02}", t.wHour, t.wMinute)
}

fn dia() -> u16 {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    t.wDay
}

/// Placas que não são a internet de verdade (WSL, Hyper-V, loopback, Bluetooth).
fn ignorar(nome: &str) -> bool {
    let n = nome.to_lowercase();
    ["loopback", "vethernet", "isatap", "teredo", "bluetooth", "wsl", "hyper-v", "virtual"].iter().any(|x| n.contains(x))
}

/// Tempo pra abrir uma conexão com servidores públicos (Cloudflare e Google).
fn medir() -> Option<u32> {
    for alvo in ["1.1.1.1:443", "8.8.8.8:443"] {
        let Ok(end) = alvo.parse::<SocketAddr>() else { continue };
        let t = Instant::now();
        if TcpStream::connect_timeout(&end, Duration::from_secs(2)).is_ok() {
            return Some(t.elapsed().as_millis() as u32);
        }
    }
    None
}

fn texto_queda(q: &Queda) -> String {
    match q.duracao {
        None => tx!("{} · fora agora", "{} · down now", q.inicio),
        Some(s) if s < 60 => tx!("{} · {} s fora", "{} · {} s down", q.inicio, s),
        Some(s) => tx!("{} · {} min fora", "{} · {} min down", q.inicio, (s + 30) / 60),
    }
}

pub fn iniciar(ao_mudar: impl Fn(Estado) + Send + 'static) {
    std::thread::Builder::new()
        .name("rede".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let Ok(mut redes) = sysinfo::Networks::new_with_refreshed_list() else {
                crate::spotify::log("rede: não consegui listar as placas de rede");
                return;
            };
            let mut ultima = Instant::now();
            let mut latencia = medir();
            let mut ultima_medida = Instant::now();
            let mut falhas = 0u32;
            let mut quedas: Vec<Queda> = Vec::new();
            let mut fora_desde: Option<SystemTime> = None;
            let mut hoje = dia();
            let mut quedas_hoje = 0u32;
            loop {
                std::thread::sleep(Duration::from_secs(2));
                redes.refresh(true);
                let seg = ultima.elapsed().as_secs_f64().max(0.5);
                ultima = Instant::now();
                let (mut rx, mut tx) = (0u64, 0u64);
                for (nome, d) in redes.iter() {
                    if !ignorar(&nome.to_string_lossy()) {
                        rx += d.received();
                        tx += d.transmitted();
                    }
                }

                // latência a cada 5 s (o pedido TCP é minúsculo)
                if ultima_medida.elapsed() >= Duration::from_secs(5) {
                    ultima_medida = Instant::now();
                    latencia = medir();
                    if latencia.is_some() {
                        falhas = 0;
                        if let Some(desde) = fora_desde.take() {
                            let s = SystemTime::now().duration_since(desde).unwrap_or_default().as_secs();
                            if let Some(q) = quedas.first_mut() {
                                q.duracao = Some(s);
                            }
                        }
                    } else {
                        falhas += 1;
                        if falhas == 2 && fora_desde.is_none() {
                            fora_desde = Some(SystemTime::now());
                            quedas.insert(0, Queda { inicio: hora(), duracao: None });
                            quedas.truncate(20);
                            quedas_hoje += 1;
                        }
                    }
                }
                if dia() != hoje {
                    hoje = dia();
                    quedas_hoje = 0;
                }
                ao_mudar(Estado {
                    baixando: (rx as f64 / seg) as u64,
                    enviando: (tx as f64 / seg) as u64,
                    latencia,
                    online: fora_desde.is_none(),
                    quedas: quedas.iter().map(texto_queda).collect(),
                    quedas_hoje,
                });
            }
        })
        .ok();
}

/// "12.3 MB/s", "840 KB/s"
pub fn velocidade(bps: u64) -> String {
    let b = bps as f64;
    if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB/s", b / 1024.0 / 1024.0)
    } else if b >= 1024.0 {
        format!("{:.0} KB/s", b / 1024.0)
    } else {
        format!("{:.0} B/s", b)
    }
}
