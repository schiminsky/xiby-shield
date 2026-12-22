#![windows_subsystem = "windows"]

#[macro_use]
mod idioma;
mod atalhos;
mod bandeja;
mod config;
mod ene;
mod git;
mod gpu_rgb;
mod hardware;
mod layout;
mod memoria;
mod notas;
mod pawnio;
mod razer;
mod rgb;
mod saida_som;
mod sem_admin;
mod smbus;
mod spotify;
mod steam;
mod switch;
mod wsl;

use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};
use std::cell::RefCell;
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, mpsc};
use std::time::Duration;
use sysinfo::{MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, CpuRefreshKind, System};

slint::include_modules!();

/// `painel.exe --diag`: lê tudo uma vez, grava em %APPDATA%\painel\diag.txt e sai.
fn diagnostico(cfg: &config::Config) {
    use std::fmt::Write;
    let mut s = String::new();
    match pawnio::CpuIntel::abrir() {
        Ok(mut c) => {
            c.ler();
            std::thread::sleep(Duration::from_millis(500));
            let l = c.ler();
            let _ = writeln!(s, "CPU: pacote {}°C, núcleo máx {}°C, {:?} W", l.pacote, l.nucleo_max, l.watts);
        }
        Err(e) => {
            let _ = writeln!(s, "CPU: ERRO {e}");
        }
    }
    match nvml_wrapper::Nvml::init() {
        Ok(n) => {
            use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
            if let Ok(d) = n.device_by_index(0) {
                let _ = writeln!(
                    s,
                    "GPU: {:?} {:?}°C uso {:?} power {:?} mW fan {:?}",
                    d.name().ok(),
                    d.temperature(TemperatureSensor::Gpu).ok(),
                    d.utilization_rates().ok().map(|u| u.gpu),
                    d.power_usage().ok(),
                    d.fan_speed(0).ok()
                );
            }
        }
        Err(e) => {
            let _ = writeln!(s, "GPU: ERRO {e}");
        }
    }
    let _ = writeln!(s, "Switch: {:?}", switch::ping(cfg));
    let repos = git::listar(&cfg.pasta_projetos);
    let _ = writeln!(s, "Git: {} repos, {} com erro", repos.len(), repos.iter().filter(|r| r.erro).count());
    for r in repos.iter().take(5) {
        let _ = writeln!(s, "  {} [{}] ±{} ↑{} ↓{}", r.nome, r.branch, r.pendentes, r.frente, r.atras);
    }
    s += &rgb::diagnostico();
    let _ = std::fs::write(config::pasta_dados().join("diag.txt"), s);
}

fn main() -> Result<(), slint::PlatformError> {
    let cfg = config::carregar();
    if std::env::args().any(|a| a == "--diag") {
        diagnostico(&cfg);
        return Ok(());
    }
    if std::env::args().any(|a| a == "--sair") {
        memoria::pedir_saida();
        return Ok(());
    }
    let ui = Painel::new()?;
    idioma::aplicar(&cfg.idioma);
    ui.set_cfg_idioma_idx(match cfg.idioma.as_str() { "pt" => 1, "en" => 2, _ => 0 });

    // Abrir o .exe de novo só traz a janela da cópia que já está rodando
    let w = ui.as_weak();
    let primeira = memoria::instancia_unica(move || {
        let w = w.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = w.upgrade() {
                mostrar(&ui);
            }
        });
    });
    if !primeira {
        return Ok(());
    }
    memoria::ouvir_saida(|| {
        let _ = slint::invoke_from_event_loop(|| {
            let _ = slint::quit_event_loop();
        });
    });

    ui.set_switch_endereco(format!("{}:{}", cfg.switch_ip, cfg.switch_porta).into());
    ui.set_envios(ModelRc::new(VecModel::from(
        cfg.envios.iter().map(|e| Envio { nome: e.nome.clone().into() }).collect::<Vec<_>>(),
    )));


    // componentes desligados nas configurações não sobem nenhuma thread
    let comp = cfg.componentes.clone();
    ui.set_comp_ligado(ModelRc::new(VecModel::from(comp.lista().to_vec())));
    iniciar_sensores(ui.as_weak(), cfg.clone());
    if comp.switch {
        iniciar_switch(&ui, cfg.clone());
    }
    if comp.git {
        iniciar_git(&ui, cfg.clone());
    }
    if comp.perifericos {
        iniciar_rgb(&ui, cfg.clone());
        iniciar_hardware(&ui, &cfg.nomes);
    }
    if comp.postits {
        iniciar_postits(&ui);
    }
    iniciar_bandeja(&ui);
    iniciar_lousa(&ui);
    iniciar_lateral(&ui, &comp);
    let wsl_tx = iniciar_wsl(&ui, &cfg, comp.wsl);
    if comp.jogos {
        iniciar_steam(&ui);
    }
    if comp.spotify {
        spotify::definir_saida(&cfg.spotify_saida);
        iniciar_spotify(&ui);
        iniciar_saidas(&ui, cfg.saidas_visiveis.clone());
    }
    iniciar_config(&ui, cfg.clone(), wsl_tx);
    // tela cheia (F11) fica lembrada em janela.json
    {
        let arq = config::pasta_dados().join("janela.json");
        let cheia = std::fs::read_to_string(&arq).map(|t| t.contains("true")).unwrap_or(false);
        ui.set_tela_cheia(cheia);
        ui.on_tela_cheia_mudou(move |v| {
            let _ = std::fs::write(&arq, serde_json::json!({ "tela_cheia": v }).to_string());
        });
    }
    atalhos::iniciar();

    if std::env::args().any(|a| a == "--bandeja") {
        ficou_escondido();
    } else {
        mostrar(&ui);
    }
    slint::run_event_loop_until_quit()
}

// ------------------------------------------------------------------ lousa
thread_local! {
    static LOUSA: RefCell<Vec<layout::Cx>> = RefCell::new(layout::carregar());
    static MODELO_LOUSA: RefCell<Option<Rc<VecModel<Caixa>>>> = const { RefCell::new(None) };
}

fn para_caixa(c: &layout::Cx) -> Caixa {
    Caixa { x: c.x, y: c.y, w: c.w, h: c.h }
}

/// Copia a disposição atual pro modelo da interface (só as linhas que mudaram).
fn aplicar_lousa(ui: &Painel) {
    LOUSA.with(|l| {
        let l = l.borrow();
        MODELO_LOUSA.with(|m| {
            let mut m = m.borrow_mut();
            let modelo = m.get_or_insert_with(|| {
                let novo = Rc::new(VecModel::from(l.iter().map(para_caixa).collect::<Vec<_>>()));
                ui.set_caixas(ModelRc::from(novo.clone()));
                novo
            });
            for (i, c) in l.iter().enumerate() {
                if modelo.row_data(i).map(|a| (a.x, a.y, a.w, a.h)) != Some((c.x, c.y, c.w, c.h)) {
                    modelo.set_row_data(i, para_caixa(c));
                }
            }
        });
        let (colunas, linhas) = layout::extensao(&l);
        ui.set_lousa_colunas(colunas);
        ui.set_lousa_linhas(linhas);
    });
}

fn iniciar_lousa(ui: &Painel) {
    aplicar_lousa(ui);
    let fraco = ui.as_weak();
    ui.on_mover_caixa(move |i, x, y| {
        let Some(ui) = fraco.upgrade() else { return };
        LOUSA.with(|l| {
            let mut l = l.borrow_mut();
            if (i as usize) < l.len() {
                layout::mover(&mut l, i as usize, x, y);
                layout::salvar(&l);
            }
        });
        aplicar_lousa(&ui);
    });
    let fraco = ui.as_weak();
    ui.on_redimensionar_caixa(move |i, w, h| {
        let Some(ui) = fraco.upgrade() else { return };
        LOUSA.with(|l| {
            let mut l = l.borrow_mut();
            if (i as usize) < l.len() {
                layout::redimensionar(&mut l, i as usize, w, h);
                layout::salvar(&l);
            }
        });
        aplicar_lousa(&ui);
    });
}

// ------------------------------------------------------------------ bandeja
static MOSTRADA: AtomicBool = AtomicBool::new(false);
static PEDIR_GIT: OnceLock<mpsc::Sender<()>> = OnceLock::new();

fn dica_bandeja(cpu: Option<i32>, gpu: Option<u32>) -> String {
    let f = |v: Option<String>| v.unwrap_or_else(|| "—".into());
    format!("Xiby Shield · CPU {}°C · GPU {}°C", f(cpu.map(|c| c.to_string())), f(gpu.map(|g| g.to_string())))
}

fn mostrar(ui: &Painel) {
    let _ = ui.show();
    ui.window().set_minimized(false);
    MOSTRADA.store(true, Ordering::Relaxed);
    atalhos::definir_janela_aberta(true);
    if !bandeja::VISIVEL.swap(true, Ordering::Relaxed) {
        if let Some(tx) = PEDIR_GIT.get() {
            let _ = tx.send(());
        }
    }
}

fn esconder(ui: &Painel) {
    let _ = ui.hide();
    MOSTRADA.store(false, Ordering::Relaxed);
    ficou_escondido();
}

