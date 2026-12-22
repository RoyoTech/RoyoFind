//! Walker Windows propio: `FindFirstFileExW` + `FIND_FIRST_EX_LARGE_FETCH` con rayon,
//! poda de exclusiones y sin seguir junctions/symlinks/mount points (salvo Cloud Files).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use rayon::prelude::*;

use crate::config::{Config, ExclusionSet};
use crate::index::codec::{extension_of, BuildRecord, MAX_PATH_BYTES};
use crate::platform::{self, DirEntry};

pub type ProgressFn = Arc<dyn Fn(u64) + Send + Sync>;

pub struct WalkOptions {
    pub roots: Vec<PathBuf>,
    pub exclusions: ExclusionSet,
    pub extensions: Vec<String>,
    pub verbose: bool,
    pub progress: Option<ProgressFn>,
}

impl WalkOptions {
    pub fn from_config(cfg: &Config, roots: Vec<PathBuf>, exclusions: ExclusionSet) -> WalkOptions {
        WalkOptions {
            roots,
            exclusions,
            extensions: cfg.extensiones.clone(),
            verbose: false,
            progress: None,
        }
    }
}

#[derive(Default, Clone)]
pub struct WalkStats {
    pub files: u64,
    pub dirs: u64,
    pub pruned: u64,
    pub denied: u64,
    pub warnings: u64,
    pub skipped_long: u64,
    pub details: Vec<String>,
    /// Prefijos (en minúsculas) de directorios inaccesibles: sus registros no se borran al reconciliar.
    pub denied_prefixes: Vec<String>,
}

impl WalkStats {
    fn merge(&mut self, other: WalkStats) {
        self.files += other.files;
        self.dirs += other.dirs;
        self.pruned += other.pruned;
        self.denied += other.denied;
        self.warnings += other.warnings;
        self.skipped_long += other.skipped_long;
        if self.details.len() < 200 {
            self.details.extend(other.details);
        }
        if self.denied_prefixes.len() < 200 {
            self.denied_prefixes.extend(other.denied_prefixes);
        }
    }
    pub fn total_warnings(&self) -> u64 {
        self.warnings + self.denied + self.skipped_long
    }
}

#[derive(Clone)]
struct DirJob {
    path: PathBuf,
    comps: Vec<String>,
    full_lower: String,
}

fn ext_of_name(name: &std::ffi::OsStr) -> String {
    let s = platform::display_string(name).to_lowercase();
    match s.rfind('.') {
        Some(i) if i > 0 && i + 1 < s.len() => s[i + 1..].to_string(),
        _ => String::new(),
    }
}

fn scan_dir(
    job: &DirJob,
    exclusions: &ExclusionSet,
    extensions: &[String],
    verbose: bool,
    counter: &AtomicU64,
    progress: &Option<ProgressFn>,
) -> (Vec<BuildRecord>, Vec<DirJob>, WalkStats) {
    let mut files = Vec::new();
    let mut subdirs = Vec::new();
    let mut stats = WalkStats::default();
    match platform::list_dir(job.path.as_os_str()) {
        Ok(entries) => {
            for DirEntry { name, meta } in entries {
                let full = job.path.join(&name);
                let lower = platform::display_string(&name).to_lowercase();
                let full_lower = if job.full_lower.ends_with('\\') {
                    format!("{}{}", job.full_lower, lower)
                } else {
                    format!("{}\\{}", job.full_lower, lower)
                };
                if platform::is_dir_attr(meta.attrs) {
                    if meta.attrs & 0x400 != 0
                        && !platform::dir_is_traversable(meta.attrs, meta.reparse_tag)
                    {
                        stats.pruned += 1;
                        if verbose {
                            stats
                                .details
                                .push(format!("Enlace no seguido: {}", full.display()));
                        }
                        continue;
                    }
                    let mut comps = job.comps.clone();
                    comps.push(lower);
                    if exclusions.is_excluded(&comps, &full_lower) {
                        stats.pruned += 1;
                        continue;
                    }
                    stats.dirs += 1;
                    subdirs.push(DirJob {
                        path: full,
                        comps,
                        full_lower,
                    });
                } else {
                    if !extensions.is_empty() {
                        let ext = ext_of_name(&name);
                        if !extensions.iter().any(|e| e == &ext) {
                            continue;
                        }
                    }
                    let rec = BuildRecord::from_meta(
                        &full,
                        &meta,
                        platform::is_cloud_placeholder(meta.attrs, meta.reparse_tag),
                    );
                    if rec.orig.len() > MAX_PATH_BYTES || rec.fold.len() > MAX_PATH_BYTES {
                        stats.skipped_long += 1;
                        if verbose {
                            stats
                                .details
                                .push(format!("Ruta demasiado larga, omitida: {}", full.display()));
                        }
                        continue;
                    }
                    files.push(rec);
                    stats.files += 1;
                    let n = counter.fetch_add(1, Ordering::Relaxed) + 1;
                    if n.is_multiple_of(256) {
                        if let Some(cb) = progress {
                            cb(n);
                        }
                    }
                }
            }
        }
        Err(code) => {
            if code == platform::ERROR_ACCESS_DENIED {
                stats.denied += 1;
                stats.denied_prefixes.push(job.full_lower.clone());
                if verbose {
                    stats
                        .details
                        .push(format!("Acceso denegado: {}", job.path.display()));
                }
            } else if code == platform::ERROR_FILE_NOT_FOUND
                || code == platform::ERROR_PATH_NOT_FOUND
            {
                // Desapareció durante el recorrido: no es error.
            } else {
                stats.warnings += 1;
                if verbose {
                    stats.details.push(format!(
                        "Error al leer «{}» (código {})",
                        job.path.display(),
                        code
                    ));
                }
            }
        }
    }
    (files, subdirs, stats)
}

