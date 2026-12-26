#![windows_subsystem = "windows"]

#[macro_use]
mod idioma;
mod atalhos;
mod atualizacao;
mod vigia;
mod bandeja;
mod clickup;
mod config;
mod ene;
mod git;
mod gpu_rgb;
mod hardware;
mod jogo;
mod layout;
mod memoria;
mod notas;
mod pawnio;
mod razer;
mod rede;
mod rgb;
mod saida_som;
mod sem_admin;
mod smbus;
mod spotify;
mod steam;
mod switch;
mod tarefas;
mod tema;
mod wsl;

use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};
use std::cell::RefCell;
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, mpsc};
use std::time::Duration;
use xiby_nucleo::foco::{Estado as EstadoFoco, Fase, Tempos, Tique};
use xiby_nucleo::texto::{hex_para_rgb, mmss};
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
    let args: Vec<String> = std::env::args().collect();
    let depois = |nome: &str| args.iter().position(|a| a == nome).and_then(|i| args.get(i + 1));
    if args.iter().any(|a| a == "--version") {
        atualizacao::imprimir_versao();
        return Ok(());
    }
    // processo vigia de uma atualização (roda a partir do .exe antigo): --vigiar <pid> <exe>
    if let Some(i) = args.iter().position(|a| a == "--vigiar") {
        if let (Some(pid), Some(exe)) = (args.get(i + 1).and_then(|p| p.parse().ok()), args.get(i + 2)) {
            atualizacao::vigiar(pid, std::path::Path::new(exe));
        }
        return Ok(());
    }
    // versão nova recém-instalada: espera a anterior fechar antes de ocupar o lugar dela
    if let Some(pid) = depois("--depois-de").and_then(|p| p.parse().ok()) {
        atualizacao::depois_de(pid);
    }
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
    // a interface bate a cada segundo; se parar de bater por 20 s, a vigia reabre o app
    BATIDA.with(|t| t.start(slint::TimerMode::Repeated, Duration::from_secs(1), vigia::bater));
    vigia::iniciar(|| MOSTRADA.load(Ordering::Relaxed));
    idioma::aplicar(&cfg.idioma);
    ui.set_cfg_idioma_idx(match cfg.idioma.as_str() { "pt" => 1, "en" => 2, _ => 0 });
    tema::aplicar(&ui, cfg.tema);
    ui.set_cfg_tema_idx(cfg.tema.min(tema::TEMAS.len() - 1) as i32);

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
    iniciar_lousa(&ui, cfg.grade);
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
    if comp.rede {
        iniciar_rede(&ui);
    }
    if comp.foco {
        iniciar_foco(&ui, cfg.foco.clone());
    }
    if comp.tarefas {
        iniciar_tarefas(&ui, &cfg);
    }
    if comp.jogo {
        iniciar_jogo(&ui, &cfg);
    }
    iniciar_config(&ui, cfg.clone(), wsl_tx);
    iniciar_atualizacao(&ui, cfg.procurar_atualizacoes);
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
    static LOUSA: RefCell<Vec<layout::Cx>> = const { RefCell::new(Vec::new()) };
    static GRADE: std::cell::Cell<usize> = const { std::cell::Cell::new(layout::GRADE_PADRAO) };
    static MINIMOS: std::cell::Cell<layout::Minimos> = const { std::cell::Cell::new([(1, 1); layout::TOTAL]) };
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
        // grade fixa: o número de quadrados não muda, só o tamanho deles
        let g = layout::grade(GRADE.with(|g| g.get()));
        ui.set_lousa_colunas(g.colunas);
        ui.set_lousa_linhas(g.linhas);
    });
}

/// Lê da interface o mínimo de cada card (em quadrados) e faz os cards respeitarem.
fn garantir_minimos(ui: &Painel) {
    // janela escondida na bandeja ou ainda sem tamanho: as medidas não valem
    let t = ui.window().size();
    if !ui.window().is_visible() || t.width < 400 || t.height < 300 {
        return;
    }
    let g = GRADE.with(|g| g.get());
    let da_tela: Vec<i32> = ui.get_minimos_lousa().iter().collect();
    let m = layout::minimos(g, &da_tela);
    if MINIMOS.with(|c| c.replace(m)) != m {
        spotify::log(&format!("lousa: mínimos em quadrados {m:?} (tela {da_tela:?})"));
    }
    let mudou = LOUSA.with(|l| {
        let mut l = l.borrow_mut();
        let mudou = layout::garantir(&mut l, g, &m);
        if mudou {
            layout::salvar(&l, g);
        }
        mudou
    });
    if mudou {
        aplicar_lousa(ui);
    }
}

fn iniciar_lousa(ui: &Painel, grade: usize) {
    let grade = grade.min(layout::GRADES.len() - 1);
    GRADE.with(|g| g.set(grade));
    LOUSA.with(|l| *l.borrow_mut() = layout::carregar(grade));
    ui.set_cfg_grade_idx(grade as i32);
    aplicar_lousa(ui);
    ui.on_caixa_cabe(|i, c| {
        let g = GRADE.with(|g| g.get());
        let m = MINIMOS.with(|m| m.get());
        LOUSA.with(|l| layout::cabe(&l.borrow(), i as usize, layout::Cx { x: c.x, y: c.y, w: c.w, h: c.h }, g, &m))
    });
    // o mínimo de cada card depende do tamanho da janela: quando muda, os cards crescem se precisar
    // espera a janela parar de mudar (no início ela ainda não tem tamanho e os mínimos saem absurdos)
    let w = ui.as_weak();
    let espera = Rc::new(slint::Timer::default());
    let agendar = {
        let espera = espera.clone();
        move || {
            let w = w.clone();
            espera.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(700), move || {
                if let Some(ui) = w.upgrade() {
                    garantir_minimos(&ui);
                }
            });
        }
    };
    agendar();
    ui.on_minimos_mudaram(agendar);
    let fraco = ui.as_weak();
    ui.on_mover_caixa(move |i, x, y| {
        let Some(ui) = fraco.upgrade() else { return };
        LOUSA.with(|l| {
            let mut l = l.borrow_mut();
            if (i as usize) < l.len() {
                let g = GRADE.with(|g| g.get());
                layout::mover(&mut l, i as usize, x, y, g);
                layout::salvar(&l, g);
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
                let g = GRADE.with(|g| g.get());
                let m = MINIMOS.with(|m| m.get());
                layout::redimensionar(&mut l, i as usize, w, h, g, &m);
                layout::salvar(&l, g);
            }
        });
        aplicar_lousa(&ui);
    });
}

// ------------------------------------------------------------------ bandeja
static MOSTRADA: AtomicBool = AtomicBool::new(false);
thread_local! {
    static BATIDA: slint::Timer = slint::Timer::default();
}
static PEDIR_GIT: OnceLock<mpsc::Sender<()>> = OnceLock::new();
static RGB_TX: OnceLock<mpsc::Sender<rgb::Comando>> = OnceLock::new();
/// os apps que mais usam RAM (nome amigável e executáveis), pra lista do modo jogo
static TOP_APPS: std::sync::Mutex<Vec<(String, Vec<String>)>> = std::sync::Mutex::new(Vec::new());

fn dica_bandeja(cpu: Option<i32>, gpu: Option<u32>) -> String {
    let f = |v: Option<String>| v.unwrap_or_else(|| "—".into());
    format!("Xiby Shield · CPU {}°C · GPU {}°C", f(cpu.map(|c| c.to_string())), f(gpu.map(|g| g.to_string())))
}

/// "Efeitos de animação" do Windows (Acessibilidade → Efeitos visuais).
fn animacoes_do_windows() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
    let mut v: i32 = 1;
    // falhou: fica como estava (com animação)
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut v as *mut i32 as *mut _, 0) };
    v != 0
}

