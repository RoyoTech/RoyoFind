//! Almacén del índice: snapshot inmutable con overlay delta, publicación atómica,
//! lock exclusivo de escritor y composición de cambios por lotes.
//!
//! Soporta lectura transparente de índices base v1 (`ROYOFIND`) y v2 (`ROYOIDX2`).
//! Todas las escrituras de base nueva (construcción completa, compactación y migración)
//! publican en formato compacto v2.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering as AtomicOrdering};
use std::sync::Arc;

use super::codec::{
    self, BuildRecord, IndexImage, ERR_CORRUPTO, FLAG_CLOUD, MAGIC_BASE, MAGIC_DELTA,
};
use super::codec_v2::{self, IndexImageV2, MAGIC_V2};
use crate::config::{DELTA_FILE, INDEX_FILE, LOCK_FILE, STATE_FILE};
use crate::platform;

/// Límites del overlay delta: al superarlos se compacta en una base nueva.
pub const DELTA_MAX_KEYS: usize = 10_000;
pub const DELTA_MAX_BYTES: u64 = 16 * 1024 * 1024;

/// Vista unificada y sin asignaciones de un registro de índice (v1, v2 o delta).
#[derive(Clone, Copy, Debug)]
pub struct RecordMeta<'a> {
    pub index: usize,
    pub dir_orig: &'a [u8],
    pub name_orig: &'a [u8],
    pub dir_fold: &'a [u8],
    pub name_fold: &'a [u8],
    pub ext: &'a str,
    pub flags: u32,
    pub attrs: u32,
    pub mtime_ms: i64,
    pub size: u64,
}

impl<'a> RecordMeta<'a> {
    #[inline]
    pub fn is_cloud(&self) -> bool {
        self.flags & FLAG_CLOUD != 0
    }

    pub fn from_v1(r: codec::RecordRef<'a>) -> Self {
        let (dir_orig, name_orig) = codec_v2::split_dir_name(r.orig);
        let (dir_fold, name_fold) = codec_v2::split_dir_name(r.fold);
        RecordMeta {
            index: r.index,
            dir_orig,
            name_orig,
            dir_fold,
            name_fold,
            ext: r.ext,
            flags: r.flags,
            attrs: r.attrs,
            mtime_ms: r.mtime_ms,
            size: r.size,
        }
    }
}

/// Imagen base de `names.idx`: v1 heredada o v2 compacta.
pub enum BaseImage {
    V1(IndexImage),
    V2(IndexImageV2),
}

impl BaseImage {
    #[inline]
    pub fn count(&self) -> usize {
        match self {
            BaseImage::V1(img) => img.count(),
            BaseImage::V2(img) => img.count(),
        }
    }

    #[inline]
    pub fn file_len(&self) -> u64 {
        match self {
            BaseImage::V1(img) => img.file_len(),
            BaseImage::V2(img) => img.file_len(),
        }
    }

    #[inline]
    pub fn generation(&self) -> u64 {
        match self {
            BaseImage::V1(img) => img.header.generation,
            BaseImage::V2(img) => img.header.generation,
        }
    }

    #[inline]
    pub fn base_id(&self) -> [u8; 16] {
        match self {
            BaseImage::V1(img) => img.header.base_id,
            BaseImage::V2(img) => img.header.base_id,
        }
    }

    #[inline]
    pub fn timestamp_ms(&self) -> i64 {
        match self {
            BaseImage::V1(img) => img.header.timestamp_ms,
            BaseImage::V2(img) => img.header.timestamp_ms,
        }
    }

    #[inline]
    pub fn warnings(&self) -> u64 {
        match self {
            BaseImage::V1(img) => img.header.warnings,
            BaseImage::V2(img) => img.header.warnings,
        }
    }

    #[inline]
    pub fn roots_wtf8(&self) -> &[Vec<u8>] {
        match self {
            BaseImage::V1(img) => img.roots_wtf8(),
            BaseImage::V2(img) => img.roots_wtf8(),
        }
    }

