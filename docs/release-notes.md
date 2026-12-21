Primeira versão pública do **Xiby Shield**: um painel leve para Windows, em Rust + Slint, com sensores do PC, RGB direto no hardware, Spotify embutido, biblioteca da Steam, controle do WSL, envio de arquivos ao Switch por FTP, git dos projetos e post-its. Usa cerca de 21 MB de memória privada.

![Visão geral](https://raw.githubusercontent.com/schiminsky/xiby-shield/main/docs/prints/visao-geral.png)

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
- O arquivo `SHA256SUMS.txt` traz o hash do `.zip`, para conferir o download.
