//! Spotify dentro do Xiby: um aparelho Spotify Connect ("Xiby Shield") feito com o librespot,
//! mais a Web API do Spotify pra mostrar o que está tocando, listar playlists e buscar.
//!
//! - Login: OAuth com PKCE, aberto no navegador comum (o Xiby roda elevado, então o link é
//!   aberto pelo explorer) e recebido em http://127.0.0.1:8898/login. Só o refresh token fica
//!   salvo, em spotify.json.
//! - Som: librespot (rodio/WASAPI) numa thread com tokio próprio.
//! - O que está tocando e as playlists vêm do próprio aparelho (eventos do player e a lista
//!   interna do Spotify). A Web API, que tem limite de uso apertado pro ID do librespot, só é
//!   usada na busca.

use librespot::connect::{ConnectConfig, LoadRequest, LoadRequestOptions, Spirc};
use librespot::core::{authentication::Credentials, cache::Cache, config::DeviceType, config::SessionConfig, session::Session};
use librespot::playback::{
    audio_backend,
    config::{AudioFormat, Bitrate, PlayerConfig},
    mixer::{self, MixerConfig},
    player::Player,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime};

const REDIRECT: &str = "http://127.0.0.1:8898/login";
const ESCOPOS: &str = "streaming user-read-playback-state user-modify-playback-state user-read-currently-playing \
                       playlist-read-private playlist-read-collaborative user-library-read user-read-private";
pub const NOME_APARELHO: &str = "Xiby Shield";
const SEM_JANELA: u32 = 0x0800_0000;

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Salvo {
    refresh_token: String,
    device_id: String,
    volume: u8,
    /// App próprio do usuário (developer.spotify.com): a Web API dele não tem o limite
    /// apertado do ID compartilhado do librespot
    web_client_id: String,
    web_refresh: String,
}

fn pasta() -> std::path::PathBuf {
    crate::config::pasta_dados().join("spotify")
}

fn carregar() -> Salvo {
    let s: Salvo = std::fs::read_to_string(crate::config::pasta_dados().join("spotify.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    s
}

fn salvar(s: &Salvo) {
    if let Ok(t) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(crate::config::pasta_dados().join("spotify.json"), t);
    }
}

#[derive(Clone)]
pub enum Comando {
    Entrar,
    Sair,
    TocarPausar,
    Anterior,
    Proxima,
    Volume(u8),
    Aleatorio(bool),
    Playlist(usize),
    Buscar(String),
    TocarResultado(usize),
    TrazerPraCa,
    /// Pula pra esse ponto da música (0 = começo, 1 = fim)
    Pular(f32),
    Repetir(bool),
    /// Abriu (ou trocou de aba) a gaveta: 0 fila, 1 playlists, 2 álbuns, 3 busca
    Gaveta(i32),
    /// Clicou num item da gaveta
    ItemGaveta(i32, usize),
    /// Entrar com o app próprio do usuário (Client ID do developer.spotify.com); "" desliga
    EntrarWeb(String),
}

#[derive(Default, Clone)]
pub struct Tocando {
    pub musica: String,
    pub artista: String,
    pub tocando: bool,
    pub progresso_ms: u64,
    pub duracao_ms: u64,
    pub volume: u8,
    pub aleatorio: bool,
    pub repetir: bool,
    pub aqui: bool,
    pub dispositivo: String,
}

pub enum Evento {
    Login { logado: bool, texto: String },
    Tocando(Option<Tocando>),
    Capa(Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>>),
    Playlists(Vec<String>),
    /// Itens de uma aba da gaveta: (nome, linha de baixo, é o que está tocando) e um aviso
    Gaveta { aba: i32, itens: Vec<(String, String, bool)>, aviso: String },
    /// Capinhas dos itens da aba, na mesma ordem (chegam depois)
    GavetaCapas { aba: i32, capas: Vec<Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>>> },
    /// Situação do app próprio do usuário
    Web { ligado: bool, id: String, texto: String },
}

/// Item da gaveta antes de ir pra tela.
#[derive(Clone, Default)]
struct Item {
    nome: String,
    sub: String,
    uri: String,
    capa: String,
}

fn url_imagem(id: &[u8]) -> String {
    if id.is_empty() {
        return String::new();
    }
    let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
    format!("https://i.scdn.co/image/{hex}")
}

fn baixar_capinha(http: &reqwest::blocking::Client, url: &str) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    if url.is_empty() {
        return None;
    }
    let b = http.get(url).send().ok()?.bytes().ok()?;
    let img = image::load_from_memory(&b).ok()?.thumbnail(64, 64).to_rgba8();
    Some(slint::SharedPixelBuffer::clone_from_slice(img.as_raw(), img.width(), img.height()))
}

// ------------------------------------------------------------------ token

struct Token {
    acesso: String,
    // relógio de parede: o Instant do Windows pode não andar enquanto o PC está suspenso
    expira: SystemTime,
}