fn ficou_escondido() {
    bandeja::VISIVEL.store(false, Ordering::Relaxed);
    atalhos::definir_janela_aberta(false);
    // espera a janela sumir de vez e devolve a memória livre ao Windows
    slint::Timer::single_shot(Duration::from_secs(3), || {
        if !bandeja::visivel() {
            bandeja::enxugar_memoria();
        }
    });
}

fn iniciar_bandeja(ui: &Painel) {
    // O X da janela manda pra bandeja em vez de fechar
    let w = ui.as_weak();
    ui.window().on_close_requested(move || {
        if let Some(ui) = w.upgrade() {
            esconder(&ui);
        }
        slint::CloseRequestResponse::HideWindow
    });

    let w = ui.as_weak();
    bandeja::criar(move |acao| {
        let Some(ui) = w.upgrade() else { return };
        match acao {
            bandeja::Acao::Alternar if bandeja::visivel() => esconder(&ui),
            bandeja::Acao::Alternar | bandeja::Acao::Abrir => mostrar(&ui),
            bandeja::Acao::Print => atalhos::abrir_recorte(),
            bandeja::Acao::RestaurarLayout => {
                LOUSA.with(|l| *l.borrow_mut() = layout::restaurar());
                aplicar_lousa(&ui);
                mostrar(&ui);
            }
            bandeja::Acao::Sair => {
                let _ = slint::quit_event_loop();
            }
        }
    });

    // Minimizar também pausa as leituras
    let w = ui.as_weak();
    let vigia = slint::Timer::default();
    vigia.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
        let Some(ui) = w.upgrade() else { return };
        if !MOSTRADA.load(Ordering::Relaxed) {
            return;
        }
        let minimizada = ui.window().is_minimized();
        if minimizada && bandeja::visivel() {
            ficou_escondido();
        } else if !minimizada && !bandeja::visivel() {
            mostrar(&ui);
        } else if !minimizada {
            atalhos::definir_janela_aberta(true);
        }
    });
    std::mem::forget(vigia); // vive até o fim do programa
}

fn em_ui(ui: &Weak<Painel>, f: impl FnOnce(Painel) + Send + 'static) {
    let ui = ui.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui.upgrade() {
            f(ui);
        }
    });
}

// ------------------------------------------------------------------ barra lateral
// Ordem dos cards fixos (0 CPU, 1 GPU, 2 Memória, 3 WSL, 4 RAM por app, 5 Switch) em lateral.json.
fn arquivo_lateral() -> std::path::PathBuf {
    config::pasta_dados().join("lateral.json")
}

// 0 CPU, 1 GPU, 2 Memória, 3 WSL, 4 RAM por app, 5 Switch, 6 Periféricos
const PADRAO_LATERAL: [i32; 7] = [0, 1, 2, 6, 4, 3, 5];

