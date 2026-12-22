//! Watcher y reconciliador: `notify` recursivo con debounce ~500 ms, resolución del
//! estado real por ruta, reconciliación completa en overflow y escritor único.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};

use crate::config::{Config, ExclusionSet, Paths};
use crate::index::codec::{extension_of, name_start, BuildRecord};
use crate::index::store::{
    self, apply_changes, base_identity, write_full_index, ChangeSet, PublishHooks, SharedSnapshot,
    Snapshot,
};
use crate::platform;
use crate::walk::{self, WalkOptions};

pub const DEBOUNCE_MS: u64 = 500;
pub const WINDOW_POLL_MS: u64 = 250;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fase {
    AlDia,
    Actualizando,
}

#[derive(Clone)]
pub enum WatchMsg {
    Progreso(u64),
    Snapshot(Arc<Snapshot>),
    Fase(Fase),
    Error(String),
    Listo,
}

#[derive(Default, Debug)]
pub struct WatchStats {
    pub full_scans: AtomicU64,
    pub delta_pubs: AtomicU64,
    pub base_pubs: AtomicU64,
    pub events: AtomicU64,
    pub overflows: AtomicU64,
}

pub struct WatchHandle {
    pub rx: Receiver<WatchMsg>,
    pub stats: Arc<WatchStats>,
    pub stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<i32>>,
}

impl WatchHandle {
    pub fn join(mut self) -> i32 {
        match self.join.take() {
            Some(j) => j.join().unwrap_or(2),
            None => 0,
        }
    }
}

struct Queue {
    paths: HashSet<PathBuf>,
    overflow: bool,
    first_event: Option<Instant>,
    not_before: Option<Instant>,
    stop: bool,
}

fn lower_of(p: &Path) -> String {
    platform::lower_path_string(p)
}

fn rec_to_map(records: Vec<BuildRecord>) -> HashMap<(Vec<u8>, Vec<u8>), BuildRecord> {
    let mut m = HashMap::with_capacity(records.len());
    for r in records {
        m.insert((r.fold.clone(), r.orig.clone()), r);
    }
    m
}

fn same_record(a: &BuildRecord, b: &BuildRecord) -> bool {
    a.orig == b.orig
        && a.fold == b.fold
        && a.ext == b.ext
        && a.flags == b.flags
        && a.attrs == b.attrs
        && a.mtime_ms == b.mtime_ms
        && a.size == b.size
}

/// Diferencia entre dos inventarios (claves = ruta plegada + original).
pub fn diff_maps(
    current: &HashMap<(Vec<u8>, Vec<u8>), BuildRecord>,
    desired: &HashMap<(Vec<u8>, Vec<u8>), BuildRecord>,
    keep_prefixes: &[String],
) -> ChangeSet {
    let mut changes = ChangeSet::default();
    for (k, rec) in desired {
        match current.get(k) {
            Some(old) if same_record(old, rec) => {}
            _ => changes.upsert(rec.clone()),
        }
    }
    for (k, old) in current {
        if desired.contains_key(k) {
            continue;
        }
        let fold_lower = String::from_utf8_lossy(&old.fold).to_lowercase();
        if keep_prefixes.iter().any(|p| {
            fold_lower == *p
                || (fold_lower.starts_with(p.as_str())
                    && fold_lower.as_bytes().get(p.len()) == Some(&b'\\'))
        }) {
            continue; // bajo un directorio inaccesible: no se interpreta como baja
        }
        changes.remove(&old.orig, &old.fold);
    }
    changes
}

/// Reconciliación completa: recorre todas las raíces y publica solo las diferencias.
pub fn reconcile_full(
    dir: &Path,
    cfg: &Config,
    paths: &Paths,
    shared: &SharedSnapshot,
    hooks: &PublishHooks,
    verbose: bool,
    progress: Option<walk::ProgressFn>,
) -> Result<(Arc<Snapshot>, walk::WalkStats), String> {
    let snap = store::shared_get(shared)
        .ok_or_else(|| "No hay índice cargado para reconciliar.".to_string())?;
    let roots = cfg.roots(paths);
    let exclusions = cfg.exclusion_set(paths);
    let mut opts = WalkOptions::from_config(cfg, roots.clone(), exclusions);
    opts.verbose = verbose;
    opts.progress = progress;
    let (records, stats) = walk::walk(&opts);
    let desired = rec_to_map(records);
    let current = rec_to_map(snap.live_build_records());
    let changes = diff_maps(&current, &desired, &stats.denied_prefixes);
    let warnings = stats.total_warnings();
    drop(snap);
    let new_snap = apply_changes(dir, shared, changes, warnings, hooks)?;
    Ok((new_snap, stats))
}

