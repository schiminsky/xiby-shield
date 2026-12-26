Segunda versão do **Xiby Shield**: tarefas com ClickUp, temas, modo jogo, rede, Pomodoro, inglês e, a partir de agora, atualização pelo próprio app.

## Novidades

**Tarefas e post-its num card só.** Mini kanban (a fazer, fazendo, feito) ou lista agrupada por status, com tags e cor por tarefa. Com um token pessoal do ClickUp, as tarefas de uma lista dele aparecem junto, com detalhes, checklists, subtarefas e anexos.

**Quatro temas.** Escuro, claro, verde e rosa, em *Configurações → tema*.

**Modo jogo.** Quando um jogo da Steam abre, o Xiby fecha os apps que você escolher (em *Configurações → Apps fechados no modo jogo*); quando o jogo fecha, eles voltam.

**Rede.** Velocidade de download e upload, latência e quedas de conexão na barra lateral.

**Foco (Pomodoro).** Foco, pausa e pausa longa, com aviso sonoro e uma cor de RGB enquanto o foco corre.

**GitHub no card de projetos.** Revisões pedidas a você, seus PRs abertos e o CI do branch atual de cada repositório (com um token só de leitura).

**Português e inglês.** A interface segue o idioma do Windows ou o escolhido nas configurações.

**Componentes ligáveis.** Desmarque nas configurações o que você não usa: some da tela e para de rodar.

**Atualizações pelo app.** Em *Configurações → Atualizações* o Xiby procura versão nova no GitHub (dá pra desligar) e mostra um ponto verde na engrenagem quando tem. *Atualizar* baixa o `.exe`, confere o tamanho e o SHA-256 publicado pelo GitHub, testa se a versão nova abre e só então troca. Se ela fechar com erro no primeiro minuto, a anterior volta sozinha. Nada é instalado sem o clique.

**Também:**
- o Spotify se recupera sozinho depois de o PC voltar da suspensão;
- as animações seguem a opção "Efeitos de animação" do Windows;
- um `config.json` que o app não entende é guardado como `config.json.invalido` antes de ser trocado pelo padrão;
- `xiby-shield.exe --version` mostra a versão.

## Vindo da 0.1.0

A 0.1.0 não tem o atualizador, então esta vez é à mão: feche o Xiby, troque o `xiby-shield.exe` da sua pasta pelo desta release e abra de novo. Configurações, post-its e layout ficam em `%APPDATA%\Xiby Shield` e continuam valendo. Das próximas vezes, é só clicar em *Atualizar*.

## Como instalar

1. Instale o driver [PawnIO](https://pawnio.eu/). Sem ele, a temperatura da CPU e o RGB das memórias não aparecem.
2. Baixe o `.zip` abaixo e extraia numa pasta fixa (por exemplo, `C:\Programas\Xiby Shield`).
3. Abra o `xiby-shield.exe`. Ele pede administrador, por causa do PawnIO.
4. Opcional: para abrir com o Windows sem o aviso do UAC, rode o `instalar-inicializacao.ps1` num PowerShell como administrador. Ele também pode ser ligado e desligado pela engrenagem do app.

As configurações ficam em `%APPDATA%\Xiby Shield\config.json`, criado na primeira execução.

## Requisitos

- Windows 10 ou 11, 64 bits
- CPU Intel, para temperatura e consumo da CPU
- GPU NVIDIA, para os dados e o RGB da placa de vídeo
- Spotify Premium, para o player embutido

O RGB e os ajustes de periféricos funcionam com memórias e placas ASUS com chip ENE e com o Razer Cynosa V2 e o DeathAdder Essential V2. Peças não suportadas simplesmente não aparecem. Detalhes no [README](https://github.com/schiminsky/xiby-shield#limitações).

## Observações

- O `.exe` não é assinado digitalmente, então o Windows SmartScreen pode avisar na primeira vez ("Mais informações" → "Executar assim mesmo").
- O `SHA256SUMS.txt` traz o hash do `.zip` e do `.exe`, para conferir o download.
