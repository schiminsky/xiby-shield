//! Configuração em %APPDATA%\Xiby Shield\config.json (criada na primeira execução).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone)]
pub struct GrupoApp {
    pub nome: String,
    /// Nomes de processo (sem diferenciar maiúsculas), ex.: "msedge.exe"
    pub processos: Vec<String>,
    /// Acima disso (MB) a barra fica vermelha
    pub limite_mb: u64,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct EnvioRapido {
    pub nome: String,
    /// Arquivo no PC
    pub local: String,
    /// Caminho no SD, ex.: "/switch/autorun/autorun.nro"
    pub remoto: String,
}

/// Nome curto de cada peça, mostrado na interface. Edite à vontade no config.json.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Nomes {
    pub ram1: String,
    pub ram2: String,
    pub gpu: String,
    pub teclado: String,
    pub mouse: String,
}

impl Default for Nomes {
    fn default() -> Self {
        Nomes {
            // vazio = nome genérico no idioma da interface
            ram1: String::new(),
            ram2: String::new(),
            gpu: String::new(),
            teclado: String::new(),
            mouse: String::new(),
        }
    }
}

/// Componentes que aparecem e rodam. Desligado = some da tela e não roda nada por trás
/// (vale por completo depois de reiniciar o app).
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Componentes {
    pub cpu: bool,
    pub gpu: bool,
    pub memoria: bool,
    pub wsl: bool,
    pub ram_apps: bool,
    pub switch: bool,
    pub perifericos: bool,
    pub spotify: bool,
    pub jogos: bool,
    pub postits: bool,
    pub git: bool,
}

impl Default for Componentes {
    fn default() -> Self {
        Componentes {
            cpu: true,
            gpu: true,
            memoria: true,
            wsl: true,
            ram_apps: true,
            switch: true,
            perifericos: true,
            spotify: true,
            jogos: true,
            postits: true,
            git: true,
        }
    }
}

impl Componentes {
    /// Na ordem da interface: 0..6 são os itens da barra lateral (CPU, GPU, Memória, WSL,
    /// RAM por app, Switch, Periféricos) e 7..10 os cards da lousa (Spotify, Jogos, Post-its, Git).
    pub fn lista(&self) -> [bool; 11] {
        [self.cpu, self.gpu, self.memoria, self.wsl, self.ram_apps, self.switch, self.perifericos, self.spotify, self.jogos, self.postits, self.git]
    }

    pub fn definir(&mut self, i: usize, v: bool) {
        let campo = match i {
            0 => &mut self.cpu,
            1 => &mut self.gpu,
            2 => &mut self.memoria,
            3 => &mut self.wsl,
            4 => &mut self.ram_apps,
            5 => &mut self.switch,
            6 => &mut self.perifericos,
            7 => &mut self.spotify,
            8 => &mut self.jogos,
            9 => &mut self.postits,
            10 => &mut self.git,
            _ => return,
        };
        *campo = v;
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub nomes: Nomes,
    pub intervalo_sensores_ms: u64,
    pub switch_ip: String,
    pub switch_porta: u16,
    pub switch_usuario: String,
    pub switch_senha: String,
    pub pasta_projetos: String,
    pub intervalo_git_min: u64,
    /// Desliga o WSL depois de tantos minutos parado (0 = nunca)
    pub wsl_desligar_min: u64,
    /// Saída de som do Spotify ("" = a padrão do Windows, acompanhando as trocas)
    pub spotify_saida: String,
    /// Só as saídas de som cujo nome contém um destes trechos aparecem nas configurações
    pub saidas_visiveis: Vec<String>,
    pub apps: Vec<GrupoApp>,
    pub envios: Vec<EnvioRapido>,
    pub componentes: Componentes,
    /// "" = o idioma do Windows, "pt" ou "en"
    pub idioma: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            nomes: Nomes::default(),
            intervalo_sensores_ms: 2000,
            switch_ip: "192.168.0.10".into(),
            switch_porta: 5000,
            switch_usuario: "anonymous".into(),
            switch_senha: String::new(),
            // pasta padrão de repositórios do Visual Studio; mude no config.json
            pasta_projetos: std::env::var("USERPROFILE").map(|h| format!(r"{h}\source\repos")).unwrap_or_default(),
            intervalo_git_min: 5,
            wsl_desligar_min: 15,
            spotify_saida: String::new(),
            // vazio = mostra todas as saídas de som do Windows
            saidas_visiveis: vec![],
            // limites opcionais por app (a barra fica vermelha acima deles), ex.:
            // { "nome": "Edge", "processos": ["msedge.exe"], "limite_mb": 2000 }
            apps: vec![],
            envios: vec![],
            componentes: Componentes::default(),
            idioma: String::new(),
        }
    }
}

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
        Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
        Err(_) => {
            let c = Config::default();
            if let Ok(s) = serde_json::to_string_pretty(&c) {
                let _ = std::fs::write(&arq, s);
            }
            c
        }
    }
}

pub fn salvar(c: &Config) {
    if let Ok(s) = serde_json::to_string_pretty(c) {
        let arq = pasta_dados().join("config.json");
        let tmp = arq.with_extension("tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(tmp, arq);
        }
    }
}