    #[inline]
    pub fn is_v2(&self) -> bool {
        matches!(self, BaseImage::V2(_))
    }

    #[inline]
    pub fn format_version(&self) -> u32 {
        match self {
            BaseImage::V1(_) => 1,
            BaseImage::V2(_) => 2,
        }
    }

    #[inline]
    pub fn record_meta(&self, i: usize) -> RecordMeta<'_> {
        match self {
            BaseImage::V1(img) => RecordMeta::from_v1(img.record(i)),
            BaseImage::V2(img) => {
                let r = img.record(i);
                RecordMeta {
                    index: r.index,
                    dir_orig: &img.dirs[r.dir_id as usize],
                    name_orig: r.orig,
                    dir_fold: &img.dirs_fold[r.dir_id as usize],
                    name_fold: r.fold,
                    ext: r.ext,
                    flags: u32::from(r.flags & codec_v2::FLAG_CLOUD_V2),
                    attrs: r.attrs,
                    mtime_ms: r.mtime_ms,
                    size: r.size,
                }
            }
        }
    }

    pub fn build_record(&self, i: usize) -> BuildRecord {
        match self {
            BaseImage::V1(img) => record_to_build(&img.record(i)),
            BaseImage::V2(img) => img.to_build_record(i),
        }
    }

    pub fn key_owned(&self, i: usize) -> (Vec<u8>, Vec<u8>) {
        match self {
            BaseImage::V1(img) => {
                let (f, o) = img.key(i);
                (f.to_vec(), o.to_vec())
            }
            BaseImage::V2(img) => {
                let r = img.record(i);
                let f = codec_v2::join_dir_name(&img.dirs_fold[r.dir_id as usize], r.fold);
                let o = codec_v2::join_dir_name(&img.dirs[r.dir_id as usize], r.orig);
                (f, o)
            }
        }
    }

    pub fn find_key(&self, fold: &[u8], orig: &[u8]) -> Result<usize, usize> {
        match self {
            BaseImage::V1(img) => img.find_key(fold, orig),
            BaseImage::V2(img) => img.find_key(fold, orig),
        }
    }

    pub fn find_fold_lower_bound(&self, prefix: &[u8]) -> usize {
        match self {
            BaseImage::V1(img) => {
                let mut lo = 0usize;
                let mut hi = img.count();
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let (fold, _) = img.key(mid);
                    if fold.cmp(prefix) == Ordering::Less {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                lo
            }
            BaseImage::V2(img) => img.find_fold_lower_bound(prefix),
        }
    }

    #[inline]
    pub fn fold_starts_with(&self, i: usize, prefix: &[u8]) -> bool {
        match self {
            BaseImage::V1(img) => img.key(i).0.starts_with(prefix),
            BaseImage::V2(img) => img.fold_starts_with(i, prefix),
        }
    }
}

/// Detecta el formato leyendo el magic y abre la imagen base correspondiente.
fn open_base_image(path: &Path) -> Result<BaseImage, String> {
    let mut magic = [0u8; 8];
    {
        let mut f = std::fs::File::open(path)
            .map_err(|e| format!("No se pudo abrir «{}»: {}.", path.display(), e))?;
        let n = f
            .read(&mut magic)
            .map_err(|e| format!("No se pudo leer «{}»: {}.", path.display(), e))?;
        if n < 8 {
            return Err(format!("{} (archivo truncado)", ERR_CORRUPTO));
        }
    }
    if &magic == MAGIC_V2 {
        Ok(BaseImage::V2(IndexImageV2::open(path)?))
    } else if &magic == MAGIC_BASE {
        Ok(BaseImage::V1(IndexImage::open(path, false)?))
    } else {
        Err(format!("{} (magic desconocido)", ERR_CORRUPTO))
    }
}