fn mostrar(ui: &Painel) {
    // relido a cada vez que a janela aparece: mudou no Windows, vale na próxima
    ui.global::<Tema>().set_animar(animacoes_do_windows());
    let _ = ui.show();
    ui.window().set_minimized(false);
    MOSTRADA.store(true, Ordering::Relaxed);
    atalhos::definir_janela_aberta(true);
    // confere o tamanho mínimo dos cards quando a janela assentar
    ui.invoke_minimos_mudaram();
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
                LOUSA.with(|l| *l.borrow_mut() = layout::restaurar(GRADE.with(|g| g.get())));
                aplicar_lousa(&ui);
                garantir_minimos(&ui);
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

/// Roda `f` na thread da interface. Marca de onde a atualização veio: se a interface travar
/// ali, a vigia escreve no log o arquivo e a linha.
#[track_caller]
fn em_ui(ui: &Weak<Painel>, f: impl FnOnce(Painel) + Send + 'static) {
    let onde = std::panic::Location::caller();
    let ui = ui.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui.upgrade() {
            let _etapa = vigia::entrar(onde);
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
const PADRAO_LATERAL: [i32; 10] = [7, 8, 0, 1, 2, 9, 6, 4, 3, 5];

fn carregar_lateral() -> Vec<i32> {
    let mut v: Vec<i32> = std::fs::read_to_string(arquivo_lateral()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let mut o = v.clone();
    o.sort();
    // ordem salva de antes dos periféricos: põe eles logo depois da Memória
    if o == (0..6).collect::<Vec<_>>() {
        let p = v.iter().position(|k| *k == 2).map(|p| p + 1).unwrap_or(v.len());
        v.insert(p, 6);
        o = (0..7).collect();
    }
    if o == (0..7).collect::<Vec<_>>() {
        // de antes de Foco, Jogo e Rede: Foco e Jogo no topo, Rede logo depois da Memória
        let p = v.iter().position(|k| *k == 2).map(|p| p + 1).unwrap_or(v.len());
        v.insert(p, 9);
        v.insert(0, 8);
        v.insert(0, 7);
        return v;
    }
    if o == (0..10).collect::<Vec<_>>() { v } else { PADRAO_LATERAL.to_vec() }
}

thread_local! {
    // ordem completa da barra lateral (inclui os desligados) e o que a tela mostra
    static LATERAL: RefCell<Vec<i32>> = RefCell::new(carregar_lateral());
    static LATERAL_LIGADOS: RefCell<[bool; config::LATERAL_COMP]> = const { RefCell::new([true; config::LATERAL_COMP]) };
    static MODELO_LATERAL: RefCell<Option<Rc<VecModel<i32>>>> = const { RefCell::new(None) };
}

/// Manda pra tela só os itens ligados, na ordem salva.
fn aplicar_lateral(ui: &Painel) {
    let visiveis: Vec<i32> = LATERAL.with(|l| {
        LATERAL_LIGADOS.with(|g| {
            l.borrow()
                .iter()
                .copied()
                .filter(|k| g.borrow().get(*k as usize).copied().unwrap_or(true))
                // 8 era a linha JOGO, que saiu: o número continua reservado na ordem salva
                .filter(|k| *k != 8)
                .collect()
        })
    });
    MODELO_LATERAL.with(|m| {
        let modelo = Rc::new(VecModel::from(visiveis));
        ui.set_ordem_lateral(ModelRc::from(modelo.clone()));
        *m.borrow_mut() = Some(modelo);
    });
}

fn iniciar_lateral(ui: &Painel, comp: &config::Componentes) {
    let l = comp.lista();
    LATERAL_LIGADOS.with(|g| g.borrow_mut().copy_from_slice(&l[..config::LATERAL_COMP]));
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
// ------------------------------------------------------------------ rede
fn iniciar_rede(ui: &Painel) {
    let fraco = ui.as_weak();
    rede::iniciar(move |e| {
        em_ui(&fraco, move |ui| {
            let mb = |b: u64| b as f32 / 1_048_576.0;
            guardar(7, mb(e.baixando));
            guardar(8, mb(e.enviando));
            // os dois gráficos na mesma escala (o maior valor dos 5 min)
            let teto = min_max(7).map(|m| m.1).unwrap_or(0.0).max(min_max(8).map(|m| m.1).unwrap_or(0.0)).max(1.0);
            ui.set_rede_graf_down(caminho(7, 0.0, teto));
            ui.set_rede_graf_up(caminho(8, 0.0, teto));
            ui.set_rede_baixando(rede::velocidade(e.baixando).into());
            ui.set_rede_enviando(rede::velocidade(e.enviando).into());
            ui.set_rede_curto(format!("↓{:.1} ↑{:.1}", mb(e.baixando), mb(e.enviando)).into());
            ui.set_rede_latencia(e.latencia.map(|ms| format!("{ms} ms")).unwrap_or_else(|| "—".into()).into());
            ui.set_rede_online(e.online);
            ui.set_rede_quedas_hoje(e.quedas_hoje as i32);
            ui.set_rede_quedas(ModelRc::new(VecModel::from(e.quedas.into_iter().map(SharedString::from).collect::<Vec<_>>())));
        });
    });
}

// ------------------------------------------------------------------ atualização
// A conta (versões, release válida, SHA-256) fica em xiby_nucleo; o download e a troca do
// .exe em atualizacao.rs. Aqui só a tela.
static PROCURAR_ATU: AtomicBool = AtomicBool::new(true);
static ATU_OCUPADO: AtomicBool = AtomicBool::new(false);
thread_local! {
    static ATU_NOVA: RefCell<Option<xiby_nucleo::versao::Release>> = const { RefCell::new(None) };
}

fn iniciar_atualizacao(ui: &Painel, procurar: bool) {
    PROCURAR_ATU.store(procurar, Ordering::Relaxed);
    ui.set_cfg_atu_procurar(procurar);
    ui.set_atu_versao(atualizacao::propria().to_string().into());
    let w = ui.as_weak();
    ui.on_atu_procurar(move || procurar_atualizacao(&w, true));
    let w = ui.as_weak();
    ui.on_atu_instalar(move || instalar_atualizacao(&w));
    // sozinho: um minuto depois de abrir e depois a cada 6 horas
    let w = ui.as_weak();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        loop {
            if PROCURAR_ATU.load(Ordering::Relaxed) {
                procurar_atualizacao(&w, false);
            }
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}

fn atu_livre(ui: &Painel) {
    ATU_OCUPADO.store(false, Ordering::Relaxed);
    ui.set_atu_ocupado(false);
}

/// `pedido`: o usuário clicou em "Procurar agora" (aí mostra também os erros).
fn procurar_atualizacao(w: &Weak<Painel>, pedido: bool) {
    if ATU_OCUPADO.swap(true, Ordering::Relaxed) {
        return;
    }
    if pedido {
        em_ui(w, |ui| {
            ui.set_atu_ocupado(true);
            ui.set_atu_texto(tx!("procurando…", "checking…").into());
        });
    }
    let w = w.clone();
    std::thread::spawn(move || {
        let r = atualizacao::procurar();
        em_ui(&w, move |ui| {
            atu_livre(&ui);
            match r {
                Ok(Some(r)) if r.mais_nova_que(atualizacao::propria()) => {
                    ui.set_atu_disponivel(true);
                    ui.set_atu_nova(r.versao.to_string().into());
                    ui.set_atu_pagina(r.pagina.clone().into());
                    ui.set_atu_texto(tx!("versão {v} disponível", "version {v} available", v = r.versao).into());
                    ATU_NOVA.with(|n| *n.borrow_mut() = Some(r));
                }
                Ok(_) => {
                    ui.set_atu_disponivel(false);
                    ATU_NOVA.with(|n| *n.borrow_mut() = None);
                    ui.set_atu_texto(tx!("é a mais nova", "up to date").into());
                }
                Err(e) if pedido => ui.set_atu_texto(tx!("não deu pra procurar: {e}", "could not check: {e}").into()),
                // procura automática sem internet: fica quieto e tenta de novo depois
                Err(_) => {}
            }
        });
    });
}

fn instalar_atualizacao(w: &Weak<Painel>) {
    let Some(r) = ATU_NOVA.with(|n| n.borrow().clone()) else { return };
    if ATU_OCUPADO.swap(true, Ordering::Relaxed) {
        return;
    }
    em_ui(w, |ui| {
        ui.set_atu_ocupado(true);
        ui.set_atu_texto(tx!("baixando…", "downloading…").into());
    });
    let w = w.clone();
    std::thread::spawn(move || {
        let w2 = w.clone();
        let feito = atualizacao::baixar(&r, move |p| {
            let p = (p * 100.0).round() as u32;
            em_ui(&w2, move |ui| ui.set_atu_texto(tx!("baixando {p}%", "downloading {p}%").into()));
        })
        .and_then(|b| {
            em_ui(&w, |ui| ui.set_atu_texto(tx!("conferindo e instalando…", "checking and installing…").into()));
            atualizacao::instalar(&b, &r)
        });
        em_ui(&w, move |ui| match feito {
            // a versão nova já subiu e espera esta fechar
            Ok(()) => {
                ui.set_atu_texto(tx!("abrindo a versão nova…", "opening the new version…").into());
                let _ = slint::quit_event_loop();
            }
            Err(e) => {
                atu_livre(&ui);
                ui.set_atu_texto(e.into());
            }
        });
    });
}

// ------------------------------------------------------------------ foco (pomodoro)
// a máquina de estados fica em xiby_nucleo::foco; aqui só a tela, o som e o RGB
thread_local! {
    static FOCO_CFG: RefCell<config::Foco> = RefCell::new(config::Foco::default());
    static FOCO: RefCell<EstadoFoco> = const { RefCell::new(EstadoFoco::novo()) };
    static FOCO_TIMER: slint::Timer = slint::Timer::default();
}

fn tempos_foco() -> Tempos {
    FOCO_CFG.with(|c| Tempos::from(&*c.borrow()))
}

/// Cor de foco no RGB enquanto a fase de trabalho roda; fora dela, volta ao que estava.
fn rgb_do_foco(trabalhando: bool) {
    let (usar, cor) = FOCO_CFG.with(|c| (c.borrow().usar_rgb, c.borrow().cor.clone()));
    if let Some(t) = RGB_TX.get() {
        if trabalhando && usar {
            if let Some(c) = hex_para_rgb(&cor) {
                let _ = t.send(rgb::Comando::Temporaria(c));
            }
        } else {
            let _ = t.send(rgb::Comando::Restaurar);
        }
    }
}

fn aviso_sonoro() {
    if FOCO_CFG.with(|c| c.borrow().som) {
        unsafe {
            windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK);
        }
    }
}

fn mostrar_foco(ui: &Painel) {
    let t = tempos_foco();
    FOCO.with(|f| {
        let f = f.borrow();
        ui.set_foco_texto(f.texto(&t).into());
        ui.set_foco_fase(match f.fase_mostrada() {
            Fase::Trabalho | Fase::Parado => 1,
            Fase::Pausa => 2,
            Fase::PausaLonga => 3,
        });
        ui.set_foco_rodando(f.rodando);
        ui.set_foco_ativo(f.fase != Fase::Parado);
        ui.set_foco_ciclos(f.ciclos as i32);
        ui.set_foco_progresso(f.progresso());
    });
}

/// Aplica um botão do Pomodoro, acerta o RGB e redesenha.
fn mexer_no_foco(w: &Weak<Painel>, acao: impl FnOnce(&mut EstadoFoco, &Tempos)) {
    let t = tempos_foco();
    let trabalhando = FOCO.with(|f| {
        let mut f = f.borrow_mut();
        acao(&mut f, &t);
        f.trabalhando()
    });
    rgb_do_foco(trabalhando);
    if let Some(ui) = w.upgrade() {
        mostrar_foco(&ui);
    }
}

fn iniciar_foco(ui: &Painel, cfg: config::Foco) {
    FOCO_CFG.with(|c| *c.borrow_mut() = cfg);
    mostrar_foco(ui);
    let w = ui.as_weak();
    ui.on_foco_play(move || mexer_no_foco(&w, |f, t| f.play(t)));
    let w = ui.as_weak();
    ui.on_foco_pular(move || mexer_no_foco(&w, |f, t| f.pular(t, false)));
    let w = ui.as_weak();
    ui.on_foco_zerar(move || mexer_no_foco(&w, |f, _| f.zerar()));
    let w = ui.as_weak();
    FOCO_TIMER.with(|t| {
        t.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
            let tempos = tempos_foco();
            let (tique, trabalhando) = FOCO.with(|f| {
                let mut f = f.borrow_mut();
                (f.tique(&tempos), f.trabalhando())
            });
            if tique == Tique::Terminou {
                aviso_sonoro();
                rgb_do_foco(trabalhando);
            }
            if tique != Tique::Nada {
                if let Some(ui) = w.upgrade() {
                    mostrar_foco(&ui);
                }
            }
        });
    });
}

// ------------------------------------------------------------------ tarefas e notas (local + ClickUp)
thread_local! {
    static TAREFAS: RefCell<Vec<tarefas::Tarefa>> = const { RefCell::new(Vec::new()) };
    static TAGS_CORES: RefCell<std::collections::HashMap<String, String>> = RefCell::new(std::collections::HashMap::new());
    static CU_ITENS: RefCell<Vec<clickup::Item>> = const { RefCell::new(Vec::new()) };
    static CU_LISTAS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    static CU_LISTA_ID: RefCell<String> = const { RefCell::new(String::new()) };
    // statuses da tarefa aberta na janela de detalhes (pra o seletor)
    static CU_DET_STATUS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    // cria um post-it com o texto (registrado pelos post-its)
    static NOTA_NOVA: RefCell<Option<Rc<dyn Fn(String)>>> = const { RefCell::new(None) };
}

enum CuCmd {
    Token(String),
    Atualizar,
    Listas,
    Detalhe(String),
    Coluna(String, u8),
    Status(String, String),
    Prioridade(String, u8),
    Comentar(String, String),
    Marcar(String, String, bool),
    Criar(String, String),
    Imagem(String),
    Baixar(String, String),
}

static CU_TX: OnceLock<mpsc::Sender<CuCmd>> = OnceLock::new();

fn cu_pedir(c: CuCmd) {
    if let Some(tx) = CU_TX.get() {
        let _ = tx.send(c);
    }
}

/// Abre o link no navegador padrão, como o usuário normal (o Xiby roda como administrador).
/// Passar o link direto pro explorer falha com alguns caracteres (e ele abre "Documentos"):
/// um atalho .url funciona com qualquer link.
fn abrir_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    let arq = std::env::temp_dir().join(format!("xiby-link-{n}.url"));
    if std::fs::write(&arq, format!("[InternetShortcut]\r\nURL={url}\r\n")).is_ok() {
        let _ = std::process::Command::new("explorer.exe").arg(&arq).creation_flags(git::SEM_JANELA).spawn();
        // o atalho só precisa existir até o navegador abrir
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(20));
            let _ = std::fs::remove_file(arq);
        });
    }
}

