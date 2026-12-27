//! RoyoFind — buscador de archivos nativo para Windows.
//! Sin argumentos abre la GUI; con argumentos ejecuta la CLI (`busca`).

#![cfg_attr(not(test), windows_subsystem = "windows")]
#![allow(dead_code)]

mod bench;
mod cli;
mod config;
mod content;
mod extract;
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
    // Punto de entrada del proceso hijo de extracción aislada (--extract-file <ruta>).
    // Se resuelve antes de cualquier otra cosa: el hijo extrae el texto del documento
    // y sale, sin tocar el motor de nombres ni la GUI.
    if extract::serve_extract() {
        return;
    }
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