fn carregar_lateral() -> Vec<i32> {
    let mut v: Vec<i32> = std::fs::read_to_string(arquivo_lateral()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let mut o = v.clone();
    o.sort();
    // ordem salva de antes dos periféricos: põe eles logo depois da Memória
    if o == (0..6).collect::<Vec<_>>() {
        let p = v.iter().position(|k| *k == 2).map(|p| p + 1).unwrap_or(v.len());
        v.insert(p, 6);
        return v;
    }
    if o == (0..7).collect::<Vec<_>>() { v } else { PADRAO_LATERAL.to_vec() }
}

thread_local! {
    // ordem completa da barra lateral (inclui os desligados) e o que a tela mostra
    static LATERAL: RefCell<Vec<i32>> = RefCell::new(carregar_lateral());
    static LATERAL_LIGADOS: RefCell<[bool; 7]> = const { RefCell::new([true; 7]) };
    static MODELO_LATERAL: RefCell<Option<Rc<VecModel<i32>>>> = const { RefCell::new(None) };
}

/// Manda pra tela só os itens ligados, na ordem salva.
fn aplicar_lateral(ui: &Painel) {
    let visiveis: Vec<i32> = LATERAL.with(|l| {
        LATERAL_LIGADOS.with(|g| l.borrow().iter().copied().filter(|k| g.borrow().get(*k as usize).copied().unwrap_or(true)).collect())
    });
    MODELO_LATERAL.with(|m| {
        let modelo = Rc::new(VecModel::from(visiveis));
        ui.set_ordem_lateral(ModelRc::from(modelo.clone()));
        *m.borrow_mut() = Some(modelo);
    });
}

fn iniciar_lateral(ui: &Painel, comp: &config::Componentes) {
    let l = comp.lista();
    LATERAL_LIGADOS.with(|g| g.borrow_mut().copy_from_slice(&l[..7]));
    aplicar_lateral(ui);
    ui.on_lateral_mover(move |de, para| {
        let (de, para) = (de as usize, para as usize);
        let Some(modelo) = MODELO_LATERAL.with(|m| m.borrow().clone()) else { return };
        if de >= modelo.row_count() || para >= modelo.row_count() || de == para {
            return;
        }
        // a tela só tem os ligados: acha as posições certas na ordem completa
        let k_de = modelo.row_data(de).unwrap_or(-1);
        let k_para = modelo.row_data(para).unwrap_or(-1);
        let k = modelo.remove(de);
        modelo.insert(para, k);
        LATERAL.with(|l| {
            let mut l = l.borrow_mut();
            l.retain(|x| *x != k_de);
            let p = l.iter().position(|x| *x == k_para).unwrap_or(l.len());
            l.insert(if para > de { p + 1 } else { p }, k_de);
            if let Ok(s) = serde_json::to_string(&*l) {
                let _ = std::fs::write(arquivo_lateral(), s);
            }
        });
    });
}

// ------------------------------------------------------------------ wsl
fn iniciar_wsl(ui: &Painel, cfg: &config::Config, ligado: bool) -> mpsc::Sender<wsl::Comando> {
    let (tx, rx) = mpsc::channel();
    let devolver = tx.clone();
    let t = tx.clone();
    ui.on_wsl_liberar(move || {
        let _ = t.send(wsl::Comando::Liberar);
    });
    let t = tx.clone();
    ui.on_wsl_desligar(move || {
        let _ = t.send(wsl::Comando::Desligar);
    });
    let t = tx.clone();
    ui.on_wsl_ligar(move || {
        let _ = t.send(wsl::Comando::Ligar);
    });
    // RAM por app: "fechar" pede pro app fechar (sem /F: ele pode salvar as coisas antes)
    let t = tx.clone();
    ui.on_fechar_app(move |chave| {
        if chave == "wsl" {
            let _ = t.send(wsl::Comando::Desligar);
            return;
        }
        let exes: Vec<String> = chave.split(';').map(String::from).collect();
        std::thread::spawn(move || {
            for e in exes {
                let _ = std::process::Command::new("taskkill.exe").args(["/IM", &e]).creation_flags(git::SEM_JANELA).output();
            }
        });
    });
    ui.on_detalhe_mudou(|d| wsl::detalhe_aberto(d == 3));
    if !ligado {
        return devolver;
    }
    let w = ui.as_weak();
    wsl::iniciar(cfg.wsl_desligar_min, rx, move |e| {
        em_ui(&w, move |ui| {
            let gb = |mb: u64| format!("{:.1} GB", mb as f64 / 1024.0);
            ui.set_wsl_ligado(e.ligado);
            ui.set_wsl_txt(gb(e.usado_mb).into());
            ui.set_wsl_limite(tx!("de {} reservados", "of {} reserved", gb(e.limite_mb)).replace(".0 GB", " GB").into());
            ui.set_wsl_fracao(if e.ligado && e.limite_mb > 0 { e.usado_mb as f32 / e.limite_mb as f32 } else { 0.0 });
            ui.set_wsl_status(e.texto.into());
            guardar(5, e.usado_mb as f32 / 1024.0);
            guardar(6, e.cpu.min(100.0));
            ui.set_wsl_graf_ram(caminho(5, 0.0, (e.limite_mb as f32 / 1024.0).max(1.0)));
            ui.set_wsl_graf_cpu(caminho(6, 0.0, 100.0));
            ui.set_wsl_cpu(format!("{:.0}%", e.cpu).into());
            ui.set_wsl_desliga(e.desliga_em.into());
            if let Some(p) = e.procs {
                ui.set_wsl_procs(ModelRc::new(VecModel::from(
                    p.into_iter().map(|(n, mb)| Par { nome: n.into(), valor: format!("{mb} MB").into(), ok: true }).collect::<Vec<_>>(),
                )));
            }
        });
    });
    devolver
}

// ------------------------------------------------------------------ configurações
const WSL_MIN: [u64; 5] = [0, 5, 15, 30, 60];

fn iniciar_config(ui: &Painel, cfg: config::Config, wsl_tx: mpsc::Sender<wsl::Comando>) {
    let cfg = Rc::new(RefCell::new(cfg));
    let saidas: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let wi = WSL_MIN.iter().position(|m| *m == cfg.borrow().wsl_desligar_min).unwrap_or(2);
    ui.set_cfg_wsl_idx(wi as i32);

    // lista as saídas de som toda vez que o painel abre (podem ter mudado)
    {
        let (c, sd, w) = (cfg.clone(), saidas.clone(), ui.as_weak());
        ui.on_cfg_abrir(move || {
            let Some(ui) = w.upgrade() else { return };
            let mut nomes = vec![tx!("Padrão do Windows", "Windows default").to_string()];
            let filtro: Vec<String> = c.borrow().saidas_visiveis.iter().map(|f| f.to_lowercase()).collect();
            nomes.extend(spotify::saidas().into_iter().filter(|n| filtro.is_empty() || filtro.iter().any(|f| n.to_lowercase().contains(f))));
            let atual = c.borrow().spotify_saida.clone();
            let idx = if atual.is_empty() { 0 } else { nomes.iter().position(|n| *n == atual).unwrap_or(0) };
            ui.set_cfg_saidas(ModelRc::new(VecModel::from(nomes.iter().map(|n| SharedString::from(n.as_str())).collect::<Vec<_>>())));
            ui.set_cfg_saida_idx(idx as i32);
            *sd.borrow_mut() = nomes;
        });
    }
    {
        let (c, sd) = (cfg.clone(), saidas.clone());
        ui.on_cfg_saida(move |i| {
            let nome = if i <= 0 { String::new() } else { sd.borrow().get(i as usize).cloned().unwrap_or_default() };
            spotify::definir_saida(&nome);
            c.borrow_mut().spotify_saida = nome;
            config::salvar(&c.borrow());
        });
    }
    {
        let c = cfg.clone();
        ui.on_cfg_wsl(move |i| {
            let m = WSL_MIN.get(i.max(0) as usize).copied().unwrap_or(15);
            c.borrow_mut().wsl_desligar_min = m;
            config::salvar(&c.borrow());
            let _ = wsl_tx.send(wsl::Comando::Tempo(m));
        });
    }
    // abrir com o Windows = a tarefa agendada "Xiby Shield" ligada ou desligada
    {
        let w = ui.as_weak();
        std::thread::spawn(move || {
            let saida = std::process::Command::new("schtasks.exe")
                .args(["/query", "/tn", "Xiby Shield", "/fo", "LIST"])
                .creation_flags(git::SEM_JANELA)
                .output();
            let ligado = match saida {
                Ok(o) if o.status.success() => {
                    let t = String::from_utf8_lossy(&o.stdout).to_lowercase();
                    !(t.contains("desabilit") || t.contains("disabled"))
                }
                _ => false,
            };
            em_ui(&w, move |ui| ui.set_cfg_iniciar_windows(ligado));
        });
    }
    ui.on_cfg_iniciar_windows_mudou(move |v| {
        std::thread::spawn(move || {
            let _ = std::process::Command::new("schtasks.exe")
                .args(["/change", "/tn", "Xiby Shield", if v { "/enable" } else { "/disable" }])
                .creation_flags(git::SEM_JANELA)
                .output();
        });
    });
    {
        let w = ui.as_weak();
        ui.on_cfg_restaurar_layout(move || {
            let Some(ui) = w.upgrade() else { return };
            LOUSA.with(|l| *l.borrow_mut() = layout::restaurar());
            aplicar_lousa(&ui);
        });
    }
    {
        let (c, w) = (cfg.clone(), ui.as_weak());
        ui.on_comp_mudou(move |i, v| {
            let Some(ui) = w.upgrade() else { return };
            c.borrow_mut().componentes.definir(i as usize, v);
            config::salvar(&c.borrow());
            let lista = c.borrow().componentes.lista();
            ui.set_comp_ligado(ModelRc::new(VecModel::from(lista.to_vec())));
            LATERAL_LIGADOS.with(|g| g.borrow_mut().copy_from_slice(&lista[..7]));
            aplicar_lateral(&ui);
            ui.set_comp_reiniciar(true);
        });
    }
    // reinicia o app (o novo sobe já elevado, porque herda do atual) e este fecha
    ui.on_reiniciar(|| {
        if let Ok(exe) = std::env::current_exe() {
            let cmd = format!("ping -n 2 127.0.0.1 >nul & start \"\" \"{}\"", exe.display());
            let _ = std::process::Command::new("cmd.exe").args(["/c", &cmd]).creation_flags(git::SEM_JANELA).spawn();
        }
        let _ = slint::quit_event_loop();
    });
    {
        let (c, w) = (cfg.clone(), ui.as_weak());
        ui.on_cfg_idioma(move |i| {
            let escolha = match i { 1 => "pt", 2 => "en", _ => "" };
            c.borrow_mut().idioma = escolha.into();
            config::salvar(&c.borrow());
            idioma::aplicar(escolha);
            // a lista de saídas tem o "Padrão do Windows" montado aqui no Rust
            if let Some(ui) = w.upgrade() {
                ui.invoke_cfg_abrir();
            }
        });
    }
    ui.on_cfg_abrir_pasta(|| {
        let _ = std::process::Command::new("explorer.exe").arg(config::pasta_dados()).creation_flags(git::SEM_JANELA).spawn();
    });
}

// ------------------------------------------------------------------ saída de som do Windows
thread_local! {
    static SP_ITENS: RefCell<Option<Rc<VecModel<SpItem>>>> = const { RefCell::new(None) };
    static SAIDAS: RefCell<Vec<saida_som::Aparelho>> = const { RefCell::new(Vec::new()) };
}

fn mostrar_saidas(ui: &Painel, lista: Vec<saida_som::Aparelho>) {
    let tipo = lista.iter().find(|a| a.padrao).map(|a| saida_som::tipo(&a.nome)).unwrap_or(0);
    ui.set_saida_tipo(tipo);
    ui.set_saidas(ModelRc::new(VecModel::from(
        lista.iter().map(|a| SaidaSom { nome: a.nome.clone().into(), tipo: saida_som::tipo(&a.nome), ativa: a.padrao }).collect::<Vec<_>>(),
    )));
    SAIDAS.with(|s| *s.borrow_mut() = lista);
}

fn iniciar_saidas(ui: &Painel, filtro: Vec<String>) {
    let filtro: Vec<String> = filtro.into_iter().map(|f| f.to_lowercase()).collect();
    let (tx, rx) = mpsc::channel::<Option<String>>();
    // uma thread só pro áudio do Windows (COM): lista de tempos em tempos e troca quando pedido
    let w = ui.as_weak();
    std::thread::Builder::new()
        .name("saidas".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut ultima: Vec<saida_som::Aparelho> = Vec::new();
            loop {
                let pedido = rx.recv_timeout(if bandeja::visivel() { Duration::from_secs(3) } else { Duration::from_secs(30) });
                if let Ok(Some(id)) = &pedido {
                    saida_som::definir_padrao(id);
                }
                if matches!(pedido, Err(mpsc::RecvTimeoutError::Disconnected)) {
                    break;
                }
                let lista: Vec<saida_som::Aparelho> = saida_som::listar()
                    .into_iter()
                    .filter(|a| filtro.is_empty() || filtro.iter().any(|f| a.nome.to_lowercase().contains(f)))
                    .collect();
                if lista != ultima {
                    ultima = lista.clone();
                    em_ui(&w, move |ui| mostrar_saidas(&ui, lista));
                }
            }
        })
        .ok();
    let _ = tx.send(None);
    let t = tx.clone();
    ui.on_saidas_abrir(move || {
        let _ = t.send(None);
    });
    ui.on_escolher_saida(move |i| {
        if let Some(id) = SAIDAS.with(|s| s.borrow().get(i.max(0) as usize).map(|a| a.id.clone())) {
            let _ = tx.send(Some(id));
        }
    });
}

