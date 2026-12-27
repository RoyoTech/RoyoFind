//! Formato binario v2 de `names.idx` — índice compacto.
//!
//! A diferencia de v1 (que duplica la ruta completa original + plegada en cada registro),
//! v2 guarda el nombre base una vez y una referencia al directorio padre (`dir_id`). Las rutas
//! de directorio se almacenan en una tabla separada, eliminando la duplicación masiva que
//! ocurre en carpetas con muchos archivos.
//!
//! Optimizaciones clave en v2:
//! - Tabla de directorios deduplicada (`dir_id: u32`).
//! - Registros compactos de 40 bytes (vs 48 bytes en v1).
//! - Deduplicación del nombre plegado con `FLAG_FOLD_SAME_V2`: si `orig == fold`, no se
//!   duplica en `fold_blob`.
//! - Los registros se ordenan por clave completa `(ruta_plegada, ruta_original)` para
//!   mantener búsqueda binaria O(log n) compatible con deltas y watcher.
//! - Las raíces indexadas se almacenan junto a la tabla de directorios.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::Path;

use memmap2::Mmap;
use rayon::prelude::*;

use super::codec::{name_start, BuildRecord, FLAG_CLOUD, FLAG_TOMBSTONE};
use crate::platform;

pub const MAGIC_V2: &[u8; 8] = b"ROYOIDX2";
pub const VERSION_V2: u32 = 2;
pub const HEADER_LEN_V2: usize = 160;
pub const RECORD_LEN_V2: usize = 40;

pub const FLAG_CLOUD_V2: u16 = 1;
pub const FLAG_TOMBSTONE_V2: u16 = 2;
pub const FLAG_FOLD_SAME_V2: u16 = 4;
const FLAG_KNOWN_V2: u16 = FLAG_CLOUD_V2 | FLAG_TOMBSTONE_V2 | FLAG_FOLD_SAME_V2;

pub const ERR_CORRUPTO_V2: &str = "El índice está corrupto. Ejecuta «busca indexar» o pulsa «Reconstruir índice» para regenerarlo.";

// ---------------------------------------------------------------------------
// Cabecera
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct HeaderV2 {
    pub magic: [u8; 8],
    pub version: u32,
    pub header_len: u32,
    pub generation: u64,
    pub timestamp_ms: i64,
    pub count: u64,
    pub base_id: [u8; 16],
    pub warnings: u64,
    pub dirs_off: u64,
    pub dirs_len: u64,
    pub orig_off: u64,
    pub orig_len: u64,
    pub fold_off: u64,
    pub fold_len: u64,
    pub ext_off: u64,
    pub ext_len: u64,
    pub rec_off: u64,
    pub rec_len: u64,
    pub crc_body: u32,
    pub crc_header: u32,
}

#[inline]
fn le_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
#[inline]
fn le_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
#[inline]
fn le_u64(b: &[u8], off: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[off..off + 8]);
    u64::from_le_bytes(a)
}
#[inline]
fn le_i64(b: &[u8], off: usize) -> i64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[off..off + 8]);
    i64::from_le_bytes(a)
}

pub fn read_header_v2(b: &[u8]) -> Result<HeaderV2, String> {
    if b.len() < HEADER_LEN_V2 {
        return Err(format!("{} (archivo truncado)", ERR_CORRUPTO_V2));
    }
    let mut magic = [0u8; 8];
    magic.copy_from_slice(&b[0..8]);
    let mut base_id = [0u8; 16];
    base_id.copy_from_slice(&b[40..56]);
    Ok(HeaderV2 {
        magic,
        version: le_u32(b, 8),
        header_len: le_u32(b, 12),
        generation: le_u64(b, 16),
        timestamp_ms: le_i64(b, 24),
        count: le_u64(b, 32),
        base_id,
        warnings: le_u64(b, 56),
        dirs_off: le_u64(b, 64),
        dirs_len: le_u64(b, 72),
        orig_off: le_u64(b, 80),
        orig_len: le_u64(b, 88),
        fold_off: le_u64(b, 96),
        fold_len: le_u64(b, 104),
        ext_off: le_u64(b, 112),
        ext_len: le_u64(b, 120),
        rec_off: le_u64(b, 128),
        rec_len: le_u64(b, 136),
        crc_body: le_u32(b, 144),
        crc_header: le_u32(b, 148),
    })
}

