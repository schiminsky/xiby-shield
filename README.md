# Xiby Shield

**Português** · [English](README.en.md)

Painel pessoal para Windows, feito em **Rust + Slint**. Ele junta num lugar só o que antes ficava espalhado em vários programas abertos:

- sensores do PC;
- iluminação RGB;
- teclado e mouse Razer;
- Spotify;
- biblioteca da Steam;
- WSL;
- envio de arquivos para o Switch por FTP;
- status do git dos projetos;
- post-its.

A ideia central é **gastar o mínimo possível de RAM**. Não tem navegador embutido nem Electron: a interface é desenhada por software (sem GPU) e o app acessa o hardware direto. OpenRGB, Razer Synapse, Armoury Crate e o app do Spotify deixam de ser necessários.

> **Sobre o projeto.** O Xiby Shield é um projeto pessoal. Nasceu para melhorar o desempenho do meu PC: os programas pesados de grandes empresas, que ficavam abertos o tempo todo só para ajustar luz, mouse ou tocar música, foram trocados por configurações simples dentro de um único software leve. Ele foi pensado para ficar aberto principalmente num **segundo monitor**, num PC pessoal que também é usado para trabalhar. Por isso a lousa ocupa a tela toda, funciona bem em tela cheia (`F11`) e mostra tudo de relance.

![Visão geral](docs/prints/visao-geral.png)

## Sumário