/// Instantánea inmutable: base mmap (v1 o v2) + overlay delta opcional resuelto con bitset.
pub struct Snapshot {
    pub base: Arc<BaseImage>,
    pub delta: Option<Arc<IndexImage>>,
    pub generation: u64,
    pub base_id: [u8; 16],
    pub timestamp_ms: i64,
    pub warnings: u64,
    pub total_bytes: u64,
    hidden: Vec<u64>,
    pub hidden_count: u64,
    /// Índices de registros vivos del delta (altas o reemplazos).
    pub delta_live: Vec<usize>,
    pub live_count: u64,
}

impl Snapshot {
    pub fn from_images(base: Arc<BaseImage>, delta: Option<Arc<IndexImage>>) -> Snapshot {
        let base_count = base.count();
        let mut hidden = vec![0u64; base_count.div_ceil(64)];
        let mut hidden_count: u64 = 0;
        let mut delta_live = Vec::new();
        let mut generation = base.generation();
        let mut timestamp_ms = base.timestamp_ms();
        let mut warnings = base.warnings();
        let mut total_bytes = base.file_len();
        if let Some(d) = &delta {
            generation = d.header.generation;
            timestamp_ms = d.header.timestamp_ms;
            warnings = d.header.warnings;
            total_bytes += d.file_len();
            for i in 0..d.count() {
                let r = d.record(i);
                let (fold, orig) = r.key();
                let found = base.find_key(fold, orig);
                match found {
                    Ok(pos) => {
                        let word = pos / 64;
                        let bit = 1u64 << (pos % 64);
                        if hidden[word] & bit == 0 {
                            hidden[word] |= bit;
                            hidden_count += 1;
                        }
                        if !r.is_tombstone() {
                            delta_live.push(i);
                        }
                    }
                    Err(_) => {
                        if !r.is_tombstone() {
                            delta_live.push(i);
                        }
                    }
                }
            }
        }
        let live_count = base_count as u64 - hidden_count + delta_live.len() as u64;
        let base_id = base.base_id();
        Snapshot {
            base,
            delta,
            generation,
            base_id,
            timestamp_ms,
            warnings,
            total_bytes,
            hidden,
            hidden_count,
            delta_live,
            live_count,
        }
    }

    #[inline]
    pub fn is_hidden(&self, base_index: usize) -> bool {
        let w = base_index / 64;
        (self.hidden[w] >> (base_index % 64)) & 1 != 0
    }

    pub fn roots_wtf8(&self) -> &[Vec<u8>] {
        self.base.roots_wtf8()
    }

    pub fn roots_display(&self) -> Vec<String> {
        self.base
            .roots_wtf8()
            .iter()
            .map(|b| platform::display_string(&platform::wtf8_to_os(b).unwrap_or_default()))
            .collect()
    }

    /// Registro live por índice global compacto (0..live_count) como `BuildRecord`.
    pub fn live_record(&self, mut live_idx: usize) -> Option<BuildRecord> {
        let base_count = self.base.count();
        if live_idx < base_count {
            let mut skipped = 0usize;
            for i in 0..base_count {
                if !self.is_hidden(i) {
                    if skipped == live_idx {
                        return Some(self.base.build_record(i));
                    }
                    skipped += 1;
                }
            }
            live_idx -= skipped;
        } else {
            live_idx -= base_count - self.hidden_count as usize;
        }
        let d = self.delta.as_ref()?;
        let di = *self.delta_live.get(live_idx)?;
        Some(record_to_build(&d.record(di)))
    }

    /// Todos los registros vivos como `BuildRecord` (para compactación, migración o tests).
    pub fn live_build_records(&self) -> Vec<BuildRecord> {
        let mut out = Vec::with_capacity(self.live_count as usize);
        for i in 0..self.base.count() {
            if !self.is_hidden(i) {
                out.push(self.base.build_record(i));
            }
        }
        if let Some(d) = &self.delta {
            for &di in &self.delta_live {
                out.push(record_to_build(&d.record(di)));
            }
        }
        out
    }
}

