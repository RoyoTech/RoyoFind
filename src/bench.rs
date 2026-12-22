//! Benchmark reproducible con corpus sintético (semilla 42, sin datos personales).
//! Mide motor (en proceso) y proceso CLI real, percentiles nearest-rank y RSS.

use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use crate::config::{Paths, APP_NAME};
use crate::index::codec::{self, BuildRecord, MAGIC_BASE};
use crate::index::store::{self, PublishHooks};
use crate::platform;
use crate::query::Query;
use crate::search;

pub const SEED: u64 = 42;
pub const WARMUPS: usize = 5;
pub const SAMPLES: usize = 50;
pub const BENCH_VERSION: u32 = 1;

const TOKENS: &[&str] = &[
    "informe",
    "presupuesto",
    "contrato",
    "acta",
    "factura",
    "nomina",
];
const EXTS: &[&str] = &[
    "pdf", "docx", "txt", "md", "png", "jpg", "xlsx", "pptx", "rs", "json",
];
const UNICODE: &[&str] = &["ñandú", "memória", "résumé", "über", "señal"];
const AREAS: &[&str] = &["docs", "fotos", "facturas", "rrhh", "legal"];

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next() % n
        }
    }
}

fn year_of(i: usize) -> u32 {
    2019 + ((i / 6) % 7) as u32
}

fn name_of(i: usize) -> String {
    let token = TOKENS[i % 6];
    let year = year_of(i);
    let ext = EXTS[i % EXTS.len()];
    if i.is_multiple_of(7) {
        format!(
            "{}_{}_{:05}_{}.{}",
            token,
            year,
            i,
            UNICODE[(i / 7) % 5],
            ext
        )
    } else {
        format!("{}_{}_{:05}.{}", token, year, i, ext)
    }
}

fn folder_of(i: usize, rng: &mut Rng) -> String {
    let p = rng.below(40);
    let area = AREAS[rng.below(AREAS.len() as u64) as usize];
    let year = year_of(i);
    format!(
        "C:\\RoyoBench\\datos\\Proyecto_{:02}\\{}\\{}",
        p, area, year
    )
}

/// Genera el corpus sintético determinista.
pub fn generate_corpus(n: usize) -> Vec<BuildRecord> {
    let mut rng = Rng::new(SEED);
    let mut out = Vec::with_capacity(n);
    // Tamaños deterministas ANTES del bucle para que las rutas no dependan del rng de tamaño.
    let start_ms: i64 = 1_546_300_800_000; // 2019-01-01 UTC
    let end_ms: i64 = 1_767_225_600_000; // 2026-01-01 UTC
    for i in 0..n {
        let folder = folder_of(i, &mut rng);
        let name = name_of(i);
        let path = format!("{}\\{}", folder, name);
        let size = rng.below(2_000_000);
        let mtime = start_ms + (rng.below((end_ms - start_ms) as u64) as i64);
        let orig = path.into_bytes();
        let fold = platform::fold_str(&String::from_utf8_lossy(&orig)).into_bytes();
        let ext = codec::extension_of(&orig);
        out.push(BuildRecord {
            orig,
            fold,
            ext,
            flags: 0,
            attrs: 0x20,
            mtime_ms: mtime,
            size,
        });
    }
    out
}

/// Lista fija publicada de consultas del benchmark (equilibrada y con distinta selectividad).
pub fn bench_queries() -> Vec<(Vec<String>, bool)> {
    vec![
        // igualdad de nombre exacto
        (vec![name_of(1200)], false),
        // prefijo
        (vec!["informe_2023_01".to_string()], false),
        // AND de dos términos
        (vec!["informe_2023".to_string(), "012".to_string()], false),
        // frase entre comillas
        (vec!["\"2023_012\"".to_string()], false),
        // filtros ext + tamaño
        (
            vec![
                "factura".to_string(),
                "ext:docx".to_string(),
                "tamano:>1mb".to_string(),
            ],
            false,
        ),
        // filtro ruta + término
        (
            vec!["factura_2024".to_string(), "ruta:Proyecto_07".to_string()],
            false,
        ),
        // Unicode + inclusión/exclusión de extensión
        (
            vec![
                "factura".to_string(),
                "ñandú".to_string(),
                "ext:txt".to_string(),
                "-ext:md".to_string(),
            ],
            false,
        ),
    ]
}

