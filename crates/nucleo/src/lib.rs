//! A lógica do Xiby Shield que não depende do Windows nem da interface. Tudo aqui tem
//! testes e roda em qualquer sistema: `cargo test -p xiby-nucleo`.
//!
//! Regra: nada de arquivo, rede, Windows ou Slint neste crate. Quem lê e grava fica no app;
//! aqui entra texto e sai decisão.

pub mod config;
pub mod foco;
pub mod grade;
pub mod sha256;
pub mod texto;
pub mod versao;
