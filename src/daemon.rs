//! Daemon residente de RoyoFind (nivel de usuario, sin elevación).
//! Carga el índice de nombres una vez y responde consultas a través del named pipe.
//! Detecta cambios de generación y recarga el índice automáticamente.
//!
//! Véase `docs/adr/0003-elevacion-y-reversion.md` (sin SYSTEM, sin tareas programadas).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::cli::load_setup;
use crate::gui::state::format_size;
use crate::index::store::{self, SharedSnapshot};
use crate::ipc;
use crate::search;

/// Ejecuta el daemon residente. Carga el índice, inicia el pipe server y
/// atiende consultas hasta recibir señal de parada.
pub fn run() {
    eprintln!("RoyoFind daemon iniciado. Pipe: {}", ipc::PIPE_NAME);

    let (paths, _cfg) = match load_setup(&mut std::io::stderr()) {
        Ok(v) => v,
        Err(c) => {
            eprintln!("Error al cargar la configuración: salida {}", c);
            std::process::exit(c);
        }
    };

    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = stop.clone();

    // Manejador de señal para parada ordenada (Ctrl+C).
    ctrlc::set_handler(move || {
        stop_clone.store(true, Ordering::SeqCst);
    })
    .expect("No se pudo instalar el manejador de señal");

    let shared: SharedSnapshot =
        store::new_shared(store::load_snapshot(&paths.data_dir).ok().flatten());

    // Hilo de vigilancia del índice: recarga cuando cambia la generación.
    let shared_watch = Arc::clone(&shared);
    let data_dir = paths.data_dir.clone();
    let stop_watch = stop.clone();
    std::thread::spawn(move || loop {
        if stop_watch.load(Ordering::Relaxed) {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
        if let Ok(Some(snap)) = store::load_snapshot(&data_dir) {
            let current = shared_watch.lock().unwrap();
            let changed =
                current.is_none() || current.as_ref().unwrap().generation != snap.generation;
            drop(current);
            if changed {
                let gen = snap.generation;
                shared_watch.lock().unwrap().replace(snap);
                eprintln!("Índice recargado (generación {})", gen);
            }
        }
    });

    // Handler de consultas: busca en el índice actual y devuelve resultados como texto.
    let handler = move |request: &str| -> String {
        let snap = match shared.lock().unwrap().as_ref() {
            Some(s) => s.clone(),
            None => return "Índice no disponible. Ejecuta «busca indexar\" primero.\n".to_string(),
        };

        let (terms, exacto, difuso) = parse_request(request);
        let q = match crate::query::Query::from_cli_args(&terms, exacto, difuso) {
            Ok(q) => q,
            Err(e) => return format!("Error: {e}\n"),
        };

        let res = search::search(&snap, &q, None);
        format_results(&res)
    };

    // Iniciar el pipe server (bloqueante hasta que stop se ponga en true).
    let handler_arc: Arc<dyn Fn(&str) -> String + Send + Sync> = Arc::new(handler);
    let result = ipc::start_pipe_server(stop, handler_arc);
    if let Err(e) = result {
        eprintln!("Error del pipe server: {e}");
    }
    eprintln!("RoyoFind daemon detenido.");
}

/// Parsea una solicitud de cliente: puede ser texto plano ("término1 término2")
/// o una línea JSON con {"terms":["a","b"],"exacto":false,"difuso":false}.
fn parse_request(request: &str) -> (Vec<String>, bool, bool) {
    let trimmed = request.trim();
    if trimmed.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let terms = val
                .get("terms")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let exacto = val.get("exacto").and_then(|v| v.as_bool()).unwrap_or(false);
            let difuso = val.get("difuso").and_then(|v| v.as_bool()).unwrap_or(false);
            return (terms, exacto, difuso);
        }
    }
    // Texto plano: separar por espacios.
    let terms: Vec<String> = trimmed.split_whitespace().map(|s| s.to_string()).collect();
    (terms, false, false)
}

/// Formatea los resultados de búsqueda como texto legible.
fn format_results(res: &crate::search::SearchOutput) -> String {
    if res.resultados.is_empty() {
        return "Sin resultados.\n".to_string();
    }
    let mut out = String::new();
    out.push_str(&format!("{} resultado(s):\n", res.total));
    for r in &res.resultados {
        out.push_str(&format!(
            "{}  {}  {}  {}\n",
            r.coincidencia,
            format_size(r.tamano_bytes),
            r.modificado_ms,
            r.ruta
        ));
    }
    out
}