fn roots_wtf8(roots: &[PathBuf]) -> Vec<Vec<u8>> {
    roots
        .iter()
        .map(|r| platform::os_to_wtf8(r.as_os_str()))
        .collect()
}

/// Construye la base completa desde cero (primer arranque o `busca indexar`).
pub fn build_initial(
    dir: &Path,
    cfg: &Config,
    paths: &Paths,
    shared: &SharedSnapshot,
    hooks: &PublishHooks,
    verbose: bool,
    progress: Option<walk::ProgressFn>,
) -> Result<(Arc<Snapshot>, walk::WalkStats), String> {
    let roots = cfg.roots(paths);
    let exclusions = cfg.exclusion_set(paths);
    let mut opts = WalkOptions::from_config(cfg, roots.clone(), exclusions);
    opts.verbose = verbose;
    opts.progress = progress;
    let (records, stats) = walk::walk(&opts);
    let snap = write_full_index(
        dir,
        records,
        &roots_wtf8(&roots),
        stats.total_warnings(),
        shared,
        hooks,
    )?;
    Ok((snap, stats))
}

/// Recolecta claves vivas cuya ruta plegada empieza por `prefix` (bytes plegados).
fn keys_with_fold_prefix(snap: &Snapshot, prefix: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut out = Vec::new();
    let base = &snap.base;
    let n = base.count();
    // Búsqueda binaria del primer registro con fold >= prefix.
    let mut lo = 0usize;
    let mut hi = n;
    while lo < hi {
        let mid = (lo + hi) / 2;
        let (fold, _) = base.key(mid);
        if fold < prefix {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    let mut i = lo;
    while i < n {
        let (fold, orig) = base.key(i);
        if !fold.starts_with(prefix) {
            break;
        }
        if !snap.is_hidden(i) {
            out.push((fold.to_vec(), orig.to_vec()));
        }
        i += 1;
    }
    if let Some(d) = &snap.delta {
        for &di in &snap.delta_live {
            let r = d.record(di);
            if r.fold.starts_with(prefix) {
                out.push((r.fold.to_vec(), r.orig.to_vec()));
            }
        }
    }
    out
}

/// Quita el prefijo técnico de rutas de evento y normaliza la forma.
fn normalize_event_path(p: &Path) -> Option<PathBuf> {
    let s = p.as_os_str().to_string_lossy();
    let stripped: String = if let Some(r) = s.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{}", r)
    } else if let Some(r) = s.strip_prefix("\\\\?\\") {
        r.to_string()
    } else {
        s.to_string()
    };
    let mut pb = PathBuf::from(stripped);
    // Eliminar separadores finales.
    loop {
        let st = pb.as_os_str().to_string_lossy().to_string();
        if st.len() > 3 && (st.ends_with('\\') || st.ends_with('/')) {
            pb = PathBuf::from(&st[..st.len() - 1]);
        } else {
            break;
        }
    }
    platform::normalize_abs(&pb)
}

/// Comprueba ancestros: si alguno no existe ⇒ ausente; si es enlace no cloud ⇒ fuera de alcance.
enum AncestorState {
    Ok,
    Gone,
    OutOfScope,
}

fn check_ancestors(path: &Path) -> AncestorState {
    let mut chain: Vec<&Path> = Vec::new();
    let mut cur = path.parent();
    while let Some(p) = cur {
        chain.push(p);
        cur = p.parent();
    }
    chain.reverse();
    for a in chain {
        match platform::metadata_of(a.as_os_str()) {
            Ok(Some(m)) => {
                if !m.is_dir {
                    return AncestorState::Gone;
                }
                if !platform::dir_is_traversable(m.attrs, m.reparse_tag) {
                    return AncestorState::OutOfScope;
                }
            }
            Ok(None) => return AncestorState::Gone,
            Err(_) => return AncestorState::OutOfScope,
        }
    }
    AncestorState::Ok
}

/// Reconcilia un subárbol (directorio nuevo o renombrado): purga claves ausentes y añade las nuevas.
fn reconcile_subtree(
    snap: &Arc<Snapshot>,
    real_dir: &Path,
    old_dir: Option<&Path>,
    cfg: &Config,
    exclusions: &ExclusionSet,
    changes: &mut ChangeSet,
) {
    // Purga de prefijos: ruta real nueva (por si había restos) y ruta anterior.
    let prefixes = [real_dir, old_dir.unwrap_or(real_dir)];
    for pre in prefixes {
        let fold = platform::fold_os(pre.as_os_str()).into_bytes();
        let mut prefix = fold.clone();
        prefix.push(b'\\');
        for (kf, ko) in keys_with_fold_prefix(snap, &prefix) {
            changes.remove(&ko, &kf);
        }
        // La propia ruta (si era un archivo antes) se quita también.
        for (kf, ko) in keys_with_fold_prefix(snap, &fold) {
            if kf.len() == fold.len() {
                changes.remove(&ko, &kf);
            }
        }
    }
    let mut opts = WalkOptions::from_config(cfg, vec![real_dir.to_path_buf()], exclusions.clone());
    opts.verbose = false;
    let (records, _stats) = walk::walk(&opts);
    for rec in records {
        changes.upsert(rec);
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_one(
    raw_path: &Path,
    snap: &Arc<Snapshot>,
    cfg: &Config,
    roots: &[PathBuf],
    exclusions: &ExclusionSet,
    changes: &mut ChangeSet,
    retry: &mut Vec<PathBuf>,
    denied: &mut u32,
) {
    let Some(path) = normalize_event_path(raw_path) else {
        return;
    };
    if !walk::path_under_roots(&path, roots) {
        return;
    }
    if walk::path_is_excluded(&path, roots, exclusions) {
        return;
    }
    // Si es la propia raíz, no se procesa como evento.
    if roots.iter().any(|r| lower_of(r) == lower_of(&path)) {
        return;
    }
    match check_ancestors(&path) {
        AncestorState::OutOfScope => return,
        AncestorState::Gone => {
            // Padre ausente: baja de la clave y de cualquier subárbol.
            remove_path_and_subtree(snap, &path, changes);
            return;
        }
        AncestorState::Ok => {}
    }
    match platform::metadata_with_real_name(path.as_os_str()) {
        Ok(Some((meta, real_name))) => {
            let parent = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let real_path = parent.join(&real_name);
            if platform::is_dir_attr(meta.attrs) {
                if !platform::dir_is_traversable(meta.attrs, meta.reparse_tag) {
                    return;
                }
                if walk::path_is_excluded(&real_path, roots, exclusions) {
                    return;
                }
                reconcile_subtree(snap, &real_path, Some(&path), cfg, exclusions, changes);
            } else {
                match walk::record_for_existing(&real_path, cfg) {
                    Ok(Some(rec)) => {
                        changes.upsert(rec);
                    }
                    Ok(None) => {
                        remove_path_and_subtree(snap, &path, changes);
                    }
                    Err(_) => {
                        retry.push(path.clone());
                        *denied += 1;
                    }
                }
            }
        }
        Ok(None) => {
            remove_path_and_subtree(snap, &path, changes);
        }
        Err(code) => {
            // Permisos/compartición: conservar y reintentar en la siguiente ventana.
            if code == platform::ERROR_ACCESS_DENIED
                || code == platform::ERROR_SHARING_VIOLATION
                || code == platform::ERROR_LOCK_VIOLATION
            {
                retry.push(path.clone());
                *denied += 1;
            } else {
                remove_path_and_subtree(snap, &path, changes);
            }
        }
    }
}

fn remove_path_and_subtree(snap: &Arc<Snapshot>, path: &Path, changes: &mut ChangeSet) {
    let fold = platform::fold_os(path.as_os_str()).into_bytes();
    for (kf, ko) in keys_with_fold_prefix(snap, &fold) {
        if kf.len() == fold.len() {
            changes.remove(&ko, &kf);
        }
    }
    let mut prefix = fold;
    prefix.push(b'\\');
    for (kf, ko) in keys_with_fold_prefix(snap, &prefix) {
        changes.remove(&ko, &kf);
    }
}

/// Resuelve un lote de rutas afectadas y devuelve los cambios netos.
pub fn resolve_paths(
    paths: &[PathBuf],
    snap: &Arc<Snapshot>,
    cfg: &Config,
    roots: &[PathBuf],
    exclusions: &ExclusionSet,
    retries: &mut Vec<PathBuf>,
) -> (ChangeSet, u32) {
    let mut changes = ChangeSet::default();
    let mut denied = 0u32;
    for p in paths {
        resolve_one(
            p,
            snap,
            cfg,
            roots,
            exclusions,
            &mut changes,
            retries,
            &mut denied,
        );
    }
    (changes, denied)
}

fn register_watcher(
    roots: &[PathBuf],
    exclusions: &ExclusionSet,
    queue: Arc<(Mutex<Queue>, Condvar)>,
    stats: Arc<WatchStats>,
) -> Result<RecommendedWatcher, String> {
    let excl = exclusions.clone();
    let roots_cb: Vec<PathBuf> = roots.to_vec();
    let mut watcher =
        notify::recommended_watcher(move |res: Result<notify::Event, notify::Error>| {
            let (lock, cv) = &*queue;
            let mut ok = false;
            match res {
                Ok(ev) => {
                    let mut q = match lock.lock() {
                        Ok(g) => g,
                        Err(p) => p.into_inner(),
                    };
                    stats.events.fetch_add(1, Ordering::Relaxed);
                    if ev.need_rescan() {
                        q.overflow = true;
                        stats.overflows.fetch_add(1, Ordering::Relaxed);
                        ok = true;
                    }
                    for p in ev.paths {
                        if !walk::path_is_excluded(&p, &roots_cb, &excl) {
                            q.paths.insert(p);
                            ok = true;
                        }
                    }
                    if ok && q.first_event.is_none() {
                        q.first_event = Some(Instant::now());
                    }
                }
                Err(_) => {
                    let mut q = match lock.lock() {
                        Ok(g) => g,
                        Err(p) => p.into_inner(),
                    };
                    q.overflow = true;
                    stats.overflows.fetch_add(1, Ordering::Relaxed);
                    ok = true;
                }
            }
            if ok {
                cv.notify_all();
            }
        })
        .map_err(|e| format!("No se pudo iniciar el vigilante de cambios: {}.", e))?;
    for r in roots {
        if let Err(e) = watcher.watch(r, RecursiveMode::Recursive) {
            // Raíz inexistente o sin permisos: no es fatal, se avisa.
            let _ = e;
        }
    }
    Ok(watcher)
}

/// Arranca el trabajador (líder o seguidor) en segundo plano. GUI y `busca vigilar` lo comparten.
pub fn start_worker(
    paths: Paths,
    cfg: Config,
    shared: SharedSnapshot,
    verbose: bool,
    stop: Arc<AtomicBool>,
    progress: Option<walk::ProgressFn>,
) -> WatchHandle {
    let (tx, rx) = channel::<WatchMsg>();
    let stats = Arc::new(WatchStats::default());
    let stats2 = Arc::clone(&stats);
    let stop2 = Arc::clone(&stop);
    let join = std::thread::Builder::new()
        .name("royofind-watch".into())
        .spawn(move || worker_main(tx, paths, cfg, shared, verbose, stop2, stats2, progress))
        .ok();
    WatchHandle {
        rx,
        stats,
        stop,
        join,
    }
}

fn send(tx: &Sender<WatchMsg>, msg: WatchMsg) {
    let _ = tx.send(msg);
}

#[allow(clippy::too_many_arguments)]
fn worker_main(
    tx: Sender<WatchMsg>,
    paths: Paths,
    cfg: Config,
    shared: SharedSnapshot,
    verbose: bool,
    stop: Arc<AtomicBool>,
    stats: Arc<WatchStats>,
    progress: Option<walk::ProgressFn>,
) -> i32 {
    let dir = paths.data_dir.clone();
    let hooks = PublishHooks::default();
    let roots = cfg.roots(&paths);
    let exclusions = cfg.exclusion_set(&paths);

    // Fase 1: conseguir el lock de escritor (o seguir publicaciones de otro proceso).
    let lock_guard;
    loop {
        if stop.load(Ordering::Relaxed) {
            return 0;
        }
        match store::acquire_lock(&dir) {
            Ok(store::LockOutcome::Acquired(g)) => {
                lock_guard = g;
                break;
            }
            Ok(store::LockOutcome::Busy) => {
                // Seguidor: sondear cambios de snapshot y estado del escritor cada 250 ms.
                let cur = store::shared_get(&shared);
                let cur_gen = cur.as_ref().map(|s| (s.generation, s.base_id));
                drop(cur);
                match store::load_snapshot(&dir) {
                    Ok(Some(s)) => {
                        let changed = match cur_gen {
                            Some((g, id)) => g != s.generation || id != s.base_id,
                            None => true,
                        };
                        if changed {
                            store::shared_set(&shared, Some(Arc::clone(&s)));
                            send(&tx, WatchMsg::Snapshot(s));
                        }
                    }
                    Ok(None) => {}
                    Err(_) => {}
                }
                let fase = match store::read_state(&dir) {
                    Some((_, f)) if f == "actualizando" => Fase::Actualizando,
                    _ => Fase::AlDia,
                };
                send(&tx, WatchMsg::Fase(fase));
                std::thread::sleep(Duration::from_millis(WINDOW_POLL_MS));
            }
            Err(e) => {
                send(&tx, WatchMsg::Error(e));
                return 2;
            }
        }
    }
    let _lock = &lock_guard;

    // Fase 2: registrar watcher ANTES de reconciliar para no perder eventos de arranque.
    let queue = Arc::new((
        Mutex::new(Queue {
            paths: HashSet::new(),
            overflow: false,
            first_event: None,
            not_before: None,
            stop: false,
        }),
        Condvar::new(),
    ));
    let mut watcher =
        match register_watcher(&roots, &exclusions, Arc::clone(&queue), Arc::clone(&stats)) {
            Ok(w) => Some(w),
            Err(e) => {
                send(&tx, WatchMsg::Error(e));
                None
            }
        };

    // Fase 3: reconciliación inicial / construcción.
    send(&tx, WatchMsg::Fase(Fase::Actualizando));
    store::write_state(&dir, 0, "actualizando");
    store::cleanup_orphans(&dir);
    let hay_indice = store::shared_get(&shared).is_some();
    if !hay_indice {
        send(&tx, WatchMsg::Progreso(0));
        match build_initial(
            &dir,
            &cfg,
            &paths,
            &shared,
            &hooks,
            verbose,
            progress.clone(),
        ) {
            Ok((snap, st)) => {
                stats.full_scans.fetch_add(1, Ordering::Relaxed);
                stats.base_pubs.fetch_add(1, Ordering::Relaxed);
                if verbose {
                    let _ = tx.send(WatchMsg::Error(format!(
                        "Índice inicial: {} archivos, {} avisos",
                        snap.live_count,
                        st.total_warnings()
                    )));
                }
                send(&tx, WatchMsg::Snapshot(snap));
            }
            Err(e) => {
                send(&tx, WatchMsg::Error(e));
                send(&tx, WatchMsg::Fase(Fase::AlDia));
                return 2;
            }
        }
    } else {
        // Con índice existente: reconciliar diferencias (cambios offline).
        let gen_prev = store::shared_get(&shared)
            .map(|s| s.generation)
            .unwrap_or(0);
        match reconcile_full(
            &dir,
            &cfg,
            &paths,
            &shared,
            &hooks,
            verbose,
            progress.clone(),
        ) {
            Ok((new_snap, _st)) => {
                stats.full_scans.fetch_add(1, Ordering::Relaxed);
                if new_snap.generation != gen_prev {
                    stats.delta_pubs.fetch_add(1, Ordering::Relaxed);
                    send(&tx, WatchMsg::Snapshot(new_snap));
                }
            }
            Err(e) => {
                // Conservar el último snapshot válido y avisar.
                send(&tx, WatchMsg::Error(e));
            }
        }
    }
    store::write_state(
        &dir,
        store::shared_get(&shared)
            .map(|s| s.generation)
            .unwrap_or(0),
        "al_dia",
    );
    send(&tx, WatchMsg::Fase(Fase::AlDia));
    send(&tx, WatchMsg::Listo);

    // Fase 4: bucle de eventos con ventanas de ~500 ms.
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        // Esperar a que haya eventos y a que venza la ventana.
        let mut batch: Vec<PathBuf> = Vec::new();
        let overflow: bool;
        {
            let (lock, cv) = &*queue;
            let mut q = match lock.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                match q.first_event {
                    None => {
                        let (g, _) = match cv.wait_timeout(q, Duration::from_millis(WINDOW_POLL_MS))
                        {
                            Ok(v) => v,
                            Err(p) => p.into_inner(),
                        };
                        q = g;
                    }
                    Some(t0) => {
                        let mut deadline = t0 + Duration::from_millis(DEBOUNCE_MS);
                        if let Some(nb) = q.not_before {
                            if nb > deadline {
                                deadline = nb;
                            }
                        }
                        let now = Instant::now();
                        if now >= deadline {
                            break;
                        }
                        let wait = deadline - now;
                        let (g, _) = match cv
                            .wait_timeout(q, wait.min(Duration::from_millis(WINDOW_POLL_MS)))
                        {
                            Ok(v) => v,
                            Err(p) => p.into_inner(),
                        };
                        q = g;
                    }
                }
            }
            batch.extend(q.paths.drain());
            overflow = q.overflow;
            q.overflow = false;
            q.first_event = None;
            q.not_before = None;
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if batch.is_empty() && !overflow {
            continue;
        }
        let gen_before = store::shared_get(&shared)
            .map(|s| s.generation)
            .unwrap_or(0);
        if gen_before == 0 {
            continue;
        }
        store::write_state(&dir, gen_before, "actualizando");
        send(&tx, WatchMsg::Fase(Fase::Actualizando));
        let id_before = base_identity(&dir);

        if overflow {
            // Rearmar el watcher y reconciliar por completo.
            drop(watcher.take());
            watcher =
                register_watcher(&roots, &exclusions, Arc::clone(&queue), Arc::clone(&stats)).ok();
            match reconcile_full(&dir, &cfg, &paths, &shared, &hooks, verbose, None) {
                Ok((new_snap, _st)) => {
                    stats.full_scans.fetch_add(1, Ordering::Relaxed);
                    if new_snap.generation != gen_before {
                        if base_identity(&dir) != id_before {
                            stats.base_pubs.fetch_add(1, Ordering::Relaxed);
                        } else {
                            stats.delta_pubs.fetch_add(1, Ordering::Relaxed);
                        }
                        send(&tx, WatchMsg::Snapshot(new_snap));
                    }
                }
                Err(e) => {
                    send(&tx, WatchMsg::Error(e));
                    // Reintentar la reconciliación en la próxima ventana.
                    let (lock, cv) = &*queue;
                    if let Ok(mut q) = lock.lock() {
                        q.overflow = true;
                        q.first_event = Some(Instant::now());
                        q.not_before = Some(Instant::now() + Duration::from_secs(1));
                        cv.notify_all();
                    }
                }
            }
        } else {
            let mut retries: Vec<PathBuf> = Vec::new();
            let (changes, denied) = {
                match store::shared_get(&shared) {
                    Some(snap) => {
                        resolve_paths(&batch, &snap, &cfg, &roots, &exclusions, &mut retries)
                    }
                    None => (ChangeSet::default(), 0),
                }
            };
            if denied > 0 {
                // Conservar y reintentar.
                let (lock, cv) = &*queue;
                if let Ok(mut q) = lock.lock() {
                    for p in &retries {
                        q.paths.insert(p.clone());
                    }
                    q.first_event = Some(Instant::now());
                    q.not_before = Some(Instant::now() + Duration::from_secs(1));
                    cv.notify_all();
                }
            }
            if !changes.is_empty() {
                match apply_changes(&dir, &shared, changes, 0, &hooks) {
                    Ok(new_snap) => {
                        if new_snap.generation != gen_before {
                            if base_identity(&dir) != id_before {
                                stats.base_pubs.fetch_add(1, Ordering::Relaxed);
                            } else {
                                stats.delta_pubs.fetch_add(1, Ordering::Relaxed);
                            }
                            send(&tx, WatchMsg::Snapshot(new_snap));
                        }
                    }
                    Err(e) => {
                        send(&tx, WatchMsg::Error(e));
                        let (lock, cv) = &*queue;
                        if let Ok(mut q) = lock.lock() {
                            for p in &batch {
                                q.paths.insert(p.clone());
                            }
                            q.first_event = Some(Instant::now());
                            q.not_before = Some(Instant::now() + Duration::from_secs(1));
                            cv.notify_all();
                        }
                    }
                }
            }
        }
        store::write_state(
            &dir,
            store::shared_get(&shared)
                .map(|s| s.generation)
                .unwrap_or(0),
            "al_dia",
        );
        send(&tx, WatchMsg::Fase(Fase::AlDia));
    }
    let _ = lock_guard;
    0
}

/// Utilidad: extensión de un nombre (reexportada para tests del watcher).
pub fn ext_of_orig(orig: &[u8]) -> String {
    extension_of(orig)
}

/// Nombre base de una ruta original (reexportado para tests).
pub fn name_of_orig(orig: &[u8]) -> &[u8] {
    let ns = name_start(orig);
    if ns >= orig.len() {
        &[]
    } else {
        &orig[ns..]
    }
}