fn record_to_build(r: &codec::RecordRef<'_>) -> BuildRecord {
    BuildRecord {
        orig: r.orig.to_vec(),
        fold: r.fold.to_vec(),
        ext: r.ext.to_string(),
        flags: r.flags & FLAG_CLOUD,
        attrs: r.attrs,
        mtime_ms: r.mtime_ms,
        size: r.size,
    }
}

/// Carga el snapshot publicado. `Ok(None)` si aún no hay índice.
pub fn load_snapshot(dir: &Path) -> Result<Option<Arc<Snapshot>>, String> {
    let base_path = dir.join(INDEX_FILE);
    if !base_path.exists() {
        return Ok(None);
    }
    let base = Arc::new(open_base_image(&base_path)?);
    let delta_path = dir.join(DELTA_FILE);
    let mut delta = None;
    if delta_path.exists() {
        match IndexImage::open(&delta_path, true) {
            Ok(d) => {
                if d.header.base_id == base.base_id() && d.header.generation > base.generation() {
                    delta = Some(Arc::new(d));
                }
            }
            Err(_) => {
                // Delta ilegible o de otra generación: se ignora y se sigue usando la base válida.
            }
        }
    }
    Ok(Some(Arc::new(Snapshot::from_images(base, delta))))
}

// ---------------------------------------------------------------------------
// Lock exclusivo de escritor
// ---------------------------------------------------------------------------

pub struct WriterLock {
    _handle: platform::RawHandle,
}

pub enum LockOutcome {
    Acquired(WriterLock),
    Busy,
}

pub fn acquire_lock(dir: &Path) -> Result<LockOutcome, String> {
    std::fs::create_dir_all(dir).map_err(|e| {
        format!(
            "No se pudo preparar la carpeta de datos «{}»: {}. Comprueba permisos y espacio libre.",
            dir.display(),
            e
        )
    })?;
    let lock_path = dir.join(LOCK_FILE);
    match platform::open_exclusive_lock(lock_path.as_os_str()) {
        Ok(h) => Ok(LockOutcome::Acquired(WriterLock { _handle: h })),
        Err(e)
            if e == platform::ERROR_SHARING_VIOLATION || e == platform::ERROR_LOCK_VIOLATION =>
        {
            Ok(LockOutcome::Busy)
        }
        Err(e) => Err(format!(
            "No se pudo crear el bloqueo de escritor en «{}» (código {}). Comprueba permisos de la carpeta de datos.",
            dir.display(),
            e
        )),
    }
}

// ---------------------------------------------------------------------------
// Publicación atómica
// ---------------------------------------------------------------------------

/// Ganchos de inyección de fallos para pruebas (AC-17). En producción: `Default`.
pub struct PublishHooks {
    pub fail_write_at: Option<u64>,
    pub fail_sync: bool,
    pub fail_rename_times: AtomicU32,
}

impl Default for PublishHooks {
    fn default() -> Self {
        PublishHooks {
            fail_write_at: None,
            fail_sync: false,
            fail_rename_times: AtomicU32::new(0),
        }
    }
}

const RETRY_DELAYS_MS: [u64; 5] = [25, 50, 100, 200, 400];

fn retryable(code: u32) -> bool {
    code == platform::ERROR_SHARING_VIOLATION
        || code == platform::ERROR_LOCK_VIOLATION
        || code == platform::ERROR_ACCESS_DENIED
}