/// Log do Spotify em %APPDATA%\Xiby Shield\spotify.log (até ~512 KB; o anterior vira .old).
pub fn log(msg: &str) {
    use std::io::Write;
    let arq = crate::config::pasta_dados().join("spotify.log");
    if std::fs::metadata(&arq).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        let _ = std::fs::rename(&arq, arq.with_extension("log.old"));
    }
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(arq) {
        let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {msg}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    }
}

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn pedir_token(http: &reqwest::blocking::Client, form: &[(&str, &str)]) -> Result<(Token, Option<String>), String> {
    let r = http.post("https://accounts.spotify.com/api/token").form(form).send().map_err(|e| e.to_string())?;
    let st = r.status();
    let v: Value = serde_json::from_str(&r.text().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if !st.is_success() {
        return Err(v.get("error_description").or(v.get("error")).and_then(|e| e.as_str()).map(String::from).unwrap_or_else(|| tx!("erro no login", "login error")));
    }
    let acesso = v["access_token"].as_str().ok_or("sem access_token")?.to_string();
    let exp = v["expires_in"].as_u64().unwrap_or(3600);
    Ok((Token { acesso, expira: SystemTime::now() + Duration::from_secs(exp) }, v["refresh_token"].as_str().map(String::from)))
}

/// Abre a página de login do Spotify no navegador e espera a volta em 127.0.0.1:8898.
fn login(http: &reqwest::blocking::Client, client_id: &str) -> Result<(Token, String), String> {
    let (desafio, verificador) = oauth2::PkceCodeChallenge::new_random_sha256();
    let url = format!(
        "https://accounts.spotify.com/authorize?response_type=code&client_id={client_id}&redirect_uri={}&code_challenge_method=S256&code_challenge={}&scope={}",
        enc(REDIRECT),
        desafio.as_str(),
        enc(ESCOPOS)
    );
    let ouvinte = std::net::TcpListener::bind("127.0.0.1:8898").map_err(|e| tx!("porta 8898 ocupada: {e}", "port 8898 is in use: {e}"))?;
    ouvinte.set_nonblocking(true).map_err(|e| e.to_string())?;
    // O explorer abre o navegador do usuário (não um navegador elevado), mas não aceita bem o
    // link comprido do Spotify: abre um endereço curto daqui, que redireciona pro login.
    let _ = std::process::Command::new("explorer.exe").arg("http://127.0.0.1:8898/").creation_flags(SEM_JANELA).spawn();

    let limite = Instant::now() + Duration::from_secs(300);
    let codigo = loop {
        if Instant::now() > limite {
            return Err(tx!("o login demorou demais", "the login took too long").into());
        }
        match ouvinte.accept() {
            Ok((mut s, _)) => {
                let _ = s.set_nonblocking(false);
                let mut linha = String::new();
                let _ = BufReader::new(&s).read_line(&mut linha);
                let caminho = linha.split_whitespace().nth(1).unwrap_or("").to_string();
                let q = caminho.split_once('?').map(|x| x.1).unwrap_or("");
                let mut codigo = None;
                let mut erro = None;
                for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
                    match k.as_ref() {
                        "code" => codigo = Some(v.to_string()),
                        "error" => erro = Some(v.to_string()),
                        _ => {}
                    }
                }
                if codigo.is_none() && erro.is_none() {
                    if caminho == "/" {
                        let _ = write!(s, "HTTP/1.1 302 Found\r\nLocation: {url}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    } else {
                        // favicon e afins
                        let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                    }
                    continue;
                }
                let corpo = if codigo.is_some() {
                    "<h2 style='font-family:sans-serif'>Pronto! O Xiby Shield entrou no Spotify. Pode fechar esta aba.</h2>"
                } else {
                    "<h2 style='font-family:sans-serif'>O login foi cancelado.</h2>"
                };
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{corpo}", corpo.len());
                match (codigo, erro) {
                    (Some(c), _) => break c,
                    (_, e) => return Err(tx!("login recusado: {}", "login refused: {}", e.unwrap_or_default())),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(200)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let (t, refresh) = pedir_token(
        http,
        &[
            ("grant_type", "authorization_code"),
            ("code", &codigo),
            ("redirect_uri", REDIRECT),
            ("client_id", client_id),
            ("code_verifier", verificador.secret()),
        ],
    )?;
    Ok((t, refresh.ok_or(tx!("o Spotify não mandou refresh token", "Spotify didn't send a refresh token"))?))
}

// ------------------------------------------------------------------ Web API

struct Api {
    http: reqwest::blocking::Client,
    client_id: String,
    token: Option<Token>,
    /// true = usa o app próprio do usuário (web_refresh); false = o login do aparelho
    web: bool,
}

impl Api {
    fn acesso(&mut self, salvo: &mut Salvo) -> Result<String, String> {
        if let Some(t) = &self.token {
            if t.expira > SystemTime::now() + Duration::from_secs(60) {
                return Ok(t.acesso.clone());
            }
        }
        let refresh = if self.web { salvo.web_refresh.clone() } else { salvo.refresh_token.clone() };
        if refresh.is_empty() || self.client_id.is_empty() {
            return Err(tx!("sem login", "not logged in").into());
        }
        let (t, novo) = pedir_token(&self.http, &[("grant_type", "refresh_token"), ("refresh_token", &refresh), ("client_id", &self.client_id)])?;
        if let Some(r) = novo {
            if self.web {
                salvo.web_refresh = r;
            } else {
                salvo.refresh_token = r;
            }
            salvar(salvo);
        }
        let a = t.acesso.clone();
        self.token = Some(t);
        Ok(a)
    }

    fn chamar(&mut self, salvo: &mut Salvo, metodo: reqwest::Method, caminho: &str, corpo: Option<Value>) -> Result<Option<Value>, String> {
        let tk = self.acesso(salvo)?;
        let mut r = self.http.request(metodo, format!("https://api.spotify.com/v1{caminho}")).bearer_auth(tk);
        if let Some(c) = corpo {
            r = r.header("Content-Type", "application/json").body(c.to_string());
        } else {
            r = r.header("Content-Length", "0");
        }
        let resp = r.send().map_err(|e| e.to_string())?;
        let st = resp.status();
        let txt = resp.text().unwrap_or_default();
        if st.as_u16() == 401 {
            self.token = None;
        }
        if !st.is_success() {
            let msg = serde_json::from_str::<Value>(&txt).ok().and_then(|v| v["error"]["message"].as_str().map(String::from));
            return Err(msg.unwrap_or_else(|| format!("HTTP {st}")));
        }
        Ok(if txt.trim().is_empty() { None } else { serde_json::from_str(&txt).ok() })
    }

    fn get(&mut self, s: &mut Salvo, caminho: &str) -> Result<Option<Value>, String> {
        self.chamar(s, reqwest::Method::GET, caminho, None)
    }
}

fn baixar_capa(http: &reqwest::blocking::Client, url: &str) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    let b = http.get(url).send().ok()?.bytes().ok()?;
    let img = image::load_from_memory(&b).ok()?.thumbnail(384, 384).to_rgba8();
    Some(slint::SharedPixelBuffer::clone_from_slice(img.as_raw(), img.width(), img.height()))
}

// ------------------------------------------------------------------ saída de som

use librespot::playback::audio_backend::{Sink, SinkResult};
use librespot::playback::convert::Converter;
use librespot::playback::decoder::AudioPacket;

/// Aparelho de som escolhido nas configurações ("" = o padrão do Windows, seguindo as trocas).
static SAIDA: Mutex<String> = Mutex::new(String::new());

pub fn definir_saida(nome: &str) {
    if let Ok(mut s) = SAIDA.lock() {
        *s = nome.to_string();
    }
}

/// Nomes das saídas de som do Windows.
pub fn saidas() -> Vec<String> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    host.output_devices().map(|d| d.filter_map(|x| x.name().ok()).collect()).unwrap_or_default()
}

/// Qual aparelho deveria estar tocando agora (None = nenhum disponível).
fn saida_alvo() -> Option<String> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let escolhida = SAIDA.lock().map(|s| s.clone()).unwrap_or_default();
    if !escolhida.is_empty() && saidas().iter().any(|n| *n == escolhida) {
        return Some(escolhida);
    }
    cpal::default_host().default_output_device().and_then(|d| d.name().ok())
}

/// Descarta o som (quando não há nenhuma saída de áudio ligada).
struct Mudo;
impl Sink for Mudo {
    fn write(&mut self, _: AudioPacket, _: &mut Converter) -> SinkResult<()> {
        Ok(())
    }
}

/// Saída que acompanha o Windows: a do rodio fica presa ao aparelho em que foi aberta, então
/// esta confere a cada segundo qual deveria ser e, se mudou (trocou do headset pro monitor,
/// por exemplo), reabre no aparelho novo.
struct Saida {
    dentro: Box<dyn Sink>,
    formato: AudioFormat,
    aberta_em: Option<String>,
    conferida: Instant,
    tocando: bool,
}

impl Saida {
    fn abrir(formato: AudioFormat) -> Self {
        let mut s = Saida { dentro: Box::new(Mudo), formato, aberta_em: None, conferida: Instant::now(), tocando: false };
        s.reabrir(saida_alvo());
        s
    }

    fn reabrir(&mut self, alvo: Option<String>) {
        let _ = self.dentro.stop();
        // o rodio derruba o app se o aparelho não existir, então só abre o que acabou de ser visto
        self.dentro = match &alvo {
            Some(nome) => audio_backend::find(None).map(|b| b(Some(nome.clone()), self.formato)).unwrap_or_else(|| Box::new(Mudo)),
            None => Box::new(Mudo),
        };
        self.aberta_em = alvo;
        if self.tocando {
            let _ = self.dentro.start();
        }
    }
}

impl Sink for Saida {
    fn start(&mut self) -> SinkResult<()> {
        self.tocando = true;
        let alvo = saida_alvo();
        if alvo != self.aberta_em {
            self.reabrir(alvo);
            return Ok(());
        }
        self.dentro.start()
    }
    fn stop(&mut self) -> SinkResult<()> {
        self.tocando = false;
        self.dentro.stop()
    }
    fn write(&mut self, pacote: AudioPacket, conv: &mut Converter) -> SinkResult<()> {
        if self.conferida.elapsed() > Duration::from_secs(1) {
            self.conferida = Instant::now();
            let alvo = saida_alvo();
            if alvo != self.aberta_em {
                self.reabrir(alvo);
            }
        }
        self.dentro.write(pacote, conv)
    }
}

// ------------------------------------------------------------------ aparelho (librespot)

type Controle = Arc<Mutex<Option<Arc<Spirc>>>>;

/// O que o aparelho conta pra thread de controle.
enum Interno {
    Faixa { nome: String, artista: String, duracao_ms: u32, capa: String, uri: String },
    Tocando(u32),
    Pausado(u32),
    Parado,
    Volume(u16),
    Aleatorio(bool),
    Repetir(bool),
    Playlists(Vec<Item>),
    Lista { aba: i32, itens: Vec<Item> },
    ListaErro { aba: i32, erro: String },
    Capas { aba: i32, capas: Vec<Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>>> },
    Erro(String),
    Usuario(String),
}

/// Lista de playlists da conta (a mesma da barra lateral do app), sem a Web API.
async fn playlists(session: &Session) -> Result<Vec<Item>, String> {
    use librespot::protocol::playlist4_external::SelectedListContent;
    use protobuf::Message;
    let b = session.spclient().get_rootlist(0, Some(500)).await.map_err(|e| e.to_string())?;
    let l = SelectedListContent::parse_from_bytes(&b).map_err(|e| e.to_string())?;
    let c = l.contents.get_or_default();
    let mut v = Vec::new();
    for (i, it) in c.items.iter().enumerate() {
        let uri = it.uri().to_string();
        if !uri.starts_with("spotify:playlist:") {
            continue; // pastas e separadores
        }
        let attr = c.meta_items.get(i).map(|m| m.attributes.get_or_default().clone()).unwrap_or_default();
        let nome = attr.name().to_string();
        v.push(Item {
            nome: if nome.is_empty() { tx!("(sem nome)", "(untitled)").into() } else { nome },
            sub: c.meta_items.get(i).map(|m| tx!("{} músicas", "{} songs", m.length())).unwrap_or_default(),
            uri,
            // playlist sem foto própria: o Spotify monta um mosaico, que vem em picture_size
            capa: if !attr.picture().is_empty() {
                url_imagem(attr.picture())
            } else {
                attr.picture_size
                    .iter()
                    .find(|p| p.target_name() == "small" || p.target_name() == "default")
                    .or(attr.picture_size.first())
                    .map(|p| p.url().to_string())
                    .unwrap_or_default()
            },
        });
    }
    Ok(v)
}

/// Músicas de uma playlist, álbum ou das curtidas (até `max`), sem a Web API.
async fn faixas(session: &Session, contexto: &str, max: usize) -> Result<Vec<Item>, String> {
    use librespot::core::SpotifyUri;
    use librespot::metadata::{Metadata, Track};
    use librespot::protocol::context_page::ContextPage;
    let c = session.spclient().get_context(contexto).await.map_err(|e| e.to_string())?;
    let mut uris: Vec<String> = Vec::new();
    for p in &c.pages {
        let mut faixas: Vec<String> = p.tracks.iter().map(|t| t.uri().to_string()).collect();
        // página que ainda não veio: busca pelo endereço dela
        if faixas.is_empty() && !p.page_url().is_empty() {
            if let Ok(b) = session.spclient().get_next_page(p.page_url()).await {
                if let Ok(pg) = protobuf_json_mapping::parse_from_str::<ContextPage>(&String::from_utf8_lossy(&b)) {
                    faixas = pg.tracks.iter().map(|t| t.uri().to_string()).collect();
                }
            }
        }
        uris.extend(faixas.into_iter().filter(|u| u.starts_with("spotify:track:")));
        if uris.len() >= max {
            break;
        }
    }
    uris.truncate(max);
    let pedidos = uris.iter().map(|u| async move {
        let id = SpotifyUri::from_uri(u).ok()?;
        let t = Track::get(session, &id).await.ok()?;
        let capa = t.album.covers.0.iter().min_by_key(|i| i.width).and_then(|i| i.id.to_base16().ok()).map(|h| format!("https://i.scdn.co/image/{h}")).unwrap_or_default();
        Some(Item { nome: t.name, sub: t.artists.iter().map(|a| a.name.clone()).collect::<Vec<_>>().join(", "), uri: u.clone(), capa })
    });
    Ok(futures_util::future::join_all(pedidos).await.into_iter().flatten().collect())
}

/// Protobuf da coleção (collection2v2), escrito à mão: o librespot não compila esse .proto.
///   PageRequest  { 1 username, 2 set, 3 pagination_token, 4 limit }
///   PageResponse { 1 repeated CollectionItem { 1 uri, 2 added_at, 3 is_removed, 4 context_uri }, 2 next_page_token }
mod pb {
    fn varint(v: &mut Vec<u8>, mut n: u64) {
        loop {
            let b = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                v.push(b);
                break;
            }
            v.push(b | 0x80);
        }
    }
    fn texto(v: &mut Vec<u8>, campo: u64, s: &str) {
        if s.is_empty() {
            return;
        }
        varint(v, campo << 3 | 2);
        varint(v, s.len() as u64);
        v.extend_from_slice(s.as_bytes());
    }
    pub fn pedido_colecao(usuario: &str, conjunto: &str, token: &str, limite: u32) -> Vec<u8> {
        let mut v = Vec::new();
        texto(&mut v, 1, usuario);
        texto(&mut v, 2, conjunto);
        texto(&mut v, 3, token);
        varint(&mut v, 4 << 3);
        varint(&mut v, limite as u64);
        v
    }
    fn ler_varint(b: &[u8], i: &mut usize) -> Option<u64> {
        let mut n = 0u64;
        for k in 0..10 {
            let x = *b.get(*i)?;
            *i += 1;
            n |= ((x & 0x7f) as u64) << (7 * k);
            if x & 0x80 == 0 {
                return Some(n);
            }
        }
        None
    }
    /// Percorre os campos: (número, valor varint, bytes do campo delimitado)
    fn campos(b: &[u8]) -> Vec<(u64, u64, &[u8])> {
        let mut v = Vec::new();
        let mut i = 0;
        while i < b.len() {
            let Some(chave) = ler_varint(b, &mut i) else { break };
            match chave & 7 {
                0 => {
                    let Some(n) = ler_varint(b, &mut i) else { break };
                    v.push((chave >> 3, n, &b[0..0]));
                }
                2 => {
                    let Some(n) = ler_varint(b, &mut i) else { break };
                    let fim = (i + n as usize).min(b.len());
                    v.push((chave >> 3, 0, &b[i..fim]));
                    i = fim;
                }
                1 => i += 8,
                5 => i += 4,
                _ => break,
            }
        }
        v
    }
    /// (uris não removidos, próximo token)
    pub fn resposta_colecao(b: &[u8]) -> (Vec<String>, String) {
        let mut uris = Vec::new();
        let mut proximo = String::new();
        for (campo, _, dado) in campos(b) {
            match campo {
                1 => {
                    let mut uri = String::new();
                    let mut removido = false;
                    for (c, n, d) in campos(dado) {
                        match c {
                            1 => uri = String::from_utf8_lossy(d).into_owned(),
                            3 => removido = n != 0,
                            _ => {}
                        }
                    }
                    if !removido && !uri.is_empty() {
                        uris.push(uri);
                    }
                }
                2 => proximo = String::from_utf8_lossy(dado).into_owned(),
                _ => {}
            }
        }
        (uris, proximo)
    }
}

/// Álbuns salvos na biblioteca, pela coleção interna do Spotify (sem a Web API).
async fn albuns_salvos(session: &Session) -> Result<Vec<Item>, String> {
    use librespot::core::SpotifyUri;
    use librespot::metadata::{Album, Metadata};
    let mut uris: Vec<String> = Vec::new();
    // o conjunto "collection" tem as músicas curtidas e os álbuns salvos misturados
    let mut token = String::new();
    for _ in 0..10 {
        let corpo = pb::pedido_colecao(&session.username(), "collection", &token, 500);
        let mut h = http::HeaderMap::new();
        let tipo = http::HeaderValue::from_static("application/vnd.collection-v2.spotify.proto");
        h.insert(http::header::CONTENT_TYPE, tipo.clone());
        h.insert(http::header::ACCEPT, tipo);
        let b = session
            .spclient()
            .request(&http::Method::POST, "/collection/v2/paging", Some(h), Some(&corpo))
            .await
            .map_err(|e| e.to_string())?;
        let (itens, proximo) = pb::resposta_colecao(&b);
        uris.extend(itens.into_iter().filter(|u| u.starts_with("spotify:album:")));
        if proximo.is_empty() || uris.len() >= 200 {
            break;
        }
        token = proximo;
    }
    uris.truncate(200);
    let pedidos = uris.iter().map(|u| async move {
        let id = SpotifyUri::from_uri(u).ok()?;
        let a = Album::get(session, &id).await.ok()?;
        let capa = a.covers.0.iter().min_by_key(|i| i.width).and_then(|i| i.id.to_base16().ok()).map(|h| format!("https://i.scdn.co/image/{h}")).unwrap_or_default();
        Some(Item { nome: a.name, sub: a.artists.iter().map(|x| x.name.clone()).collect::<Vec<_>>().join(", "), uri: u.clone(), capa })
    });
    Ok(futures_util::future::join_all(pedidos).await.into_iter().flatten().collect())
}

/// Busca de músicas pelo mesmo caminho que resolve playlists (spotify:search:...), sem a Web API.
async fn buscar(session: &Session, q: &str) -> Result<Vec<Item>, String> {
    let termo: Vec<String> = q.split_whitespace().map(enc).collect();
    faixas(session, &format!("spotify:search:{}", termo.join("+")), 20).await
}

/// Liga o tokio do aparelho e a sessão, pra a thread de controle pedir coisas assíncronas.
type Sessao = Arc<Mutex<Option<(tokio::runtime::Handle, Session)>>>;

/// Sobe o aparelho Spotify Connect numa thread própria e o reconecta se a sessão cair.
fn iniciar_aparelho(device_id: String, volume: u8, acesso: Arc<Mutex<String>>, controle: Controle, sessao: Sessao, reconectar: Arc<AtomicBool>, tx: mpsc::Sender<Interno>) {
    std::thread::Builder::new()
        .name("spotify-som".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(r) => r,
                Err(e) => {
                    let _ = tx.send(Interno::Erro(format!("tokio: {e}")));
                    return;
                }
            };
            let mut tentativa = 0u32;
            loop {
                log(&format!("aparelho: conectando (tentativa {tentativa})"));
                let tx2 = tx.clone();
                let r: Result<(), String> = rt.block_on(async {
                    let mut cfg = SessionConfig::default();
                    cfg.device_id = device_id.clone();
                    let dir = pasta();
                    let cache = Cache::new(Some(&dir), Some(&dir), None, None).ok();
                    // da segunda vez em diante a sessão usa as credenciais que ela mesma guardou
                    let cred = match cache.as_ref().and_then(|c| c.credentials()) {
                        Some(c) if tentativa == 0 => c,
                        _ => Credentials::with_access_token(acesso.lock().map(|a| a.clone()).unwrap_or_default()),
                    };
                    let session = Session::new(cfg, cache);
                    let mixer = mixer::find(None).ok_or("sem mixer")?(MixerConfig::default()).map_err(|e| e.to_string())?;
                    let player = Player::new(
                        PlayerConfig { bitrate: Bitrate::Bitrate320, normalisation: true, ..Default::default() },
                        session.clone(),
                        mixer.get_soft_volume(),
                        || Box::new(Saida::abrir(AudioFormat::default())) as Box<dyn Sink>,
                    );
                    let mut eventos = player.get_player_event_channel();
                    let conf = ConnectConfig {
                        name: NOME_APARELHO.into(),
                        device_type: DeviceType::Computer,
                        initial_volume: (volume as u32 * u16::MAX as u32 / 100) as u16,
                        ..Default::default()
                    };
                    // rede ainda voltando (logo depois da suspensão) pode deixar a conexão pendurada: desiste em 30 s
                    let (spirc, tarefa) = tokio::time::timeout(Duration::from_secs(30), Spirc::new(conf, session.clone(), cred, player, mixer))
                        .await
                        .map_err(|_| "a conexão demorou mais de 30 s".to_string())?
                        .map_err(|e| e.to_string())?;
                    if let Ok(mut c) = controle.lock() {
                        *c = Some(Arc::new(spirc));
                    }
                    log(&format!("aparelho: conectado como {}", session.username()));
                    let _ = tx2.send(Interno::Usuario(session.username()));
                    if let Ok(mut x) = sessao.lock() {
                        *x = Some((tokio::runtime::Handle::current(), session.clone()));
                    }

                    // eventos do player -> thread de controle
                    let t = tx2.clone();
                    let ouvir = async move {
                        use librespot::metadata::audio::UniqueFields;
                        use librespot::playback::player::PlayerEvent as E;
                        while let Some(e) = eventos.recv().await {
                            let m = match e {
                                E::TrackChanged { audio_item: a } => {
                                    let artista = match &a.unique_fields {
                                        UniqueFields::Track { artists, .. } => artists.iter().map(|x| x.name.clone()).collect::<Vec<_>>().join(", "),
                                        UniqueFields::Episode { show_name, .. } => show_name.clone(),
                                        UniqueFields::Local { artists, .. } => artists.clone().unwrap_or_default(),
                                    };
                                    // a maior capa (640 px): o card mostra ela grande
                                    let capa = a.covers.iter().max_by_key(|c| c.width).map(|c| c.url.clone()).unwrap_or_default();
                                    Interno::Faixa { nome: a.name.clone(), artista, duracao_ms: a.duration_ms, capa, uri: a.uri.clone() }
                                }
                                E::Playing { position_ms, .. } | E::PositionCorrection { position_ms, .. } | E::Seeked { position_ms, .. } | E::PositionChanged { position_ms, .. } => {
                                    Interno::Tocando(position_ms)
                                }
                                E::Paused { position_ms, .. } => Interno::Pausado(position_ms),
                                E::Stopped { .. } | E::SessionDisconnected { .. } => Interno::Parado,
                                E::VolumeChanged { volume } => Interno::Volume(volume),
                                E::ShuffleChanged { shuffle } => Interno::Aleatorio(shuffle),
                                E::RepeatChanged { context, track } => Interno::Repetir(context || track),
                                _ => continue,
                            };
                            if t.send(m).is_err() {
                                break;
                            }
                        }
                    };

                    // playlists: agora e a cada 10 minutos
                    let t = tx2.clone();
                    let s2 = session.clone();
                    let listas = async move {
                        loop {
                            match playlists(&s2).await {
                                Ok(v) => {
                                    let _ = t.send(Interno::Playlists(v));
                                }
                                Err(e) => {
                                    let _ = t.send(Interno::Erro(format!("playlists: {e}")));
                                }
                            }
                            tokio::time::sleep(Duration::from_secs(600)).await;
                        }
                    };

                    // vigia: a conexão pode cair em silêncio (PC suspenso, internet oscilando) sem a
                    // tarefa do Spirc terminar; aí os comandos somem. Sessão inválida ou pedido da
                    // thread de controle (play sem resposta) derruba tudo e o laço reconecta.
                    let (s3, rc) = (session.clone(), reconectar.clone());
                    let vigia = async move {
                        loop {
                            tokio::time::sleep(Duration::from_secs(5)).await;
                            if s3.is_invalid() {
                                log("vigia: sessão inválida, reconectando");
                                break;
                            }
                            if rc.swap(false, Ordering::SeqCst) {
                                log("vigia: reconexão pedida");
                                break;
                            }
                        }
                    };

                    tokio::select! {
                        _ = tarefa => log("aparelho: a tarefa do Spirc terminou"),
                        _ = ouvir => log("aparelho: o canal de eventos do player fechou"),
                        _ = listas => {}
                        _ = vigia => {}
                    }
                    Ok(())
                });
                if let Ok(mut c) = controle.lock() {
                    *c = None;
                }
                if let Ok(mut x) = sessao.lock() {
                    *x = None;
                }
                let _ = tx.send(Interno::Parado);
                match r {
                    Ok(()) => tentativa = 0,
                    Err(e) => {
                        tentativa += 1;
                        log(&format!("aparelho: falhou: {e}"));
                        let _ = tx.send(Interno::Erro(format!("aparelho: {e}")));
                    }
                }
                std::thread::sleep(Duration::from_secs(if tentativa > 3 { 60 } else { 2 }));
            }
        })
        .ok();
}

