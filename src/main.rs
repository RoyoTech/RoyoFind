//! RoyoFind — buscador de archivos nativo para Windows.
//! Sin argumentos abre la GUI; con argumentos ejecuta la CLI (`busca`).

#![cfg_attr(not(test), windows_subsystem = "windows")]
#![allow(dead_code)]

mod apps;
mod bench;
mod cli;
mod config;
mod content;
mod daemon;
mod extract;
mod gui;
mod index;
mod ipc;
mod platform;
mod query;
mod search;
mod shell;
mod shortcuts;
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
    // Punto de entrada del daemon residente (--daemon).
    // Carga el índice una vez y responde consultas a través del named pipe.
    if args_contains_daemon() {
        return daemon::run();
    }
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| platform::display_string(&a))
        .collect();
    let code = if args.is_empty() {
        gui::run()
    } else if args.len() == 1 && (args[0] == "--oculto" || args[0] == "--hidden") {
        gui::run_with_visibility(false)
    } else {
        cli::run(args)
    };
    std::process::exit(code);
}

fn args_contains_daemon() -> bool {
    std::env::args_os()
        .skip(1)
        .any(|a| a.to_string_lossy() == "--daemon")
}