/// Escribe `bytes` en `dir/name` de forma atómica: tmp único → sync_all → MoveFileExW
/// con reintentos y backoff. Si falla, la versión anterior queda intacta.
pub fn publish_file(
    dir: &Path,
    name: &str,
    bytes: &[u8],
    hooks: &PublishHooks,
) -> Result<(), String> {
    use std::io::Write;
    std::fs::create_dir_all(dir).map_err(|e| {
        format!(
            "No se pudo preparar la carpeta de datos «{}»: {}.",
            dir.display(),
            e
        )
    })?;
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let n = COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
    let tmp = dir.join(format!("{}.tmp.{}.{}", name, std::process::id(), n));
    let final_path = dir.join(name);
    let write_res: Result<(), String> = (|| {
        let mut f = std::fs::File::create(&tmp).map_err(|e| {
            format!("No se pudo crear el archivo temporal del índice: {}. ¿Disco lleno o permisos insuficientes?", e)
        })?;
        if let Some(limit) = hooks.fail_write_at {
            let part = (limit as usize).min(bytes.len());
            f.write_all(&bytes[..part])
                .map_err(|e| format!("Fallo al escribir el índice: {}.", e))?;
            return Err("Fallo de escritura inyectado (disco lleno simulado). Se conserva el índice anterior.".into());
        }
        f.write_all(bytes)
            .map_err(|e| format!("Fallo al escribir el índice: {}. ¿Disco lleno?", e))?;
        if hooks.fail_sync {
            return Err("Fallo al sincronizar el índice con el disco (inyectado). Se conserva el índice anterior.".into());
        }
        f.sync_all()
            .map_err(|e| format!("Fallo al sincronizar el índice con el disco: {}.", e))?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let mut last_code: u32;
    let mut attempt = 0usize;
    loop {
        let injected = hooks.fail_rename_times.fetch_update(
            AtomicOrdering::SeqCst,
            AtomicOrdering::SeqCst,
            |v| if v > 0 { Some(v - 1) } else { None },
        );
        let res = if injected.is_ok() {
            Err(platform::ERROR_SHARING_VIOLATION)
        } else {
            platform::move_file_replace(tmp.as_os_str(), final_path.as_os_str())
        };
        match res {
            Ok(()) => return Ok(()),
            Err(code) => {
                last_code = code;
                if !retryable(code) || attempt >= RETRY_DELAYS_MS.len() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(RETRY_DELAYS_MS[attempt]));
                attempt += 1;
            }
        }
    }
    let _ = std::fs::remove_file(&tmp);
    Err(format!(
        "No se pudo publicar «{}» (código {}): el archivo está en uso por otro programa. Se conserva la versión anterior del índice; reintenta en unos segundos.",
        name, last_code
    ))
}

/// Elimina temporales huérfanos de publicaciones interrumpidas. Llamar con el lock tomado.
pub fn cleanup_orphans(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with("names.idx.tmp.") || name.starts_with("names.delta.tmp.") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Estado efímero del escritor para que seguidores (GUI) muestren «Actualizando índice…».
pub fn write_state(dir: &Path, generation: u64, fase: &str) {
    let content = format!("generacion={}\nfase={}\n", generation, fase);
    let tmp = dir.join(format!("{}.tmp.{}", STATE_FILE, std::process::id()));
    if std::fs::write(&tmp, content).is_ok() {
        let _ = platform::move_file_replace(tmp.as_os_str(), dir.join(STATE_FILE).as_os_str());
    }
}

pub fn read_state(dir: &Path) -> Option<(u64, String)> {
    let text = std::fs::read_to_string(dir.join(STATE_FILE)).ok()?;
    let mut gen = None;
    let mut fase = None;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("generacion=") {
            gen = v.trim().parse::<u64>().ok();
        } else if let Some(v) = line.strip_prefix("fase=") {
            fase = Some(v.trim().to_string());
        }
    }
    Some((gen?, fase.unwrap_or_else(|| "al_dia".to_string())))
}

pub fn clear_state(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(STATE_FILE));
}

// ---------------------------------------------------------------------------
// Composición de cambios (delta neto)
// ---------------------------------------------------------------------------

