fn main() {
    // as traduções (lang/<idioma>/LC_MESSAGES/xiby-shield.po) vão embutidas no .exe
    let dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let cfg = slint_build::CompilerConfiguration::new().with_bundled_translations(dir.join("lang"));
    slint_build::compile_with_config("ui/painel.slint", cfg).expect("falha ao compilar a UI");
    println!("cargo:rerun-if-changed=lang");

    // O PawnIO só abre com privilégio de administrador: pede elevação ao abrir o .exe.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='requireAdministrator' uiAccess='false'");
    }
    println!("cargo:rerun-if-changed=modulos/IntelMSR.bin");
    println!("cargo:rerun-if-changed=recursos/xiby-shield.ico");

    // ícone e nome do .exe no Explorer / barra de tarefas
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("recursos/xiby-shield.ico")
            .set("ProductName", "Xiby Shield")
            .set("FileDescription", "Xiby Shield")
            .set("InternalName", "xiby-shield");
        r.compile().expect("falha ao embutir o ícone");
    }
}