fn root_job(root: &Path) -> DirJob {
    // Los componentes se cuentan relativos a la raíz: una raíz explícita siempre se recorre,
    // aunque esté dentro de una ruta con componentes excluidos (p. ej. tests en Temp).
    DirJob {
        path: root.to_path_buf(),
        comps: Vec::new(),
        full_lower: platform::lower_path_string(root),
    }
}

/// Recorre las raíces en anchura con paralelismo por directorios.
pub fn walk(opts: &WalkOptions) -> (Vec<BuildRecord>, WalkStats) {
    let counter = AtomicU64::new(0);
    let mut all_files: Vec<BuildRecord> = Vec::new();
    let mut stats = WalkStats::default();
    let mut frontier: Vec<DirJob> = opts.roots.iter().map(|r| root_job(r)).collect();
    while !frontier.is_empty() {
        let batches: Vec<(Vec<BuildRecord>, Vec<DirJob>, WalkStats)> = frontier
            .par_iter()
            .map(|job| {
                scan_dir(
                    job,
                    &opts.exclusions,
                    &opts.extensions,
                    opts.verbose,
                    &counter,
                    &opts.progress,
                )
            })
            .collect();
        let mut next: Vec<DirJob> = Vec::new();
        for (mut files, subdirs, st) in batches {
            all_files.append(&mut files);
            next.extend(subdirs);
            stats.merge(st);
        }
        frontier = next;
    }
    if let Some(cb) = &opts.progress {
        cb(counter.load(Ordering::Relaxed));
    }
    (all_files, stats)
}

/// Comprueba si una ruta cae en una exclusión, contando componentes relativos a la raíz
/// que la contiene (las rutas fuera de las raíces no se consideran excluidas).
pub fn path_is_excluded(path: &Path, roots: &[PathBuf], exclusions: &ExclusionSet) -> bool {
    let low = platform::lower_path_string(path);
    for r in roots {
        let rl = platform::lower_path_string(r);
        if low == rl {
            return false;
        }
        if low.starts_with(rl.as_str()) && low.as_bytes().get(rl.len()) == Some(&b'\\') {
            let rel = &low[rl.len() + 1..];
            let comps: Vec<String> = rel.split('\\').map(|s| s.to_string()).collect();
            return exclusions.is_excluded(&comps, &low);
        }
    }
    false
}

/// ¿Está la ruta dentro de alguna raíz efectiva?
pub fn path_under_roots(path: &Path, roots: &[PathBuf]) -> bool {
    let low = platform::lower_path_string(path);
    for r in roots {
        let rl = platform::lower_path_string(r);
        if low == rl
            || (low.starts_with(rl.as_str()) && low.as_bytes().get(rl.len()) == Some(&b'\\'))
        {
            return true;
        }
    }
    false
}

/// Registro actual de un archivo existente según la política del walker.
pub fn record_for_existing(path: &Path, cfg: &Config) -> Result<Option<BuildRecord>, u32> {
    let meta = match platform::metadata_of(path.as_os_str())? {
        Some(m) => m,
        None => return Ok(None),
    };
    if meta.is_dir {
        return Ok(None);
    }
    let rec = BuildRecord::from_meta(
        path,
        &meta,
        platform::is_cloud_placeholder(meta.attrs, meta.reparse_tag),
    );
    if !cfg.extensiones.is_empty() && !cfg.extensiones.iter().any(|e| e == &rec.ext) {
        return Ok(None);
    }
    if rec.orig.len() > MAX_PATH_BYTES || rec.fold.len() > MAX_PATH_BYTES {
        return Ok(None);
    }
    Ok(Some(rec))
}

/// Filtro de extensión por nombre para comprobaciones rápidas.
pub fn extension_of_os(name: &std::ffi::OsStr) -> String {
    extension_of(&platform::os_to_wtf8(name))
}