// ------------------------------------------------------------------ spotify
fn mmss(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

fn iniciar_spotify(ui: &Painel) {
    use spotify::Comando as C;
    let (tx, rx) = mpsc::channel::<C>();
    macro_rules! enviar {
        ($cb:ident, |$($a:ident),*| $c:expr) => {{
            let t = tx.clone();
            ui.$cb(move |$($a),*| {
                let _ = t.send($c);
            });
        }};
    }
    enviar!(on_sp_entrar, | | C::Entrar);
    enviar!(on_sp_sair, | | C::Sair);
    enviar!(on_sp_tocar_pausar, | | C::TocarPausar);
    enviar!(on_sp_anterior, | | C::Anterior);
    enviar!(on_sp_proxima, | | C::Proxima);
    enviar!(on_sp_volume_mudou, |v| C::Volume(v.round().clamp(0.0, 100.0) as u8));
    enviar!(on_sp_aleatorio_mudou, |b| C::Aleatorio(b));
    enviar!(on_sp_playlist, |i| C::Playlist(i.max(0) as usize));
    enviar!(on_sp_buscar, |q| C::Buscar(q.to_string()));
    enviar!(on_sp_tocar_resultado, |i| C::TocarResultado(i.max(0) as usize));
    enviar!(on_sp_trazer, | | C::TrazerPraCa);
    enviar!(on_sp_pular, |f| C::Pular(f.clamp(0.0, 1.0)));
    enviar!(on_sp_repetir_mudou, |b| C::Repetir(b));
    enviar!(on_sp_gaveta, |a| C::Gaveta(a));
    enviar!(on_sp_web_entrar, |id| C::EntrarWeb(id.to_string()));
    ui.on_sp_web_painel(|| {
        let _ = std::process::Command::new("explorer.exe").arg("https://developer.spotify.com/dashboard").creation_flags(git::SEM_JANELA).spawn();
    });
    enviar!(on_sp_item_gaveta, |a, i| C::ItemGaveta(a, i.max(0) as usize));

    let w = ui.as_weak();
    spotify::iniciar(rx, move |e| {
        em_ui(&w, move |ui| match e {
            spotify::Evento::Login { logado, texto } => {
                ui.set_sp_logado(logado);
                ui.set_sp_status(texto.into());
            }
            spotify::Evento::Tocando(t) => match t {
                Some(t) => {
                    ui.set_sp_tem_musica(true);
                    ui.set_sp_musica(t.musica.into());
                    ui.set_sp_artista(t.artista.into());
                    ui.set_sp_tocando(t.tocando);
                    ui.set_sp_fracao(if t.duracao_ms > 0 { t.progresso_ms as f32 / t.duracao_ms as f32 } else { 0.0 });
                    ui.set_sp_tempo(format!("{} / {}", mmss(t.progresso_ms), mmss(t.duracao_ms)).into());
                    ui.set_sp_atual(mmss(t.progresso_ms).into());
                    ui.set_sp_total(mmss(t.duracao_ms).into());
                    ui.set_sp_repetir(t.repetir);
                    ui.set_sp_volume(t.volume as f32);
                    ui.set_sp_aleatorio(t.aleatorio);
                    ui.set_sp_aqui(t.aqui);
                }
                None => {
                    ui.set_sp_tem_musica(false);
                    ui.set_sp_tocando(false);
                    ui.set_sp_artista("".into());
                    ui.set_sp_fracao(0.0);
                    ui.set_sp_tempo("".into());
                    ui.set_sp_atual("".into());
                    ui.set_sp_total("".into());
                    ui.set_sp_aqui(false);
                }
            },
            spotify::Evento::Capa(c) => {
                ui.set_sp_tem_capa(c.is_some());
                ui.set_sp_capa(c.map(slint::Image::from_rgba8).unwrap_or_default());
            }
            spotify::Evento::Playlists(n) => {
                ui.set_sp_playlists(ModelRc::new(VecModel::from(n.into_iter().map(SharedString::from).collect::<Vec<_>>())));
            }
            spotify::Evento::Gaveta { aba, itens, aviso } => {
                // resposta de outra aba (o usuário já trocou): ignora
                if aba != ui.get_sp_aba() {
                    return;
                }
                let m = Rc::new(VecModel::from(
                    itens
                        .into_iter()
                        .map(|(nome, sub, atual)| SpItem { nome: nome.into(), sub: sub.into(), capa: Default::default(), tem_capa: false, atual })
                        .collect::<Vec<_>>(),
                ));
                SP_ITENS.with(|x| *x.borrow_mut() = Some(m.clone()));
                ui.set_sp_itens(ModelRc::from(m));
                ui.set_sp_aviso(aviso.into());
            }
            spotify::Evento::Web { ligado, id, texto } => {
                ui.set_sp_web_ligado(ligado);
                ui.set_sp_web_id(id.into());
                ui.set_sp_web_texto(texto.into());
            }
            spotify::Evento::GavetaCapas { aba, capas } => {
                if aba != ui.get_sp_aba() {
                    return;
                }
                SP_ITENS.with(|x| {
                    if let Some(m) = x.borrow().as_ref() {
                        for (i, c) in capas.into_iter().enumerate() {
                            if let (Some(c), Some(mut it)) = (c, m.row_data(i)) {
                                it.capa = slint::Image::from_rgba8(c);
                                it.tem_capa = true;
                                m.set_row_data(i, it);
                            }
                        }
                    }
                });
            }
        });
    });
}

// ------------------------------------------------------------------ jogos (steam)
fn iniciar_steam(ui: &Painel) {
    // a única opção do card fica em steam.json
    let arq = config::pasta_dados().join("steam.json");
    let fechar = std::fs::read_to_string(&arq)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("fechar_ao_sair").and_then(|b| b.as_bool()))
        .unwrap_or(true);
    ui.set_steam_fechar_ao_sair(fechar);

    let (tx, rx) = mpsc::channel();
    let t = tx.clone();
    ui.on_jogar(move |id| {
        let _ = t.send(steam::Comando::Jogar(id as u32));
    });
    let t = tx.clone();
    ui.on_steam_abrir(move || {
        let _ = t.send(steam::Comando::AbrirSteam);
    });
    let t = tx.clone();
    ui.on_steam_fechar(move || {
        let _ = t.send(steam::Comando::FecharSteam);
    });
    ui.on_steam_fechar_ao_sair_mudou(move |v| {
        let _ = std::fs::write(&arq, serde_json::json!({ "fechar_ao_sair": v }).to_string());
        let _ = tx.send(steam::Comando::FecharAoSair(v));
    });

    let w = ui.as_weak();
    steam::iniciar(fechar, rx, move |e| {
        // as capas são decodificadas aqui (fora da interface) e já reduzidas
        let jogos = e.jogos.map(|l| {
            l.into_iter()
                .map(|j| (j.appid, j.nome, j.capa.as_deref().and_then(steam::carregar_capa)))
                .collect::<Vec<_>>()
        });
        em_ui(&w, move |ui| {
            if let Some(l) = jogos {
                let v: Vec<Jogo> = l
                    .into_iter()
                    .map(|(appid, nome, capa)| Jogo {
                        appid: appid as i32,
                        nome: nome.into(),
                        tem_capa: capa.is_some(),
                        capa: capa.map(slint::Image::from_rgba8).unwrap_or_default(),
                    })
                    .collect();
                ui.set_jogos(ModelRc::new(VecModel::from(v)));
            }
            ui.set_steam_aberta(e.aberta);
            ui.set_steam_jogando(e.jogando as i32);
            ui.set_steam_status(e.texto.into());
        });
    });
}

// ------------------------------------------------------------------ histórico (gráficos de 5 min)
// 0 CPU temp, 1 CPU uso, 2 GPU temp, 3 GPU uso, 4 memória (GB), 5 WSL RAM (GB), 6 WSL CPU
const PONTOS: usize = 150; // 5 min a cada 2 s
thread_local! {
    static HIST: RefCell<[std::collections::VecDeque<f32>; 7]> = RefCell::new(Default::default());
}

fn guardar(i: usize, v: f32) {
    HIST.with(|h| {
        let mut h = h.borrow_mut();
        h[i].push_back(v);
        while h[i].len() > PONTOS {
            h[i].pop_front();
        }
    });
}

/// Linha do gráfico em comandos de Path (caixa 300 x 60), da direita pra esquerda.
fn caminho(i: usize, min: f32, max: f32) -> SharedString {
    HIST.with(|h| {
        let h = h.borrow();
        let v = &h[i];
        if v.len() < 2 {
            return SharedString::from("M 0 58 L 300 58");
        }
        let passo = 300.0 / (PONTOS - 1) as f32;
        let x0 = 300.0 - (v.len() - 1) as f32 * passo;
        let mut s = String::with_capacity(v.len() * 12);
        for (k, val) in v.iter().enumerate() {
            let y = 58.0 - ((val - min) / (max - min).max(0.001)).clamp(0.0, 1.0) * 56.0;
            s += &format!("{} {:.1} {:.1} ", if k == 0 { "M" } else { "L" }, x0 + k as f32 * passo, y);
        }
        SharedString::from(s)
    })
}

fn min_max(i: usize) -> Option<(f32, f32)> {
    HIST.with(|h| {
        let h = h.borrow();
        let v = &h[i];
        (!v.is_empty()).then(|| (v.iter().cloned().fold(f32::MAX, f32::min), v.iter().cloned().fold(f32::MIN, f32::max)))
    })
}

