//! Só leitura: DPI e polling do mouse, modo jogo do teclado. cargo run --release --example razer_sonda
// o razer.rs usa a macro de idioma do app; aqui basta o texto em português
macro_rules! tx {
    ($pt:literal, $en:literal $(, $($arg:tt)*)?) => {
        format!($pt $(, $($arg)*)?)
    };
}

#[path = "../src/razer.rs"]
mod razer;

fn main() {
    let api = hidapi::HidApi::new().expect("hidapi");
    for d in api.device_list().filter(|d| d.vendor_id() == razer::VID_RAZER) {
        println!("{:04X} if={} uso={:04X}:{:04X} {:?}", d.product_id(), d.interface_number(), d.usage_page(), d.usage(), d.path());
    }
    match razer::Razer::abrir(&api, razer::PID_MOUSE, 0) {
        Ok(m) => println!("mouse: dpi {:?} polling {:?}", m.ler_dpi(), m.ler_polling()),
        Err(e) => println!("mouse: ERRO {e}"),
    }
    match razer::Razer::abrir(&api, razer::PID_TECLADO, 2) {
        Ok(t) => println!("teclado: modo jogo {:?}", t.ler_modo_jogo()),
        Err(e) => println!("teclado: ERRO {e}"),
    }
}