/// Cambios netos sobre rutas: clave (plegada, original) → Some(upsert) | None(baja).
#[derive(Default, Clone, Debug)]
pub struct ChangeSet {
    pub changes: BTreeMap<(Vec<u8>, Vec<u8>), Option<BuildRecord>>,
}

impl ChangeSet {
    pub fn upsert(&mut self, rec: BuildRecord) {
        self.changes
            .insert((rec.fold.clone(), rec.orig.clone()), Some(rec));
    }
    pub fn remove(&mut self, orig: &[u8], fold: &[u8]) {
        self.changes.insert((fold.to_vec(), orig.to_vec()), None);
    }
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
    pub fn len(&self) -> usize {
        self.changes.len()
    }
}

fn same_content_meta(a: &BuildRecord, r: &RecordMeta<'_>) -> bool {
    a.flags & FLAG_CLOUD == r.flags & FLAG_CLOUD
        && a.attrs == r.attrs
        && a.mtime_ms == r.mtime_ms
        && a.size == r.size
        && a.ext == r.ext
}

/// Snapshot compartido en proceso. Los escritores lo vacían antes de reemplazar
/// archivos mapeados: en Windows no se puede renombrar sobre una vista mmap activa.
pub type SharedSnapshot = Arc<std::sync::Mutex<Option<Arc<Snapshot>>>>;

pub fn new_shared(snap: Option<Arc<Snapshot>>) -> SharedSnapshot {
    Arc::new(std::sync::Mutex::new(snap))
}

