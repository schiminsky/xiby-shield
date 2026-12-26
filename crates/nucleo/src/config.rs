//! Configuração do Xiby Shield: os campos, os valores padrão e como o config.json é lido.
//! O app guarda o arquivo em %APPDATA%\Xiby Shield\config.json.

use serde::{Deserialize, Serialize};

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

/// Nome curto de cada peça, mostrado na interface. Edite à vontade no config.json;
/// vazio = nome genérico no idioma da interface.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Nomes {
    pub ram1: String,
    pub ram2: String,
    pub gpu: String,
    pub teclado: String,
    pub mouse: String,
}

/// Itens da barra lateral (0..LATERAL_COMP) + cards da lousa.
pub const TOTAL_COMP: usize = 15;
pub const LATERAL_COMP: usize = 10;

/// Tema escolhido na primeira execução (0 = escuro).
pub const TEMA_PADRAO: usize = 0;

/// Pomodoro: tempos em minutos e a cor de RGB durante o foco.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Foco {
    pub trabalho_min: u32,
    pub pausa_min: u32,
    pub pausa_longa_min: u32,
    /// a cada quantos focos vem a pausa longa
    pub ciclos_longa: u32,
    pub usar_rgb: bool,
    /// RRGGBB
    pub cor: String,
    pub som: bool,
}

impl Default for Foco {
    fn default() -> Self {
        Foco { trabalho_min: 25, pausa_min: 5, pausa_longa_min: 15, ciclos_longa: 4, usar_rgb: true, cor: "FF6A00".into(), som: true }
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
    pub foco: bool,
    pub jogo: bool,
    pub rede: bool,
    pub spotify: bool,
    pub jogos: bool,
    pub postits: bool,
    pub git: bool,
    pub tarefas: bool,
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
            foco: true,
            jogo: true,
            rede: true,
            spotify: true,
            jogos: true,
            postits: true,
            git: true,
            tarefas: true,
        }
    }
}

impl Componentes {
    /// Na ordem da interface: 0..9 são os itens da barra lateral (CPU, GPU, Memória, WSL,
    /// RAM por app, Switch, Periféricos, Foco, Jogo, Rede) e 10..14 os cards da lousa
    /// (Spotify, Jogos, Post-its, Git, Tarefas).
    pub fn lista(&self) -> [bool; TOTAL_COMP] {
        [
            self.cpu, self.gpu, self.memoria, self.wsl, self.ram_apps, self.switch, self.perifericos, self.foco, self.jogo, self.rede,
            self.spotify, self.jogos, self.postits, self.git, self.tarefas,
        ]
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
            7 => &mut self.foco,
            8 => &mut self.jogo,
            9 => &mut self.rede,
            10 => &mut self.spotify,
            11 => &mut self.jogos,
            12 => &mut self.postits,
            13 => &mut self.git,
            14 => &mut self.tarefas,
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
    pub foco: Foco,
    /// Modo jogo: executáveis fechados quando um jogo da Steam abre (e reabertos ao sair)
    pub jogo_fechar: Vec<String>,
    /// Token do GitHub (só leitura basta) pra PRs, revisões e CI no card de git
    pub github_token: String,
    /// Grade da lousa: 0 = 16 × 10, 1 = 24 × 15, 2 = 32 × 20
    pub grade: usize,
    /// Tema: 0 = escuro, 1 = claro, 2 = verde, 3 = rosa
    pub tema: usize,
    /// Token pessoal do ClickUp (pk_...) e a lista onde criar tarefas
    pub clickup_token: String,
    pub clickup_lista: String,
    /// Tarefas: 0 = kanban, 1 = lista agrupada; e quanto do card fica com elas
    pub tarefas_modo: u8,
    pub tarefas_fracao: f32,
    /// largura das colunas A fazer e Fazendo do kanban (Feito fica com o resto)
    pub tarefas_colunas: [f32; 2],
    /// largura da descrição na janela de uma tarefa do ClickUp
    pub cu_div: f32,
    /// Procura versão nova nas releases do GitHub algumas vezes por dia
    pub procurar_atualizacoes: bool,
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
            foco: Foco::default(),
            jogo_fechar: vec![],
            github_token: String::new(),
            grade: crate::grade::GRADE_PADRAO,
            tema: TEMA_PADRAO,
            clickup_token: String::new(),
            clickup_lista: String::new(),
            tarefas_modo: 0,
            tarefas_fracao: 0.58,
            tarefas_colunas: [0.34, 0.33],
            cu_div: 0.6,
            procurar_atualizacoes: true,
        }
    }
}

/// Lê o texto do config.json. Campos que faltam ficam com o padrão e campos desconhecidos
/// são ignorados; `None` quando o texto não é um config (JSON quebrado, tipo errado...),
/// pra quem chamou não sobrescrever o arquivo do usuário sem guardar uma cópia.
pub fn ler(texto: &str) -> Option<Config> {
    // o serde aceitaria uma lista no lugar do objeto ("[]" viraria o config padrão)
    let v: serde_json::Value = serde_json::from_str(texto.trim_start_matches('\u{feff}')).ok()?;
    if !v.is_object() {
        return None;
    }
    serde_json::from_value(v).ok()
}

pub fn escrever(c: &Config) -> Option<String> {
    serde_json::to_string_pretty(c).ok()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn vai_e_volta() {
        let mut c = Config { tema: 3, foco: Foco { trabalho_min: 50, ..Foco::default() }, ..Config::default() };
        c.componentes.definir(5, false);
        let d = ler(&escrever(&c).unwrap()).unwrap();
        assert_eq!(d.tema, 3);
        assert!(!d.componentes.switch);
        assert_eq!(d.foco.trabalho_min, 50);
    }

    #[test]
    fn config_antigo_ganha_os_padroes() {
        // um config.json de antes de existirem tema, foco e atualizações
        let c = ler(r#"{"switch_ip": "10.0.0.2", "componentes": {"spotify": false}}"#).unwrap();
        assert_eq!(c.switch_ip, "10.0.0.2");
        assert!(!c.componentes.spotify);
        assert!(c.componentes.git);
        assert_eq!(c.foco.trabalho_min, 25);
        assert!(c.procurar_atualizacoes);
        assert_eq!(c.tema, TEMA_PADRAO);
    }

    #[test]
    fn ignora_campo_desconhecido() {
        assert!(ler("\u{feff}{\"campo_do_futuro\": [1, 2, 3]}").is_some());
    }

    #[test]
    fn texto_que_nao_e_config() {
        for t in ["", "{", "[]", "null", "42", r#"{"tema": "rosa"}"#, r#"{"switch_porta": 99999}"#] {
            assert!(ler(t).is_none(), "{t:?}");
        }
    }

    #[test]
    fn componentes_na_ordem_da_interface() {
        let mut c = Componentes::default();
        for i in 0..TOTAL_COMP {
            c.definir(i, false);
            assert!(!c.lista()[i], "item {i}");
            assert_eq!(c.lista().iter().filter(|x| !**x).count(), i + 1);
        }
        // fora da lista não mexe em nada
        let mut d = Componentes::default();
        d.definir(TOTAL_COMP, false);
        assert!(d.lista().iter().all(|x| *x));
    }
}
