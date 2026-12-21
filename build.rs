fn main() {
    slint_build::compile("ui/painel.slint").expect("falha ao compilar a UI");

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