fn anexo_ui(a: &clickup::Anexo) -> AnexoUi {
    AnexoUi { nome: a.0.clone().into(), url: a.1.clone().into(), imagem: a.2 }
}

/// Pasta Downloads do usuário, com um nome que ainda não existe lá
fn destino_download(nome: &str) -> std::path::PathBuf {
    let pasta = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Downloads");
    let limpo: String = nome.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let limpo = if limpo.trim().is_empty() { "anexo".to_string() } else { limpo };
    let p = std::path::Path::new(&limpo);
    let (base, ext) = (p.file_stem().and_then(|s| s.to_str()).unwrap_or("anexo").to_string(), p.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default());
    let mut c = pasta.join(&limpo);
    let mut i = 1;
    while c.exists() {
        c = pasta.join(format!("{base} ({i}){ext}"));
        i += 1;
    }
    c
}

fn tag_ui(nome: &str, base: u32) -> TagUi {
    let (fundo, letra) = tema::tingir(base);
    TagUi { nome: nome.into(), fundo: tema::cor_de(fundo), letra: tema::cor_de(letra) }
}

fn mostrar_tarefas(ui: &Painel) {
    let mut cols: [Vec<TarefaUi>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let agora = clickup::agora_ms();
    let mut hoje = 0;
    TAGS_CORES.with(|tc| {
        let tc = tc.borrow();
        TAREFAS.with(|t| {
            for (i, x) in t.borrow().iter().enumerate() {
                let base = tarefas::ler_hex(&x.cor);
                let (fundo, _) = base.map(tema::tingir).unwrap_or((0, 0));
                cols[x.coluna.min(2) as usize].push(TarefaUi {
                    id: format!("L{i}").into(),
                    origem: 0,
                    texto: x.texto.clone().into(),
                    coluna: x.coluna as i32,
                    status: SharedString::new(),
                    tem_cor: base.is_some(),
                    fundo: tema::cor_de(fundo),
                    ponto: tema::cor_de(base.unwrap_or(0)),
                    tags: ModelRc::new(VecModel::from(x.tags.iter().map(|g| tag_ui(g, tema::cor_da_tag(g, &tc))).collect::<Vec<_>>())),
                    prazo: SharedString::new(),
                    atrasada: false,
                    cor_hex: if base.is_some() { x.cor.trim_start_matches('#').to_uppercase().into() } else { SharedString::new() },
                    tags_texto: x.tags.join(", ").into(),
                });
            }
        });
    });
    CU_ITENS.with(|c| {
        let mut v = c.borrow().clone();
        // com prazo primeiro, do mais perto pro mais longe
        v.sort_by_key(|i| i.prazo_ms.unwrap_or(i64::MAX));
        for it in v {
            let col = clickup::coluna(&it.tipo);
            let prazo = it.prazo_ms.map(clickup::prazo_curto).unwrap_or_default();
            if col != 2 && prazo == tx!("hoje", "today") {
                hoje += 1;
            }
            cols[col as usize].push(TarefaUi {
                id: it.id.clone().into(),
                origem: 1,
                texto: it.nome.clone().into(),
                coluna: col as i32,
                status: it.status.clone().into(),
                tem_cor: false,
                fundo: tema::cor_de(0),
                ponto: tema::cor_de(it.status_cor),
                tags: ModelRc::new(VecModel::from(it.tags.iter().map(|(n, b)| tag_ui(n, *b)).collect::<Vec<_>>())),
                prazo: prazo.into(),
                atrasada: col != 2 && it.prazo_ms.is_some_and(|p| p < agora),
                cor_hex: SharedString::new(),
                tags_texto: SharedString::new(),
            });
        }
    });
    let abertas = cols[0].len() + cols[1].len();
    ui.set_tarefas_resumo(match (abertas, hoje) {
        (0, _) => SharedString::new(),
        (a, 0) => tx!("{} abertas", "{} open", a).into(),
        (a, h) => tx!("{} abertas · {} pra hoje", "{} open · {} due today", a, h).into(),
    });
    let [c0, c1, c2] = cols;
    ui.set_tarefas_col0(ModelRc::new(VecModel::from(c0)));
    ui.set_tarefas_col1(ModelRc::new(VecModel::from(c1)));
    ui.set_tarefas_col2(ModelRc::new(VecModel::from(c2)));
    ui.set_sugestoes_cor(ModelRc::new(VecModel::from(
        tema::sugestoes(tema::indice())
            .into_iter()
            .map(|(b, f, _)| CorSugestao { hex: format!("{b:06X}").into(), fundo: tema::cor_de(f) })
            .collect::<Vec<_>>(),
    )));
}

/// Índice da tarefa local a partir do id ("L3" → 3)
fn indice_local(t: &TarefaUi) -> Option<usize> {
    if t.origem != 0 {
        return None;
    }
    t.id.strip_prefix('L').and_then(|s| s.parse().ok())
}

fn modelo<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

fn detalhe_vazio(nome: &str, carregando: bool, erro: &str) -> CuDetalhe {
    CuDetalhe {
        carregando,
        erro: erro.into(),
        id: SharedString::new(),
        nome: nome.into(),
        caminho: SharedString::new(),
        url: SharedString::new(),
        status_cor: tema::cor_de(tema::atual().fraco),
        statuses: ModelRc::default(),
        status_idx: -1,
        prioridade: 0,
        prazo: SharedString::new(),
        inicio: SharedString::new(),
        estimado: SharedString::new(),
        gasto: SharedString::new(),
        responsaveis: SharedString::new(),
        ligacoes: SharedString::new(),
        tags: ModelRc::default(),
        descricao: ModelRc::default(),
        checklists: ModelRc::default(),
        subtarefas: ModelRc::default(),
        campos: ModelRc::default(),
        anexos: ModelRc::default(),
        comentarios: ModelRc::default(),
    }
}

fn mostrar_detalhe(ui: &Painel, d: clickup::Detalhe, statuses: Vec<(String, String, u32)>) {
    let nomes: Vec<String> = statuses.iter().map(|s| s.0.clone()).collect();
    let idx = nomes.iter().position(|n| n.eq_ignore_ascii_case(&d.status)).map(|i| i as i32).unwrap_or(-1);
    CU_DET_STATUS.with(|c| *c.borrow_mut() = nomes.clone());
    ui.set_cu_det(CuDetalhe {
        carregando: false,
        erro: SharedString::new(),
        id: d.id.into(),
        nome: d.nome.into(),
        caminho: d.caminho.into(),
        url: d.url.into(),
        status_cor: tema::cor_de(d.status_cor),
        statuses: modelo(nomes.into_iter().map(SharedString::from).collect()),
        status_idx: idx,
        prioridade: d.prioridade as i32,
        prazo: d.prazo.into(),
        inicio: d.inicio.into(),
        estimado: d.estimado.into(),
        gasto: d.gasto.into(),
        responsaveis: d.responsaveis.into(),
        ligacoes: d.ligacoes.into(),
        tags: modelo(d.tags.iter().map(|(n, b)| tag_ui(n, *b)).collect()),
        descricao: modelo(d.descricao.into_iter().map(|(tipo, texto, url)| LinhaMd { tipo, texto: texto.into(), url: url.into() }).collect()),
        checklists: modelo(d
            .checklists
            .into_iter()
            .map(|(id, nome, itens)| ChecklistUi {
                id: id.into(),
                nome: nome.into(),
                itens: modelo(itens.into_iter().map(|(id, nome, feito)| ItemCheck { id: id.into(), nome: nome.into(), feito }).collect()),
            })
            .collect()),
        subtarefas: modelo(d.subtarefas.into_iter().map(|(id, nome, st, cor)| SubUi { id: id.into(), nome: nome.into(), status: st.into(), cor: tema::cor_de(cor) }).collect()),
        campos: modelo(d.campos.into_iter().map(|(n, v)| CampoUi { nome: n.into(), valor: v.into() }).collect()),
        anexos: modelo(d.anexos.iter().map(anexo_ui).collect()),
        comentarios: modelo(
            d.comentarios
                .into_iter()
                .map(|(a, q, t, im)| ComentUi { autor: a.into(), quando: q.into(), texto: t.into(), imagens: modelo(im.iter().map(anexo_ui).collect()) })
                .collect(),
        ),
    });
}

/// Thread do ClickUp: busca as tarefas a cada 2 minutos e faz o que a interface pedir.
fn iniciar_clickup(ui: &Painel, token: String) {
    let (tx, rx) = mpsc::channel::<CuCmd>();
    let _ = CU_TX.set(tx.clone());
    let w = ui.as_weak();
    std::thread::spawn(move || {
        let mut cu: Option<clickup::Cu> = None;
        let mut uid: Option<i64> = None;
        let mut statuses: std::collections::HashMap<String, Vec<(String, String, u32)>> = std::collections::HashMap::new();
        let mut lista_de: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        let aviso = |w: &slint::Weak<Painel>, s: String| {
            let _ = w.upgrade_in_event_loop(move |ui| ui.set_cu_status(s.into()));
        };
        let mut fila: std::collections::VecDeque<CuCmd> = std::collections::VecDeque::new();
        if !token.trim().is_empty() {
            fila.push_back(CuCmd::Token(token));
        }
        loop {
            let cmd = match fila.pop_front() {
                Some(c) => c,
                None => match rx.recv_timeout(std::time::Duration::from_secs(if cu.is_some() { 120 } else { 3600 })) {
                    Ok(c) => c,
                    Err(mpsc::RecvTimeoutError::Timeout) => CuCmd::Atualizar,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                },
            };
            match cmd {
                CuCmd::Token(t) => {
                    statuses.clear();
                    uid = None;
                    if t.trim().is_empty() {
                        cu = None;
                        let _ = w.upgrade_in_event_loop(|ui| {
                            CU_ITENS.with(|c| c.borrow_mut().clear());
                            ui.set_cu_tem(false);
                            ui.set_cu_status(SharedString::new());
                            mostrar_tarefas(&ui);
                        });
                    } else {
                        cu = Some(clickup::Cu::new(&t));
                        let _ = w.upgrade_in_event_loop(|ui| ui.set_cu_tem(true));
                        fila.push_back(CuCmd::Atualizar);
                        fila.push_back(CuCmd::Listas);
                    }
                }
                _ if cu.is_none() => {}
                CuCmd::Atualizar => {
                    let c = cu.as_ref().unwrap();
                    if uid.is_none() {
                        match c.usuario() {
                            Ok((id, _)) => uid = Some(id),
                            Err(e) => {
                                aviso(&w, format!("ClickUp: {e}"));
                                continue;
                            }
                        }
                    }
                    match c.tarefas(uid.unwrap()) {
                        Ok(v) => {
                            lista_de = v.iter().map(|i| (i.id.clone(), i.lista.clone())).collect();
                            let _ = w.upgrade_in_event_loop(move |ui| {
                                CU_ITENS.with(|c| *c.borrow_mut() = v);
                                ui.set_cu_status(SharedString::new());
                                mostrar_tarefas(&ui);
                            });
                        }
                        Err(e) => aviso(&w, format!("ClickUp: {e}")),
                    }
                }
                CuCmd::Listas => match cu.as_ref().unwrap().listas() {
                    Ok(v) => {
                        let _ = w.upgrade_in_event_loop(move |ui| {
                            let escolhida = CU_LISTA_ID.with(|l| l.borrow().clone());
                            let idx = v.iter().position(|(id, _)| *id == escolhida).map(|i| i as i32).unwrap_or(-1);
                            ui.set_cu_listas(ModelRc::new(VecModel::from(v.iter().map(|(_, n)| SharedString::from(n.as_str())).collect::<Vec<_>>())));
                            ui.set_cu_lista_idx(idx);
                            CU_LISTAS.with(|l| *l.borrow_mut() = v);
                        });
                    }
                    Err(e) => aviso(&w, format!("ClickUp: {e}")),
                },
                CuCmd::Detalhe(id) => {
                    let c = cu.as_ref().unwrap();
                    match c.detalhe(&id) {
                        Ok(d) => {
                            if !statuses.contains_key(&d.lista) {
                                if let Ok(s) = c.statuses(&d.lista) {
                                    statuses.insert(d.lista.clone(), s);
                                }
                            }
                            lista_de.insert(id.clone(), d.lista.clone());
                            let s = statuses.get(&d.lista).cloned().unwrap_or_default();
                            let _ = w.upgrade_in_event_loop(move |ui| mostrar_detalhe(&ui, d, s));
                        }
                        Err(e) => {
                            let _ = w.upgrade_in_event_loop(move |ui| ui.set_cu_det(detalhe_vazio("", false, &e)));
                        }
                    }
                }
                CuCmd::Coluna(id, col) => {
                    let c = cu.as_ref().unwrap();
                    let Some(lista) = lista_de.get(&id).cloned() else { continue };
                    if !statuses.contains_key(&lista) {
                        if let Ok(s) = c.statuses(&lista) {
                            statuses.insert(lista.clone(), s);
                        }
                    }
                    let alvo = statuses.get(&lista).and_then(|s| s.iter().find(|(_, tipo, _)| clickup::coluna(tipo) == col)).map(|s| s.0.clone());
                    match alvo {
                        Some(nome) => {
                            if let Err(e) = c.mudar_status(&id, &nome) {
                                aviso(&w, format!("ClickUp: {e}"));
                            }
                        }
                        None => aviso(&w, tx!("ClickUp: essa lista não tem um status pra essa coluna", "ClickUp: this list has no status for that column")),
                    }
                    fila.push_back(CuCmd::Atualizar);
                }
                CuCmd::Status(id, nome) => {
                    if let Err(e) = cu.as_ref().unwrap().mudar_status(&id, &nome) {
                        aviso(&w, format!("ClickUp: {e}"));
                    }
                    fila.push_back(CuCmd::Atualizar);
                    fila.push_back(CuCmd::Detalhe(id));
                }
                CuCmd::Prioridade(id, p) => {
                    if let Err(e) = cu.as_ref().unwrap().mudar_prioridade(&id, p) {
                        aviso(&w, format!("ClickUp: {e}"));
                    }
                    fila.push_back(CuCmd::Detalhe(id));
                }
                CuCmd::Comentar(id, t) => {
                    if let Err(e) = cu.as_ref().unwrap().comentar(&id, &t) {
                        aviso(&w, format!("ClickUp: {e}"));
                    }
                    fila.push_back(CuCmd::Detalhe(id));
                }
                CuCmd::Marcar(cl, item, feito) => {
                    if let Err(e) = cu.as_ref().unwrap().marcar_item(&cl, &item, feito) {
                        aviso(&w, format!("ClickUp: {e}"));
                    }
                }
                CuCmd::Imagem(url) => {
                    let r = cu.as_ref().unwrap().baixar(&url).and_then(|b| image::load_from_memory(&b).map_err(|e| e.to_string()));
                    match r {
                        Ok(img) => {
                            // imagem enorme não precisa de mais que isso na tela (e gasta RAM)
                            let img = if img.width() > 2400 || img.height() > 2400 { img.thumbnail(2400, 2400) } else { img };
                            let rgba = img.to_rgba8();
                            let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height());
                            let _ = w.upgrade_in_event_loop(move |ui| {
                                ui.set_cu_img(slint::Image::from_rgba8(buf));
                                ui.set_cu_img_status(SharedString::new());
                            });
                        }
                        Err(e) => {
                            let s = tx!("Não deu pra mostrar aqui ({}). Use Baixar ou Abrir no navegador.", "Can't show it here ({}). Use Download or Open in browser.", e);
                            let _ = w.upgrade_in_event_loop(move |ui| ui.set_cu_img_status(s.into()));
                        }
                    }
                }
                CuCmd::Baixar(url, nome) => match cu.as_ref().unwrap().baixar(&url) {
                    Ok(b) => {
                        let destino = destino_download(&nome);
                        let msg = match std::fs::write(&destino, b) {
                            Ok(_) => {
                                let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", destino.display())).creation_flags(git::SEM_JANELA).spawn();
                                tx!("salvo em {}", "saved to {}", destino.display())
                            }
                            Err(e) => tx!("não deu pra salvar: {}", "couldn't save: {}", e),
                        };
                        let _ = w.upgrade_in_event_loop(move |ui| {
                            ui.set_cu_aviso(msg.clone().into());
                            ui.set_cu_img_status(msg.into());
                        });
                    }
                    Err(e) => {
                        let msg = tx!("não deu pra baixar: {}", "couldn't download: {}", e);
                        let _ = w.upgrade_in_event_loop(move |ui| {
                            ui.set_cu_aviso(msg.clone().into());
                            ui.set_cu_img_status(msg.into());
                        });
                    }
                },
                CuCmd::Criar(lista, nome) => {
                    let c = cu.as_ref().unwrap();
                    if uid.is_none() {
                        uid = c.usuario().ok().map(|u| u.0);
                    }
                    match c.criar(&lista, &nome, uid.unwrap_or(0)) {
                        Ok(_) => fila.push_back(CuCmd::Atualizar),
                        Err(e) => aviso(&w, format!("ClickUp: {e}")),
                    }
                }
            }
        }
    });
}