pub fn validate_header_v2(h: &HeaderV2, b: &[u8]) -> Result<(), String> {
    if &h.magic != MAGIC_V2 {
        return Err(format!("{} (magic desconocido)", ERR_CORRUPTO_V2));
    }
    if h.version != VERSION_V2 {
        return Err(format!(
            "El índice usa una versión desconocida ({}); esta versión de RoyoFind solo lee la versión {}. Ejecuta «busca indexar» o pulsa «Reconstruir índice».",
            h.version, VERSION_V2
        ));
    }
    if h.header_len != HEADER_LEN_V2 as u32 {
        return Err(format!(
            "{} (longitud de cabecera inválida)",
            ERR_CORRUPTO_V2
        ));
    }
    if b[152..160].iter().any(|&x| x != 0) {
        return Err(format!("{} (reservados no nulos)", ERR_CORRUPTO_V2));
    }
    if h.base_id.iter().all(|&x| x == 0) {
        return Err(format!("{} (identificador de base vacío)", ERR_CORRUPTO_V2));
    }
    // CRC de cabecera con su propio campo a cero.
    let mut hdr = [0u8; HEADER_LEN_V2];
    hdr.copy_from_slice(&b[..HEADER_LEN_V2]);
    hdr[148..152].fill(0);
    if crc32fast::hash(&hdr) != h.crc_header {
        return Err(format!(
            "{} (checksum de cabecera no coincide)",
            ERR_CORRUPTO_V2
        ));
    }
    if crc32fast::hash(&b[HEADER_LEN_V2..]) != h.crc_body {
        return Err(format!(
            "{} (checksum del cuerpo no coincide)",
            ERR_CORRUPTO_V2
        ));
    }
    // Validar layout contiguo de secciones.
    let len = b.len() as u64;
    if h.dirs_off != HEADER_LEN_V2 as u64 {
        return Err(format!("{} (layout de secciones)", ERR_CORRUPTO_V2));
    }
    let mut expect = h.dirs_off;
    for (off, sl) in [
        (h.dirs_off, h.dirs_len),
        (h.orig_off, h.orig_len),
        (h.fold_off, h.fold_len),
        (h.ext_off, h.ext_len),
        (h.rec_off, h.rec_len),
    ] {
        if off != expect {
            return Err(format!("{} (secciones no contiguas)", ERR_CORRUPTO_V2));
        }
        expect = off
            .checked_add(sl)
            .ok_or_else(|| format!("{} (desbordamiento)", ERR_CORRUPTO_V2))?;
    }
    if expect != len {
        return Err(format!("{} (longitud total inesperada)", ERR_CORRUPTO_V2));
    }
    let rec_len = h
        .count
        .checked_mul(RECORD_LEN_V2 as u64)
        .ok_or_else(|| format!("{} (conteo desbordado)", ERR_CORRUPTO_V2))?;
    if rec_len != h.rec_len {
        return Err(format!(
            "{} (tabla de registros incoherente)",
            ERR_CORRUPTO_V2
        ));
    }
    if h.count > u32::MAX as u64 {
        return Err(format!("{} (demasiados registros)", ERR_CORRUPTO_V2));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Utilidades de comparación / unión sin asignaciones
// ---------------------------------------------------------------------------

/// Separa una ruta completa en `(directorio, nombre_base)`.
/// Para raíces de unidad (`C:\foo.txt`), conserva la barra final en el directorio (`C:\`).
pub fn split_dir_name(path: &[u8]) -> (&[u8], &[u8]) {
    let ns = name_start(path);
    if ns == 0 {
        return (&[], path);
    }
    let dir = if ns <= 3 && path.len() >= 2 && path[1] == b':' {
        &path[..ns]
    } else {
        &path[..ns - 1]
    };
    (dir, &path[ns..])
}

/// Une `(dir, name)` en un `Vec<u8>` con `\` si el directorio no termina en `\`.
pub fn join_dir_name(dir: &[u8], name: &[u8]) -> Vec<u8> {
    let sep = !dir.is_empty() && !dir.ends_with(b"\\");
    let mut out = Vec::with_capacity(dir.len() + usize::from(sep) + name.len());
    out.extend_from_slice(dir);
    if sep {
        out.push(b'\\');
    }
    out.extend_from_slice(name);
    out
}

/// Compara lexicográficamente `(dir + sep + name)` contra `target` sin asignar memoria.
#[inline]
pub fn cmp_joined(dir: &[u8], name: &[u8], target: &[u8]) -> Ordering {
    let sep = !dir.is_empty() && !dir.ends_with(b"\\");
    let dlen = dir.len();
    let n_dir = dlen.min(target.len());
    match dir[..n_dir].cmp(&target[..n_dir]) {
        Ordering::Equal => {}
        o => return o,
    }
    let mut pos = n_dir;
    if pos < dlen {
        return Ordering::Greater;
    }
    if sep {
        match target.get(pos) {
            Some(&b) => match b'\\'.cmp(&b) {
                Ordering::Equal => pos += 1,
                o => return o,
            },
            None => return Ordering::Greater,
        }
    }
    name.cmp(&target[pos..])
}

/// Compara lexicográficamente dos pares `(d1 + sep + n1)` vs `(d2 + sep + n2)` sin asignar memoria.
#[inline]
pub fn cmp_joined_pair(d1: &[u8], n1: &[u8], d2: &[u8], n2: &[u8]) -> Ordering {
    #[inline]
    fn byte_at(dir: &[u8], sep: bool, name: &[u8], idx: usize) -> Option<u8> {
        if idx < dir.len() {
            return Some(dir[idx]);
        }
        let mut rem = idx - dir.len();
        if sep {
            if rem == 0 {
                return Some(b'\\');
            }
            rem -= 1;
        }
        name.get(rem).copied()
    }
    let sep1 = !d1.is_empty() && !d1.ends_with(b"\\");
    let sep2 = !d2.is_empty() && !d2.ends_with(b"\\");
    let len1 = d1.len() + usize::from(sep1) + n1.len();
    let len2 = d2.len() + usize::from(sep2) + n2.len();
    // Prefijo común rápido cuando los directorios coinciden exactamente.
    if d1 == d2 {
        return n1.cmp(n2);
    }
    let min_len = len1.min(len2);
    for i in 0..min_len {
        let a = byte_at(d1, sep1, n1, i);
        let b = byte_at(d2, sep2, n2, i);
        match a.cmp(&b) {
            Ordering::Equal => {}
            o => return o,
        }
    }
    len1.cmp(&len2)
}

/// Comprueba si `(dir + sep + name)` empieza por `prefix` sin asignar memoria.
#[inline]
pub fn joined_starts_with(dir: &[u8], name: &[u8], prefix: &[u8]) -> bool {
    let sep = !dir.is_empty() && !dir.ends_with(b"\\");
    let total = dir.len() + usize::from(sep) + name.len();
    if prefix.len() > total {
        return false;
    }
    let n_dir = dir.len().min(prefix.len());
    if dir[..n_dir] != prefix[..n_dir] {
        return false;
    }
    let mut pos = n_dir;
    if pos == prefix.len() {
        return true;
    }
    if sep {
        if prefix[pos] != b'\\' {
            return false;
        }
        pos += 1;
        if pos == prefix.len() {
            return true;
        }
    }
    name.starts_with(&prefix[pos..])
}

// ---------------------------------------------------------------------------
// Registro v2 (40 bytes)
// ---------------------------------------------------------------------------

/// Registro preparado por el constructor (aún sin offsets).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildRecordV2 {
    pub dir_id: u32,
    pub orig: Vec<u8>, // nombre base original (WTF-8)
    pub fold: Vec<u8>, // nombre base plegado (UTF-8)
    pub ext: String,   // extensión en minúsculas sin punto
    pub flags: u16,
    pub attrs: u32,
    pub mtime_ms: i64,
    pub size: u64,
}

/// Vista validada de un registro v2.
#[derive(Clone, Copy, Debug)]
pub struct RecordRefV2<'a> {
    pub index: usize,
    pub dir_id: u32,
    pub orig: &'a [u8],
    pub fold: &'a [u8],
    pub ext: &'a str,
    pub flags: u16,
    pub attrs: u32,
    pub mtime_ms: i64,
    pub size: u64,
}

