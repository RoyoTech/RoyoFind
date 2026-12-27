//! Daemon residente de RoyoFind (nivel de usuario, sin elevación).
//! Carga el índice de nombres una vez y responde consultas a través del named pipe.
//! Detecta cambios de archivo/generación y recarga el índice automáticamente.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::cli::load_setup;
use crate::config::{DELTA_FILE, INDEX_FILE};
use crate::gui::state::{format_datetime, format_size};
use crate::index::store::{self, SharedSnapshot};
use crate::ipc;
use crate::query::Query;
use crate::search;

type FileStamp = Option<(u64, Option<SystemTime>)>;

fn file_stamp(path: &Path) -> FileStamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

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

    ctrlc::set_handler(move || {
        stop_clone.store(true, Ordering::SeqCst);
    })
    .expect("No se pudo instalar el manejador de señal");

    let shared: SharedSnapshot =
        store::new_shared(store::load_snapshot(&paths.data_dir).ok().flatten());

    // Hilo de vigilancia del índice: solo reabre/valida mmap si cambió tamaño o mtime en disco.
    let shared_watch = Arc::clone(&shared);
    let data_dir = paths.data_dir.clone();
    let stop_watch = stop.clone();
    let watch_join = std::thread::spawn(move || {
        let idx_path = data_dir.join(INDEX_FILE);
        let delta_path = data_dir.join(DELTA_FILE);
        let mut last_stamp = (file_stamp(&idx_path), file_stamp(&delta_path));
        loop {
            if stop_watch.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
            let stamp = (file_stamp(&idx_path), file_stamp(&delta_path));
            if stamp == last_stamp {
                continue;
            }
            last_stamp = stamp;
            if let Ok(Some(snap)) = store::load_snapshot(&data_dir) {
                let mut current = shared_watch.lock().unwrap_or_else(|p| p.into_inner());
                let changed = current
                    .as_ref()
                    .is_none_or(|c| c.generation != snap.generation || c.base_id != snap.base_id);
                if changed {
                    let gen = snap.generation;
                    current.replace(snap);
                    eprintln!("Índice recargado (generación {})", gen);
                }
            }
        }
    });

    // Handler de consultas: busca en el índice actual y devuelve resultados como texto.
    let handler = move |request: &str| -> String {
        let snap = match shared.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            Some(s) => s.clone(),
            None => return "Índice no disponible. Ejecuta «busca indexar» primero.\n".to_string(),
        };

        let q = match parse_query(request) {
            Ok(q) => q,
            Err(e) => return format!("Error: {e}\n"),
        };

        let res = search::search(&snap, &q, None);
        format_results(&res)
    };

    let handler_arc: Arc<dyn Fn(&str) -> String + Send + Sync> = Arc::new(handler);
    let result = ipc::start_pipe_server(Arc::clone(&stop), handler_arc);
    stop.store(true, Ordering::SeqCst);
    let _ = watch_join.join();
    if let Err(e) = result {
        eprintln!("Error del pipe server: {e}");
    }
    eprintln!("RoyoFind daemon detenido.");
}

/// Parsea una solicitud de cliente: JSON `{"terms":[...],"exacto":false,"difuso":false}`
/// o texto plano respetando comillas.
fn parse_query(request: &str) -> Result<Query, String> {
    let trimmed = request.trim();
    if trimmed.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let terms = val
                .get("terms")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let exacto = val.get("exacto").and_then(|v| v.as_bool()).unwrap_or(false);
            let difuso = val.get("difuso").and_then(|v| v.as_bool()).unwrap_or(false);
            return Query::from_cli_args(&terms, exacto, difuso);
        }
    }
    Query::parse_text(trimmed, false, false)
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
            format_datetime(r.modificado_ms),
            r.ruta
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_query_preserva_frases_entre_comillas_y_flags_json() {
        let q = parse_query("\"informe 2024\" ext:pdf").unwrap();
        assert_eq!(q.terms.len(), 1);
        assert!(q.terms[0].phrase);
        assert_eq!(q.terms[0].needle, "informe 2024");
        assert_eq!(q.ext_include, vec!["pdf"]);

        let qj = parse_query(r#"{"terms":["PL0001"],"exacto":true,"difuso":false}"#).unwrap();
        assert!(qj.exacto);
        assert!(!qj.difuso);
        assert_eq!(qj.terms[0].needle, "PL0001");
    }
}
