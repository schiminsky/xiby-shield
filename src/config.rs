//! Configuração em %APPDATA%\Xiby Shield\config.json (criada na primeira execução).
//! Os campos e a leitura ficam em `xiby_nucleo::config`; aqui só o arquivo.

use std::path::PathBuf;
pub use xiby_nucleo::config::*;

pub fn pasta_dados() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let p = base.join("Xiby Shield");
    // o app se chamava "painel": leva os dados (post-its, macros, config) pra pasta nova
    let antiga = base.join("painel");
    if !p.exists() && antiga.exists() {
        let _ = std::fs::rename(&antiga, &p);
    }
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn carregar() -> Config {
    let arq = pasta_dados().join("config.json");
    match std::fs::read_to_string(&arq) {
        Ok(s) => ler(&s).unwrap_or_else(|| {
            // não entendeu o arquivo: guarda uma cópia antes que a próxima gravação o substitua
            let _ = std::fs::copy(&arq, arq.with_extension("json.invalido"));
            Config::default()
        }),
        Err(_) => {
            let c = Config::default();
            if let Some(s) = escrever(&c) {
                let _ = std::fs::write(&arq, s);
            }
            c
        }
    }
}

pub fn salvar(c: &Config) {
    if let Some(s) = escrever(c) {
        let arq = pasta_dados().join("config.json");
        let tmp = arq.with_extension("tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(tmp, arq);
        }
    }
}