impl<'a> RecordRefV2<'a> {
    pub fn is_cloud(&self) -> bool {
        self.flags & FLAG_CLOUD_V2 != 0
    }
}

/// Documento validado en memoria (mmap solo lectura).
pub struct IndexImageV2 {
    mmap: Mmap,
    pub header: HeaderV2,
    pub roots: Vec<Vec<u8>>,
    pub dirs: Vec<Vec<u8>>,
    pub dirs_fold: Vec<Vec<u8>>,
    ext_offsets: Vec<(u32, u32)>,
}

/// Primera y última clave (índice de registro) de un bloque validado.
struct BloqueV2 {
    first: Option<usize>,
    last: Option<usize>,
}

impl IndexImageV2 {
    /// Abre y valida un archivo v2. Reintenta si el archivo cambió durante la apertura.
    pub fn open(path: &Path) -> Result<IndexImageV2, String> {
        for _ in 0..4 {
            let file = std::fs::File::open(path)
                .map_err(|e| format!("No se pudo abrir «{}»: {}.", path.display(), e))?;
            let id_before = {
                use std::os::windows::io::AsRawHandle;
                platform::file_identity_handle(file.as_raw_handle() as _)
            };
            let mm = unsafe {
                Mmap::map(&file)
                    .map_err(|e| format!("No se pudo mapear «{}»: {}.", path.display(), e))?
            };
            drop(file);
            let img = IndexImageV2::from_mmap(mm)?;
            let id_after = platform::file_identity(path.as_os_str());
            if let (Some(a), Some(b)) = (id_before, id_after) {
                if a != b {
                    continue;
                }
            }
            return Ok(img);
        }
        Err(
            "El índice se está reemplazando en este momento. Inténtalo de nuevo en unos segundos."
                .into(),
        )
    }

    pub fn from_mmap(mmap: Mmap) -> Result<IndexImageV2, String> {
        let bytes: &[u8] = &mmap;
        let h = read_header_v2(bytes)?;
        validate_header_v2(&h, bytes)?;
        let dirs_sec = &bytes[h.dirs_off as usize..(h.dirs_off + h.dirs_len) as usize];
        let orig_blob = &bytes[h.orig_off as usize..(h.orig_off + h.orig_len) as usize];
        let fold_blob = &bytes[h.fold_off as usize..(h.fold_off + h.fold_len) as usize];
        let ext_sec = &bytes[h.ext_off as usize..(h.ext_off + h.ext_len) as usize];
        let rec_sec = &bytes[h.rec_off as usize..(h.rec_off + h.rec_len) as usize];

        let RootsAndDirs { roots, dirs } = parse_roots_and_dirs_v2(dirs_sec)?;
        let dirs_fold: Vec<Vec<u8>> = dirs
            .iter()
            .map(|d| {
                platform::wtf8_to_os(d)
                    .map(|os| platform::fold_os(&os).into_bytes())
                    .unwrap_or_else(|_| {
                        platform::fold_str(&String::from_utf8_lossy(d)).into_bytes()
                    })
            })
            .collect();

        platform::validate_wtf8(orig_blob)
            .map_err(|e| format!("{} (nombres originales: {})", ERR_CORRUPTO_V2, e))?;
        std::str::from_utf8(fold_blob)
            .map_err(|_| format!("{} (nombres plegados no UTF-8)", ERR_CORRUPTO_V2))?;
        if memchr::memchr(0, fold_blob).is_some() {
            return Err(format!("{} (NUL en nombres plegados)", ERR_CORRUPTO_V2));
        }

        let ext_offsets = parse_ext_v2(ext_sec)?;

        // Validación completa de registros y orden en paralelo.
        let count = h.count as usize;
        let nthreads = rayon::current_num_threads().max(1);
        let chunk_recs = count.div_ceil(nthreads).max(1);
        let ext_count = ext_offsets.len();
        let dir_count = dirs.len();

        let raw_key = |idx: usize| -> (usize, &[u8], &[u8]) {
            let r = &rec_sec[idx * RECORD_LEN_V2..(idx + 1) * RECORD_LEN_V2];
            let dir_id = le_u32(r, 0) as usize;
            let o_off = le_u32(r, 4) as usize;
            let f_off = le_u32(r, 8) as usize;
            let o_len = le_u16(r, 12) as usize;
            let f_len = le_u16(r, 14) as usize;
            let flags = le_u16(r, 18);
            let orig = &orig_blob[o_off..o_off + o_len];
            let fold = if flags & FLAG_FOLD_SAME_V2 != 0 {
                orig
            } else {
                &fold_blob[f_off..f_off + f_len]
            };
            (dir_id, fold, orig)
        };

        let cmp_idx = |a: usize, b: usize| -> Ordering {
            let (da, fa, oa) = raw_key(a);
            let (db, fb, ob) = raw_key(b);
            cmp_joined_pair(&dirs_fold[da], fa, &dirs_fold[db], fb)
                .then_with(|| cmp_joined_pair(&dirs[da], oa, &dirs[db], ob))
        };

        let bloques: Vec<Result<BloqueV2, String>> = (0..count)
            .into_par_iter()
            .step_by(chunk_recs)
            .map(|start| {
                let end = (start + chunk_recs).min(count);
                let mut first = None;
                let mut prev = None;
                for idx in start..end {
                    let r = &rec_sec[idx * RECORD_LEN_V2..(idx + 1) * RECORD_LEN_V2];
                    validate_record_v2(r, orig_blob, fold_blob, ext_count, dir_count)?;
                    if let Some(p) = prev {
                        if cmp_idx(p, idx) != Ordering::Less {
                            return Err(format!(
                                "{} (registros desordenados o duplicados)",
                                ERR_CORRUPTO_V2
                            ));
                        }
                    } else {
                        first = Some(idx);
                    }
                    prev = Some(idx);
                }
                Ok(BloqueV2 { first, last: prev })
            })
            .collect();

        let mut prev_last: Option<usize> = None;
        for b in bloques {
            let b = b?;
            if let (Some(pl), Some(fk)) = (prev_last, b.first) {
                if cmp_idx(pl, fk) != Ordering::Less {
                    return Err(format!(
                        "{} (registros desordenados o duplicados)",
                        ERR_CORRUPTO_V2
                    ));
                }
            }
            prev_last = b.last;
        }

        Ok(IndexImageV2 {
            mmap,
            header: h,
            roots,
            dirs,
            dirs_fold,
            ext_offsets,
        })
    }

