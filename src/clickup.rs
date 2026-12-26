//! ClickUp pela API v2 com o token pessoal (pk_...). Tudo bloqueante: roda na thread do ClickUp.
//! Limite do plano grátis: 100 requisições por minuto por token; aqui são poucas por minuto.

use serde_json::{json, Value};

const API: &str = "https://api.clickup.com/api/v2";

pub struct Cu {
    http: reqwest::blocking::Client,
    token: String,
}

/// Uma tarefa atribuída ao usuário
#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub nome: String,
    pub status: String,
    pub status_cor: u32,
    /// "open", "custom", "closed" ou "done"
    pub tipo: String,
    pub tags: Vec<(String, u32)>,
    pub prazo_ms: Option<i64>,
    pub url: String,
    pub lista: String,
}

pub struct Detalhe {
    pub id: String,
    pub nome: String,
    pub caminho: String,
    pub url: String,
    pub status: String,
    pub status_cor: u32,
    pub lista: String,
    pub prioridade: u8,
    pub prazo: String,
    pub inicio: String,
    pub estimado: String,
    pub gasto: String,
    pub responsaveis: String,
    pub ligacoes: String,
    pub tags: Vec<(String, u32)>,
    /// (tipo, texto, link): 0 parágrafo, 1 título, 2 subtítulo, 3 item de lista, 4 código, 5 citação,
    /// 6 caixinha feita, 7 caixinha aberta, 8 imagem
    pub descricao: Vec<(i32, String, String)>,
    /// (id, nome, itens: (id, nome, feito))
    pub checklists: Vec<(String, String, Vec<(String, String, bool)>)>,
    /// (id, nome, status, cor)
    pub subtarefas: Vec<(String, String, String, u32)>,
    pub campos: Vec<(String, String)>,
    /// (nome, link, é imagem)
    pub anexos: Vec<Anexo>,
    /// (autor, quando, texto, imagens)
    pub comentarios: Vec<(String, String, String, Vec<Anexo>)>,
}

pub type Anexo = (String, String, bool);

/// Pelo nome ou pelo link: é imagem que dá pra mostrar aqui?
pub fn e_imagem(nome: &str, url: &str) -> bool {
    let ext = |s: &str| s.split(['?', '#']).next().unwrap_or("").rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    ["png", "jpg", "jpeg", "gif", "webp", "bmp"].contains(&ext(nome).as_str()) || ["png", "jpg", "jpeg", "gif", "webp", "bmp"].contains(&ext(url).as_str())
}

pub fn coluna(tipo: &str) -> u8 {
    match tipo {
        "open" => 0,
        "closed" | "done" => 2,
        _ => 1,
    }
}

fn hex(v: &Value) -> u32 {
    v.as_str().and_then(|s| u32::from_str_radix(s.trim_start_matches('#'), 16).ok()).unwrap_or(0x9DA5B4)
}

fn texto(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => if *b { "✓".into() } else { "✗".into() },
        _ => String::new(),
    }
}

fn ms(v: &Value) -> Option<i64> {
    match v {
        Value::String(s) => s.parse().ok(),
        Value::Number(n) => n.as_i64(),
        _ => None,
    }
}

// ------------------------------------------------------------------ datas no fuso do Windows

fn fuso_min() -> i64 {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
        let mut tz: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let r = GetTimeZoneInformation(&mut tz);
        let mut bias = tz.Bias as i64;
        if r == 2 {
            bias += tz.DaylightBias as i64;
        }
        -bias
    }
    #[cfg(not(windows))]
    0
}