fn iniciar_tarefas(ui: &Painel, cfg: &config::Config) {
    TAREFAS.with(|t| *t.borrow_mut() = tarefas::carregar());
    TAGS_CORES.with(|t| *t.borrow_mut() = tarefas::carregar_tags());
    CU_LISTA_ID.with(|l| *l.borrow_mut() = cfg.clickup_lista.clone());
    ui.set_tarefas_modo(cfg.tarefas_modo.min(1) as i32);
    ui.set_tarefas_fracao(cfg.tarefas_fracao.clamp(0.3, 0.75));
    let [k0, k1] = cfg.tarefas_colunas;
    if k0 >= 0.15 && k1 >= 0.15 && k0 + k1 <= 0.85 {
        ui.set_tarefas_k0(k0);
        ui.set_tarefas_k1(k1);
    }
    ui.set_cu_div(cfg.cu_div.clamp(0.25, 0.8));
    ui.set_cu_tem(!cfg.clickup_token.trim().is_empty());
    mostrar_tarefas(ui);
    iniciar_clickup(ui, cfg.clickup_token.clone());

    let mexer = |ui: &Painel, f: &dyn Fn(&mut Vec<tarefas::Tarefa>)| {
        TAREFAS.with(|t| {
            let mut t = t.borrow_mut();
            f(&mut t);
            tarefas::salvar(&t);
        });
        mostrar_tarefas(ui);
    };
    ui.on_abrir_link(|url| abrir_url(url.as_str()));
    let w = ui.as_weak();
    ui.on_tarefa_adicionar(move |texto, origem| {
        let texto = texto.trim().to_string();
        let Some(ui) = w.upgrade() else { return };
        if texto.is_empty() {
            return;
        }
        if origem == 1 {
            let lista = CU_LISTA_ID.with(|l| l.borrow().clone());
            if lista.is_empty() {
                ui.set_cu_status(tx!("Escolha nas configurações a lista do ClickUp onde criar tarefas.", "Pick in the settings the ClickUp list to create tasks in.").into());
            } else {
                ui.set_cu_status(tx!("criando no ClickUp…", "creating in ClickUp…").into());
                cu_pedir(CuCmd::Criar(lista, texto));
            }
        } else {
            mexer(&ui, &|t| t.push(tarefas::Tarefa::nova(texto.clone())));
        }
    });
    let w = ui.as_weak();
    ui.on_tarefa_abrir(move |t| {
        let Some(ui) = w.upgrade() else { return };
        if t.origem == 1 {
            ui.set_cu_det(detalhe_vazio(&t.texto, true, ""));
            ui.set_cu_aberto(true);
            cu_pedir(CuCmd::Detalhe(t.id.to_string()));
        }
    });
    let w = ui.as_weak();
    ui.on_cu_abrir_tarefa(move |id| {
        if let Some(ui) = w.upgrade() {
            ui.set_cu_det(detalhe_vazio("", true, ""));
            cu_pedir(CuCmd::Detalhe(id.to_string()));
        }
    });
    let w = ui.as_weak();
    ui.on_tarefa_mover(move |t, c| {
        let Some(ui) = w.upgrade() else { return };
        let c = c.clamp(0, 2) as u8;
        if let Some(i) = indice_local(&t) {
            mexer(&ui, &|v| {
                if let Some(x) = v.get_mut(i) {
                    x.coluna = c;
                }
            });
        } else if t.origem == 1 {
            // já mostra na coluna nova enquanto o ClickUp confirma
            CU_ITENS.with(|v| {
                if let Some(x) = v.borrow_mut().iter_mut().find(|x| x.id == t.id.as_str()) {
                    x.tipo = ["open", "custom", "closed"][c as usize].into();
                }
            });
            mostrar_tarefas(&ui);
            cu_pedir(CuCmd::Coluna(t.id.to_string(), c));
        }
    });
    let w = ui.as_weak();
    ui.on_tarefa_renomear(move |t, v| {
        let (Some(ui), Some(i)) = (w.upgrade(), indice_local(&t)) else { return };
        let v = v.trim().to_string();
        if !v.is_empty() {
            mexer(&ui, &|x| {
                if let Some(x) = x.get_mut(i) {
                    x.texto = v.clone();
                }
            });
        }
    });
    let w = ui.as_weak();
    ui.on_tarefa_cor(move |t, v| {
        let (Some(ui), Some(i)) = (w.upgrade(), indice_local(&t)) else { return };
        let cor = if v.trim().is_empty() {
            Some(String::new())
        } else {
            tarefas::ler_hex(&v).map(|h| format!("{h:06X}"))
        };
        if let Some(cor) = cor {
            mexer(&ui, &|x| {
                if let Some(x) = x.get_mut(i) {
                    x.cor = cor.clone();
                }
            });
        }
    });
    let w = ui.as_weak();
    ui.on_tarefa_tags(move |t, v| {
        let (Some(ui), Some(i)) = (w.upgrade(), indice_local(&t)) else { return };
        // "nome=#RRGGBB" escolhe a cor da tag à mão
        let mut tags = Vec::new();
        for parte in tarefas::ler_tags(&v) {
            match parte.split_once('=') {
                Some((n, h)) if tarefas::ler_hex(h).is_some() => {
                    let n = n.trim().to_string();
                    TAGS_CORES.with(|tc| {
                        let mut tc = tc.borrow_mut();
                        tc.insert(n.to_lowercase(), format!("{:06X}", tarefas::ler_hex(h).unwrap()));
                        tarefas::salvar_tags(&tc);
                    });
                    tags.push(n);
                }
                _ => tags.push(parte),
            }
        }
        mexer(&ui, &|x| {
            if let Some(x) = x.get_mut(i) {
                x.tags = tags.clone();
            }
        });
    });
    let w = ui.as_weak();
    ui.on_tarefa_apagar(move |t| {
        let (Some(ui), Some(i)) = (w.upgrade(), indice_local(&t)) else { return };
        mexer(&ui, &|x| {
            if i < x.len() {
                x.remove(i);
            }
        });
    });
    ui.on_tarefa_virar_nota(|t| {
        let f = NOTA_NOVA.with(|n| n.borrow().clone());
        if let Some(f) = f {
            f(t.texto.to_string());
        }
    });
    ui.on_tarefa_navegador(move |t| {
        let url = CU_ITENS.with(|c| c.borrow().iter().find(|x| x.id == t.id.as_str()).map(|x| x.url.clone()));
        if let Some(u) = url {
            abrir_url(&u);
        }
    });
    let w = ui.as_weak();
    ui.on_tarefas_limpar(move || {
        if let Some(ui) = w.upgrade() {
            mexer(&ui, &|t| t.retain(|x| x.coluna != 2));
        }
    });
    ui.on_cu_status_escolhido(|id, i| {
        let nome = CU_DET_STATUS.with(|s| s.borrow().get(i.max(0) as usize).cloned());
        if let Some(n) = nome {
            cu_pedir(CuCmd::Status(id.to_string(), n));
        }
    });
    ui.on_cu_prioridade(|id, p| cu_pedir(CuCmd::Prioridade(id.to_string(), p.clamp(0, 4) as u8)));
    ui.on_cu_comentar(|id, t| {
        let t = t.trim().to_string();
        if !t.is_empty() {
            cu_pedir(CuCmd::Comentar(id.to_string(), t));
        }
    });
    ui.on_cu_marcar(|_, cl, item, v| cu_pedir(CuCmd::Marcar(cl.to_string(), item.to_string(), v)));
    let w = ui.as_weak();
    ui.on_cu_anexo_ver(move |a| {
        let Some(ui) = w.upgrade() else { return };
        ui.set_cu_img(slint::Image::default());
        ui.set_cu_img_anexo(a.clone());
        ui.set_cu_img_status(tx!("carregando…", "loading…").into());
        ui.set_cu_img_aberto(true);
        cu_pedir(CuCmd::Imagem(a.url.to_string()));
    });
    ui.on_cu_anexo_navegador(|a| abrir_url(a.url.as_str()));
    let w = ui.as_weak();
    ui.on_cu_anexo_baixar(move |a| {
        if let Some(ui) = w.upgrade() {
            ui.set_cu_aviso(tx!("baixando {}…", "downloading {}…", a.nome).into());
        }
        cu_pedir(CuCmd::Baixar(a.url.to_string(), a.nome.to_string()));
    });
}