// ------------------------------------------------------------------ Web API (app próprio)

fn item_json(t: &Value) -> Option<Item> {
    let nome = t["name"].as_str()?.to_string();
    let uri = t["uri"].as_str()?.to_string();
    let sub = t["artists"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    let imgs = t["album"]["images"].as_array().or(t["images"].as_array());
    let capa = imgs.and_then(|i| i.last()).and_then(|i| i["url"].as_str()).unwrap_or_default().to_string();
    Some(Item { nome, sub, uri, capa })
}

/// Fila de verdade (a próxima de cada vez, como no app), pela Web API.
fn fila_web(web: &mut Api, salvo: &mut Salvo) -> Result<Vec<Item>, String> {
    let v = web.get(salvo, "/me/player/queue")?.unwrap_or_default();
    let mut itens: Vec<Item> = item_json(&v["currently_playing"]).into_iter().collect();
    itens.extend(v["queue"].as_array().into_iter().flatten().filter_map(item_json));
    Ok(itens)
}

fn albuns_web(web: &mut Api, salvo: &mut Salvo) -> Result<Vec<Item>, String> {
    let v = web.get(salvo, "/me/albums?limit=50")?.unwrap_or_default();
    Ok(v["items"].as_array().into_iter().flatten().filter_map(|a| item_json(&a["album"])).collect())
}

fn buscar_web(web: &mut Api, salvo: &mut Salvo, q: &str) -> Result<Vec<Item>, String> {
    let v = web.get(salvo, &format!("/search?type=track&limit=20&q={}", enc(q)))?.unwrap_or_default();
    Ok(v["tracks"]["items"].as_array().into_iter().flatten().filter_map(item_json).collect())
}

// ------------------------------------------------------------------ gaveta

/// Manda a aba pra tela (sem capas) e baixa as capinhas numa thread à parte.
fn mostrar_aba(aba: i32, itens: &[Item], atual: &str, aviso: &str, tx: &mpsc::Sender<Interno>, http: &reqwest::blocking::Client, ao_evento: &dyn Fn(Evento)) {
    ao_evento(Evento::Gaveta {
        aba,
        itens: itens.iter().map(|i| (i.nome.clone(), i.sub.clone(), !atual.is_empty() && i.uri == atual)).collect(),
        aviso: aviso.into(),
    });
    let urls: Vec<String> = itens.iter().map(|i| i.capa.clone()).collect();
    if urls.iter().all(|u| u.is_empty()) {
        return;
    }
    // 4 downloads ao mesmo tempo; a tela recebe as capas em lotes, conforme chegam
    let urls = std::sync::Arc::new(urls);
    let prox = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let feitas = std::sync::Arc::new(std::sync::Mutex::new(vec![None; urls.len()]));
    let restantes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(4));
    for _ in 0..4 {
        let (tx, http, urls, prox, feitas, restantes) = (tx.clone(), http.clone(), urls.clone(), prox.clone(), feitas.clone(), restantes.clone());
        std::thread::spawn(move || {
            let mut desde = 0usize;
            loop {
                let i = prox.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= urls.len() {
                    break;
                }
                // tenta duas vezes (a CDN às vezes recusa quando são muitas seguidas)
                let c = baixar_capinha(&http, &urls[i]).or_else(|| {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    baixar_capinha(&http, &urls[i])
                });
                if let Ok(mut f) = feitas.lock() {
                    f[i] = c;
                }
                desde += 1;
                if desde >= 8 {
                    desde = 0;
                    if let Ok(f) = feitas.lock() {
                        let _ = tx.send(Interno::Capas { aba, capas: f.clone() });
                    }
                }
            }
            // a última thread a terminar manda tudo
            if restantes.fetch_sub(1, std::sync::atomic::Ordering::AcqRel) == 1 {
                if let Ok(f) = feitas.lock() {
                    let _ = tx.send(Interno::Capas { aba, capas: f.clone() });
                }
            }
        });
    }
}

