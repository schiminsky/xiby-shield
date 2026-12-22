//! Idioma da interface: português (o original) ou inglês.
//! Os textos do .slint são traduzidos pelo próprio Slint (lang/en/LC_MESSAGES/xiby-shield.po);
//! as mensagens montadas aqui no Rust usam a macro `tx!` com as duas versões lado a lado.

use std::sync::atomic::{AtomicBool, Ordering};

static INGLES: AtomicBool = AtomicBool::new(false);

pub fn ingles() -> bool {
    INGLES.load(Ordering::Relaxed)
}

/// "" ou "auto" = o idioma do Windows; "pt" ou "en" = fixo.
pub fn aplicar(escolha: &str) {
    let en = match escolha {
        "pt" => false,
        "en" => true,
        _ => !windows_em_portugues(),
    };
    INGLES.store(en, Ordering::Relaxed);
    let _ = slint::select_bundled_translation(if en { "en" } else { "" });
}

fn windows_em_portugues() -> bool {
    // LANGID: os 10 bits de baixo são o idioma principal; 0x16 = português
    let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    id & 0x3ff == 0x16
}

/// `tx!("texto", "text")` ou `tx!("{n} músicas", "{n} songs", n = 3)`: devolve a String no idioma atual.
#[macro_export]
macro_rules! tx {
    ($pt:literal, $en:literal $(, $($arg:tt)*)?) => {
        if $crate::idioma::ingles() { format!($en $(, $($arg)*)?) } else { format!($pt $(, $($arg)*)?) }
    };
}

/// Nomes fixos que vêm de tabelas (efeitos de luz): traduz na hora de mostrar.
pub fn termo(pt: &str) -> String {
    if !ingles() {
        return pt.to_string();
    }
    match pt {
        "Fixo" => "Static",
        "Respirar" => "Breathing",
        "Piscar" => "Flash",
        "Ciclo de cores" => "Color cycle",
        "Arco-íris" => "Rainbow",
        "Perseguição" => "Chase",
        "Rastro" => "Trail",
        "Cintilar" => "Twinkle",
        "Onda" => "Wave",
        "Reativo" => "Reactive",
        "Estrelas" => "Starlight",
        "Desligado" => "Off",
        outro => outro,
    }
    .to_string()
}
