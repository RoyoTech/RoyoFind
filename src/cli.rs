//! CLI de `busca`: despacho de subcomandos, búsqueda, estado, indexación y vigilancia.

use std::io::Write;
use std::path::Path;

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

use crate::bench;
use crate::config::{Config, Paths};
use crate::content::ContentIndex;
use crate::gui::state as fmt;
use crate::index::store::{self, LockOutcome, PublishHooks};
use crate::ipc;
use crate::platform::{self, ConsoleWriter};
use crate::query::Query;
use crate::search;
use crate::watch::{self, WatchMsg};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn usage() -> String {
    format!(
        "RoyoFind {v} — buscador de archivos por nombre\n\
\n\
Uso:\n\
  busca.exe                      Abre la ventana de RoyoFind\n\
  busca <consulta...> [opciones] Busca archivos por nombre\n\
  busca indexar [-v]             Reconstruye el índice de nombres\n\
  busca vigilar [-v]             Vigila cambios y mantiene el índice al día\n\
  busca estado                   Muestra el estado del índice\n\
  busca --texto <consulta...>    Busca dentro del contenido de los documentos\n\
  busca bench --sintetico [--registros N] [--json]\n\
\n\
Opciones de búsqueda:\n\
  --json         Salida JSON v1 (esquema estable)\n\
  --solo-rutas   Una ruta por línea\n\
  --exacto       Coincidencia literal sensible a mayúsculas y acentos; sin aproximadas\n\
  --difuso       Añade coincidencias aproximadas tras las literales\n\
  --             Todo lo que sigue se trata como consulta\n\
\n\
Filtros: ext:pdf,docx  -ext:tmp  tamano:>1mb  fecha:>2026-01-01  ruta:Proyectos\n\
Frases entre comillas: \"informe 2024\"\n\
\n\
Códigos de salida: 0 con resultados/éxito · 1 búsqueda sin coincidencias · 2 uso o error\n\
Configuración: %APPDATA%\\RoyoFind\\config.toml · Índice: %LOCALAPPDATA%\\RoyoFind\\",
        v = VERSION
    )
}

pub fn run(args: Vec<String>) -> i32 {
    let mut out = ConsoleWriter::stdout();
    let mut err = ConsoleWriter::stderr();
    if args.is_empty() {
        return crate::gui::run();
    }
    let first = args[0].as_str();
    match first {
        "indexar" => cmd_indexar(&args[1..], &mut out, &mut err),
        "vigilar" => cmd_vigilar(&args[1..], &mut out, &mut err),
        "estado" => cmd_estado(&args[1..], &mut out, &mut err),
        "texto" => cmd_texto(&args[1..], &mut out, &mut err),
        "bench" => {
            if args.get(1).map(|s| s.as_str()) == Some("--interno-rss") {
                bench::run_interno_rss(&args[2..], &mut out)
            } else {
                bench::run_bench(&args[1..], &mut out, &mut err)
            }
        }
        "--ayuda" | "-h" | "ayuda" | "--help" => {
            let _ = writeln!(out, "{}", usage());
            0
        }
        "--version" | "-V" => {
            let _ = writeln!(out, "RoyoFind {} (busca)", VERSION);
            0
        }
        _ => cmd_buscar(&args, &mut out, &mut err),
    }
}

pub fn load_setup(err: &mut dyn Write) -> Result<(Paths, Config), i32> {
    let paths = Paths::resolve();
    match Config::load(&paths) {
        Ok(cfg) => Ok((paths, cfg)),
        Err(e) => {
            let _ = writeln!(err, "Error: {}", e);
            Err(2)
        }
    }
}

