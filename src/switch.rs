//! Status do Switch pelo servidor FTP e envios rápidos de arquivos.

use crate::config::{Config, EnvioRapido};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};
use suppaftp::FtpStream;
use suppaftp::types::FileType;

fn endereco(c: &Config) -> Option<SocketAddr> {
    (c.switch_ip.as_str(), c.switch_porta).to_socket_addrs().ok()?.next()
}

/// Devolve a latência da conexão TCP, ou None se o FTP não respondeu.
pub fn ping(c: &Config) -> Option<Duration> {
    let addr = endereco(c)?;
    let t0 = Instant::now();
    TcpStream::connect_timeout(&addr, Duration::from_millis(800)).ok()?;
    Some(t0.elapsed())
}

/// Caminho no SD pra um arquivo escolhido: .nro vai pra /switch/, o resto pra raiz.
pub fn destino(local: &std::path::Path) -> String {
    let nome = local.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if nome.to_lowercase().ends_with(".nro") { format!("/switch/{nome}") } else { format!("/{nome}") }
}

pub fn enviar(c: &Config, e: &EnvioRapido) -> Result<u64, String> {
    let mut arq = std::fs::File::open(&e.local).map_err(|err| format!("{}: {err}", e.local))?;
    let addr = endereco(c).ok_or(tx!("IP do Switch inválido", "invalid Switch IP"))?;
    let mut ftp = FtpStream::connect_timeout(addr, Duration::from_secs(3)).map_err(|err| err.to_string())?;
    ftp.login(&c.switch_usuario, &c.switch_senha).map_err(|err| err.to_string())?;
    ftp.transfer_type(FileType::Binary).map_err(|err| err.to_string())?;
    let n = ftp.put_file(&e.remoto, &mut arq).map_err(|err| err.to_string())?;
    let _ = ftp.quit();
    Ok(n)
}