- [Consumo](#consumo)
- [O que tem](#o-que-tem)
- [Janelas de detalhe](#janelas-de-detalhe)
- [Como funciona por dentro](#como-funciona-por-dentro)
- [Compilar e instalar](#compilar-e-instalar)
- [Configuração e arquivos](#configuração-e-arquivos)
- [Atalhos](#atalhos)
- [Estrutura do código](#estrutura-do-código)
- [Limitações](#limitações)
- [Aviso sobre o hardware](#aviso-sobre-o-hardware)
- [Contribuições](#contribuições)
- [Licença](#licença)

## Consumo

Medido com a janela aberta e o Spotify tocando:

| | |
|---|---|
| Memória privada (Gerenciador de Tarefas) | ~21 MB |
| Working set | ~41–66 MB (sobe com as capas carregadas e o histórico dos gráficos) |
| CPU | ~0,9% do total |
| Executável | ~14 MB, arquivo único |

## O que tem

### Barra lateral fixa

A barra lateral é uma lista compacta, com uma linha por item. Um clique na linha abre a janela de detalhe. A ordem muda arrastando o puxador de 6 pontos e fica salva.

| Item | Mostra |
|---|---|
| **CPU** | Temperatura do pacote, consumo em W e uso |
| **GPU** | Temperatura do núcleo, consumo em W e uso |
| **MEM** | RAM em uso e barra de ocupação |
| **PERIF.** | Uma bolinha por peça de RGB, na cor atual |
| **RAM por app** | Os apps que mais usam memória, em vermelho quando passam do limite definido. A altura acompanha a quantidade de itens |
| **WSL** | RAM da VM e botão para ligar e desligar |
| **Switch** | Online/offline do sys-ftpd |

A engrenagem no topo abre as configurações:

- **componentes**: desligue o que você não usa (por exemplo, o Switch para quem não tem um, ou a GPU para quem não usa NVIDIA). O componente desligado some da tela e, depois de reiniciar o app (há um botão para isso), não roda mais nada por trás;
- idioma: português ou inglês (o padrão segue o idioma do Windows);
- saída de som;
- conta do Spotify;
- Client ID próprio do Spotify (opcional);
- tempo para desligar o WSL parado;
- iniciar com o Windows;
- tela cheia;
- restaurar layout;
- abrir a pasta de dados.

### Lousa

O resto da janela é uma grade onde os cards podem ser **movidos e redimensionados**. Fontes, espaçamentos e componentes escalam junto com o tamanho da janela, então o layout fica igual em qualquer monitor.

**Spotify**

- Player completo com capa grande e barra de progresso clicável.
- Aleatório, repetir e volume.
- Botão de saída de som, que troca a saída padrão do Windows.
- Gaveta com **Fila, Playlists, Álbuns e Buscar**, aberta pela aba lateral.

**Jogos**

- Biblioteca da Steam com as capas.
- Um clique abre o jogo.
- A Steam pode fechar sozinha quando você sai do jogo.

**Projetos · git**

- `git status` de cada repositório da pasta de projetos: branch e arquivos pendentes.
- Clique esquerdo abre a pasta; o botão direito abre o menu.

![Menu do git](docs/prints/git.png)

**Post-its**

- Lousa livre com notas arrastáveis, redimensionáveis e sobrepostas.
- Barra de formatação (botão direito): cor do papel, tamanho, negrito, itálico, alinhamento horizontal e vertical, espaçamento, cor do texto, duplicar e apagar.

![Formatação dos post-its](docs/prints/postits.png)

## Janelas de detalhe

Todas abrem no centro, com o fundo escurecido. Fecham pelo X, pelo Esc ou com um clique fora. Os gráficos mostram os **últimos 5 minutos**, com uma leitura a cada 2 s.

| CPU | GPU |
|---|---|
| ![CPU](docs/prints/cpu.png) | ![GPU](docs/prints/gpu.png) |
| Pacote, núcleo mais quente, uso, consumo, gráfico de temperatura e uso, temperatura de cada núcleo físico | Núcleo, uso, consumo, fan, VRAM, limite de consumo e clocks |

| Memória | RAM por app |
|---|---|
| ![Memória](docs/prints/memoria.png) | ![RAM por app](docs/prints/ram-por-app.png) |
| Em uso, livre, quanto o próprio Xiby usa e quem está usando | Os 8 apps que mais usam, com o limite de cada um e botão para fechar o app |

| WSL | Switch |
|---|---|
| ![WSL](docs/prints/wsl.png) | ![Switch](docs/prints/switch.png) |
| RAM, CPU, contagem para desligar, processos rodando dentro e liberar cache | Status, tempo de resposta, envio de arquivo (`.nro` vai para `/switch/`) e histórico de envios |

**Periféricos**

A lista de peças fica de um lado. Do outro ficam os ajustes da peça escolhida: efeito, cor, brilho, DPI, modo jogo e macros.

![Periféricos](docs/prints/perifericos.png)

## Como funciona por dentro

### Interface

- **Slint 1.19** com o renderizador por software e o backend winit. A interface fica em `ui/painel.slint` e é compilada junto com o executável.
- Escala global: `Escala.k = clamp(min(largura/1696, altura/960), 0.7, 3)`. Todos os tokens de espaçamento, tamanho e fonte (`Esp`, `Tam`, `Fonte`) são múltiplos dela.
- A lousa é uma grade de células, e `layout.json` guarda cada card em células, não em pixels.
- Os gráficos são `Path` gerados a partir de um buffer de 150 pontos por série.

### Sensores

| Dado | Origem |
|---|---|
| Temperatura da CPU (pacote e por núcleo) e consumo RAPL | Driver **PawnIO** + módulo assinado `IntelMSR` (embutido no .exe). Lê os MSRs `0x19C`, `0x1B1`, `0x1A2` e `0x611` |
| GPU: temperatura, uso, VRAM, consumo, limite, clocks e fan | **NVML** do driver NVIDIA |
| Memória e processos | `sysinfo` + Toolhelp32. O WSL é medido pelo working set do `vmmemWSL` |

### Iluminação e periféricos, sem OpenRGB nem Synapse

| Peça | Protocolo |
|---|---|
| Memórias XPG | SMBus da placa-mãe pelo PawnIO + módulo `SmbusI801`, chip ENE |
| Placa de vídeo | I²C pelo **NvAPI**, chip ENE em `0x67` |
| Teclado Razer Cynosa V2 e mouse DeathAdder Essential V2 | Feature reports HID da Razer, o mesmo protocolo do openrazer: efeitos, DPI, polling rate e modo jogo |

As escolhas ficam em `iluminacao.json` e são reaplicadas quando o app abre. As macros são atalhos globais tratados pelo próprio app, porque o Cynosa não guarda macros.

### Spotify embutido

- **librespot 0.8** registra um dispositivo Spotify Connect chamado *Xiby Shield* e toca o áudio dentro do app. Precisa de Spotify Premium.
- O login é OAuth PKCE, com um listener local em `127.0.0.1:8898`.
- O áudio sai por um *sink* próprio que acompanha a saída padrão do Windows. A cada 1 s ele confere o dispositivo e reabre se a saída mudou.
- O botão de saída troca a **saída padrão do Windows** pela interface `IPolicyConfig` (console, multimídia e comunicação).
- Playlists, faixas, álbuns salvos e busca usam as APIs internas do cliente (rootlist, context-resolve e collection2). A Web API com o client ID compartilhado do librespot vive esbarrando no limite de requisições.
- Com um **Client ID próprio** configurado (developer.spotify.com, Redirect URI `http://127.0.0.1:8898/login`), fila, álbuns e busca passam a usar a Web API oficial. As APIs internas ficam como reserva.
- As capas da gaveta baixam em 4 threads e aparecem em lotes. Playlists sem foto própria usam o mosaico que o Spotify gera.

### Steam e WSL

**Steam**

- O app lê as bibliotecas e os manifests locais.
- As capas vêm do cache da própria Steam.
- O jogo aberto é detectado pelo `RunningAppID` no registro.
- A Steam abre com `-silent`, como usuário comum (ver abaixo).

**WSL**

- Liga com `wsl -e true` e desliga com `wsl --shutdown`.
- Desliga sozinho depois de X minutos sem uso de CPU.
- Os processos de dentro só são listados enquanto a janela de detalhe está aberta.

### Rodando como administrador sem atrapalhar o resto

O app precisa de administrador por causa do PawnIO. Algumas coisas não funcionam direito quando abertas por um processo elevado, como a Steam e a ferramenta de captura do Print Screen. Para essas, o `sem_admin.rs` cria tarefas agendadas com `RunLevel Limited` e as dispara com `schtasks /run`, e elas abrem como o usuário normal.

A atualização também não pede UAC. O app escuta os eventos nomeados `Local\xiby-shield-sair` e `Local\xiby-shield-mostrar`. O `atualizar.ps1`:

1. compila a versão nova;
2. pede para a versão antiga sair;
3. reinicia o app pela tarefa de logon.

## Compilar e instalar

### Baixar pronto

Baixe o `.zip` da página de [Releases](https://github.com/schiminsky/xiby-shield/releases/latest), extraia numa pasta fixa e abra o `xiby-shield.exe`. É preciso ter o driver [PawnIO](https://pawnio.eu/) instalado. Para abrir com o Windows, rode o `instalar-inicializacao.ps1` como administrador.

Cada release é compilada pelo GitHub Actions a partir da tag correspondente (`.github/workflows/release.yml`), que antes confere se a tag bate com a versão do `Cargo.toml`, roda os testes e checa o `xiby-shield.exe --version`.

### Atualizações

Em *Configurações → Atualizações* o Xiby mostra a versão instalada e procura versão nova nas releases do GitHub (um minuto depois de abrir e a cada 6 horas; dá pra desligar). Quando tem, aparece um ponto verde na engrenagem. *Atualizar* baixa o `.exe` da release (com a velocidade limitada), confere o tamanho e o SHA-256 que o GitHub publicou, testa se a versão nova abre e só então troca o arquivo. Se a versão nova fechar com erro no primeiro minuto, a anterior volta sozinha. Nada é instalado sem o clique.

### Compilar

Requisitos:

- Windows 10 ou 11
- Rust MSVC (a versão está fixada em `rust-toolchain.toml`)
- Driver [PawnIO](https://pawnio.eu/) instalado
- GPU NVIDIA, para os dados da GPU e o RGB dela

```powershell
.\compilar.ps1                   # release
.\compilar.ps1 -Rapido           # perfil fast: sem LTO, compila em segundos (target\fast)
.\compilar.ps1 -Debug
.\instalar-inicializacao.ps1     # tarefa agendada que abre o Xiby no logon, já elevado
.\atualizar.ps1                  # compila e troca a versão em execução sem UAC
```

Um `cargo build --release` comum também funciona. Opcionalmente, o `compilar.ps1` limita a velocidade dos downloads do `cargo`: basta apontar a variável de ambiente `XIBY_PROXY_LIMITE` para um proxy HTTP em Python que receba `<porta> <MB/s>` (e `XIBY_PYTHON` para o `python.exe`, se ele não estiver no PATH).

Testes: `cargo test -p xiby-nucleo` roda os testes da lógica em qualquer sistema; `cargo test --workspace` roda todos (num terminal de administrador, porque o `.exe` de teste também pede elevação). O GitHub Actions (`.github/workflows/ci.yml`) roda os dois em cada push e PR.

O executável pede administrador ao abrir. `xiby-shield.exe --version` mostra a versão. `xiby-shield.exe --diag` lê todos os sensores e peças uma vez e grava o resultado em `%APPDATA%\Xiby Shield\diag.txt`.

## Configuração e arquivos

Tudo fica em `%APPDATA%\Xiby Shield\`:

| Arquivo | Conteúdo |
|---|---|
| `config.json` | Criado na primeira execução. Componentes ligados, IP e porta do Switch, pasta dos projetos (padrão `%USERPROFILE%\source\repos`), nome de cada peça de RGB, limites de RAM por app, tempo do WSL e filtro das saídas de som (vazio mostra todas) |
| `layout.json` | Posição e tamanho dos cards da lousa |
| `lateral.json` | Ordem da barra lateral |
| `janela.json` | Tela cheia |
| `iluminacao.json`, `macros.json` | RGB e macros |
| `postits.json` | Notas, salvas 1,5 s depois que você para de digitar |
| `spotify.json` | Token de renovação, volume e Client ID próprio (opcional) |
| `steam.json`, `envios.json` | Preferências da Steam e histórico de envios ao Switch |

## Atalhos

| Atalho | Ação |
|---|---|
| `F11` | Tela cheia |
| `Esc` | Fecha a janela de detalhe aberta |
| `Print Screen` | Abre a ferramenta de captura do Windows, inclusive com o app em foco |
| Botão direito num post-it | Barra de formatação |
| Botão direito num projeto | Abrir com VS Code / abrir pasta |

Nas macros, o texto é digitado como está e os comandos vão entre chaves:

- teclas: `{enter}` `{tab}` `{esc}` `{apagar}` `{del}` `{espaco}` `{cima}` `{baixo}` `{esquerda}` `{direita}` `{home}` `{end}` `{f1}`…`{f12}`;
- combinações: `{ctrl+c}` `{ctrl+shift+esc}` `{win+d}` `{alt+tab}`;
- pausas: `{espera 300}` (em ms).

## Estrutura do código

```
crates/nucleo/      a lógica sem Windows nem interface, com testes: config, grade da
                    lousa, Pomodoro, cores e tags, versões e SHA-256 do atualizador
src/
  main.rs           janela, laço dos sensores, ligação entre a UI e os módulos
  pawnio.rs         driver PawnIO (MSR da CPU)
  smbus.rs, ene.rs  SMBus e chip ENE das memórias
  gpu_rgb.rs        RGB da placa de vídeo via NvAPI
  razer.rs          protocolo HID da Razer
  rgb.rs            peças de luz e efeitos
  hardware.rs       NVML e sysinfo
  memoria.rs        processos, instância única, eventos de sair/mostrar
  spotify.rs        librespot, login, gaveta, capas
  saida_som.rs      listar e trocar a saída padrão do Windows
  steam.rs          biblioteca, capas, abrir e fechar
  wsl.rs            estado, ligar/desligar, processos
  switch.rs         FTP do Switch
  git.rs            status dos repositórios
  notas.rs          post-its
  layout.rs         layout.json (a grade em si está no núcleo)
  atualizacao.rs    baixar a release, conferir e trocar o .exe
  atalhos.rs        macros, Print Screen, modo jogo
  sem_admin.rs      tarefas agendadas para rodar sem elevação
  bandeja.rs        ícone na bandeja
  config.rs         config.json (os campos estão no núcleo)
  idioma.rs         português/inglês dos textos montados no Rust
ui/painel.slint     toda a interface
lang/en/            tradução da interface para o inglês (.po, embutido no .exe)
modulos/            módulos assinados do PawnIO (embutidos no .exe)
recursos/           ícones
docs/prints/        imagens deste README
```

## Limitações

- Só funciona no Windows.
- O sensor de CPU usa os MSRs da Intel. Em CPUs AMD, temperatura e consumo da CPU não aparecem.
- Dados de GPU e RGB da placa de vídeo só com NVIDIA.
- RGB e ajustes de periféricos são detectados automaticamente, mas só para estes chips e modelos:
  - memórias com chip ENE (ASUS Aura) no SMBus Intel;
  - placas de vídeo ASUS com chip ENE no I²C da NVIDIA;
  - teclado Razer Cynosa Chroma V2 e mouse Razer DeathAdder Essential V2.

  Peças que não são encontradas simplesmente não aparecem. Os nomes mostrados podem ser trocados em `nomes` no `config.json`.
- O Spotify precisa de conta Premium.

## Aviso sobre o hardware

O Xiby Shield conversa direto com o hardware: lê registradores da CPU, escreve no SMBus da placa-mãe (memórias), no I²C da placa de vídeo e envia comandos HID para teclado e mouse. Isso é o mesmo que ferramentas como OpenRGB e openrazer fazem, mas, em casos raros, comandos para uma peça não suportada ou com firmware diferente podem deixá-la com comportamento estranho até o próximo desligamento, ou pior.

**Use por sua conta e risco.** O software é fornecido "como está", sem garantia de nenhum tipo (veja a [licença](LICENSE)). Se você não tem as peças listadas em [Limitações](#limitações), desligue **Periféricos e RGB** nas configurações.

## Contribuições

Commits, issues e pull requests são bem-vindos! O projeto nasceu para o meu PC, então muita coisa ainda falta, por exemplo:

- **CPUs AMD**: temperatura e consumo (o PawnIO já tem módulos para AMD);
- **GPUs AMD e Intel**: temperatura, uso e consumo, hoje só NVIDIA;
- **outros periféricos e RGB**: outros modelos Razer, Logitech, Corsair, SteelSeries, memórias e placas de outras marcas;
- traduções para outros idiomas (basta um `lang/<idioma>/LC_MESSAGES/xiby-shield.po`) e melhorias na interface.

Todo pull request é analisado e, se fizer sentido, incorporado. Para peças novas, ajuda muito informar o modelo exato e testar no próprio hardware, porque não tenho como testar peças que não possuo.

## Licença

O código está sob a licença [MIT](LICENSE). As licenças dos componentes de terceiros (Slint, módulos do PawnIO, librespot e outros) estão em [LICENCAS.md](LICENCAS.md).

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)