pub fn percentile_nearest_rank(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let n = sorted.len() as f64;
    let rank = (p / 100.0 * n).ceil() as usize;
    let idx = rank.saturating_sub(1).min(sorted.len() - 1);
    sorted[idx]
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn finite(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

fn self_exe() -> Result<PathBuf, String> {
    std::env::current_exe()
        .map_err(|e| format!("No se pudo localizar el ejecutable actual: {}.", e))
}

/// Subcomando interno: lector caliente aislado para medir RSS (WorkingSet).
pub fn run_interno_rss(args: &[String], out: &mut dyn Write) -> i32 {
    if args.len() < 2 {
        let _ = writeln!(out, "uso interno: bench --interno-rss <dir> <consulta...>");
        return 2;
    }
    let dir = PathBuf::from(&args[0]);
    let qargs: Vec<String> = args[1..].to_vec();
    let snap = match store::load_snapshot(&dir) {
        Ok(Some(s)) => s,
        _ => return 2,
    };
    let q = match Query::from_cli_args(&qargs, false, false) {
        Ok(q) => q,
        Err(_) => return 2,
    };
    let res = search::search(&snap, &q, None);
    let rss = platform::working_set_bytes();
    let _ = writeln!(out, "{} {}", rss, res.total);
    0
}

pub struct BenchReport {
    pub registros: u64,
    pub semilla: u64,
    pub muestras: u64,
    pub indice_bytes: u64,
    pub rss_bytes: u64,
    pub motor_p50: f64,
    pub motor_p95: f64,
    pub cli_p50: f64,
    pub cli_p95: f64,
    pub generacion_ms: f64,
    pub rss_consulta: String,
}

impl BenchReport {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"version\":{},\"registros\":{},\"semilla\":{},\"muestras\":{},\"indice_bytes\":{},\"rss_bytes\":{},\"motor_ms\":{{\"p50\":{},\"p95\":{}}},\"cli_ms\":{{\"p50\":{},\"p95\":{}}},\"generacion_ms\":{}}}",
            BENCH_VERSION,
            self.registros,
            self.semilla,
            self.muestras,
            self.indice_bytes,
            self.rss_bytes,
            round3(finite(self.motor_p50)),
            round3(finite(self.motor_p95)),
            round3(finite(self.cli_p50)),
            round3(finite(self.cli_p95)),
            round3(finite(self.generacion_ms)),
        )
    }
}

pub fn run_bench(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let mut registros: usize = 500_000;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--sintetico" => {}
            "--json" => json = true,
            "--registros" => {
                i += 1;
                if i >= args.len() {
                    let _ = writeln!(
                        err,
                        "Error: falta el número tras --registros (por ejemplo --registros 500000)."
                    );
                    return 2;
                }
                match args[i].parse::<usize>() {
                    Ok(n) if (1..=5_000_000).contains(&n) => registros = n,
                    _ => {
                        let _ = writeln!(err, "Error: valor de --registros no válido: «{}». Usa un entero entre 1 y 5000000.", args[i]);
                        return 2;
                    }
                }
            }
            other => {
                let _ = writeln!(err, "Error: opción desconocida para bench: «{}». Uso: busca bench --sintetico --registros N --json", other);
                return 2;
            }
        }
        i += 1;
    }
    match run_bench_inner(registros, &mut |msg| {
        let _ = writeln!(err, "{}", msg);
    }) {
        Ok(rep) => {
            let _ = platform::working_set_bytes();
            if json {
                let _ = writeln!(out, "{}", rep.to_json());
            } else {
                let _ = writeln!(
                    out,
                    "RoyoFind — benchmark sintético (semilla {})",
                    rep.semilla
                );
                let _ = writeln!(out, "Registros: {}", rep.registros);
                let _ = writeln!(
                    out,
                    "Muestras por modalidad: {} ({} calentamientos)",
                    rep.muestras, WARMUPS
                );
                let _ = writeln!(
                    out,
                    "Generación del índice sintético: {:.1} ms",
                    rep.generacion_ms
                );
                let _ = writeln!(out, "Tamaño del índice: {} bytes", rep.indice_bytes);
                let _ = writeln!(
                    out,
                    "Motor (ms): p50 {:.2} · p95 {:.2}",
                    rep.motor_p50, rep.motor_p95
                );
                let _ = writeln!(
                    out,
                    "Proceso CLI (ms): p50 {:.2} · p95 {:.2}",
                    rep.cli_p50, rep.cli_p95
                );
                let _ = writeln!(out, "RSS lector caliente: {} bytes", rep.rss_bytes);
                let _ = writeln!(
                    out,
                    "Puertas: motor p95 < 50 ms · CLI p95 < 150 ms · índice ≤ 200000000 B"
                );
            }
            0
        }
        Err(e) => {
            let _ = writeln!(err, "Error: {}", e);
            2
        }
    }
}

