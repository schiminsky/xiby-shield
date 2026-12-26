//! Pequenas leituras de texto digitado pelo usuário (cores, tags) e formatos de tempo.

/// "a, b ,, c" → ["a", "b", "c"] (sem repetidas)
pub fn ler_tags(texto: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for t in texto.split(',').map(|t| t.trim()).filter(|t| !t.is_empty()) {
        if !v.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            v.push(t.to_string());
        }
    }
    v
}

/// "#a1B2c3", "a1b2c3" → Some(0xA1B2C3)
pub fn ler_hex(texto: &str) -> Option<u32> {
    let t = texto.trim().trim_start_matches('#');
    // só dígitos hexadecimais: from_str_radix aceitaria um "+" na frente
    if t.len() == 6 && t.bytes().all(|b| b.is_ascii_hexdigit()) { u32::from_str_radix(t, 16).ok() } else { None }
}

/// "#FF6A00" → Some((255, 106, 0))
pub fn hex_para_rgb(texto: &str) -> Option<(u8, u8, u8)> {
    let v = ler_hex(texto)?;
    Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// Milissegundos → "m:ss" (posição de uma música).
pub fn mmss(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tags() {
        assert_eq!(ler_tags(" a, b ,, c, A "), ["a", "b", "c"]);
        assert!(ler_tags(" , ,").is_empty());
    }

    #[test]
    fn cores() {
        assert_eq!(ler_hex("#a1B2c3"), Some(0xA1B2C3));
        assert_eq!(ler_hex(" a1b2c3 "), Some(0xA1B2C3));
        assert_eq!(hex_para_rgb("FF6A00"), Some((255, 106, 0)));
        for ruim in ["", "#", "12345", "1234567", "+12345", "gg0000", "ççç", "#-12345"] {
            assert_eq!(ler_hex(ruim), None, "{ruim:?}");
        }
    }

    #[test]
    fn tempo() {
        assert_eq!(mmss(0), "0:00");
        assert_eq!(mmss(61_999), "1:01");
        assert_eq!(mmss(3_600_000), "60:00");
    }
}