    #[inline]
    pub fn file_len(&self) -> u64 {
        self.mmap.len() as u64
    }

    #[inline]
    pub fn count(&self) -> usize {
        self.header.count as usize
    }

    #[inline]
    pub fn roots_wtf8(&self) -> &[Vec<u8>] {
        &self.roots
    }

    #[inline]
    fn orig_blob(&self) -> &[u8] {
        let h = &self.header;
        &self.mmap[h.orig_off as usize..(h.orig_off + h.orig_len) as usize]
    }
    #[inline]
    fn fold_blob(&self) -> &[u8] {
        let h = &self.header;
        &self.mmap[h.fold_off as usize..(h.fold_off + h.fold_len) as usize]
    }
    #[inline]
    fn ext_section(&self) -> &[u8] {
        let h = &self.header;
        &self.mmap[h.ext_off as usize..(h.ext_off + h.ext_len) as usize]
    }

    #[inline]
    pub fn ext_by_id(&self, id: u16) -> &str {
        let sec = self.ext_section();
        let (off, len) = self.ext_offsets[id as usize];
        std::str::from_utf8(&sec[off as usize..(off + len) as usize]).unwrap_or("")
    }

    /// Registro por índice (0..count).
    #[inline]
    pub fn record(&self, i: usize) -> RecordRefV2<'_> {
        let h = &self.header;
        let base = h.rec_off as usize + i * RECORD_LEN_V2;
        let r = &self.mmap[base..base + RECORD_LEN_V2];
        let dir_id = le_u32(r, 0);
        let o_off = le_u32(r, 4) as usize;
        let f_off = le_u32(r, 8) as usize;
        let o_len = le_u16(r, 12) as usize;
        let f_len = le_u16(r, 14) as usize;
        let ext_id = le_u16(r, 16);
        let flags = le_u16(r, 18);
        let attrs = le_u32(r, 20);
        let mtime_ms = le_i64(r, 24);
        let size = le_u64(r, 32);
        let orig = &self.orig_blob()[o_off..o_off + o_len];
        let fold = if flags & FLAG_FOLD_SAME_V2 != 0 {
            orig
        } else {
            &self.fold_blob()[f_off..f_off + f_len]
        };
        RecordRefV2 {
            index: i,
            dir_id,
            orig,
            fold,
            ext: self.ext_by_id(ext_id),
            flags,
            attrs,
            mtime_ms,
            size,
        }
    }

    /// Compara la clave completa `(fold, orig)` del registro `i` contra una clave dada.
    #[inline]
    pub fn cmp_key(&self, i: usize, target_fold: &[u8], target_orig: &[u8]) -> Ordering {
        let r = self.record(i);
        let d_fold = &self.dirs_fold[r.dir_id as usize];
        cmp_joined(d_fold, r.fold, target_fold).then_with(|| {
            let d_orig = &self.dirs[r.dir_id as usize];
            cmp_joined(d_orig, r.orig, target_orig)
        })
    }

    /// Búsqueda binaria por clave completa `(plegada, original)`.
    pub fn find_key(&self, fold: &[u8], orig: &[u8]) -> Result<usize, usize> {
        let mut lo = 0usize;
        let mut hi = self.count();
        while lo < hi {
            let mid = (lo + hi) / 2;
            match self.cmp_key(mid, fold, orig) {
                Ordering::Less => lo = mid + 1,
                Ordering::Greater => hi = mid,
                Ordering::Equal => return Ok(mid),
            }
        }
        Err(lo)
    }

    /// Primer índice cuya ruta plegada es `>= prefix`.
    pub fn find_fold_lower_bound(&self, prefix: &[u8]) -> usize {
        let mut lo = 0usize;
        let mut hi = self.count();
        while lo < hi {
            let mid = (lo + hi) / 2;
            let r = self.record(mid);
            let d_fold = &self.dirs_fold[r.dir_id as usize];
            if cmp_joined(d_fold, r.fold, prefix) == Ordering::Less {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    /// Comprueba si la ruta plegada del registro `i` empieza por `prefix`.
    #[inline]
    pub fn fold_starts_with(&self, i: usize, prefix: &[u8]) -> bool {
        let r = self.record(i);
        let d_fold = &self.dirs_fold[r.dir_id as usize];
        joined_starts_with(d_fold, r.fold, prefix)
    }

    /// Ruta completa original del registro `i`: directorio + nombre base.
    pub fn full_path(&self, i: usize) -> Option<Vec<u8>> {
        if i >= self.count() {
            return None;
        }
        let rec = self.record(i);
        let dir_path = self.dirs.get(rec.dir_id as usize)?;
        Some(join_dir_name(dir_path, rec.orig))
    }

    /// Ruta completa plegada del registro `i`.
    pub fn full_fold(&self, i: usize) -> Option<Vec<u8>> {
        if i >= self.count() {
            return None;
        }
        let rec = self.record(i);
        let dir_fold = self.dirs_fold.get(rec.dir_id as usize)?;
        Some(join_dir_name(dir_fold, rec.fold))
    }

    /// Convierte el registro `i` a `BuildRecord` completo (para compactación o deltas).
    pub fn to_build_record(&self, i: usize) -> BuildRecord {
        let rec = self.record(i);
        let dir_orig = &self.dirs[rec.dir_id as usize];
        let dir_fold = &self.dirs_fold[rec.dir_id as usize];
        BuildRecord {
            orig: join_dir_name(dir_orig, rec.orig),
            fold: join_dir_name(dir_fold, rec.fold),
            ext: rec.ext.to_string(),
            flags: u32::from(rec.flags & FLAG_CLOUD_V2),
            attrs: rec.attrs,
            mtime_ms: rec.mtime_ms,
            size: rec.size,
        }
    }
}

fn validate_record_v2(
    r: &[u8],
    orig_blob: &[u8],
    fold_blob: &[u8],
    ext_count: usize,
    dir_count: usize,
) -> Result<(), String> {
    let dir_id = le_u32(r, 0) as usize;
    let o_off = le_u32(r, 4) as usize;
    let f_off = le_u32(r, 8) as usize;
    let o_len = le_u16(r, 12) as usize;
    let f_len = le_u16(r, 14) as usize;
    let ext_id = le_u16(r, 16) as usize;
    let flags = le_u16(r, 18);

    if dir_id >= dir_count {
        return Err(format!("{} (directorio fuera de rango)", ERR_CORRUPTO_V2));
    }
    if flags & !FLAG_KNOWN_V2 != 0 {
        return Err(format!("{} (flags desconocidos)", ERR_CORRUPTO_V2));
    }
    if flags & FLAG_TOMBSTONE_V2 != 0 {
        return Err(format!("{} (tombstone en base v2)", ERR_CORRUPTO_V2));
    }
    let o_end = o_off
        .checked_add(o_len)
        .ok_or_else(|| format!("{} (offset desbordado)", ERR_CORRUPTO_V2))?;
    if o_end > orig_blob.len() || o_len == 0 {
        return Err(format!(
            "{} (offset/longitud de nombre fuera de límites)",
            ERR_CORRUPTO_V2
        ));
    }
    let orig = &orig_blob[o_off..o_end];
    if orig.contains(&b'\\') || orig.contains(&b'/') {
        return Err(format!(
            "{} (nombre original con separador)",
            ERR_CORRUPTO_V2
        ));
    }
    if flags & FLAG_FOLD_SAME_V2 != 0 {
        if f_off != 0 || f_len != 0 {
            return Err(format!(
                "{} (flag fold_same con offset no nulo)",
                ERR_CORRUPTO_V2
            ));
        }
        if std::str::from_utf8(orig).is_err() {
            return Err(format!(
                "{} (nombre plegado compartido no UTF-8)",
                ERR_CORRUPTO_V2
            ));
        }
    } else {
        let f_end = f_off
            .checked_add(f_len)
            .ok_or_else(|| format!("{} (offset desbordado)", ERR_CORRUPTO_V2))?;
        if f_end > fold_blob.len() || f_len == 0 {
            return Err(format!(
                "{} (offset/longitud plegado fuera de límites)",
                ERR_CORRUPTO_V2
            ));
        }
        let fold = &fold_blob[f_off..f_end];
        if std::str::from_utf8(fold).is_err() {
            return Err(format!("{} (nombre plegado no UTF-8)", ERR_CORRUPTO_V2));
        }
        if fold.contains(&b'\\') || fold.contains(&b'/') {
            return Err(format!(
                "{} (nombre plegado con separador)",
                ERR_CORRUPTO_V2
            ));
        }
    }
    if ext_id >= ext_count {
        return Err(format!("{} (extensión fuera de rango)", ERR_CORRUPTO_V2));
    }
    Ok(())
}

fn parse_string_list(raw: &[u8], off: &mut usize, label: &str) -> Result<Vec<Vec<u8>>, String> {
    if *off + 4 > raw.len() {
        return Err(format!("{} (tabla de {} truncada)", ERR_CORRUPTO_V2, label));
    }
    let count = le_u32(raw, *off) as usize;
    *off += 4;
    let mut out = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        if *off + 4 > raw.len() {
            return Err(format!("{} (tabla de {} truncada)", ERR_CORRUPTO_V2, label));
        }
        let l = le_u32(raw, *off) as usize;
        *off += 4;
        if *off + l > raw.len() || l == 0 {
            return Err(format!("{} ({} fuera de límites)", ERR_CORRUPTO_V2, label));
        }
        let s = &raw[*off..*off + l];
        platform::validate_wtf8(s)
            .map_err(|e| format!("{} ({}: {})", ERR_CORRUPTO_V2, label, e))?;
        out.push(s.to_vec());
        *off += l;
    }
    Ok(out)
}

struct RootsAndDirs {
    roots: Vec<Vec<u8>>,
    dirs: Vec<Vec<u8>>,
}

fn parse_roots_and_dirs_v2(raw: &[u8]) -> Result<RootsAndDirs, String> {
    let mut off = 0usize;
    let roots = parse_string_list(raw, &mut off, "raíces")?;
    for s in &roots {
        if s.len() < 3 || s[1] != b':' || !(s[0] as char).is_ascii_alphabetic() {
            return Err(format!("{} (raíz no absoluta)", ERR_CORRUPTO_V2));
        }
        if s[s.len() - 1] == b'\\' {
            return Err(format!("{} (raíz con separador final)", ERR_CORRUPTO_V2));
        }
    }
    let dirs = parse_string_list(raw, &mut off, "directorios")?;
    if off != raw.len() {
        return Err(format!(
            "{} (tabla de directorios con bytes sobrantes)",
            ERR_CORRUPTO_V2
        ));
    }
    Ok(RootsAndDirs { roots, dirs })
}

fn parse_ext_v2(raw: &[u8]) -> Result<Vec<(u32, u32)>, String> {
    if raw.len() < 4 {
        return Err(format!(
            "{} (tabla de extensiones truncada)",
            ERR_CORRUPTO_V2
        ));
    }
    let count = le_u32(raw, 0) as usize;
    let mut off = 4usize;
    let mut out: Vec<(u32, u32)> = Vec::with_capacity(count.min(256));
    for i in 0..count {
        if off + 4 > raw.len() {
            return Err(format!(
                "{} (tabla de extensiones truncada)",
                ERR_CORRUPTO_V2
            ));
        }
        let l = le_u32(raw, off) as usize;
        off += 4;
        if off + l > raw.len() {
            return Err(format!("{} (extensión fuera de límites)", ERR_CORRUPTO_V2));
        }
        let s = std::str::from_utf8(&raw[off..off + l])
            .map_err(|_| format!("{} (extensión no UTF-8)", ERR_CORRUPTO_V2))?;
        if i == 0 && !s.is_empty() {
            return Err(format!("{} (extension id 0 no vacía)", ERR_CORRUPTO_V2));
        }
        if s.contains('.') || s.contains('\\') || s.contains('/') || s != s.to_lowercase() {
            return Err(format!("{} (extensión mal formada)", ERR_CORRUPTO_V2));
        }
        out.push((off as u32, l as u32));
        off += l;
    }
    if off != raw.len() {
        return Err(format!(
            "{} (tabla de extensiones con bytes sobrantes)",
            ERR_CORRUPTO_V2
        ));
    }
    Ok(out)
}

/// Construye un índice v2 directamente a partir de registros completos `BuildRecord` (v1),
/// ordenando por clave completa `(ruta_plegada, ruta_original)` y deduplicando directorios.
pub fn build_image_v2_from_records(
    base_id: &[u8; 16],
    generation: u64,
    timestamp_ms: i64,
    warnings: u64,
    roots: &[Vec<u8>],
    mut records: Vec<BuildRecord>,
) -> Result<Vec<u8>, String> {
    records.sort_by(|a, b| a.key().cmp(&b.key()));
    for w in records.windows(2) {
        if w[0].key() == w[1].key() {
            return Err("registro duplicado al construir el índice v2".into());
        }
    }

    let mut dirs: Vec<Vec<u8>> = Vec::new();
    let mut dir_map: HashMap<Vec<u8>, u32> = HashMap::new();
    let mut v2_recs: Vec<BuildRecordV2> = Vec::with_capacity(records.len());

    for r in records {
        if r.flags & FLAG_TOMBSTONE != 0 {
            return Err("tombstone no permitido en base v2".into());
        }
        let (dir_orig, name_orig) = split_dir_name(&r.orig);
        let (_dir_fold, name_fold) = split_dir_name(&r.fold);
        if name_orig.is_empty() || name_fold.is_empty() || dir_orig.is_empty() {
            return Err("ruta inválida al construir índice v2".into());
        }
        let dir_id = match dir_map.get(dir_orig) {
            Some(&id) => id,
            None => {
                let id = u32::try_from(dirs.len())
                    .map_err(|_| "demasiados directorios para índice v2")?;
                let dv = dir_orig.to_vec();
                dir_map.insert(dv.clone(), id);
                dirs.push(dv);
                id
            }
        };
        v2_recs.push(BuildRecordV2 {
            dir_id,
            orig: name_orig.to_vec(),
            fold: name_fold.to_vec(),
            ext: r.ext,
            flags: if r.flags & FLAG_CLOUD != 0 {
                FLAG_CLOUD_V2
            } else {
                0
            },
            attrs: r.attrs,
            mtime_ms: r.mtime_ms,
            size: r.size,
        });
    }

    build_image_v2(
        base_id,
        generation,
        timestamp_ms,
        warnings,
        roots,
        &dirs,
        v2_recs,
    )
}

/// Construye el documento binario v2 completo.
pub fn build_image_v2(
    base_id: &[u8; 16],
    generation: u64,
    timestamp_ms: i64,
    warnings: u64,
    roots: &[Vec<u8>],
    dirs: &[Vec<u8>],
    records: Vec<BuildRecordV2>,
) -> Result<Vec<u8>, String> {
    if *base_id == [0u8; 16] {
        return Err("identificador de base vacío".into());
    }

    // Extensiones deduplicadas; id 0 = "".
    let mut ext_list: Vec<String> = vec![String::new()];
    let mut ext_map: HashMap<String, u16> = HashMap::new();
    ext_map.insert(String::new(), 0);

    // Tabla combinada de raíces + directorios.
    let mut dirs_sec: Vec<u8> = Vec::new();
    dirs_sec.extend_from_slice(&(roots.len() as u32).to_le_bytes());
    for r in roots {
        dirs_sec.extend_from_slice(&(r.len() as u32).to_le_bytes());
        dirs_sec.extend_from_slice(r);
    }
    dirs_sec.extend_from_slice(&(dirs.len() as u32).to_le_bytes());
    for d in dirs {
        dirs_sec.extend_from_slice(&(d.len() as u32).to_le_bytes());
        dirs_sec.extend_from_slice(d);
    }

    // Blobs de nombres base y registros.
    let mut orig_blob: Vec<u8> = Vec::new();
    let mut fold_blob: Vec<u8> = Vec::new();
    let mut rec_bytes: Vec<u8> = Vec::with_capacity(records.len() * RECORD_LEN_V2);

    for r in &records {
        if r.dir_id as usize >= dirs.len() {
            return Err("directorio fuera de rango al construir índice v2".into());
        }
        if r.orig.is_empty() || r.fold.is_empty() {
            return Err("nombre base vacío al construir índice v2".into());
        }
        let orig_off = u32::try_from(orig_blob.len()).map_err(|_| "índice demasiado grande")?;
        let orig_len = u16::try_from(r.orig.len()).map_err(|_| "nombre demasiado largo")?;
        let ext_id = match ext_map.get(&r.ext) {
            Some(id) => *id,
            None => {
                let id = u16::try_from(ext_list.len()).map_err(|_| "demasiadas extensiones")?;
                ext_list.push(r.ext.clone());
                ext_map.insert(r.ext.clone(), id);
                id
            }
        };

        let fold_same = r.orig == r.fold && std::str::from_utf8(&r.orig).is_ok();
        let (fold_off, fold_len, flags) = if fold_same {
            (0u32, 0u16, (r.flags & FLAG_CLOUD_V2) | FLAG_FOLD_SAME_V2)
        } else {
            let fo = u32::try_from(fold_blob.len()).map_err(|_| "índice demasiado grande")?;
            let fl = u16::try_from(r.fold.len()).map_err(|_| "nombre plegado demasiado largo")?;
            fold_blob.extend_from_slice(&r.fold);
            (fo, fl, r.flags & FLAG_CLOUD_V2)
        };

        orig_blob.extend_from_slice(&r.orig);
        rec_bytes.extend_from_slice(&r.dir_id.to_le_bytes());
        rec_bytes.extend_from_slice(&orig_off.to_le_bytes());
        rec_bytes.extend_from_slice(&fold_off.to_le_bytes());
        rec_bytes.extend_from_slice(&orig_len.to_le_bytes());
        rec_bytes.extend_from_slice(&fold_len.to_le_bytes());
        rec_bytes.extend_from_slice(&ext_id.to_le_bytes());
        rec_bytes.extend_from_slice(&flags.to_le_bytes());
        rec_bytes.extend_from_slice(&r.attrs.to_le_bytes());
        rec_bytes.extend_from_slice(&r.mtime_ms.to_le_bytes());
        rec_bytes.extend_from_slice(&r.size.to_le_bytes());
    }

    let mut ext_sec: Vec<u8> = Vec::new();
    ext_sec.extend_from_slice(&(ext_list.len() as u32).to_le_bytes());
    for e in &ext_list {
        ext_sec.extend_from_slice(&(e.len() as u32).to_le_bytes());
        ext_sec.extend_from_slice(e.as_bytes());
    }

    let dirs_off = HEADER_LEN_V2 as u64;
    let orig_off = dirs_off + dirs_sec.len() as u64;
    let fold_off = orig_off + orig_blob.len() as u64;
    let ext_off = fold_off + fold_blob.len() as u64;
    let rec_off = ext_off + ext_sec.len() as u64;
    let total = rec_off + rec_bytes.len() as u64;

    let mut body = Vec::with_capacity((total - HEADER_LEN_V2 as u64) as usize);
    body.extend_from_slice(&dirs_sec);
    body.extend_from_slice(&orig_blob);
    body.extend_from_slice(&fold_blob);
    body.extend_from_slice(&ext_sec);
    body.extend_from_slice(&rec_bytes);

    let mut hdr = Vec::with_capacity(HEADER_LEN_V2);
    hdr.extend_from_slice(MAGIC_V2);
    hdr.extend_from_slice(&VERSION_V2.to_le_bytes());
    hdr.extend_from_slice(&(HEADER_LEN_V2 as u32).to_le_bytes());
    hdr.extend_from_slice(&generation.to_le_bytes());
    hdr.extend_from_slice(&timestamp_ms.to_le_bytes());
    hdr.extend_from_slice(&(records.len() as u64).to_le_bytes());
    hdr.extend_from_slice(base_id);
    hdr.extend_from_slice(&warnings.to_le_bytes());
    for (o, l) in [
        (dirs_off, dirs_sec.len() as u64),
        (orig_off, orig_blob.len() as u64),
        (fold_off, fold_blob.len() as u64),
        (ext_off, ext_sec.len() as u64),
        (rec_off, rec_bytes.len() as u64),
    ] {
        hdr.extend_from_slice(&o.to_le_bytes());
        hdr.extend_from_slice(&l.to_le_bytes());
    }
    let crc_body = crc32fast::hash(&body);
    hdr.extend_from_slice(&crc_body.to_le_bytes());
    let mut hdr_for_crc = hdr.clone();
    hdr_for_crc.extend_from_slice(&0u32.to_le_bytes());
    hdr_for_crc.extend_from_slice(&[0u8; 8]);
    let crc_header = crc32fast::hash(&hdr_for_crc);
    hdr.extend_from_slice(&crc_header.to_le_bytes());
    hdr.extend_from_slice(&[0u8; 8]);
    debug_assert_eq!(hdr.len(), HEADER_LEN_V2);

    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(&hdr);
    out.extend_from_slice(&body);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    fn open_test(bytes: &[u8]) -> Result<IndexImageV2, String> {
        let mut tmp = NamedTempFile::new().unwrap();
        tmp.write_all(bytes).unwrap();
        IndexImageV2::open(tmp.path())
    }

    #[test]
    fn header_validation_rejects_bad_magic() {
        let mut b = vec![0u8; HEADER_LEN_V2];
        b[0..8].copy_from_slice(b"BADMAGIC");
        let h = read_header_v2(&b).unwrap();
        assert!(validate_header_v2(&h, &b).is_err());
    }

    #[test]
    fn record_roundtrip_and_fold_dedup() {
        let roots = vec![b"C:\\Usuarios".to_vec()];
        let dirs = vec![b"C:\\Usuarios\\Juan".to_vec()];
        let records = vec![
            BuildRecordV2 {
                dir_id: 0,
                orig: b"PL0001.pdf".to_vec(),
                fold: b"pl0001.pdf".to_vec(),
                ext: "pdf".into(),
                flags: 0,
                attrs: 0x20,
                mtime_ms: 1_700_000_000_000,
                size: 1234,
            },
            BuildRecordV2 {
                dir_id: 0,
                orig: b"readme.md".to_vec(),
                fold: b"readme.md".to_vec(),
                ext: "md".into(),
                flags: FLAG_CLOUD_V2,
                attrs: 0x20,
                mtime_ms: 1_700_000_000_001,
                size: 55,
            },
        ];
        let bytes =
            build_image_v2(&[1u8; 16], 1, 1_700_000_000_000, 0, &roots, &dirs, records).unwrap();
        let img = open_test(&bytes).unwrap();
        assert_eq!(img.count(), 2);
        assert_eq!(img.roots_wtf8(), roots.as_slice());

        let r0 = img.record(0);
        assert_eq!(r0.ext, "pdf");
        assert_eq!(r0.flags & FLAG_FOLD_SAME_V2, 0);
        assert_eq!(img.full_path(0).unwrap(), b"C:\\Usuarios\\Juan\\PL0001.pdf");

        let r1 = img.record(1);
        assert_eq!(r1.ext, "md");
        assert!(r1.is_cloud());
        assert_ne!(r1.flags & FLAG_FOLD_SAME_V2, 0);
        assert_eq!(r1.fold, b"readme.md");
        assert_eq!(img.full_path(1).unwrap(), b"C:\\Usuarios\\Juan\\readme.md");

        assert_eq!(
            img.find_key(
                b"c:\\usuarios\\juan\\pl0001.pdf",
                b"C:\\Usuarios\\Juan\\PL0001.pdf"
            ),
            Ok(0)
        );
        assert_eq!(
            img.find_key(
                b"c:\\usuarios\\juan\\readme.md",
                b"C:\\Usuarios\\Juan\\readme.md"
            ),
            Ok(1)
        );
        assert!(img
            .find_key(b"c:\\usuarios\\juan\\noexiste.txt", b"x")
            .is_err());
    }

    #[test]
    fn corrupt_magic_is_rejected() {
        let roots = vec![b"C:\\Dir".to_vec()];
        let dirs = vec![b"C:\\Dir".to_vec()];
        let records = vec![BuildRecordV2 {
            dir_id: 0,
            orig: b"a.txt".to_vec(),
            fold: b"a.txt".to_vec(),
            ext: "txt".into(),
            flags: 0,
            attrs: 0x20,
            mtime_ms: 0,
            size: 0,
        }];
        let mut bytes = build_image_v2(&[1u8; 16], 1, 0, 0, &roots, &dirs, records).unwrap();
        bytes[0] ^= 0xFF;
        let img = open_test(&bytes);
        assert!(img.is_err());
    }

    #[test]
    fn from_records_handles_drive_root_and_sorting() {
        let roots = vec![b"C:\\Sub".to_vec()];
        let recs = vec![
            BuildRecord {
                orig: b"C:\\Sub\\Zeta.txt".to_vec(),
                fold: b"c:\\sub\\zeta.txt".to_vec(),
                ext: "txt".into(),
                flags: 0,
                attrs: 0x20,
                mtime_ms: 1,
                size: 10,
            },
            BuildRecord {
                orig: b"C:\\root.txt".to_vec(),
                fold: b"c:\\root.txt".to_vec(),
                ext: "txt".into(),
                flags: 0,
                attrs: 0x20,
                mtime_ms: 2,
                size: 20,
            },
        ];
        let bytes = build_image_v2_from_records(&[2u8; 16], 3, 100, 0, &roots, recs).unwrap();
        let img = open_test(&bytes).unwrap();
        assert_eq!(img.count(), 2);
        assert_eq!(img.full_path(0).unwrap(), b"C:\\root.txt");
        assert_eq!(img.full_path(1).unwrap(), b"C:\\Sub\\Zeta.txt");
        assert_eq!(img.find_fold_lower_bound(b"c:\\sub\\"), 1);
        assert!(img.fold_starts_with(1, b"c:\\sub\\"));
        assert!(!img.fold_starts_with(0, b"c:\\sub\\"));
    }
}