fn cmd_buscar(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let mut json = false;
    let mut solo_rutas = false;
    let mut exacto = false;
    let mut difuso = false;
    let mut terms: Vec<String> = Vec::new();
    let mut after_dd = false;
    for (idx, a) in args.iter().enumerate() {
        if after_dd {
            terms.push(a.clone());
            continue;
        }
        match a.as_str() {
            "--" => after_dd = true,
            "--json" => json = true,
            "--solo-rutas" => solo_rutas = true,
            "--exacto" => exacto = true,
            "--difuso" => difuso = true,
            "--ayuda" | "-h" => {
                let _ = writeln!(out, "{}", usage());
                return 0;
            }
            "--texto" => {
                let mut rest = Vec::with_capacity(args.len().saturating_sub(1));
                rest.extend_from_slice(&args[..idx]);
                rest.extend_from_slice(&args[idx + 1..]);
                return cmd_texto(&rest, &mut *out, &mut *err);
            }
            other if other.starts_with("--") => {
                let _ = writeln!(
                    err,
                    "Error: opción desconocida «{}». Usa «busca --ayuda» para ver las opciones disponibles.",
                    other
                );
                return 2;
            }
            _ => terms.push(a.clone()),
        }
    }
    if exacto && difuso {
        let _ = writeln!(
            err,
            "Error: --exacto y --difuso no se pueden usar a la vez."
        );
        return 2;
    }
    // Intenta responder a través del daemon residente (named pipe) antes de abrir el mmap local.
    // Se usa para salida de texto; --json y --solo-rutas mantienen el contrato exacto local.
    if !json && !solo_rutas {
        let req = serde_json::json!({
            "terms": terms,
            "exacto": exacto,
            "difuso": difuso,
        })
        .to_string();
        if let Ok(Some(response)) = ipc::query_pipe(&req) {
            let _ = write!(out, "{response}");
            return if response.trim().is_empty() || response.trim() == "Sin resultados." {
                1
            } else {
                0
            };
        }
    }
    let (paths, _cfg) = match load_setup(err) {
        Ok(v) => v,
        Err(c) => return c,
    };
    let snap = match store::load_snapshot(&paths.data_dir) {
        Ok(Some(s)) => s,
        Ok(None) => {
            let _ = writeln!(
                err,
                "Error: todavía no hay índice. Ejecuta «busca indexar» o abre la aplicación RoyoFind para crearlo."
            );
            return 2;
        }
        Err(e) => {
            let _ = writeln!(err, "Error: {}", e);
            return 2;
        }
    };

    let q = match Query::from_cli_args(&terms, exacto, difuso) {
        Ok(q) => q,
        Err(e) => {
            let _ = writeln!(err, "Error: {}", e);
            return 2;
        }
    };
    let res = search::search(&snap, &q, None);
    if json {
        let _ = write!(out, "{}", res.to_json());
        return if res.total > 0 { 0 } else { 1 };
    }
    let console = ConsoleWriter::stdout().is_console();
    if solo_rutas || !console {
        if res.total == 0 {
            let _ = writeln!(
                err,
                "Sin resultados. Prueba con otra palabra o revisa los filtros."
            );
            return 1;
        }
        for r in &res.resultados {
            let _ = writeln!(out, "{}", r.ruta);
        }
        if res.tiene_aproximadas() {
            let _ =
                writeln!(
                err,
                "Aviso: no hay coincidencias exactas; se muestran {} coincidencias aproximadas.",
                res.resultados.iter().filter(|r| r.coincidencia == "aproximada").count()
            );
        }
        return 0;
    }
    if res.total == 0 {
        let _ = writeln!(
            err,
            "Sin resultados. Prueba con otra palabra o revisa los filtros."
        );
        return 1;
    }
    for r in &res.resultados {
        let _ = writeln!(
            out,
            "{:<10}  {:<13}  {:>10}  {}",
            r.coincidencia,
            fmt::format_date(r.modificado_ms),
            fmt::format_size(r.tamano_bytes),
            r.ruta
        );
    }
    0
}

