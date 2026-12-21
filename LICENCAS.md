# Licenças

## Código do Xiby Shield

O código deste repositório (`src/`, `ui/`, `examples/`, scripts e documentação) está sob a **licença MIT**. Veja [LICENSE](LICENSE).

Na prática, você pode usar, copiar, modificar e distribuir o código, inclusive em projetos fechados ou comerciais. A única condição é manter o aviso de copyright e o texto da licença. O software vem sem garantia nenhuma.

## Componentes de terceiros

O executável final junta o código deste repositório com componentes de terceiros. Cada um mantém a própria licença:

| Componente | Licença | Observação |
|---|---|---|
| [Slint](https://slint.dev) (interface) | GPLv3, Royalty-free 2.0 ou Comercial, à escolha | Este projeto usa a **Slint Royalty-free Desktop, Mobile, and Web Applications License 2.0**, que exige mostrar o selo "Made with Slint" numa página pública. O selo está no [README](README.md#licença). Quem distribuir um fork precisa cumprir essa condição também, ou adotar a GPLv3 ou a licença comercial do Slint |
| Módulos do [PawnIO](https://github.com/namazso/PawnIO.Modules) (`modulos/IntelMSR.bin` e `modulos/SmbusI801.bin`) | LGPL-2.1 | Binários assinados, sem modificação, embutidos no .exe. O código-fonte está em [namazso/PawnIO.Modules](https://github.com/namazso/PawnIO.Modules), e o texto da licença em [modulos/COPYING.LGPL-2.1](modulos/COPYING.LGPL-2.1) |
| Driver [PawnIO](https://pawnio.eu/) | GPL-2.0 com exceção | **Não é distribuído** aqui. Cada usuário instala o driver oficial por conta própria |
| [librespot](https://github.com/librespot-org/librespot) (Spotify) | MIT | |
| Demais crates do Rust (`Cargo.lock`) | Na maioria MIT e/ou Apache-2.0 | Para a lista completa: `cargo install cargo-license` e depois `cargo license` |
| NVML e NvAPI (NVIDIA) | Proprietárias | Carregadas do driver da NVIDIA já instalado no PC. Nada da NVIDIA é distribuído aqui |

O protocolo HID da Razer e o do chip ENE foram reimplementados em Rust tendo como referência o comportamento documentado pelos projetos [openrazer](https://github.com/openrazer/openrazer) e [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB) (comandos, endereços e identificadores de chip).

## Marcas

Spotify, Steam, NVIDIA, Razer, ASUS, XPG, Windows e Nintendo Switch são marcas dos seus donos. Este projeto não tem ligação com nenhuma dessas empresas e não é endossado por elas.

O Spotify embutido usa o librespot e precisa de uma conta **Premium**. O uso está sujeito aos [Termos de Uso do Spotify](https://www.spotify.com/legal/end-user-agreement/).