/// Roda `f` no tokio do aparelho e manda o resultado como uma aba da gaveta.
fn pedir_aba<F, Fut>(sessao: &Sessao, tx: &mpsc::Sender<Interno>, aba: i32, f: F) -> bool
where
    F: FnOnce(Session) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<Vec<Item>, String>> + Send + 'static,
{
    let Some((h, sess)) = sessao.lock().ok().and_then(|x| x.clone()) else { return false };
    let t = tx.clone();
    h.spawn(async move {
        match f(sess).await {
            Ok(v) => drop(t.send(Interno::Lista { aba, itens: v })),
            Err(e) => drop(t.send(Interno::ListaErro { aba, erro: e })),
        }
    });
    true
}

// ------------------------------------------------------------------ thread principal

pub fn iniciar(rx: mpsc::Receiver<Comando>, ao_evento: impl Fn(Evento) + Send + Sync + 'static) {
    std::thread::Builder::new()
        .name("spotify".into())
        .stack_size(1024 * 1024)
        .spawn(move || {
            let mut salvo = carregar();
            if salvo.device_id.is_empty() {
                salvo.device_id = format!("{:040x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(7));
                salvo.volume = 50;
                salvar(&salvo);
            }
            let client_id = SessionConfig::default().client_id;
            let http = reqwest::blocking::Client::builder().timeout(Duration::from_secs(15)).build().unwrap_or_default();
            let mut api = Api { http: http.clone(), client_id: client_id.clone(), token: None, web: false };
            // Web API pelo app do próprio usuário, se ele configurou
            let mut web = Api { http: http.clone(), client_id: salvo.web_client_id.clone(), token: None, web: true };
            let web_status = |s: &Salvo| -> Evento {
                if s.web_client_id.is_empty() {
                    Evento::Web { ligado: false, id: String::new(), texto: tx!("não configurado: busca e álbuns usam o caminho interno", "not set up: search and albums use the internal path").into() }
                } else if s.web_refresh.is_empty() {
                    Evento::Web { ligado: false, id: s.web_client_id.clone(), texto: "falta entrar com este app".into() }
                } else {
                    Evento::Web { ligado: true, id: s.web_client_id.clone(), texto: "conectado: busca, álbuns e fila pela API oficial".into() }
                }
            };
            ao_evento(web_status(&salvo));
            let controle: Controle = Arc::new(Mutex::new(None));
            let acesso = Arc::new(Mutex::new(String::new()));
            let (tx_int, rx_int) = mpsc::channel::<Interno>();
            let mut aparelho_ligado = false;

            let mut playlists: Vec<String> = Vec::new();
            // resultados da busca antiga (a busca agora vive na gaveta)
            let resultados: Vec<String> = Vec::new();
            let mut faixa: Option<Tocando> = None;
            // posição: valor + quando foi lido (a barra anda sozinha entre os eventos)
            let mut pos_ms: u32 = 0;
            let mut pos_quando = Instant::now();
            let mut tocando = false;
            let mut volume = salvo.volume.max(1);
            let mut aleatorio = false;
            let mut repetir = false;
            let mut usuario = String::new();
            let sessao: Sessao = Arc::new(Mutex::new(None));
            let reconectar = Arc::new(AtomicBool::new(false));
            // play que ainda não teve resposta do player, e o que repetir depois de reconectar
            // (quando, comando, se já é a repetição)
            let mut pendente: Option<(Instant, Comando, bool)> = None;
            let mut repetir_depois: Option<Comando> = None;
            let mut repetir_em: Option<Instant> = None;
            // pra perceber que o PC voltou da suspensão (o laço nunca fica mais de 10 s parado)
            let mut relogio = SystemTime::now();
            let mut token_em = SystemTime::now();
            // gaveta: o que está tocando (contexto e faixa) e os itens de cada aba (pra saber o que foi clicado)
            let mut contexto = String::new();
            let mut faixa_uri = String::new();
            let mut lista_playlists: Vec<Item> = Vec::new();
            let mut gaveta: [Vec<Item>; 4] = Default::default();
            let mut aba_aberta: i32 = -1;

            let login_status = |logado: bool, texto: &str| ao_evento(Evento::Login { logado, texto: texto.to_string() });

            if salvo.refresh_token.is_empty() {
                login_status(false, &tx!("entre com a sua conta Premium", "log in with your Premium account"));
            }

            loop {
                // ---- voltou da suspensão: a conexão com o Spotify não sobrevive; reconecta já
                let agora = SystemTime::now();
                let pulo = agora.duration_since(relogio).unwrap_or_default();
                relogio = agora;
                let suspendeu = pulo > Duration::from_secs(60);
                if suspendeu {
                    log(&format!("o PC ficou parado {} min (suspensão?), reconectando", pulo.as_secs() / 60));
                }
                // token novo de tempos em tempos e antes de qualquer reconexão (vale 1 h)
                if aparelho_ligado && (suspendeu || agora.duration_since(token_em).unwrap_or_default() > Duration::from_secs(40 * 60)) {
                    match api.acesso(&mut salvo) {
                        Ok(a) => {
                            if let Ok(mut x) = acesso.lock() {
                                *x = a;
                            }
                            token_em = agora;
                        }
                        Err(e) => log(&format!("token: não renovou: {e}")),
                    }
                }
                if aparelho_ligado && suspendeu {
                    reconectar.store(true, Ordering::SeqCst);
                    login_status(true, &tx!("reconectando ao Spotify…", "reconnecting to Spotify…"));
                }

                // ---- liga o aparelho assim que houver login
                if !salvo.refresh_token.is_empty() && !aparelho_ligado {
                    match api.acesso(&mut salvo) {
                        Ok(a) => {
                            if let Ok(mut x) = acesso.lock() {
                                *x = a;
                            }
                            iniciar_aparelho(salvo.device_id.clone(), volume, acesso.clone(), controle.clone(), sessao.clone(), reconectar.clone(), tx_int.clone());
                            aparelho_ligado = true;
                            login_status(true, &tx!("conectando…", "connecting…"));
                            ao_evento(Evento::Playlists(vec![tx!("Músicas curtidas", "Liked Songs").into()]));
                        }
                        Err(e) => login_status(false, &tx!("login expirou ({e}), entre de novo", "login expired ({e}), log in again")),
                    }
                }

                // ---- o que o aparelho contou
                while let Ok(m) = rx_int.try_recv() {
                    match m {
                        Interno::Faixa { nome, artista, duracao_ms, capa, uri } => {
                            pendente = None;
                            faixa_uri = uri;
                            if aba_aberta == 0 {
                                mostrar_aba(0, &gaveta[0], &faixa_uri, "", &tx_int, &http, &ao_evento);
                            }
                            faixa = Some(Tocando { musica: nome, artista, duracao_ms: duracao_ms as u64, ..Default::default() });
                            pos_ms = 0;
                            pos_quando = Instant::now();
                            ao_evento(Evento::Capa(if capa.is_empty() { None } else { baixar_capa(&http, &capa) }));
                        }
                        Interno::Tocando(p) => {
                            pendente = None;
                            tocando = true;
                            pos_ms = p;
                            pos_quando = Instant::now();
                        }
                        Interno::Pausado(p) => {
                            tocando = false;
                            pos_ms = p;
                        }
                        Interno::Parado => {
                            tocando = false;
                            faixa = None;
                            ao_evento(Evento::Capa(None));
                        }
                        Interno::Volume(v) => {
                            volume = ((v as u32 * 100 + u16::MAX as u32 / 2) / u16::MAX as u32) as u8;
                            if volume > 0 && volume != salvo.volume {
                                salvo.volume = volume;
                                salvar(&salvo);
                            }
                        }
                        Interno::Aleatorio(b) => aleatorio = b,
                        Interno::Repetir(b) => repetir = b,
                        Interno::Usuario(u) => {
                            usuario = u;
                            // reconectou: repete o play que tinha se perdido (dá um tempinho pro aparelho subir)
                            if repetir_depois.is_some() {
                                repetir_em = Some(Instant::now() + Duration::from_secs(2));
                            }
                            login_status(true, &tx!("pronto", "ready"));
                        }
                        Interno::Playlists(v) => {
                            let mut nomes = vec![tx!("Músicas curtidas", "Liked Songs").to_string()];
                            playlists = vec![String::new()];
                            lista_playlists = vec![Item { nome: tx!("Músicas curtidas", "Liked Songs").into(), sub: tx!("suas músicas salvas", "your saved songs").into(), uri: String::new(), capa: String::new() }];
                            for it in v {
                                nomes.push(it.nome.clone());
                                playlists.push(it.uri.clone());
                                lista_playlists.push(it);
                            }
                            ao_evento(Evento::Playlists(nomes));
                            if aba_aberta == 1 {
                                gaveta[1] = lista_playlists.clone();
                                mostrar_aba(1, &gaveta[1], &contexto, "", &tx_int, &http, &ao_evento);
                            }
                        }
                        Interno::Lista { aba, itens } => {
                            let i = aba.clamp(0, 3) as usize;
                            gaveta[i] = itens;
                            let aviso = &if gaveta[i].is_empty() { tx!("nada aqui", "nothing here") } else { String::new() };
                            let atual = if aba == 0 || aba == 3 { faixa_uri.clone() } else { contexto.clone() };
                            mostrar_aba(aba, &gaveta[i], &atual, aviso, &tx_int, &http, &ao_evento);
                        }
                        Interno::Capas { aba, capas } => ao_evento(Evento::GavetaCapas { aba, capas }),
                        Interno::ListaErro { aba, erro } => {
                            // mostra o erro dentro da própria aba (com o que já tinha, se tinha)
                            let i = aba.clamp(0, 3) as usize;
                            if gaveta[i].is_empty() {
                                ao_evento(Evento::Gaveta { aba, itens: vec![], aviso: tx!("não consegui carregar: {erro}", "couldn't load: {erro}") });
                            }
                        }
                        Interno::Erro(e) => {
                            log(&format!("erro: {e}"));
                            login_status(true, &e);
                        }
                    }
                }
                // mostra o estado (a barra de progresso anda a cada volta)
                match &faixa {
                    Some(f) => {
                        let andou = if tocando { pos_quando.elapsed().as_millis() as u64 } else { 0 };
                        let mut t = f.clone();
                        t.progresso_ms = (pos_ms as u64 + andou).min(t.duracao_ms);
                        t.tocando = tocando;
                        t.volume = volume;
                        t.aleatorio = aleatorio;
                        t.repetir = repetir;
                        t.aqui = true;
                        t.dispositivo = NOME_APARELHO.into();
                        ao_evento(Evento::Tocando(Some(t)));
                    }
                    None => ao_evento(Evento::Tocando(None)),
                }

                // ---- espera, atendendo os comandos na hora
                let espera = if crate::bandeja::visivel() { Duration::from_millis(1000) } else { Duration::from_secs(10) };
                // play sem resposta em 8 s: a conexão caiu sem avisar; reconecta e repete uma vez
                if let Some((quando, cmd, repetido)) = &pendente {
                    if quando.elapsed() > Duration::from_secs(8) {
                        log(&format!("play sem resposta em 8 s (repetição: {repetido})"));
                        if *repetido {
                            login_status(true, &tx!("o Spotify não respondeu; tente de novo", "Spotify didn't respond; try again"));
                        } else {
                            repetir_depois = Some(cmd.clone());
                            reconectar.store(true, Ordering::SeqCst);
                            login_status(true, &tx!("reconectando ao Spotify…", "reconnecting to Spotify…"));
                        }
                        pendente = None;
                    }
                }
                let mut eh_repeticao = false;
                let c = match repetir_em {
                    Some(t) if Instant::now() >= t => {
                        repetir_em = None;
                        match repetir_depois.take() {
                            Some(c) => {
                                eh_repeticao = true;
                                c
                            }
                            None => continue,
                        }
                    }
                    _ => {
                        let espera = if repetir_em.is_some() || pendente.is_some() { espera.min(Duration::from_millis(500)) } else { espera };
                        let Ok(c) = rx.recv_timeout(espera) else { continue };
                        c
                    }
                };
                // só os comandos que mandam tocar algo esperam resposta do player
                let espera_resposta = matches!(c, Comando::Playlist(_) | Comando::TocarResultado(_) | Comando::ItemGaveta(_, _))
                    || (matches!(c, Comando::TocarPausar) && !tocando);
                let copia = if espera_resposta { Some(c.clone()) } else { None };
                let spirc = || controle.lock().ok().and_then(|c| c.clone());
                let r: Result<(), String> = (|| {
                    let s = || spirc().ok_or_else(|| tx!("o aparelho ainda está conectando", "the device is still connecting").to_string());
                    match c {
                        Comando::Entrar => {
                            login_status(false, &tx!("entre pelo navegador (ou abra 127.0.0.1:8898)", "log in through the browser (or open 127.0.0.1:8898)"));
                            let (t, refresh) = login(&http, &client_id)?;
                            salvo.refresh_token = refresh;
                            salvar(&salvo);
                            api.token = Some(t);
                            // apaga credenciais antigas da sessão
                            let _ = std::fs::remove_file(pasta().join("credentials.json"));
                            aparelho_ligado = false;
                        }
                        Comando::Sair => {
                            if let Some(x) = spirc() {
                                let _ = x.shutdown();
                            }
                            salvo.refresh_token.clear();
                            salvar(&salvo);
                            let _ = std::fs::remove_file(pasta().join("credentials.json"));
                            api.token = None;
                            login_status(false, &tx!("saiu da conta", "logged out"));
                        }
                        Comando::TocarPausar => {
                            let x = s()?;
                            if faixa.is_some() {
                                x.play_pause().map_err(|e| e.to_string())?;
                            } else {
                                // nada tocando aqui: puxa o que estiver tocando em outro aparelho
                                x.transfer(None).map_err(|e| e.to_string())?;
                            }
                        }
                        Comando::Anterior => s()?.prev().map_err(|e| e.to_string())?,
                        Comando::Proxima => s()?.next().map_err(|e| e.to_string())?,
                        Comando::Volume(v) => {
                            s()?.set_volume((v as u32 * u16::MAX as u32 / 100) as u16).map_err(|e| e.to_string())?;
                            volume = v;
                        }
                        Comando::Repetir(b) => {
                            s()?.repeat(b).map_err(|e| e.to_string())?;
                            repetir = b;
                        }
                        Comando::Aleatorio(b) => {
                            s()?.shuffle(b).map_err(|e| e.to_string())?;
                            aleatorio = b;
                        }
                        Comando::Playlist(i) => {
                            let x = s()?;
                            let uri = match playlists.get(i) {
                                Some(u) if !u.is_empty() => u.clone(),
                                _ => format!("spotify:user:{usuario}:collection"),
                            };
                            contexto = uri.clone();
                            x.activate().map_err(|e| e.to_string())?;
                            x.load(LoadRequest::from_context_uri(uri, LoadRequestOptions { start_playing: true, ..Default::default() }))
                                .map_err(|e| e.to_string())?;
                        }
                        Comando::TocarResultado(i) => {
                            let x = s()?;
                            let uri = resultados.get(i).cloned().ok_or("resultado sumiu")?;
                            x.activate().map_err(|e| e.to_string())?;
                            x.load(LoadRequest::from_tracks(vec![uri], LoadRequestOptions { start_playing: true, ..Default::default() }))
                                .map_err(|e| e.to_string())?;
                        }
                        Comando::TrazerPraCa => s()?.transfer(None).map_err(|e| e.to_string())?,
                        Comando::EntrarWeb(id) => {
                            let id = id.trim().to_string();
                            salvo.web_client_id = id.clone();
                            salvo.web_refresh.clear();
                            web = Api { http: http.clone(), client_id: id.clone(), token: None, web: true };
                            salvar(&salvo);
                            if !id.is_empty() {
                                ao_evento(Evento::Web { ligado: false, id: id.clone(), texto: tx!("autorize no navegador que abriu…", "authorize in the browser that opened…").into() });
                                match login(&http, &id) {
                                    Ok((t, refresh)) => {
                                        salvo.web_refresh = refresh;
                                        salvar(&salvo);
                                        web.token = Some(t);
                                        gaveta[2].clear();
                                    }
                                    Err(e) => {
                                        ao_evento(Evento::Web { ligado: false, id, texto: tx!("não deu: {e}", "didn't work: {e}") });
                                        return Ok(());
                                    }
                                }
                            }
                            ao_evento(web_status(&salvo));
                        }
                        Comando::Gaveta(aba) => {
                            aba_aberta = aba;
                            match aba {
                                0 if !salvo.web_refresh.is_empty() && fila_web(&mut web, &mut salvo).map(|v| gaveta[0] = v).is_ok() => {
                                    mostrar_aba(0, &gaveta[0], &faixa_uri, &if gaveta[0].is_empty() { tx!("fila vazia", "queue is empty") } else { String::new() }, &tx_int, &http, &ao_evento);
                                }
                                0 => {
                                    if contexto.is_empty() {
                                        ao_evento(Evento::Gaveta { aba, itens: vec![], aviso: tx!("Escolha uma playlist ou álbum pra ver as músicas aqui", "Pick a playlist or album to see its songs here").into() });
                                    } else {
                                        // mostra o que já tinha e atualiza em segundo plano
                                        mostrar_aba(0, &gaveta[0], &faixa_uri, &if gaveta[0].is_empty() { tx!("carregando…", "loading…") } else { String::new() }, &tx_int, &http, &ao_evento);
                                        let ctx = contexto.clone();
                                        pedir_aba(&sessao, &tx_int, 0, move |sess| async move { faixas(&sess, &ctx, 100).await });
                                    }
                                }
                                1 => {
                                    gaveta[1] = lista_playlists.clone();
                                    mostrar_aba(1, &gaveta[1], &contexto, &if gaveta[1].is_empty() { tx!("carregando…", "loading…") } else { String::new() }, &tx_int, &http, &ao_evento);
                                    // relê a lista (playlist salva agora no celular ou no navegador aparece)
                                    if let Some((h, sess)) = sessao.lock().ok().and_then(|x| x.clone()) {
                                        let t = tx_int.clone();
                                        h.spawn(async move {
                                            if let Ok(v) = self::playlists(&sess).await {
                                                let _ = t.send(Interno::Playlists(v));
                                            }
                                        });
                                    }
                                }
                                2 if !salvo.web_refresh.is_empty() && albuns_web(&mut web, &mut salvo).map(|v| gaveta[2] = v).is_ok() => {
                                    let aviso = &if gaveta[2].is_empty() { tx!("Nenhum álbum salvo", "No saved albums") } else { String::new() };
                                    mostrar_aba(2, &gaveta[2], &contexto, aviso, &tx_int, &http, &ao_evento);
                                }
                                2 => {
                                    let aviso = &if gaveta[2].is_empty() { tx!("carregando…", "loading…") } else { String::new() };
                                    mostrar_aba(2, &gaveta[2], &contexto, aviso, &tx_int, &http, &ao_evento);
                                    pedir_aba(&sessao, &tx_int, 2, |sess| async move { albuns_salvos(&sess).await });
                                }
                                _ => mostrar_aba(3, &gaveta[3], &faixa_uri, &if gaveta[3].is_empty() { tx!("Digite e aperte Enter", "Type and press Enter") } else { String::new() }, &tx_int, &http, &ao_evento),
                            }
                        }
                        Comando::ItemGaveta(aba, i) => {
                            let x = s()?;
                            let it = gaveta.get(aba.clamp(0, 3) as usize).and_then(|g| g.get(i)).cloned().ok_or("item sumiu")?;
                            x.activate().map_err(|e| e.to_string())?;
                            match aba {
                                // música da playlist atual: toca a partir dela, mantendo a playlist
                                0 if contexto.is_empty() => x.load(LoadRequest::from_tracks(vec![it.uri.clone()], LoadRequestOptions { start_playing: true, ..Default::default() })),
                                0 => x.load(LoadRequest::from_context_uri(
                                    contexto.clone(),
                                    LoadRequestOptions { start_playing: true, playing_track: Some(librespot::connect::PlayingTrack::Uri(it.uri.clone())), ..Default::default() },
                                )),
                                1 | 2 => {
                                    contexto = if it.uri.is_empty() { format!("spotify:user:{usuario}:collection") } else { it.uri.clone() };
                                    gaveta[0].clear();
                                    x.load(LoadRequest::from_context_uri(contexto.clone(), LoadRequestOptions { start_playing: true, ..Default::default() }))
                                }
                                _ => {
                                    contexto.clear();
                                    x.load(LoadRequest::from_tracks(vec![it.uri.clone()], LoadRequestOptions { start_playing: true, ..Default::default() }))
                                }
                            }
                            .map_err(|e| e.to_string())?;
                        }
                        Comando::Pular(f) => {
                            let dur = faixa.as_ref().map(|t| t.duracao_ms).unwrap_or(0);
                            if dur > 0 {
                                let ms = (f as f64 * dur as f64) as u32;
                                s()?.set_position_ms(ms).map_err(|e| e.to_string())?;
                                // a barra já vai pro lugar, sem esperar o evento do player
                                pos_ms = ms;
                                pos_quando = Instant::now();
                            }
                        }
                        Comando::Buscar(q) => {
                            let q = q.trim().to_string();
                            if q.is_empty() {
                                return Ok(());
                            }
                            ao_evento(Evento::Gaveta { aba: 3, itens: vec![], aviso: tx!("buscando…", "searching…").into() });
                            if !salvo.web_refresh.is_empty() {
                                if let Ok(v) = buscar_web(&mut web, &mut salvo, &q) {
                                    gaveta[3] = v;
                                    let aviso = &if gaveta[3].is_empty() { tx!("nada encontrado", "nothing found") } else { String::new() };
                                    mostrar_aba(3, &gaveta[3], &faixa_uri, aviso, &tx_int, &http, &ao_evento);
                                    return Ok(());
                                }
                            }
                            if !pedir_aba(&sessao, &tx_int, 3, move |sess| async move { buscar(&sess, &q).await }) {
                                return Err(tx!("o aparelho ainda está conectando", "the device is still connecting").into());
                            }
                        }
                    }
                    Ok(())
                })();
                match (r, copia) {
                    (Ok(()), Some(cmd)) => pendente = Some((Instant::now(), cmd, eh_repeticao)),
                    // o aparelho recusou (canal fechado): reconecta e repete uma vez
                    (Err(_), Some(cmd)) if aparelho_ligado && !eh_repeticao => {
                        repetir_depois = Some(cmd);
                        reconectar.store(true, Ordering::SeqCst);
                        login_status(true, &tx!("reconectando ao Spotify…", "reconnecting to Spotify…"));
                    }
                    (Err(e), _) => login_status(!salvo.refresh_token.is_empty(), &e),
                    _ => {}
                }
            }
        })
        .expect("thread spotify");
}