fn cmd_indexar(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let mut verbose = false;
    for a in args {
        match a.as_str() {
            "-v" | "--verbose" => verbose = true,
            other => {
                let _ = writeln!(
                    err,
                    "Error: opción desconocida para indexar: «{}». Uso: busca indexar [-v]",
                    other
                );
                return 2;
            }
        }
    }
    let (paths, cfg) = match load_setup(err) {
        Ok(v) => v,
        Err(c) => return c,
    };
    let _lock = match store::acquire_lock(&paths.data_dir) {
        Ok(LockOutcome::Acquired(l)) => l,
        Ok(LockOutcome::Busy) => {
            let _ = writeln!(
                err,
                "Error: otro proceso está escribiendo el índice (RoyoFind abierto o «busca vigilar» en marcha). Espera a que termine o ciérralo y reintenta."
            );
            return 2;
        }
        Err(e) => {
            let _ = writeln!(err, "Error: {}", e);
            return 2;
        }
    };
    store::cleanup_orphans(&paths.data_dir);
    let shared = store::new_shared(store::load_snapshot(&paths.data_dir).ok().flatten());
    let hooks = PublishHooks::default();
    let t0 = Instant::now();
    let roots = cfg.roots(&paths);
    let exclusions = cfg.exclusion_set(&paths);
    let mut opts = crate::walk::WalkOptions::from_config(&cfg, roots.clone(), exclusions);
    opts.verbose = verbose;
    let (records, stats) = crate::walk::walk(&opts);
    let roots_wtf8: Vec<Vec<u8>> = roots
        .iter()
        .map(|r| platform::os_to_wtf8(r.as_os_str()))
        .collect();
    let snap = match store::write_full_index(
        &paths.data_dir,
        records,
        &roots_wtf8,
        stats.total_warnings(),
        &shared,
        &hooks,
    ) {
        Ok(s) => s,
        Err(e) => {
            let _ = writeln!(err, "Error: {}", e);
            return 2;
        }
    };
    if verbose {
        for d in stats.details.iter().take(50) {
            let _ = writeln!(err, "  {}", d);
        }
    }
    let secs = t0.elapsed().as_secs_f64();
    let _ = writeln!(
        out,
        "Índice actualizado: {} archivos · generación {} · {} bytes · {:.1} s",
        snap.live_count, snap.generation, snap.total_bytes, secs
    );
    let w = stats.total_warnings();
    if w > 0 {
        let _ = writeln!(
            out,
            "Advertencias: {} ({} denegados, {} rutas largas). Usa «busca indexar -v» para ver el detalle.",
            w, stats.denied, stats.skipped_long
        );
    }
    store::clear_state(&paths.data_dir);

    // Sincronizar el índice de contenido con el índice de nombres recién publicado.
    // Los documentos extraídos se indexan en Tantivy para búsquedas con `busca --texto`.
    if let Err(e) = sync_content_index(&paths.data_dir, &snap, verbose, &mut *err) {
        let _ = writeln!(err, "Error al sincronizar índice de contenido: {}", e);
        // No fallar la indexación de nombres por un error de contenido.
    }
    0
}

/// Sincroniza el índice de contenido (Tantivy + content.manifest) desde el
/// índice de nombres publicado. Solo indexa archivos de tipos de documento.
fn sync_content_index(
    data_dir: &Path,
    snap: &store::Snapshot,
    verbose: bool,
    err: &mut dyn Write,
) -> tantivy::Result<usize> {
    use crate::content::TantivyContentIndex;

    let content_index = TantivyContentIndex::open_or_create(data_dir)?;
    let count = content_index.sync_from_snapshot(snap)?;
    if verbose {
        let _ = writeln!(err, "  Índice de contenido: {} documentos indexados", count);
    }
    Ok(count)
}

fn cmd_estado(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    if !args.is_empty() {
        let _ = writeln!(err, "Error: «busca estado» no admite argumentos.");
        return 2;
    }
    let (paths, cfg) = match load_setup(err) {
        Ok(v) => v,
        Err(c) => return c,
    };
    let snap = match store::load_snapshot(&paths.data_dir) {
        Ok(Some(s)) => s,
        Ok(None) => {
            let _ = writeln!(
                err,
                "Todavía no hay índice. Ejecuta «busca indexar» o abre RoyoFind para crearlo."
            );
            return 1;
        }
        Err(e) => {
            let _ = writeln!(err, "Error: {}", e);
            return 2;
        }
    };
    let _ = writeln!(out, "Raíces:");
    for r in cfg.roots(&paths) {
        let _ = writeln!(out, "  - {}", r.display());
    }
    let _ = writeln!(out, "Registros vivos: {}", snap.live_count);
    let _ = writeln!(out, "Generación: {}", snap.generation);
    let _ = writeln!(
        out,
        "Formato: v{} | Base: {}",
        snap.base.format_version(),
        hex_id(&snap.base_id)
    );
    let _ = writeln!(
        out,
        "Actualizado: {}",
        fmt::format_datetime(snap.timestamp_ms)
    );
    let base_bytes = snap.base.file_len();
    let delta_bytes = snap.delta.as_ref().map(|d| d.file_len()).unwrap_or(0);
    let _ = writeln!(
        out,
        "Tamaño: {} ({} bytes: names.idx {}, names.delta {})",
        fmt::format_size(snap.total_bytes),
        snap.total_bytes,
        base_bytes,
        delta_bytes
    );
    let delta_info = if snap.delta.is_some() {
        "con cambios pendientes en delta"
    } else {
        "base completa"
    };
    let _ = writeln!(out, "Advertencias: {} ({})", snap.warnings, delta_info);
    for w in store::read_state(&paths.data_dir).into_iter() {
        let _ = writeln!(out, "Escritor activo: fase {}", w.1);
    }
    0
}