// ------------------------------------------------------------------ modo jogo
static JOGO_FECHAR: OnceLock<std::sync::Arc<std::sync::Mutex<Vec<String>>>> = OnceLock::new();

thread_local! {
    // candidatos da lista "fechar quando um jogo abrir": nome amigável e executáveis
    static JOGO_APPS: RefCell<Vec<(String, Vec<String>)>> = const { RefCell::new(Vec::new()) };
}

/// Monta a lista de apps que dá pra fechar no modo jogo: os que mais usam RAM agora
/// e os que já estão marcados (mesmo fechados).
fn montar_apps_jogo(ui: &Painel) {
    let marcados = JOGO_FECHAR.get().and_then(|l| l.lock().ok().map(|l| l.clone())).unwrap_or_default();
    let fora = ["Steam", "WSL", "Xiby Shield", "Explorer", "Defender", "Svchost", "Memory compression", "Dwm", "Sistema"];
    let mut v: Vec<(String, Vec<String>)> = TOP_APPS
        .lock()
        .map(|t| t.iter().filter(|(n, _)| !fora.iter().any(|f| n.eq_ignore_ascii_case(f))).cloned().collect())
        .unwrap_or_default();
    for exe in &marcados {
        if !v.iter().any(|(_, e)| e.contains(exe)) {
            v.push((nome_app(exe.trim_end_matches(".exe")), vec![exe.clone()]));
        }
    }
    let linhas: Vec<AppJogo> = v
        .iter()
        .map(|(n, e)| AppJogo { nome: n.clone().into(), marcado: e.iter().any(|x| marcados.contains(x)) })
        .collect();
    JOGO_APPS.with(|j| *j.borrow_mut() = v);
    ui.set_jogo_apps(ModelRc::new(VecModel::from(linhas)));
}