pub fn shared_get(shared: &SharedSnapshot) -> Option<Arc<Snapshot>> {
    shared.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

pub fn shared_set(shared: &SharedSnapshot, snap: Option<Arc<Snapshot>>) {
    *shared.lock().unwrap_or_else(|p| p.into_inner()) = snap;
}

/// Quita la referencia compartida y espera a que se liberen los mmap del proceso.
fn release_and_wait(shared: &SharedSnapshot, timeout_ms: u64) -> bool {
    let mut g = shared.lock().unwrap_or_else(|p| p.into_inner());
    let old = g.take();
    drop(g);
    let weak = old.as_ref().map(Arc::downgrade);
    drop(old);
    let Some(w) = weak else { return true };
    let start = std::time::Instant::now();
    while w.strong_count() > 0 {
        if start.elapsed().as_millis() as u64 > timeout_ms {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    true
}

fn restore_shared(dir: &Path, shared: &SharedSnapshot) {
    if let Ok(Some(s)) = load_snapshot(dir) {
        shared_set(shared, Some(s));
    }
}

/// Par (ruta plegada, ruta original) que identifica un registro.
type KeyPair = (Vec<u8>, Vec<u8>);
/// Entrada neta del delta: `None` es una baja (tombstone).
type DeltaEntry = (KeyPair, Option<BuildRecord>);

/// Migra automáticamente un índice base v1 en disco a formato compacto v2.
/// Devuelve `Ok(Some(nuevo_snapshot))` si se migró, o `Ok(None)` si ya era v2 o no existía.
pub fn migrate_v1_to_v2(
    dir: &Path,
    shared: &SharedSnapshot,
    hooks: &PublishHooks,
) -> Result<Option<Arc<Snapshot>>, String> {
    let Some(snap) = shared_get(shared) else {
        return Ok(None);
    };
    if snap.base.is_v2() {
        return Ok(None);
    }
    let recs = snap.live_build_records();
    let roots = snap.base.roots_wtf8().to_vec();
    let warnings = snap.warnings;
    let new_gen = snap.generation.saturating_add(1).max(1);
    let new_id = platform::new_guid_bytes();
    let bytes = codec_v2::build_image_v2_from_records(
        &new_id,
        new_gen,
        platform::now_unix_ms(),
        warnings,
        &roots,
        recs,
    )?;
    drop(snap);
    if !release_and_wait(shared, 2500) {
        restore_shared(dir, shared);
        return Err(
            "No se pudo migrar el índice a v2: hay búsquedas en curso usándolo. Se reintentará."
                .into(),
        );
    }
    if let Err(e) = publish_file(dir, INDEX_FILE, &bytes, hooks) {
        restore_shared(dir, shared);
        return Err(e);
    }
    let _ = std::fs::remove_file(dir.join(DELTA_FILE));
    let new_snap = match load_snapshot(dir) {
        Ok(Some(s)) => s,
        Ok(None) => return Err("El índice base desapareció tras la migración v1→v2.".into()),
        Err(e) => {
            restore_shared(dir, shared);
            return Err(e);
        }
    };
    shared_set(shared, Some(Arc::clone(&new_snap)));
    Ok(Some(new_snap))
}

/// Aplica un lote de cambios publicando un delta neto, o compactando en base v2 si crece.
/// Devuelve el snapshot vigente (el mismo si no había cambios netos).
pub fn apply_changes(
    dir: &Path,
    shared: &SharedSnapshot,
    changes: ChangeSet,
    warnings: u64,
    hooks: &PublishHooks,
) -> Result<Arc<Snapshot>, String> {
    let Some(snap) = shared_get(shared) else {
        return Err("No hay índice cargado para aplicar cambios.".into());
    };
    if changes.is_empty() {
        return Ok(snap);
    }
    // 1. Estado delta acumulado: delta actual + cambios.
    let mut map: BTreeMap<KeyPair, Option<BuildRecord>> = BTreeMap::new();
    let mut old_map: BTreeMap<KeyPair, Option<BuildRecord>> = BTreeMap::new();
    if let Some(d) = &snap.delta {
        for i in 0..d.count() {
            let r = d.record(i);
            let key = (r.fold.to_vec(), r.orig.to_vec());
            if r.is_tombstone() {
                old_map.insert(key.clone(), None);
                map.insert(key, None);
            } else {
                old_map.insert(key.clone(), Some(record_to_build(&r)));
                map.insert(key, Some(record_to_build(&r)));
            }
        }
    }
    for (k, v) in changes.changes {
        map.insert(k, v);
    }
    // 2. Diferencias netas respecto a la base: cancelar altas+bajas y no-ops.
    let mut net: Vec<DeltaEntry> = Vec::new();
    for (k, v) in map {
        match snap.base.find_key(&k.0, &k.1) {
            Ok(pos) => {
                let base_rec = snap.base.record_meta(pos);
                match v {
                    None => net.push((k, None)),
                    Some(rec) => {
                        if !same_content_meta(&rec, &base_rec) {
                            net.push((k, Some(rec)));
                        }
                    }
                }
            }
            Err(_) => {
                if let Some(rec) = v {
                    net.push((k, Some(rec)));
                }
            }
        }
    }
    let net_map: BTreeMap<KeyPair, Option<BuildRecord>> = net.iter().cloned().collect();
    if net_map == old_map {
        return Ok(snap);
    }
    let new_gen = snap.generation + 1;
    let now = platform::now_unix_ms();
    // 3. Preparar bytes (delta o base v2 compactada) mientras el snapshot sigue vivo.
    enum Plan {
        Delta(Vec<u8>),
        Base(Vec<u8>),
    }
    let build_base = |snap: &Arc<Snapshot>, net: Vec<DeltaEntry>| -> Result<Vec<u8>, String> {
        let mut bm: BTreeMap<KeyPair, Option<BuildRecord>> = BTreeMap::new();
        for rec in snap.live_build_records() {
            bm.insert((rec.fold.clone(), rec.orig.clone()), Some(rec));
        }
        for (k, v) in net {
            bm.insert(k, v);
        }
        let recs: Vec<BuildRecord> = bm.into_values().flatten().collect();
        let new_id = platform::new_guid_bytes();
        let roots = snap.base.roots_wtf8().to_vec();
        codec_v2::build_image_v2_from_records(&new_id, new_gen, now, warnings, &roots, recs)
    };
    let plan = if net.len() > DELTA_MAX_KEYS {
        Plan::Base(build_base(&snap, net)?)
    } else {
        let mut recs: Vec<BuildRecord> = Vec::with_capacity(net.len());
        for (k, v) in &net {
            match v {
                Some(rec) => recs.push(rec.clone()),
                None => recs.push(BuildRecord::tombstone_for(&k.1, &k.0)),
            }
        }
        let bytes = codec::build_image(
            MAGIC_DELTA,
            &snap.base_id,
            new_gen,
            now,
            warnings,
            &[],
            recs,
        )?;
        if bytes.len() as u64 > DELTA_MAX_BYTES {
            Plan::Base(build_base(&snap, net)?)
        } else {
            Plan::Delta(bytes)
        }
    };
    drop(snap);
    if !release_and_wait(shared, 2500) {
        restore_shared(dir, shared);
        return Err(
            "No se pudo publicar el índice: hay búsquedas en curso usándolo. Se reintentará."
                .into(),
        );
    }
    // 4. Publicación atómica. El rename es el commit.
    let res = match &plan {
        Plan::Delta(bytes) => publish_file(dir, DELTA_FILE, bytes, hooks),
        Plan::Base(bytes) => {
            let r = publish_file(dir, INDEX_FILE, bytes, hooks);
            if r.is_ok() {
                let _ = std::fs::remove_file(dir.join(DELTA_FILE));
            }
            r
        }
    };
    match res {
        Ok(()) => match load_snapshot(dir) {
            Ok(Some(s)) => {
                shared_set(shared, Some(Arc::clone(&s)));
                Ok(s)
            }
            Ok(None) => {
                restore_shared(dir, shared);
                Err("El índice base desapareció tras publicar los cambios.".into())
            }
            Err(e) => {
                restore_shared(dir, shared);
                Err(e)
            }
        },
        Err(e) => {
            restore_shared(dir, shared);
            Err(e)
        }
    }
}

/// Reconstruye la base completa en formato v2 (indexación inicial o `busca indexar`).
pub fn write_full_index(
    dir: &Path,
    records: Vec<BuildRecord>,
    roots: &[Vec<u8>],
    warnings: u64,
    shared: &SharedSnapshot,
    hooks: &PublishHooks,
) -> Result<Arc<Snapshot>, String> {
    let prev_gen = shared_get(shared).map(|s| s.generation).unwrap_or(0);
    let generation = prev_gen.saturating_add(1).max(1);
    let base_id = platform::new_guid_bytes();
    let bytes = codec_v2::build_image_v2_from_records(
        &base_id,
        generation,
        platform::now_unix_ms(),
        warnings,
        roots,
        records,
    )?;
    if !release_and_wait(shared, 2500) {
        restore_shared(dir, shared);
        return Err(
            "No se pudo reconstruir el índice: hay búsquedas en curso usándolo. Se reintentará."
                .into(),
        );
    }
    if let Err(e) = publish_file(dir, INDEX_FILE, &bytes, hooks) {
        restore_shared(dir, shared);
        return Err(e);
    }
    let _ = std::fs::remove_file(dir.join(DELTA_FILE));
    let snap = match load_snapshot(dir) {
        Ok(Some(s)) => s,
        Ok(None) => return Err("No se pudo recargar el índice recién publicado.".into()),
        Err(e) => return Err(e),
    };
    shared_set(shared, Some(Arc::clone(&snap)));
    Ok(snap)
}

/// Cuenta compactaciones/commits observando identidad de la base (utilidad de tests).
pub fn base_identity(dir: &Path) -> Option<(u32, u64)> {
    platform::file_identity(dir.join(INDEX_FILE).as_os_str())
}

pub fn delta_size(dir: &Path) -> u64 {
    std::fs::metadata(dir.join(DELTA_FILE))
        .map(|m| m.len())
        .unwrap_or(0)
}