fn hex_id(id: &[u8; 16]) -> String {
    id.iter().map(|b| format!("{:02x}", b)).collect()
}

fn cmd_texto(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    if args.is_empty() {
        let _ = writeln!(
            err,
            "Error: «busca --texto» requiere una consulta. Uso: busca --texto <consulta>"
        );
        return 2;
    }
    let frase = args.join(" ");
    let (paths, _cfg) = match load_setup(err) {
        Ok(v) => v,
        Err(c) => return c,
    };
    let snap = match store::load_snapshot(&paths.data_dir) {
        Ok(Some(s)) => s,
        Ok(None) => {
            let _ = writeln!(
                err,
                "Error: todavía no hay índice de nombres. Ejecuta «busca indexar» primero."
            );
            return 2;
        }
        Err(e) => {
            let _ = writeln!(err, "Error: {}", e);
            return 2;
        }
    };
    let content_index = match crate::content::TantivyContentIndex::open_or_create(&paths.data_dir) {
        Ok(idx) => idx,
        Err(e) => {
            let _ = writeln!(err, "Error al abrir el índice de contenido: {}", e);
            return 2;
        }
    };
    // Sincronizar contenido desde names.idx (indexar archivos nuevos o modificados).
    if let Err(e) = content_index.sync_from_snapshot(&snap) {
        let _ = writeln!(err, "Error al sincronizar contenido: {}", e);
        return 2;
    }
    let hits = content_index.search(&frase, 100);
    if hits.is_empty() {
        let _ = writeln!(
            err,
            "Sin resultados en el contenido de los documentos. Prueba con otra palabra."
        );
        return 1;
    }
    for hit in &hits {
        let _ = writeln!(out, "{}  {}", hit.ruta, hit.snippet);
    }
    0
}

fn cmd_vigilar(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let mut verbose = false;
    for a in args {
        match a.as_str() {
            "-v" | "--verbose" => verbose = true,
            other => {
                let _ = writeln!(
                    err,
                    "Error: opción desconocida para vigilar: «{}». Uso: busca vigilar [-v]",
                    other
                );
                return 2;
            }
        }
    }
    let (paths, cfg) = match load_setup(err) {
        Ok(v) => v,
        Err(c) => return c,
    };
    let initial = match store::load_snapshot(&paths.data_dir) {
        Ok(s) => s,
        Err(e) => {
            let _ = writeln!(err, "Error: {}", e);
            return 2;
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    let shared = store::new_shared(initial);
    let handle = watch::start_worker(paths, cfg, shared, verbose, stop, None);
    let mut last_progress_line = Instant::now() - std::time::Duration::from_secs(10);
    loop {
        match handle.rx.recv() {
            Ok(WatchMsg::Progreso(n)) => {
                if verbose && last_progress_line.elapsed().as_millis() > 500 {
                    last_progress_line = Instant::now();
                    let _ = writeln!(out, "Encontrados {} archivos…", n);
                }
            }
            Ok(WatchMsg::Snapshot(s)) => {
                if verbose {
                    let _ = writeln!(
                        out,
                        "Índice actualizado: generación {} · {} archivos",
                        s.generation, s.live_count
                    );
                }
            }
            Ok(WatchMsg::Fase(_)) => {}
            Ok(WatchMsg::Error(e)) => {
                let _ = writeln!(err, "Error: {}", e);
                if e.contains("bloqueo") || e.contains("Otro proceso") {
                    return 2;
                }
            }
            Ok(WatchMsg::Listo) => {
                let _ = writeln!(out, "Vigilando cambios… (Ctrl+C para salir)");
            }
            Err(_) => break,
        }
    }
    handle.join()
}