fn iniciar_jogo(ui: &Painel, cfg: &config::Config) {
    let lista = std::sync::Arc::new(std::sync::Mutex::new(cfg.jogo_fechar.clone()));
    let _ = JOGO_FECHAR.set(lista.clone());
    let fraco = ui.as_weak();
    jogo::iniciar(lista, move |e| {
        em_ui(&fraco, move |ui| {
            ui.set_jogo_nome(e.nome.into());
            ui.set_jogo_tempo(if e.minutos < 60 { format!("{} min", e.minutos) } else { format!("{}h{:02}", e.minutos / 60, e.minutos % 60) }.into());
            ui.set_jogo_fechados(if e.fechados.is_empty() { tx!("nenhum", "none") } else { e.fechados.join(", ") }.into());
        });
    });
}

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
    let w = ui.as_weak();
    ui.on_detalhe_mudou(move |d| {
        wsl::detalhe_aberto(d == 3);
        if d == 8 {
            if let Some(ui) = w.upgrade() {
                montar_apps_jogo(&ui);
            }
        }
    });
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
    {
        let c = cfg.borrow();
        let idx = |op: &[u32], v: u32, padrao: usize| op.iter().position(|x| *x == v).unwrap_or(padrao) as i32;
        ui.set_foco_trab_idx(idx(&[15, 20, 25, 30, 45, 50, 60], c.foco.trabalho_min, 2));
        ui.set_foco_pausa_idx(idx(&[3, 5, 10, 15], c.foco.pausa_min, 1));
        ui.set_foco_longa_idx(idx(&[10, 15, 20, 30], c.foco.pausa_longa_min, 1));
        ui.set_foco_usar_rgb(c.foco.usar_rgb);
        ui.set_foco_cor(c.foco.cor.clone().into());
        ui.set_foco_som(c.foco.som);
        ui.set_cfg_github_tem(!c.github_token.trim().is_empty());
    }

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
    {
        let c = cfg.clone();
        ui.on_cfg_atu_procurar_mudou(move |v| {
            c.borrow_mut().procurar_atualizacoes = v;
            config::salvar(&c.borrow());
            PROCURAR_ATU.store(v, Ordering::Relaxed);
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
        let c = cfg.clone();
        let w2 = ui.as_weak();
        // troca o tamanho da grade: leva a disposição atual pra nova, mantendo as proporções
        let (c2, w3) = (c.clone(), ui.as_weak());
        ui.on_cfg_tema(move |i| {
            let Some(ui) = w3.upgrade() else { return };
            let i = (i.max(0) as usize).min(tema::TEMAS.len() - 1);
            tema::aplicar(&ui, i);
            // cores das tarefas e tags são montadas no Rust: refaz no tom novo
            mostrar_tarefas(&ui);
            c2.borrow_mut().tema = i;
            config::salvar(&c2.borrow());
        });
        let c3 = c.clone();
        ui.on_cfg_tarefas_modo(move |i| {
            c3.borrow_mut().tarefas_modo = i.clamp(0, 1) as u8;
            config::salvar(&c3.borrow());
        });
        let c7 = c.clone();
        ui.on_tarefas_colunas_mudou(move |a, b| {
            c7.borrow_mut().tarefas_colunas = [a, b];
            config::salvar(&c7.borrow());
        });
        let c8 = c.clone();
        ui.on_cu_div_mudou(move |f| {
            c8.borrow_mut().cu_div = f.clamp(0.25, 0.8);
            config::salvar(&c8.borrow());
        });
        let c4 = c.clone();
        ui.on_tarefas_fracao_mudou(move |f| {
            c4.borrow_mut().tarefas_fracao = f.clamp(0.3, 0.75);
            config::salvar(&c4.borrow());
        });
        let (c5, w5) = (c.clone(), ui.as_weak());
        ui.on_cfg_clickup_token(move |t| {
            let t = t.trim().to_string();
            c5.borrow_mut().clickup_token = t.clone();
            config::salvar(&c5.borrow());
            if let Some(ui) = w5.upgrade() {
                ui.set_cu_tem(!t.is_empty());
                ui.set_cu_status(if t.is_empty() { SharedString::new() } else { tx!("conectando ao ClickUp…", "connecting to ClickUp…").into() });
            }
            cu_pedir(CuCmd::Token(t));
        });
        let c6 = c.clone();
        ui.on_cfg_cu_lista(move |i| {
            let id = CU_LISTAS.with(|l| l.borrow().get(i.max(0) as usize).map(|x| x.0.clone()));
            if let Some(id) = id {
                CU_LISTA_ID.with(|l| *l.borrow_mut() = id.clone());
                c6.borrow_mut().clickup_lista = id;
                config::salvar(&c6.borrow());
            }
        });
        ui.on_cfg_grade(move |i| {
            let Some(ui) = w2.upgrade() else { return };
            let nova = (i.max(0) as usize).min(layout::GRADES.len() - 1);
            let velha = GRADE.with(|g| g.replace(nova));
            if velha != nova {
                let o = layout::grade(velha);
                LOUSA.with(|l| {
                    let n = layout::converter(&l.borrow(), o.colunas, o.linhas, nova);
                    layout::salvar(&n, nova);
                    *l.borrow_mut() = n;
                });
                c.borrow_mut().grade = nova;
                config::salvar(&c.borrow());
                aplicar_lousa(&ui);
                garantir_minimos(&ui);
            }
        });
        ui.on_cfg_restaurar_layout(move || {
            let Some(ui) = w.upgrade() else { return };
            LOUSA.with(|l| *l.borrow_mut() = layout::restaurar(GRADE.with(|g| g.get())));
            aplicar_lousa(&ui);
            garantir_minimos(&ui);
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
            LATERAL_LIGADOS.with(|g| g.borrow_mut().copy_from_slice(&lista[..config::LATERAL_COMP]));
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
    {
        let c = cfg.clone();
        ui.on_foco_ajustar(move |trab, pausa, longa, usar_rgb, cor, som| {
            let mut x = c.borrow_mut();
            x.foco.trabalho_min = trab.clamp(1, 180) as u32;
            x.foco.pausa_min = pausa.clamp(1, 60) as u32;
            x.foco.pausa_longa_min = longa.clamp(1, 90) as u32;
            x.foco.usar_rgb = usar_rgb;
            if hex_para_rgb(&cor).is_some() {
                x.foco.cor = cor.trim().trim_start_matches('#').to_uppercase();
            }
            x.foco.som = som;
            FOCO_CFG.with(|f| *f.borrow_mut() = x.foco.clone());
            config::salvar(&x);
        });
    }
    {
        let (c, w) = (cfg.clone(), ui.as_weak());
        ui.on_jogo_marcar(move |i, v| {
            let Some(exes) = JOGO_APPS.with(|j| j.borrow().get(i as usize).map(|x| x.1.clone())) else { return };
            let mut x = c.borrow_mut();
            x.jogo_fechar.retain(|e| !exes.contains(e));
            if v {
                x.jogo_fechar.extend(exes);
            }
            if let Some(l) = JOGO_FECHAR.get() {
                if let Ok(mut l) = l.lock() {
                    *l = x.jogo_fechar.clone();
                }
            }
            config::salvar(&x);
            drop(x);
            if let Some(ui) = w.upgrade() {
                montar_apps_jogo(&ui);
            }
        });
    }
    {
        let (c, w) = (cfg.clone(), ui.as_weak());
        ui.on_cfg_github_token(move |t| {
            let t = t.trim().to_string();
            c.borrow_mut().github_token = t.clone();
            config::salvar(&c.borrow());
            let tem = !t.is_empty();
            if let Ok(mut g) = GITHUB_TOKEN.lock() {
                *g = t;
            }
            if let Some(ui) = w.upgrade() {
                ui.set_cfg_github_tem(tem);
            }
            if let Some(p) = PEDIR_GIT.get() {
                let _ = p.send(());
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
    static HIST: RefCell<[std::collections::VecDeque<f32>; 9]> = RefCell::new(Default::default());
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
                    if let Ok(mut t) = TOP_APPS.lock() {
                        *t = v.iter().map(|(n, _, e)| (n.clone(), e.clone())).collect();
                    }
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
                        let t = tema::atual();
                        let cores = [t.azul, t.verde, t.textos[6], t.amarelo].map(tema::cor_de);
                        let total_mb = (total * 1024.0) as f32;
                        let mut partes: Vec<ParteMem> = v.iter().take(4).enumerate().map(|(i, (n, mb, _))| ParteMem {
                            nome: n.clone().into(),
                            texto: if *mb >= 1024 { format!("{:.1} GB", *mb as f32 / 1024.0) } else { format!("{mb} MB") }.into(),
                            fracao: *mb as f32 / total_mb,
                            cor: cores[i],
                        }).collect();
                        let usado_top: f32 = v.iter().take(4).map(|x| x.1 as f32).sum();
                        let outros = (usada as f32 * 1024.0 - usado_top).max(0.0);
                        partes.push(ParteMem { nome: tx!("sistema e outros", "system and others").into(), texto: format!("{:.1} GB", outros / 1024.0).into(), fracao: outros / total_mb, cor: tema::cor_de(tema::atual().fraco) });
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
static GITHUB_TOKEN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn iniciar_git(ui: &Painel, cfg: config::Config) {
    if let Ok(mut t) = GITHUB_TOKEN.lock() {
        *t = cfg.github_token.clone();
    }
    ui.on_abrir_link(|url| {
        // explorer abre o navegador padrão como o usuário normal
        if url.starts_with("https://") {
            let _ = std::process::Command::new("explorer.exe").arg(url.as_str()).creation_flags(git::SEM_JANELA).spawn();
        }
    });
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
                    ci: 0,
                })
                .collect();
            let mut lista = lista;
            let total = lista.len();
            // GitHub (com token): revisões pedidas, PRs seus e CI do branch atual
            let token = GITHUB_TOKEN.lock().map(|t| t.clone()).unwrap_or_default();
            if token.trim().is_empty() {
                em_ui(&fraco, |ui| {
                    ui.set_gh_itens(ModelRc::default());
                    ui.set_gh_status(tx!("coloque um token do GitHub nas configurações", "add a GitHub token in the settings").into());
                    ui.set_gh_revisoes(0);
                });
            } else {
                let status: Vec<git::StatusRepo> = lista
                    .iter()
                    .map(|r| git::StatusRepo { nome: r.nome.to_string(), branch: r.branch.to_string(), pendentes: 0, frente: 0, atras: 0, erro: r.erro })
                    .collect();
                match git::github(token.trim(), &cfg.pasta_projetos, &status) {
                    Ok(g) => {
                        for r in lista.iter_mut() {
                            r.ci = g.ci.get(r.nome.as_str()).copied().unwrap_or(0);
                        }
                        let n = g.revisoes;
                        let itens: Vec<GhItem> = g
                            .itens
                            .into_iter()
                            .map(|i| GhItem { titulo: i.titulo.into(), sub: i.sub.into(), tipo: i.tipo, url: i.url.into() })
                            .collect();
                        em_ui(&fraco, move |ui| {
                            let vazio = itens.is_empty();
                            ui.set_gh_itens(ModelRc::new(VecModel::from(itens)));
                            ui.set_gh_revisoes(n as i32);
                            ui.set_gh_status(if vazio { tx!("nada pendente no GitHub", "nothing pending on GitHub").into() } else { SharedString::new() });
                        });
                    }
                    Err(e) => em_ui(&fraco, move |ui| ui.set_gh_status(e.into())),
                }
            }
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

    let _ = RGB_TX.set(tx.clone());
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
        // tarefa que vira post-it entra no começo, com o texto dela
        let (d, m) = (dados.clone(), modelo.clone());
        let nova: Rc<dyn Fn(String)> = Rc::new(move |texto: String| {
            let cor = d.borrow().len() % notas::CORES.len();
            let z = notas::topo(&d.borrow());
            let n = notas::Nota::nova(texto, cor, 16.0, 16.0, z);
            m.insert(0, postit(&n));
            d.borrow_mut().insert(0, n);
            notas::salvar(&d.borrow());
        });
        NOTA_NOVA.with(|n| *n.borrow_mut() = Some(nova));
    }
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