/// Nome amigável de um executável (agrupa os processos do mesmo app).
fn nome_app(exe: &str) -> String {
    let e = exe.trim_end_matches(".exe");
    match e {
        "msedge" => "Edge".into(),
        "steam" | "steamwebhelper" | "steamservice" => "Steam".into(),
        "vmmemwsl" | "vmmem" => "WSL".into(),
        "claude" => "Claude".into(),
        "discord" => "Discord".into(),
        "xiby-shield" => "Xiby Shield".into(),
        "msedgewebview2" => "WebView2".into(),
        "explorer" => "Explorer".into(),
        "msmpeng" => "Defender".into(),
        _ => {
            let mut c = e.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

// ------------------------------------------------------------------ sensores
fn iniciar_sensores(ui: Weak<Painel>, cfg: config::Config) {
    std::thread::Builder::new()
        .name("sensores".into())
        .stack_size(512 * 1024)
        .spawn(move || {
            let comp = cfg.componentes.clone();
            let mut cpu = if comp.cpu { pawnio::CpuIntel::abrir() } else { Err(tx!("desligado nas configurações", "turned off in settings").to_string()) };
            let nvml = if comp.gpu { nvml_wrapper::Nvml::init().ok() } else { None };
            // a lista de processos é a parte mais cara: só com Memória ou RAM por app ligados
            let ler_processos = comp.memoria || comp.ram_apps;
            let mut sys = System::new_with_specifics(
                RefreshKind::nothing()
                    .with_cpu(CpuRefreshKind::nothing().with_usage())
                    .with_memory(MemoryRefreshKind::nothing().with_ram()),
            )
            .expect("sysinfo");
            sys.refresh_cpu_usage();
            let cpu_nome = sys
                .cpus()
                .first()
                .map(|c| c.brand().trim().replace("12th Gen ", "").replace("Intel(R) Core(TM) ", ""))
                .unwrap_or_default();
            let meu_pid = sysinfo::get_current_pid().ok();
            let gpu_nome_nvml = nvml
                .as_ref()
                .and_then(|n| n.device_by_index(0).ok())
                .and_then(|d| d.name().ok())
                .map(|n| n.replace("NVIDIA GeForce ", ""))
                .unwrap_or_default();
            let nomes_monitorados: std::collections::HashSet<String> =
                cfg.apps.iter().flat_map(|g| g.processos.iter().map(|n| n.to_lowercase())).collect();
            let mut volta = 0u64;
            let mut ultimo_enxugar = std::time::Instant::now();

            loop {
                // Espera o intervalo, mas acorda na hora se a janela abrir ou fechar
                let estava = bandeja::visivel();
                let espera = if estava { cfg.intervalo_sensores_ms } else { 10_000 };
                let mut t = 0;
                while t < espera && bandeja::visivel() == estava {
                    std::thread::sleep(Duration::from_millis(250));
                    t += 250;
                }

                if !bandeja::visivel() {
                    // Escondido: só as duas temperaturas, para o texto do ícone da bandeja
                    let c = cpu.as_mut().ok().map(|c| c.ler().pacote);
                    let g = nvml.as_ref().and_then(|n| {
                        use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
                        n.device_by_index(0).ok()?.temperature(TemperatureSensor::Gpu).ok()
                    });
                    let texto = dica_bandeja(c, g);
                    let _ = slint::invoke_from_event_loop(move || bandeja::dica(&texto));
                    if ultimo_enxugar.elapsed() > Duration::from_secs(300) {
                        bandeja::enxugar_memoria();
                        ultimo_enxugar = std::time::Instant::now();
                    }
                    continue;
                }
                volta += 1;

                // CPU
                let (cpu_ok, cpu_erro, leitura) = match &mut cpu {
                    Ok(c) => (true, String::new(), Some(c.ler())),
                    Err(e) => (false, e.clone(), None),
                };
                sys.refresh_cpu_usage();
                let cpu_uso = sys.global_cpu_usage();

                // GPU
                let gpu = nvml.as_ref().and_then(|n| {
                    use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
                    let d = n.device_by_index(0).ok()?;
                    Some((
                        d.temperature(TemperatureSensor::Gpu).ok()? as i32,
                        d.utilization_rates().ok().map(|u| u.gpu).unwrap_or(0),
                        d.memory_info().ok().map(|m| (m.used >> 20, m.total >> 20)).unwrap_or((0, 0)),
                        d.power_usage().ok().map(|mw| mw as f32 / 1000.0),
                        d.fan_speed(0).ok(),
                    ))
                });

                // GPU: limite de consumo e clocks (pra janela de detalhes)
                let gpu_extra = nvml.as_ref().and_then(|n| {
                    use nvml_wrapper::enum_wrappers::device::Clock;
                    let d = n.device_by_index(0).ok()?;
                    Some((
                        d.enforced_power_limit().ok().map(|mw| mw / 1000),
                        d.clock_info(Clock::Graphics).ok(),
                        d.clock_info(Clock::Memory).ok(),
                        d.memory_info().ok().map(|m| m.used as f32 / m.total.max(1) as f32).unwrap_or(0.0),
                    ))
                });

                // RAM
                sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
                let usada = sys.used_memory() as f64 / 1_073_741_824.0;
                let total = sys.total_memory() as f64 / 1_073_741_824.0;

                // Processos: a cada 2 voltas (é a parte mais cara)
                let mut apps: Option<Vec<AppRam>> = None;
                let mut top: Option<Vec<(String, u64, Vec<String>)>> = None;
                let mut painel_mb = None;
                if ler_processos && volta % 2 == 1 {
                    // Só os nomes vêm do sysinfo; a memória é a "privada em uso", a mesma
                    // coluna "Memória" do Gerenciador de Tarefas (o working set somado infla
                    // apps com muitos processos, como Steam e Edge).
                    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
                    let mut soma: HashMap<String, u64> = HashMap::new();
                    // todos os apps (pra janela de detalhes): nome amigável -> (bytes, executáveis)
                    let mut todos: HashMap<String, (u64, Vec<String>)> = HashMap::new();
                    for (pid, p) in sys.processes() {
                        let nome = p.name().to_string_lossy().to_lowercase();
                        let b = memoria::privada_em_uso(pid.as_u32()).unwrap_or(0);
                        if nomes_monitorados.contains(&nome) {
                            *soma.entry(nome.clone()).or_default() += b;
                        }
                        let e = todos.entry(nome_app(&nome)).or_default();
                        e.0 += b;
                        if !e.1.contains(&nome) {
                            e.1.push(nome);
                        }
                    }
                    // a VM do WSL não mostra memória "privada": usa o conjunto de trabalho dela
                    if let Some(w) = todos.get_mut("WSL") {
                        w.0 = sys
                            .processes()
                            .iter()
                            .filter(|(_, p)| p.name().to_string_lossy().to_lowercase().starts_with("vmmem"))
                            .map(|(pid, _)| memoria::conjunto_trabalho(pid.as_u32()).unwrap_or(0))
                            .sum();
                    }
                    let mut v: Vec<(String, u64, Vec<String>)> = todos.into_iter().map(|(n, (b, e))| (n, b >> 20, e)).collect();
                    v.sort_by(|a, b| b.1.cmp(&a.1));
                    v.truncate(8);
                    let sem_grupos = cfg.apps.is_empty();
                    let quatro: Vec<AppRam> = v.iter().take(4).map(|(n, mb, _)| AppRam { nome: n.clone().into(), mb: *mb as i32, limite: v.first().map(|x| x.1 as i32).unwrap_or(1), alerta: false }).collect();
                    top = Some(v);
                    apps = Some(if sem_grupos { quatro } else {
                        cfg.apps
                            .iter()
                            .map(|g| {
                                let mb = g.processos.iter().map(|n| soma.get(&n.to_lowercase()).copied().unwrap_or(0)).sum::<u64>() >> 20;
                                AppRam { nome: g.nome.clone().into(), mb: mb as i32, limite: g.limite_mb as i32, alerta: g.limite_mb > 0 && mb > g.limite_mb }
                            })
                            .collect()
                    });
                    painel_mb = meu_pid.and_then(|pid| memoria::privada_em_uso(pid.as_u32())).map(|b| b >> 20);
                }

                let cpu_nome = cpu_nome.clone();
                let gpu_nome = if !cfg.nomes.gpu.trim().is_empty() {
                    cfg.nomes.gpu.clone()
                } else if !gpu_nome_nvml.is_empty() {
                    gpu_nome_nvml.clone()
                } else {
                    tx!("Placa de vídeo", "Graphics card")
                };
                let texto_dica = dica_bandeja(leitura.as_ref().map(|l| l.pacote), gpu.map(|g| g.0 as u32));
                let limites: HashMap<String, u64> = cfg.apps.iter().map(|g| (g.nome.clone(), g.limite_mb)).collect();
                let tjmax = cpu.as_ref().map(|c| c.tjmax()).unwrap_or(100);
                let fisicos = System::physical_core_count().unwrap_or(0);
                em_ui(&ui, move |ui| {
                    // ---- janelas de detalhe
                    if let Some(l) = &leitura {
                        guardar(0, l.pacote as f32);
                        // com hyper-threading, dois processadores lógicos são o mesmo núcleo
                        let n = &l.nucleos;
                        let por_nucleo: Vec<i32> = if fisicos > 0 && n.len() == fisicos * 2 { n.chunks(2).map(|c| c[0].max(c[1])).collect() } else { n.clone() };
                        ui.set_cpu_nucleos(ModelRc::new(VecModel::from(por_nucleo)));
                    }
                    guardar(1, cpu_uso);
                    ui.set_cpu_graf_t(caminho(0, 20.0, 100.0));
                    ui.set_cpu_graf_u(caminho(1, 0.0, 100.0));
                    if let Some((mi, ma)) = min_max(0) {
                        ui.set_cpu_min_max(tx!("máx {ma:.0}° · mín {mi:.0}° · limite {tjmax}°", "max {ma:.0}° · min {mi:.0}° · limit {tjmax}°").into());
                    }
                    if let Some((t, uso, _, _, _)) = gpu {
                        guardar(2, t as f32);
                        guardar(3, uso as f32);
                        ui.set_gpu_graf_t(caminho(2, 20.0, 100.0));
                        ui.set_gpu_graf_u(caminho(3, 0.0, 100.0));
                    }
                    if let Some((lim, cg, cm, vf)) = gpu_extra {
                        ui.set_gpu_limite(lim.map(|l| format!("{l} W")).unwrap_or("—".into()).into());
                        ui.set_gpu_clock(format!("{} / {} MHz", cg.unwrap_or(0), cm.unwrap_or(0)).into());
                        ui.set_gpu_vram_fracao(vf);
                    }
                    guardar(4, usada as f32);
                    ui.set_mem_graf(caminho(4, 0.0, total as f32));
                    ui.set_mem_livre(format!("{:.1}", (total - usada).max(0.0)).into());
                    ui.set_mem_usada(format!("{usada:.1}").into());
                    if let Some(v) = top {
                        let cores = [Color::from_rgb_u8(0x58, 0xa6, 0xff), Color::from_rgb_u8(0x3d, 0xdc, 0x4a), Color::from_rgb_u8(0xa3, 0x71, 0xf7), Color::from_rgb_u8(0xe3, 0xb3, 0x41)];
                        let total_mb = (total * 1024.0) as f32;
                        let mut partes: Vec<ParteMem> = v.iter().take(4).enumerate().map(|(i, (n, mb, _))| ParteMem {
                            nome: n.clone().into(),
                            texto: if *mb >= 1024 { format!("{:.1} GB", *mb as f32 / 1024.0) } else { format!("{mb} MB") }.into(),
                            fracao: *mb as f32 / total_mb,
                            cor: cores[i],
                        }).collect();
                        let usado_top: f32 = v.iter().take(4).map(|x| x.1 as f32).sum();
                        let outros = (usada as f32 * 1024.0 - usado_top).max(0.0);
                        partes.push(ParteMem { nome: tx!("sistema e outros", "system and others").into(), texto: format!("{:.1} GB", outros / 1024.0).into(), fracao: outros / total_mb, cor: Color::from_rgb_u8(0x3a, 0x3f, 0x47) });
                        ui.set_mem_partes(ModelRc::new(VecModel::from(partes)));
                        let acima = v.iter().filter(|(n, mb, _)| limites.get(n).is_some_and(|l| *l > 0 && mb > l)).count();
                        ui.set_ram_maior(v.first().map(|x| x.0.clone()).unwrap_or_default().into());
                        ui.set_ram_acima(acima as i32);
                        ui.set_ram_soma(format!("{:.1} GB", v.iter().map(|x| x.1).sum::<u64>() as f32 / 1024.0).into());
                        ui.set_apps_top(ModelRc::new(VecModel::from(
                            v.into_iter()
                                .map(|(n, mb, exes)| {
                                    let lim = limites.get(&n).copied().unwrap_or(0);
                                    AppTop {
                                        alerta: lim > 0 && mb > lim,
                                        limite: lim as i32,
                                        mb: mb as i32,
                                        chave: if n == "WSL" { "wsl".into() } else { exes.join(";").into() },
                                        nome: n.into(),
                                    }
                                })
                                .collect::<Vec<_>>(),
                        )));
                    }

                    bandeja::dica(&texto_dica);
                    ui.set_cpu_nome(cpu_nome.into());
                    ui.set_cpu_ok(cpu_ok);
                    ui.set_cpu_erro(cpu_erro.into());
                    if let Some(l) = leitura {
                        ui.set_cpu_temp(l.pacote);
                        ui.set_cpu_core_max(l.nucleo_max);
                        ui.set_cpu_watts(l.watts.map(|w| format!("{w:.0} W")).unwrap_or("—".into()).into());
                    }
                    ui.set_cpu_uso(format!("{cpu_uso:.0}%").into());

                    ui.set_gpu_ok(gpu.is_some());
                    ui.set_gpu_nome(gpu_nome.into());
                    if let Some((t, uso, (vu, vt), w, fan)) = gpu {
                        ui.set_gpu_temp(t);
                        ui.set_gpu_uso(format!("{uso}%").into());
                        ui.set_gpu_vram(format!("{:.1}/{:.0} GB", vu as f32 / 1024.0, vt as f32 / 1024.0).into());
                        ui.set_gpu_watts(w.map(|w| format!("{w:.0} W")).unwrap_or("—".into()).into());
                        ui.set_gpu_fan(fan.map(|f| format!("{f}%")).unwrap_or("—".into()).into());
                    }

                    ui.set_ram_txt(format!("{usada:.1} GB").into());
                    ui.set_ram_total(tx!("em uso de {total:.0} GB", "in use of {total:.0} GB").into());
                    ui.set_ram_fracao((usada / total.max(0.1)) as f32);
                    if let Some(a) = apps {
                        ui.set_apps(ModelRc::new(VecModel::from(a)));
                    }
                    if let Some(mb) = painel_mb {
                        ui.set_painel_ram(format!("{mb} MB").into());
                    }
                });
            }
        })
        .expect("thread sensores");
}

// ------------------------------------------------------------------ switch
/// Últimos envios pro Switch (arquivo, quando, deu certo), em envios.json.
fn carregar_envios() -> Vec<(String, String, bool)> {
    std::fs::read_to_string(config::pasta_dados().join("envios.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn mostrar_envios(ui: &Painel, v: &[(String, String, bool)]) {
    let hoje = hora_agora().0;
    ui.set_switch_envios_hoje(v.iter().filter(|e| e.1.starts_with(&hoje)).count() as i32);
    ui.set_switch_historico(ModelRc::new(VecModel::from(
        v.iter()
            .take(6)
            .map(|(n, q, ok)| {
                let quando = q.strip_prefix(&hoje).map(|h| h.trim().to_string()).unwrap_or_else(|| q.split(' ').next().unwrap_or("").to_string());
                Par { nome: n.clone().into(), valor: format!("{} · {}", if *ok { "ok" } else { "falhou" }, quando).into(), ok: *ok }
            })
            .collect::<Vec<_>>(),
    )));
}

/// ("dd/mm/aaaa", "hh:mm") no horário local.
fn hora_agora() -> (String, String) {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    (format!("{:02}/{:02}/{}", t.wDay, t.wMonth, t.wYear), format!("{:02}:{:02}", t.wHour, t.wMinute))
}

/// Janela "Abrir" do Windows; devolve o arquivo escolhido.
fn escolher_arquivo() -> Option<std::path::PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OPENFILENAMEW};
    let mut buf = vec![0u16; 1024];
    let filtro: Vec<u16> = tx!("Homebrew e jogos (*.nro;*.nsp;*.xci;*.zip)\0*.nro;*.nsp;*.xci;*.zip\0Todos os arquivos\0*.*\0\0", "Homebrew and games (*.nro;*.nsp;*.xci;*.zip)\0*.nro;*.nsp;*.xci;*.zip\0All files\0*.*\0\0").encode_utf16().collect();
    let titulo: Vec<u16> = tx!("Enviar pro Switch\0", "Send to Switch\0").encode_utf16().collect();
    let mut o: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    o.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    o.lpstrFilter = filtro.as_ptr();
    o.lpstrFile = buf.as_mut_ptr();
    o.nMaxFile = buf.len() as u32;
    o.lpstrTitle = titulo.as_ptr();
    o.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;
    if unsafe { GetOpenFileNameW(&mut o) } == 0 {
        return None;
    }
    let fim = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(std::path::PathBuf::from(String::from_utf16_lossy(&buf[..fim])))
}

fn iniciar_switch(ui: &Painel, cfg: config::Config) {
    let historico = std::sync::Arc::new(std::sync::Mutex::new(carregar_envios()));
    mostrar_envios(ui, &historico.lock().unwrap());
    let fraco = ui.as_weak();

    // "Enviar arquivo…": escolhe e manda por FTP numa thread (a janela de arquivo trava a thread dela)
    {
        let (cfg, w, hist) = (cfg.clone(), fraco.clone(), historico.clone());
        ui.on_switch_enviar_arquivo(move || {
            let (cfg, w, hist) = (cfg.clone(), w.clone(), hist.clone());
            std::thread::spawn(move || {
                let Some(local) = escolher_arquivo() else { return };
                let nome = local.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let remoto = switch::destino(&local);
                em_ui(&w, {
                    let nome = nome.clone();
                    move |ui| ui.set_switch_status(tx!("enviando {nome}…", "sending {nome}…").into())
                });
                let e = config::EnvioRapido { nome: nome.clone(), local: local.to_string_lossy().into(), remoto: remoto.clone() };
                let r = switch::enviar(&cfg, &e);
                let (dia, hora) = hora_agora();
                let ok = r.is_ok();
                let msg = match r {
                    Ok(n) => format!("{nome} → {remoto} ({} KB)", n / 1024),
                    Err(err) => tx!("falhou: {err}", "failed: {err}"),
                };
                let lista = {
                    let mut h = hist.lock().unwrap();
                    h.insert(0, (nome, format!("{dia} {hora}"), ok));
                    h.truncate(20);
                    if let Ok(t) = serde_json::to_string(&*h) {
                        let _ = std::fs::write(config::pasta_dados().join("envios.json"), t);
                    }
                    h.clone()
                };
                em_ui(&w, move |ui| {
                    ui.set_switch_status(msg.into());
                    mostrar_envios(&ui, &lista);
                });
            });
        });
    }

    std::thread::Builder::new()
        .name("ftp-ping".into())
        .stack_size(128 * 1024)
        .spawn(move || loop {
            if !bandeja::visivel() {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            let r = switch::ping(&cfg);
            em_ui(&fraco, move |ui| {
                ui.set_switch_online(r.is_some());
                ui.set_switch_ms(r.map(|d| format!("{} ms", d.as_millis())).unwrap_or("—".into()).into());
                let atual = ui.get_switch_status();
                if !atual.starts_with("enviando") {
                    ui.set_switch_status(match r {
                        Some(_) => SharedString::from("online"),
                        None => SharedString::from(tx!("offline (sys-ftpd desligado?)", "offline (is sys-ftpd off?)")),
                    });
                }
            });
            // dorme em pedaços pra perceber logo se a janela foi escondida e reaberta
            for _ in 0..(if r.is_some() { 10 } else { 20 }) {
                std::thread::sleep(Duration::from_secs(1));
                if !bandeja::visivel() {
                    break;
                }
            }
        })
        .expect("thread ftp ping");
}

// ------------------------------------------------------------------ git
fn iniciar_git(ui: &Painel, cfg: config::Config) {
    let (tx, rx) = mpsc::channel::<()>();
    let _ = PEDIR_GIT.set(tx.clone());
    let tx2 = tx.clone();
    ui.on_atualizar_repos(move || {
        let _ = tx2.send(());
    });
    let pasta = cfg.pasta_projetos.clone();
    let pasta_code = cfg.pasta_projetos.clone();
    ui.on_abrir_repo_code(move |nome| {
        let caminho = std::path::Path::new(&pasta_code).join(nome.as_str());
        // o explorer repassa o link vscode:// pro VS Code sem o modo administrador do Xiby Shield
        let url = format!("vscode://file/{}", caminho.to_string_lossy().replace('\\', "/"));
        let _ = std::process::Command::new("explorer.exe").arg(url).creation_flags(git::SEM_JANELA).spawn();
    });
    ui.on_abrir_repo(move |nome| {
        let caminho = std::path::Path::new(&pasta).join(nome.as_str());
        // explorer abre sem herdar o modo administrador do painel
        let _ = std::process::Command::new("explorer.exe").arg(caminho).creation_flags(git::SEM_JANELA).spawn();
    });

    let fraco = ui.as_weak();
    std::thread::Builder::new()
        .name("git".into())
        .spawn(move || loop {
            em_ui(&fraco, |ui| ui.set_repos_status(tx!("verificando…", "checking…").into()));
            let repos = git::listar(&cfg.pasta_projetos);
            let pendentes = repos.iter().filter(|r| r.pendentes > 0 || r.frente > 0).count();
            let lista: Vec<Repo> = repos
                .into_iter()
                .map(|r| Repo {
                    nome: r.nome.into(),
                    branch: r.branch.into(),
                    pendentes: r.pendentes,
                    frente: r.frente,
                    atras: r.atras,
                    erro: r.erro,
                })
                .collect();
            let total = lista.len();
            em_ui(&fraco, move |ui| {
                ui.set_repos(ModelRc::new(VecModel::from(lista)));
                ui.set_repos_status(tx!("{pendentes} de {total} com pendências", "{pendentes} of {total} with changes").into());
            });
            // espera o intervalo ou um clique em "Atualizar" (ou a janela reabrir);
            // com a janela escondida o intervalo passa sem rodar git
            loop {
                match rx.recv_timeout(Duration::from_secs(cfg.intervalo_git_min.max(1) * 60)) {
                    Ok(()) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) if bandeja::visivel() => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
            while rx.try_recv().is_ok() {}
        })
        .expect("thread git");
    let _ = tx;
}

// ------------------------------------------------------------------ iluminação
thread_local! {
    static NOMES: RefCell<config::Nomes> = RefCell::new(config::Nomes::default());
    static AJUSTES: RefCell<Vec<rgb::Ajuste>> = RefCell::new(rgb::carregar_ajustes());
    static PECAS_OK: std::cell::Cell<[bool; 5]> = const { std::cell::Cell::new([false; 5]) };
}

fn hex_para_rgb(h: &str) -> Option<(u8, u8, u8)> {
    let h = h.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

fn linhas_rgb() -> ModelRc<LinhaRgb> {
    let ok = PECAS_OK.with(|c| c.get());
    let linhas: Vec<LinhaRgb> = AJUSTES.with(|a| {
        a.borrow()
            .iter()
            .enumerate()
            .map(|(i, aj)| {
                let ef = rgb::efeitos(aj.peca);
                LinhaRgb {
                    nome: nome_peca(aj.peca).into(),
                    ok: ok[i],
                    efeitos: ModelRc::new(VecModel::from(ef.iter().map(|e| SharedString::from(idioma::termo(e.nome))).collect::<Vec<_>>())),
                    usa_cor: ModelRc::new(VecModel::from(ef.iter().map(|e| e.usa_cor).collect::<Vec<_>>())),
                    usa_vel: ModelRc::new(VecModel::from(ef.iter().map(|e| e.usa_velocidade).collect::<Vec<_>>())),
                    tem_brilho: rgb::tem_brilho(aj.peca),
                    so_verde: aj.peca == rgb::Peca::Mouse,
                    efeito: aj.efeito.min(ef.len() - 1) as i32,
                    hex: format!("{:02X}{:02X}{:02X}", aj.cor.0, aj.cor.1, aj.cor.2).into(),
                    brilho: aj.brilho as f32,
                    velocidade: aj.velocidade as f32,
                    tipo: match aj.peca {
                        rgb::Peca::Ram1 | rgb::Peca::Ram2 => 0,
                        rgb::Peca::Gpu => 1,
                        rgb::Peca::Teclado => 2,
                        rgb::Peca::Mouse => 3,
                    },
                    cor: Color::from_rgb_u8(aj.cor.0, aj.cor.1, aj.cor.2),
                }
            })
            .collect()
    });
    ModelRc::new(VecModel::from(linhas))
}

/// O nome configurado, ou o genérico quando está vazio.
fn ou(nome: &str, generico: String) -> String {
    if nome.trim().is_empty() { generico } else { nome.to_string() }
}

fn nome_peca(p: rgb::Peca) -> String {
    NOMES.with(|n| {
        let n = n.borrow();
        match p {
            rgb::Peca::Ram1 => ou(&n.ram1, tx!("Memória 1", "Memory 1")),
            rgb::Peca::Ram2 => ou(&n.ram2, tx!("Memória 2", "Memory 2")),
            rgb::Peca::Gpu => ou(&n.gpu, tx!("Placa de vídeo", "Graphics card")),
            rgb::Peca::Teclado => ou(&n.teclado, tx!("Teclado", "Keyboard")),
            rgb::Peca::Mouse => ou(&n.mouse, tx!("Mouse", "Mouse")),
        }
    })
}

fn iniciar_rgb(ui: &Painel, cfg: config::Config) {
    NOMES.with(|n| *n.borrow_mut() = cfg.nomes.clone());
    ui.set_rgb_linhas(linhas_rgb());
    let fraco = ui.as_weak();
    let tx = rgb::iniciar(move |ev| match ev {
        rgb::Evento::Status { pecas_ok, texto } => em_ui(&fraco, move |ui| {
            ui.set_rgb_status(texto.into());
            // só recria as linhas se mudou quem está disponível (recriar no meio de um arraste atrapalha)
            if PECAS_OK.with(|c| c.replace(pecas_ok)) != pecas_ok {
                ui.set_rgb_linhas(linhas_rgb());
            }
        }),
    });

    let t = tx.clone();
    let fraco_peca = ui.as_weak();
    ui.on_rgb_peca(move |i, ef, hex, brilho, vel| {
        let Some(a) = AJUSTES.with(|a| {
            let mut a = a.borrow_mut();
            let aj = a.get_mut(i as usize)?;
            aj.efeito = ef.max(0) as usize;
            if let Some(c) = hex_para_rgb(&hex) {
                aj.cor = c;
            }
            aj.brilho = brilho.round().clamp(0.0, 100.0) as u8;
            aj.velocidade = vel.round().clamp(0.0, 100.0) as u8;
            Some(*aj)
        }) else {
            return;
        };
        let _ = t.send(rgb::Comando::Ajustar(a));
        // a lista do card mostra a cor e o efeito novos
        if let Some(ui) = fraco_peca.upgrade() {
            ui.set_rgb_linhas(linhas_rgb());
        }
    });
    let t = tx.clone();
    let fraco = ui.as_weak();
    ui.on_rgb_todas(move |hex| {
        let Some(cor) = hex_para_rgb(&hex) else {
            if let Some(ui) = fraco.upgrade() {
                ui.set_rgb_status(tx!("cor inválida, use RRGGBB", "invalid color, use RRGGBB").into());
            }
            return;
        };
        AJUSTES.with(|a| {
            for aj in a.borrow_mut().iter_mut().filter(|aj| aj.peca != rgb::Peca::Mouse) {
                aj.efeito = 0;
                aj.cor = cor;
            }
        });
        if let Some(ui) = fraco.upgrade() {
            ui.set_rgb_linhas(linhas_rgb());
        }
        let _ = t.send(rgb::Comando::Todas(cor));
    });
    ui.on_rgb_reconectar(move || {
        let _ = tx.send(rgb::Comando::Conectar);
    });
}

// ------------------------------------------------------------------ teclado e mouse
fn modelo_macros(lista: &[atalhos::Macro]) -> ModelRc<MacroItem> {
    ModelRc::new(VecModel::from(
        lista.iter().map(|m| MacroItem { atalho: m.atalho.clone().into(), texto: m.texto.clone().into() }).collect::<Vec<_>>(),
    ))
}

fn iniciar_hardware(ui: &Painel, nomes: &config::Nomes) {
    let curto = |s: &str| s.trim_start_matches("Razer ").to_string();
    ui.set_hw_nome_mouse(curto(&ou(&nomes.mouse, tx!("Mouse", "Mouse"))).into());
    ui.set_hw_nome_teclado(curto(&ou(&nomes.teclado, tx!("Teclado", "Keyboard"))).into());
    let fraco = ui.as_weak();
    let tx = hardware::iniciar(move |e| {
        em_ui(&fraco, move |ui| {
            ui.set_hw_mouse_ok(e.mouse_ok);
            ui.set_hw_teclado_ok(e.teclado_ok);
            ui.set_hw_dpi(e.dpi as i32);
            ui.set_hw_polling(e.polling as i32);
            ui.set_hw_modo_jogo(e.modo_jogo);
            let texto = if !e.texto.is_empty() {
                e.texto
            } else if e.modo_jogo {
                tx!("modo jogo ligado", "game mode on").into()
            } else {
                String::new()
            };
            ui.set_hw_status(texto.into());
        })
    });
    let t = tx.clone();
    ui.on_hw_dpi_escolhido(move |d| {
        let _ = t.send(hardware::Comando::Dpi(d.clamp(100, 6400) as u16));
    });
    let t = tx.clone();
    ui.on_hw_polling_escolhido(move |hz| {
        let _ = t.send(hardware::Comando::Polling(hz as u16));
    });
    ui.on_hw_modo_jogo_mudou(move |ligado| {
        let _ = tx.send(hardware::Comando::ModoJogo(ligado));
    });

    let lista = Rc::new(RefCell::new(atalhos::carregar()));
    ui.set_macros(modelo_macros(&lista.borrow()));
    let (l, fraco) = (lista.clone(), ui.as_weak());
    ui.on_macro_nova(move |atalho, texto| {
        let Some(ui) = fraco.upgrade() else { return };
        let atalho = atalho.trim().to_string();
        if atalhos::interpretar_atalho(&atalho).is_none() {
            ui.set_hw_status(tx!("atalho inválido: use algo como Ctrl+Alt+1 ou Ctrl+Shift+F5", "invalid shortcut: use something like Ctrl+Alt+1 or Ctrl+Shift+F5").into());
            return;
        }
        if texto.is_empty() {
            ui.set_hw_status(tx!("escreva o que a macro deve fazer", "write what the macro should do").into());
            return;
        }
        l.borrow_mut().retain(|m| !m.atalho.eq_ignore_ascii_case(&atalho));
        l.borrow_mut().push(atalhos::Macro { atalho: atalho.clone(), texto: texto.to_string() });
        atalhos::definir(l.borrow().clone());
        ui.set_macros(modelo_macros(&l.borrow()));
        ui.set_hw_status(tx!("macro {atalho} salva", "macro {atalho} saved").into());
    });
    let (l, fraco) = (lista, ui.as_weak());
    ui.on_macro_apagar(move |i| {
        let i = i as usize;
        if i < l.borrow().len() {
            l.borrow_mut().remove(i);
            atalhos::definir(l.borrow().clone());
            if let Some(ui) = fraco.upgrade() {
                ui.set_macros(modelo_macros(&l.borrow()));
            }
        }
    });
}

// ------------------------------------------------------------------ post-its
fn rgb_cor(v: u32) -> Color {
    Color::from_rgb_u8((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn cor_nota(i: usize) -> Color {
    rgb_cor(notas::CORES[i % notas::CORES.len()])
}

fn postit(n: &notas::Nota) -> PostIt {
    let e = &n.estilo;
    PostIt {
        texto: n.texto.clone().into(),
        cor: cor_nota(n.cor),
        cor_texto: rgb_cor(notas::CORES_TEXTO[e.cor_texto.min(notas::CORES_TEXTO.len() - 1)]),
        tamanho: e.tamanho as f32,
        negrito: e.negrito,
        italico: e.italico,
        espacamento: e.espacamento as f32,
        alinhamento: e.alinhamento as i32,
        vertical: e.vertical as i32,
        indice_papel: (n.cor % notas::CORES.len()) as i32,
        indice_texto: e.cor_texto as i32,
        x: n.x,
        y: n.y,
        w: n.w,
        h: n.h,
        z: n.z,
    }
}

fn iniciar_postits(ui: &Painel) {
    let dados = Rc::new(RefCell::new(notas::carregar()));
    let modelo = Rc::new(VecModel::from(dados.borrow().iter().map(postit).collect::<Vec<_>>()));
    ui.set_postits(ModelRc::from(modelo.clone()));

    // Salva com atraso de 1,5 s depois da última tecla
    let timer = Rc::new(slint::Timer::default());

    {
        let (d, m) = (dados.clone(), modelo.clone());
        ui.on_postit_novo(move || {
            let cor = d.borrow().len() % notas::CORES.len();
            let z = notas::topo(&d.borrow());
            let n = notas::Nota::nova(String::new(), cor, 16.0, 16.0, z);
            m.insert(0, postit(&n));
            d.borrow_mut().insert(0, n);
            notas::salvar(&d.borrow());
        });
    }
    {
        let (d, t) = (dados.clone(), timer.clone());
        ui.on_postit_editado(move |i, texto| {
            // Só o vetor de dados muda: mexer no modelo reiniciaria o cursor do campo
            if let Some(n) = d.borrow_mut().get_mut(i as usize) {
                n.texto = texto.to_string();
            }
            let d = d.clone();
            t.start(slint::TimerMode::SingleShot, Duration::from_millis(1500), move || notas::salvar(&d.borrow()));
        });
    }
    {
        let (d, m) = (dados.clone(), modelo.clone());
        ui.on_postit_apagar(move |i| {
            let i = i as usize;
            if i < m.row_count() {
                d.borrow_mut().remove(i);
                m.remove(i);
                notas::salvar(&d.borrow());
            }
        });
    }
    {
        let (d, m) = (dados.clone(), modelo.clone());
        ui.on_postit_cor(move |i| {
            let i = i as usize;
            let mut v = d.borrow_mut();
            if let Some(n) = v.get_mut(i) {
                n.cor = (n.cor + 1) % notas::CORES.len();
                m.set_row_data(i, postit(n));
            }
            notas::salvar(&v);
        });
    }
    {
        let (d, m) = (dados.clone(), modelo.clone());
        ui.on_postit_duplicar(move |i| {
            let i = i as usize;
            let copia = d.borrow().get(i).cloned();
            if let Some(mut n) = copia {
                n.x += 16.0;
                n.y += 16.0;
                n.z = notas::topo(&d.borrow());
                m.insert(i + 1, postit(&n));
                d.borrow_mut().insert(i + 1, n);
                notas::salvar(&d.borrow());
            }
        });
    }
    {
        // dois cliques no vazio da lousa
        let (d, m) = (dados.clone(), modelo.clone());
        ui.on_postit_novo_em(move |x, y| {
            let cor = d.borrow().len() % notas::CORES.len();
            let z = notas::topo(&d.borrow());
            let n = notas::Nota::nova(String::new(), cor, (x - 16.0).max(0.0), (y - 16.0).max(0.0), z);
            m.push(postit(&n));
            d.borrow_mut().push(n);
            notas::salvar(&d.borrow());
        });
    }
    {
        let (d, m) = (dados.clone(), modelo.clone());
        ui.on_postit_mover(move |i, x, y| {
            let i = i as usize;
            let mut v = d.borrow_mut();
            if let Some(n) = v.get_mut(i) {
                n.x = x.max(0.0);
                n.y = y.max(0.0);
                m.set_row_data(i, postit(n));
            }
            notas::salvar(&v);
        });
    }
    {
        let (d, m) = (dados.clone(), modelo.clone());
        ui.on_postit_tamanho(move |i, w, h| {
            let i = i as usize;
            let mut v = d.borrow_mut();
            if let Some(n) = v.get_mut(i) {
                n.w = w.max(96.0);
                n.h = h.max(96.0);
                m.set_row_data(i, postit(n));
            }
            notas::salvar(&v);
        });
    }
    {
        // clicar num post-it traz ele pra cima dos outros
        let (d, m) = (dados.clone(), modelo.clone());
        ui.on_postit_frente(move |i| {
            let i = i as usize;
            let topo = notas::topo(&d.borrow());
            let mut v = d.borrow_mut();
            if let Some(n) = v.get_mut(i) {
                if n.z + 1 < topo {
                    n.z = topo;
                    m.set_row_data(i, postit(n));
                    notas::salvar(&v);
                }
            }
        });
    }
    {
        // barra de estilo: texto e cor do papel
        let (d, m) = (dados.clone(), modelo.clone());
        ui.on_postit_estilo(move |i, campo, valor| {
            let i = i as usize;
            let mut v = d.borrow_mut();
            let Some(n) = v.get_mut(i) else { return };
            let mudou = if campo == "papel" {
                n.cor = (valor.max(0) as usize).min(notas::CORES.len() - 1);
                true
            } else {
                n.estilo.mudar(&campo, valor)
            };
            if mudou {
                m.set_row_data(i, postit(n));
                notas::salvar(&v);
            }
        });
    }
}
