//! Rodar coisas como usuário comum a partir do Xiby (que roda como administrador).
//!
//! Alguns programas não funcionam, ou não devem rodar, elevados: a Steam, a ferramenta de
//! recorte do Windows. Pra eles o Xiby cria (uma vez) uma tarefa agendada sem gatilho e com
//! RunLevel Limited, e a dispara com `schtasks /run`: o Agendador abre o programa na sessão
//! do usuário, sem elevação, como se ele tivesse clicado.

use std::os::windows::process::CommandExt;
use std::process::Command;

const SEM_JANELA: u32 = 0x0800_0000;

fn existe(nome: &str) -> bool {
    Command::new("schtasks.exe").args(["/query", "/tn", nome]).creation_flags(SEM_JANELA).output().map(|o| o.status.success()).unwrap_or(false)
}

/// Cria a tarefa `nome` que roda `exe args` sem elevação (se ainda não existir).
pub fn garantir(nome: &str, exe: &str, args: &str) -> bool {
    if existe(nome) {
        return true;
    }
    let args = if args.is_empty() { String::new() } else { format!("-Argument '{}'", args.replace('\'', "''")) };
    let ps = format!(
        "$a = New-ScheduledTaskAction -Execute '{}' {args}; \
         $p = New-ScheduledTaskPrincipal -UserId \"$env:USERDOMAIN\\$env:USERNAME\" -LogonType Interactive -RunLevel Limited; \
         Register-ScheduledTask -TaskName '{nome}' -Action $a -Principal $p -Force | Out-Null",
        exe.replace('\'', "''")
    );
    Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
        .creation_flags(SEM_JANELA)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Dispara a tarefa (não espera o programa terminar).
pub fn rodar(nome: &str) -> bool {
    Command::new("schtasks.exe").args(["/run", "/tn", nome]).creation_flags(SEM_JANELA).output().map(|o| o.status.success()).unwrap_or(false)
}