/// dias desde 1970 → (ano, mês, dia)
fn civil(dias: i64) -> (i64, u32, u32) {
    let z = dias + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

pub fn data(ms: i64) -> String {
    let (a, m, d) = civil((ms / 60000 + fuso_min()).div_euclid(1440));
    format!("{d:02}/{m:02}/{a}")
}

/// Prazo curto pra caber no cartão: "hoje", "amanhã", "ontem" ou "dd/mm"
pub fn prazo_curto(ms: i64) -> String {
    let agora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let dia = |t: i64| (t / 60000 + fuso_min()).div_euclid(1440);
    match dia(ms) - dia(agora) {
        0 => tx!("hoje", "today"),
        1 => tx!("amanhã", "tomorrow"),
        -1 => tx!("ontem", "yesterday"),
        _ => {
            let (_, m, d) = civil(dia(ms));
            format!("{d:02}/{m:02}")
        }
    }
}

pub fn agora_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn duracao(ms: i64) -> String {
    let min = ms / 60000;
    match (min / 60, min % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

// ------------------------------------------------------------------ descrição em Markdown

/// Tira o que o Slint não desenha: **negrito**, _itálico_, `código` e [texto](link) viram só o texto.
fn limpar_md(l: &str) -> String {
    let mut s = String::with_capacity(l.len());
    let c: Vec<char> = l.chars().collect();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '[' {
            if let Some(f) = c[i..].iter().position(|&x| x == ']') {
                let f = i + f;
                if c.get(f + 1) == Some(&'(') {
                    if let Some(g) = c[f..].iter().position(|&x| x == ')') {
                        s.extend(&c[i + 1..f]);
                        i = f + g + 1;
                        continue;
                    }
                }
            }
        }
        if matches!(c[i], '*' | '`') || (c[i] == '_' && (i == 0 || c[i - 1] == ' ' || c.get(i + 1).is_none_or(|x| *x == ' '))) {
            i += 1;
            continue;
        }
        s.push(c[i]);
        i += 1;
    }
    s.trim_end().to_string()
}

/// ![nome](link) sozinho na linha
fn imagem_md(t: &str) -> Option<(String, String)> {
    let r = t.strip_prefix("![")?;
    let (nome, resto) = r.split_once("](")?;
    let url = resto.strip_suffix(')')?.split_whitespace().next()?;
    Some((if nome.trim().is_empty() { url.rsplit('/').next().unwrap_or("imagem").to_string() } else { nome.trim().to_string() }, url.to_string()))
}

pub fn linhas_md(md: &str) -> Vec<(i32, String, String)> {
    let mut v = Vec::new();
    let mut codigo = false;
    for l in md.lines() {
        let t = l.trim();
        if t.starts_with("```") {
            codigo = !codigo;
            continue;
        }
        if codigo {
            v.push((4, l.to_string(), String::new()));
            continue;
        }
        if t.is_empty() {
            continue;
        }
        if let Some((nome, url)) = imagem_md(t) {
            v.push((8, nome, url));
            continue;
        }
        let (tipo, resto) = if let Some(r) = t.strip_prefix("# ") {
            (1, r)
        } else if let Some(r) = t.strip_prefix("## ").or_else(|| t.strip_prefix("### ")).or_else(|| t.strip_prefix("#### ")) {
            (2, r)
        } else if let Some(r) = t.strip_prefix("- [x] ").or_else(|| t.strip_prefix("* [x] ")) {
            (6, r)
        } else if let Some(r) = t.strip_prefix("- [ ] ").or_else(|| t.strip_prefix("* [ ] ")) {
            (7, r)
        } else if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ ")) {
            (3, r)
        } else if let Some(r) = t.strip_prefix("> ") {
            (5, r)
        } else if t.chars().next().is_some_and(|c| c.is_ascii_digit()) && t.contains(". ") && t.find(". ").unwrap_or(9) <= 3 {
            (3, t)
        } else {
            (0, t)
        };
        let s = limpar_md(resto);
        if !s.is_empty() {
            v.push((tipo, s, String::new()));
        }
    }
    v
}

// ------------------------------------------------------------------ campos personalizados

fn valor_campo(c: &Value) -> Option<String> {
    let v = &c["value"];
    if v.is_null() || v.as_str() == Some("") {
        return None;
    }
    let opcoes = c["type_config"]["options"].as_array();
    let s = match c["type"].as_str().unwrap_or("") {
        "drop_down" => {
            let o = opcoes?;
            match v {
                Value::Number(n) => o.iter().find(|x| x["orderindex"].as_i64() == n.as_i64()).map(|x| texto(&x["name"])),
                Value::String(id) => o.iter().find(|x| x["id"].as_str() == Some(id)).map(|x| texto(&x["name"])),
                _ => None,
            }?
        }
        "labels" => {
            let o = opcoes?;
            v.as_array()?
                .iter()
                .filter_map(|id| o.iter().find(|x| x["id"] == *id).map(|x| texto(&x["label"])))
                .collect::<Vec<_>>()
                .join(", ")
        }
        "date" => data(ms(v)?),
        "checkbox" => if v.as_bool() == Some(true) || v.as_str() == Some("true") { "✓".into() } else { "✗".into() },
        "users" => v.as_array()?.iter().map(|u| texto(&u["username"])).collect::<Vec<_>>().join(", "),
        "location" => texto(&v["formatted_address"]),
        "tasks" => v.as_array()?.iter().map(|t| texto(&t["name"])).collect::<Vec<_>>().join(", "),
        "attachment" => v.as_array()?.iter().map(|t| texto(&t["title"])).collect::<Vec<_>>().join(", "),
        _ => texto(v),
    };
    (!s.is_empty()).then_some(s)
}

// ------------------------------------------------------------------ cliente

impl Cu {
    pub fn new(token: &str) -> Self {
        Cu {
            http: reqwest::blocking::Client::builder().timeout(std::time::Duration::from_secs(25)).build().unwrap_or_default(),
            token: token.trim().to_string(),
        }
    }

    fn req(&self, metodo: reqwest::Method, caminho: &str, corpo: Option<Value>) -> Result<Value, String> {
        let mut r = self
            .http
            .request(metodo, format!("{API}{caminho}"))
            .header("Authorization", &self.token)
            .header("User-Agent", "xiby-shield");
        if let Some(c) = corpo {
            r = r.header("Content-Type", "application/json").body(c.to_string());
        }
        let r = r.send().map_err(|e| e.to_string())?;
        let st = r.status().as_u16();
        let txt = r.text().map_err(|e| e.to_string())?;
        let v: Value = if txt.trim().is_empty() { Value::Null } else { serde_json::from_str(&txt).unwrap_or(Value::Null) };
        match st {
            200..=299 => Ok(v),
            401 => Err(tx!("token do ClickUp inválido", "invalid ClickUp token")),
            429 => Err(tx!("limite do ClickUp atingido, tento de novo depois", "ClickUp rate limit hit, retrying later")),
            _ => Err(v["err"].as_str().map(|s| s.to_string()).unwrap_or_else(|| format!("HTTP {st}"))),
        }
    }

    fn get(&self, c: &str) -> Result<Value, String> {
        self.req(reqwest::Method::GET, c, None)
    }

    /// (id, nome) de quem é dono do token
    pub fn usuario(&self) -> Result<(i64, String), String> {
        let v = self.get("/user")?;
        Ok((v["user"]["id"].as_i64().ok_or("sem usuário")?, texto(&v["user"]["username"])))
    }

    pub fn equipes(&self) -> Result<Vec<String>, String> {
        let v = self.get("/team")?;
        Ok(v["teams"].as_array().into_iter().flatten().map(|t| texto(&t["id"])).collect())
    }

    fn item(v: &Value) -> Item {
        Item {
            id: texto(&v["id"]),
            nome: texto(&v["name"]),
            status: texto(&v["status"]["status"]),
            status_cor: hex(&v["status"]["color"]),
            tipo: texto(&v["status"]["type"]),
            tags: v["tags"].as_array().into_iter().flatten().map(|t| (texto(&t["name"]), hex(&t["tag_bg"]))).collect(),
            prazo_ms: ms(&v["due_date"]),
            url: texto(&v["url"]),
            lista: texto(&v["list"]["id"]),
        }
    }

    /// Tarefas abertas atribuídas a `uid` em todos os espaços, mais as fechadas nos últimos 3 dias
    pub fn tarefas(&self, uid: i64) -> Result<Vec<Item>, String> {
        let mut v = Vec::new();
        let tres_dias = agora_ms() - 3 * 24 * 3600 * 1000;
        for t in self.equipes()? {
            for (filtro, paginas) in [("include_closed=false".to_string(), 5), (format!("include_closed=true&date_done_gt={tres_dias}"), 2)] {
                for p in 0..paginas {
                    let r = self.get(&format!("/team/{t}/task?assignees[]={uid}&subtasks=true&{filtro}&order_by=due_date&reverse=true&page={p}"))?;
                    let lista = r["tasks"].as_array().cloned().unwrap_or_default();
                    for x in &lista {
                        let i = Self::item(x);
                        let fechada = coluna(&i.tipo) == 2;
                        if (filtro.starts_with("include_closed=false") || fechada) && !v.iter().any(|y: &Item| y.id == i.id) {
                            v.push(i);
                        }
                    }
                    if lista.len() < 100 || r["last_page"].as_bool() == Some(true) {
                        break;
                    }
                }
            }
        }
        Ok(v)
    }

    /// Status de uma lista: (nome, tipo, cor), na ordem do ClickUp
    pub fn statuses(&self, lista: &str) -> Result<Vec<(String, String, u32)>, String> {
        let v = self.get(&format!("/list/{lista}"))?;
        let mut s: Vec<(i64, String, String, u32)> = v["statuses"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| (x["orderindex"].as_i64().unwrap_or(0), texto(&x["status"]), texto(&x["type"]), hex(&x["color"])))
            .collect();
        s.sort_by_key(|x| x.0);
        Ok(s.into_iter().map(|x| (x.1, x.2, x.3)).collect())
    }

    pub fn mudar_status(&self, id: &str, status: &str) -> Result<(), String> {
        self.req(reqwest::Method::PUT, &format!("/task/{id}"), Some(json!({ "status": status }))).map(|_| ())
    }

    pub fn mudar_prioridade(&self, id: &str, p: u8) -> Result<(), String> {
        let v = if p == 0 { Value::Null } else { json!(p) };
        self.req(reqwest::Method::PUT, &format!("/task/{id}"), Some(json!({ "priority": v }))).map(|_| ())
    }

    pub fn comentar(&self, id: &str, txt: &str) -> Result<(), String> {
        self.req(reqwest::Method::POST, &format!("/task/{id}/comment"), Some(json!({ "comment_text": txt, "notify_all": false }))).map(|_| ())
    }

    pub fn marcar_item(&self, checklist: &str, item: &str, feito: bool) -> Result<(), String> {
        self.req(reqwest::Method::PUT, &format!("/checklist/{checklist}/checklist_item/{item}"), Some(json!({ "resolved": feito }))).map(|_| ())
    }

    pub fn criar(&self, lista: &str, nome: &str, uid: i64) -> Result<(), String> {
        self.req(reqwest::Method::POST, &format!("/list/{lista}/task"), Some(json!({ "name": nome, "assignees": [uid] }))).map(|_| ())
    }

    /// Todas as listas onde dá pra criar tarefa: (id, "Espaço › Pasta › Lista")
    pub fn listas(&self) -> Result<Vec<(String, String)>, String> {
        let mut v = Vec::new();
        for t in self.equipes()? {
            let espacos = self.get(&format!("/team/{t}/space?archived=false"))?;
            for e in espacos["spaces"].as_array().into_iter().flatten() {
                let (eid, en) = (texto(&e["id"]), texto(&e["name"]));
                let pastas = self.get(&format!("/space/{eid}/folder?archived=false"))?;
                for f in pastas["folders"].as_array().into_iter().flatten() {
                    for l in f["lists"].as_array().into_iter().flatten() {
                        v.push((texto(&l["id"]), format!("{en} › {} › {}", texto(&f["name"]), texto(&l["name"]))));
                    }
                }
                let soltas = self.get(&format!("/space/{eid}/list?archived=false"))?;
                for l in soltas["lists"].as_array().into_iter().flatten() {
                    v.push((texto(&l["id"]), format!("{en} › {}", texto(&l["name"]))));
                }
            }
        }
        Ok(v)
    }

    /// Baixa um anexo (manda o token: alguns espaços exigem login pra ver os anexos)
    pub fn baixar(&self, url: &str) -> Result<Vec<u8>, String> {
        let r = self.http.get(url).header("Authorization", &self.token).send().map_err(|e| e.to_string())?;
        if !r.status().is_success() {
            return Err(format!("HTTP {}", r.status().as_u16()));
        }
        r.bytes().map(|b| b.to_vec()).map_err(|e| e.to_string())
    }

    /// Tudo da tarefa pra janela de detalhes
    pub fn detalhe(&self, id: &str) -> Result<Detalhe, String> {
        let v = self.get(&format!("/task/{id}?include_subtasks=true&include_markdown_description=true"))?;
        let nomes = |a: &Value| a.as_array().into_iter().flatten().map(|u| texto(&u["username"])).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        let md = v["markdown_description"].as_str().filter(|s| !s.trim().is_empty()).or(v["description"].as_str()).unwrap_or("");
        let pasta = if v["folder"]["hidden"].as_bool() == Some(true) { String::new() } else { texto(&v["folder"]["name"]) };
        let caminho = [pasta, texto(&v["list"]["name"])].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" › ");
        let (mut depende, mut bloqueia) = (0, 0);
        for d in v["dependencies"].as_array().into_iter().flatten() {
            if texto(&d["task_id"]) == id { depende += 1 } else { bloqueia += 1 }
        }
        let ligadas = v["linked_tasks"].as_array().map(|a| a.len()).unwrap_or(0);
        let mut lig = Vec::new();
        if depende > 0 {
            lig.push(tx!("espera {} tarefa(s)", "waiting on {} task(s)", depende));
        }
        if bloqueia > 0 {
            lig.push(tx!("bloqueia {}", "blocking {}", bloqueia));
        }
        if ligadas > 0 {
            lig.push(tx!("{} ligada(s)", "{} linked", ligadas));
        }
        let comentarios = self
            .get(&format!("/task/{id}/comment"))
            .map(|c| {
                c["comments"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|x| {
                        // imagens e anexos colados no comentário vêm nas partes dele
                        let imagens = x["comment"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|p| {
                                let a = if p["image"].is_object() { &p["image"] } else if p["attachment"].is_object() { &p["attachment"] } else { return None };
                                let url = texto(&a["url"]);
                                if url.is_empty() {
                                    return None;
                                }
                                let nome = [texto(&a["title"]), texto(&a["name"]), texto(&p["text"])].into_iter().find(|s| !s.trim().is_empty()).unwrap_or_else(|| "imagem".into());
                                let img = p["type"].as_str() == Some("image") || e_imagem(&nome, &url);
                                Some((nome.trim().to_string(), url, img))
                            })
                            .collect();
                        (texto(&x["user"]["username"]), ms(&x["date"]).map(data).unwrap_or_default(), texto(&x["comment_text"]).trim().to_string(), imagens)
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Ok(Detalhe {
            id: id.to_string(),
            nome: texto(&v["name"]),
            caminho,
            url: texto(&v["url"]),
            status: texto(&v["status"]["status"]),
            status_cor: hex(&v["status"]["color"]),
            lista: texto(&v["list"]["id"]),
            prioridade: v["priority"]["id"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0u8).min(4),
            prazo: ms(&v["due_date"]).map(data).unwrap_or_default(),
            inicio: ms(&v["start_date"]).map(data).unwrap_or_default(),
            estimado: ms(&v["time_estimate"]).filter(|x| *x > 0).map(duracao).unwrap_or_default(),
            gasto: ms(&v["time_spent"]).filter(|x| *x > 0).map(duracao).unwrap_or_default(),
            responsaveis: nomes(&v["assignees"]),
            ligacoes: lig.join(" · "),
            tags: v["tags"].as_array().into_iter().flatten().map(|t| (texto(&t["name"]), hex(&t["tag_bg"]))).collect(),
            descricao: linhas_md(md),
            checklists: v["checklists"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| {
                    let itens = c["items"].as_array().into_iter().flatten().map(|i| (texto(&i["id"]), texto(&i["name"]), i["resolved"].as_bool().unwrap_or(false))).collect();
                    (texto(&c["id"]), texto(&c["name"]), itens)
                })
                .collect(),
            subtarefas: v["subtasks"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| (texto(&s["id"]), texto(&s["name"]), texto(&s["status"]["status"]), hex(&s["status"]["color"])))
                .collect(),
            campos: v["custom_fields"].as_array().into_iter().flatten().filter_map(|c| Some((texto(&c["name"]), valor_campo(c)?))).collect(),
            anexos: v["attachments"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|a| {
                    let (n, u) = (texto(&a["title"]), texto(&a["url"]));
                    let img = e_imagem(&n, &u);
                    (n, u, img)
                })
                .collect(),
            comentarios,
        })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn markdown() {
        let l = linhas_md("# Título\n\nTexto com **negrito** e [link](https://x.y).\n- item\n- [x] feito\n```\ncodigo()\n```\n> citação\n![image.png](https://t.clickup-attachments.com/a/b/image.png)");
        let s = |t: &str| t.to_string();
        assert_eq!(l[0], (1, s("Título"), s("")));
        assert_eq!(l[1], (0, s("Texto com negrito e link."), s("")));
        assert_eq!(l[2], (3, s("item"), s("")));
        assert_eq!(l[3], (6, s("feito"), s("")));
        assert_eq!(l[4], (4, s("codigo()"), s("")));
        assert_eq!(l[5], (5, s("citação"), s("")));
        assert_eq!(l[6], (8, s("image.png"), s("https://t.clickup-attachments.com/a/b/image.png")));
        assert!(e_imagem("x", "https://a/b/foto.JPG?x=1"));
        assert!(!e_imagem("doc.pdf", "https://a/doc.pdf"));
    }

    #[test]
    fn datas() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20811), (2026, 12, 24));
        assert_eq!(duracao(9_000_000), "2 h 30 min");
    }
}