fn run_bench_inner<F: FnMut(&str)>(registros: usize, log: &mut F) -> Result<BenchReport, String> {
    let tmp = tempfile::tempdir().map_err(|e| {
        format!(
            "No se pudo crear el directorio temporal del benchmark: {}.",
            e
        )
    })?;
    let data_dir = tmp.path().join(APP_NAME);
    let hooks = PublishHooks::default();
    let queries = bench_queries();
    // Generación (tiempo medido de construcción sintética).
    let t_gen = Instant::now();
    let records = generate_corpus(registros);
    let roots = vec![b"C:\\RoyoBench\\datos".to_vec()];
    let base_id = platform::new_guid_bytes();
    let bytes = codec::build_image(
        MAGIC_BASE,
        &base_id,
        1,
        platform::now_unix_ms(),
        0,
        &roots,
        records,
    )?;
    store::publish_file(&data_dir, crate::config::INDEX_FILE, &bytes, &hooks)?;
    drop(bytes);
    let snap = store::load_snapshot(&data_dir)?
        .ok_or_else(|| "no se pudo cargar el índice sintético".to_string())?;
    let generacion_ms = t_gen.elapsed().as_secs_f64() * 1000.0;
    let indice_bytes = snap.total_bytes;
    log(&format!(
        "índice sintético listo: {} registros, {} bytes",
        snap.live_count, indice_bytes
    ));

    // Compilar consultas.
    let compiled: Vec<(Vec<String>, Query)> = queries
        .iter()
        .map(|(args, _)| {
            let q = Query::from_cli_args(args, false, false)?;
            Ok((args.clone(), q))
        })
        .collect::<Result<Vec<_>, String>>()?;

    // Motor en caliente: 5 calentamientos y 50 muestras recorriendo la lista rotada.
    for _ in 0..WARMUPS {
        for (_, q) in &compiled {
            let _ = search::search(&snap, q, None);
        }
    }
    let mut motor_times: Vec<f64> = Vec::new();
    let mut totals: Vec<u64> = Vec::new();
    for s in 0..SAMPLES {
        for k in 0..compiled.len() {
            let (_, q) = &compiled[(k + s) % compiled.len()];
            let t0 = Instant::now();
            let res = search::search(&snap, q, None);
            let dt = t0.elapsed().as_secs_f64() * 1000.0;
            motor_times.push(dt);
            totals.push(res.total);
        }
    }
    log(&format!(
        "motor medido: {} muestras por consulta",
        motor_times.len()
    ));

    // RSS: proceso hijo lector caliente aislado de la construcción.
    let exe = self_exe()?;
    let rss_out = Command::new(&exe)
        .arg("bench")
        .arg("--interno-rss")
        .arg(&data_dir)
        .args(&compiled[0].0)
        .env("ROYOFIND_APPDATA", tmp.path().join("appdata"))
        .env("ROYOFIND_LOCALAPPDATA", tmp.path())
        .env("ROYOFIND_PERFIL", tmp.path().join("perfil"))
        .output()
        .map_err(|e| format!("No se pudo lanzar el lector de RSS: {}.", e))?;
    let mut rss_bytes = 0u64;
    let mut rss_consulta = String::from("(sin datos)");
    if rss_out.status.success() {
        let text = String::from_utf8_lossy(&rss_out.stdout);
        let mut parts = text.split_whitespace();
        if let Some(v) = parts.next().and_then(|x| x.parse::<u64>().ok()) {
            rss_bytes = v;
        }
        if let Some(t) = parts.next() {
            rss_consulta = format!("{} resultados", t);
        }
    } else {
        log("aviso: no se pudo medir el RSS del lector aislado");
    }

    // Proceso CLI real: 50 muestras rotando la lista; se valida stdout JSON y código.
    for (_, q) in &compiled {
        let _ = q;
    }
    let mut cli_times: Vec<f64> = Vec::new();
    // El hijo resuelve %LOCALAPPDATA%\RoyoFind a partir de ROYOFIND_LOCALAPPDATA.
    let local_root = tmp.path().to_path_buf();
    let appdata_root = tmp.path().join("appdata");
    let perfil_root = tmp.path().join("perfil");
    // Calentamiento del proceso CLI.
    for _ in 0..2 {
        let (qargs, _) = &compiled[0];
        let _ = run_cli_child(&exe, qargs, &local_root, &appdata_root, &perfil_root)?;
    }
    for s in 0..SAMPLES {
        let (qargs, _) = &compiled[s % compiled.len()];
        let t0 = Instant::now();
        let res = run_cli_child(&exe, qargs, &local_root, &appdata_root, &perfil_root)?;
        let dt = t0.elapsed().as_secs_f64() * 1000.0;
        if !res {
            return Err(format!(
                "la consulta CLI «{}» no devolvió un documento JSON válido",
                qargs.join(" ")
            ));
        }
        cli_times.push(dt);
    }
    log(&format!("CLI medida: {} muestras", cli_times.len()));

    motor_times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    cli_times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    Ok(BenchReport {
        registros: registros as u64,
        semilla: SEED,
        muestras: SAMPLES as u64,
        indice_bytes,
        rss_bytes,
        motor_p50: percentile_nearest_rank(&motor_times, 50.0),
        motor_p95: percentile_nearest_rank(&motor_times, 95.0),
        cli_p50: percentile_nearest_rank(&cli_times, 50.0),
        cli_p95: percentile_nearest_rank(&cli_times, 95.0),
        generacion_ms,
        rss_consulta,
    })
}

