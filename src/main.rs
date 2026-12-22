//! RoyoFind — buscador de archivos nativo para Windows.
//! Sin argumentos abre la GUI; con argumentos ejecuta la CLI (`busca`).

#![cfg_attr(not(test), windows_subsystem = "windows")]
#![allow(dead_code)]

mod bench;
mod cli;
mod config;
mod gui;
mod index;
mod platform;
mod query;
mod search;
mod shell;
mod walk;
mod watch;

#[cfg(test)]
mod tests;

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| platform::display_string(&a))
        .collect();
    let code = if args.is_empty() {
        gui::run()
    } else {
        cli::run(args)
    };
    std::process::exit(code);
}
