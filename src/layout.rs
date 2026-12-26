//! Disposição dos cards na lousa: a lógica (grade, mover, redimensionar...) fica em
//! `xiby_nucleo::grade`, com os testes; aqui só o layout.json.

pub use xiby_nucleo::grade::*;

fn arquivo() -> std::path::PathBuf {
    crate::config::pasta_dados().join("layout.json")
}

/// A disposição salva, já na grade `g` (ou a padrão).
pub fn carregar(g: usize) -> Vec<Cx> {
    ler(&std::fs::read_to_string(arquivo()).unwrap_or_default(), g)
}

pub fn salvar(v: &[Cx], g: usize) {
    if let Some(s) = escrever(v, g) {
        let _ = std::fs::write(arquivo(), s);
    }
}

pub fn restaurar(g: usize) -> Vec<Cx> {
    let v = padrao(g);
    salvar(&v, g);
    v
}