fn run_cli_child(
    exe: &PathBuf,
    qargs: &[String],
    local_root: &std::path::Path,
    appdata_root: &std::path::Path,
    perfil_root: &std::path::Path,
) -> Result<bool, String> {
    let out = Command::new(exe)
        .args(qargs)
        .arg("--json")
        .env("ROYOFIND_LOCALAPPDATA", local_root)
        .env("ROYOFIND_APPDATA", appdata_root)
        .env("ROYOFIND_PERFIL", perfil_root)
        .output()
        .map_err(|e| format!("No se pudo lanzar el proceso CLI: {}.", e))?;
    if !out.status.success() && out.status.code() != Some(1) {
        return Ok(false);
    }
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return Ok(false);
    };
    Ok(v.get("version").and_then(|x| x.as_u64()) == Some(1)
        && v.get("resultados").map(|r| r.is_array()).unwrap_or(false))
}

/// Resuelve Paths de benchmark (útil en tests).
pub fn bench_paths(tmp: &std::path::Path) -> Paths {
    Paths {
        data_dir: tmp.join(APP_NAME),
        config_dir: tmp.join("config").join(APP_NAME),
        config_path: tmp.join("config").join(APP_NAME).join("config.toml"),
        ventana_path: tmp.join(APP_NAME).join("ventana.toml"),
        profile: tmp.join("perfil"),
        real_data_dir: tmp.join("local").join(APP_NAME),
    }
}
