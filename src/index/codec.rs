//! Formato binario v1 de `names.idx` (base) y `names.delta` (overlay), little-endian.
//!
//! Cabecera fija de 160 B; secciones contiguas: raíces WTF-8, blob de rutas
//! originales WTF-8, blob de rutas plegadas UTF-8, tabla de extensiones y
//! registros fijos de 48 B ordenados por (ruta plegada, ruta original).

use std::path::Path;

use memmap2::Mmap;
use rayon::prelude::*;

use crate::platform::{self, FileMeta};

pub const MAGIC_BASE: &[u8; 8] = b"ROYOFIND";
pub const MAGIC_DELTA: &[u8; 8] = b"ROYODELT";
pub const VERSION: u32 = 1;
pub const HEADER_LEN: usize = 160;
pub const RECORD_LEN: usize = 48;
pub const BASE_ID_LEN: usize = 16;
pub const MAX_PATH_BYTES: usize = 32768;

pub const FLAG_CLOUD: u32 = 1;
pub const FLAG_TOMBSTONE: u32 = 2;
const FLAG_KNOWN: u32 = FLAG_CLOUD | FLAG_TOMBSTONE;

pub const ERR_CORRUPTO: &str = "El índice está corrupto. Ejecuta «busca indexar» o pulsa «Reconstruir índice» para regenerarlo.";

#[derive(Clone, Copy, Debug)]
pub struct Header {
    pub magic: [u8; 8],
    pub version: u32,
    pub header_len: u32,
    pub generation: u64,
    pub timestamp_ms: i64,
    pub count: u64,
    pub base_id: [u8; 16],
    pub warnings: u64,
    pub roots_off: u64,
    pub roots_len: u64,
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

fn le_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
fn le_u64(b: &[u8], off: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[off..off + 8]);
    u64::from_le_bytes(a)
}
fn le_i64(b: &[u8], off: usize) -> i64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[off..off + 8]);
    i64::from_le_bytes(a)
}

fn read_header(b: &[u8]) -> Result<Header, String> {
    if b.len() < HEADER_LEN {
        return Err(format!("{} (archivo truncado)", ERR_CORRUPTO));
    }
    let mut magic = [0u8; 8];
    magic.copy_from_slice(&b[0..8]);
    let mut base_id = [0u8; 16];
    base_id.copy_from_slice(&b[40..56]);
    Ok(Header {
        magic,
        version: le_u32(b, 8),
        header_len: le_u32(b, 12),
        generation: le_u64(b, 16),
        timestamp_ms: le_i64(b, 24),
        count: le_u64(b, 32),
        base_id,
        warnings: le_u64(b, 56),
        roots_off: le_u64(b, 64),
        roots_len: le_u64(b, 72),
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

/// Valida cabecera, CRC y layout de un documento base o delta sin confiar en sus campos.
pub fn validate_image_bytes(b: &[u8]) -> Result<Header, String> {
    let h = read_header(b)?;
    if &h.magic != MAGIC_BASE && &h.magic != MAGIC_DELTA {
        return Err(format!("{} (magic desconocido)", ERR_CORRUPTO));
    }
    if h.version != VERSION {
        return Err(format!(
            "El índice usa una versión desconocida ({}); esta versión de RoyoFind solo lee la versión {}. Ejecuta «busca indexar» o pulsa «Reconstruir índice».",
            h.version, VERSION
        ));
    }
    if h.header_len as usize != HEADER_LEN {
        return Err(format!("{} (longitud de cabecera inválida)", ERR_CORRUPTO));
    }
    if b[152..160].iter().any(|&x| x != 0) {
        return Err(format!("{} (reservados no nulos)", ERR_CORRUPTO));
    }
    if h.base_id.iter().all(|&x| x == 0) {
        return Err(format!("{} (identificador de base vacío)", ERR_CORRUPTO));
    }
    // CRC de cabecera con su propio campo a cero.
    let mut hdr = [0u8; HEADER_LEN];
    hdr.copy_from_slice(&b[..HEADER_LEN]);
    hdr[148..152].fill(0);
    if crc32fast::hash(&hdr) != h.crc_header {
        return Err(format!(
            "{} (checksum de cabecera no coincide)",
            ERR_CORRUPTO
        ));
    }
    if crc32fast::hash(&b[HEADER_LEN..]) != h.crc_body {
        return Err(format!(
            "{} (checksum del cuerpo no coincide)",
            ERR_CORRUPTO
        ));
    }
    let len = b.len() as u64;
    if h.roots_off != HEADER_LEN as u64 {
        return Err(format!("{} (layout de secciones)", ERR_CORRUPTO));
    }
    let mut expect = h.roots_off;
    for (off, sl) in [
        (h.roots_off, h.roots_len),
        (h.orig_off, h.orig_len),
        (h.fold_off, h.fold_len),
        (h.ext_off, h.ext_len),
        (h.rec_off, h.rec_len),
    ] {
        if off != expect {
            return Err(format!("{} (secciones no contiguas)", ERR_CORRUPTO));
        }
        expect = off
            .checked_add(sl)
            .ok_or_else(|| format!("{} (desbordamiento)", ERR_CORRUPTO))?;
    }
    if expect != len {
        return Err(format!("{} (longitud total inesperada)", ERR_CORRUPTO));
    }
    let rec_len = h
        .count
        .checked_mul(RECORD_LEN as u64)
        .ok_or_else(|| format!("{} (conteo desbordado)", ERR_CORRUPTO))?;
    if rec_len != h.rec_len {
        return Err(format!("{} (tabla de registros incoherente)", ERR_CORRUPTO));
    }
    if h.count > u32::MAX as u64 {
        return Err(format!("{} (demasiados registros)", ERR_CORRUPTO));
    }
    Ok(h)
}

/// Registro preparado por el constructor (aún sin offsets).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildRecord {
    pub orig: Vec<u8>,
    pub fold: Vec<u8>,
    pub ext: String,
    pub flags: u32,
    pub attrs: u32,
    pub mtime_ms: i64,
    pub size: u64,
}

impl BuildRecord {
    pub fn from_meta(path: &Path, meta: &FileMeta, cloud: bool) -> BuildRecord {
        let orig = platform::os_to_wtf8(path.as_os_str());
        let fold = platform::fold_os(path.as_os_str()).into_bytes();
        let ext = extension_of(&orig);
        BuildRecord {
            orig,
            fold,
            ext,
            flags: if cloud { FLAG_CLOUD } else { 0 },
            attrs: meta.attrs,
            mtime_ms: meta.mtime_ms,
            size: meta.size,
        }
    }

    pub fn tombstone_for(orig: &[u8], fold: &[u8]) -> BuildRecord {
        BuildRecord {
            orig: orig.to_vec(),
            fold: fold.to_vec(),
            ext: String::new(),
            flags: FLAG_TOMBSTONE,
            attrs: 0,
            mtime_ms: 0,
            size: 0,
        }
    }

    /// Clave de orden: (ruta plegada, bytes originales).
    pub fn key(&self) -> (&[u8], &[u8]) {
        (&self.fold, &self.orig)
    }
}

/// Extensión en minúsculas sin punto a partir de los bytes WTF-8 del nombre.
pub fn extension_of(orig: &[u8]) -> String {
    let name_start = orig
        .iter()
        .rposition(|&b| b == b'\\' || b == b'/')
        .map(|i| i + 1)
        .unwrap_or(0);
    let name = &orig[name_start..];
    let Some(dot) = name.iter().rposition(|&b| b == b'.') else {
        return String::new();
    };
    if dot == 0 {
        return String::new();
    }
    let ext_bytes = &name[dot + 1..];
    let s = String::from_utf8_lossy(ext_bytes).to_lowercase();
    s
}

pub fn name_start(orig: &[u8]) -> usize {
    orig.iter()
        .rposition(|&b| b == b'\\' || b == b'/')
        .map(|i| i + 1)
        .unwrap_or(0)
}

/// Primera y última clave (plegada, original) de un bloque de registros.
struct BloqueClaves<'a> {
    first: Option<(&'a [u8], &'a [u8])>,
    last: Option<(&'a [u8], &'a [u8])>,
}

/// Valida un registro de 48 bytes y devuelve su clave `(plegada, original)`.
fn validate_record<'a>(
    r: &[u8],
    orig_blob: &'a [u8],
    fold_blob: &'a [u8],
    ext_count: usize,
    is_delta: bool,
) -> Result<(&'a [u8], &'a [u8]), String> {
    let o_off = le_u32(r, 0) as usize;
    let o_len = le_u32(r, 4) as usize;
    let f_off = le_u32(r, 8) as usize;
    let f_len = le_u32(r, 12) as usize;
    let name_rel = le_u32(r, 16);
    let ext_id = le_u32(r, 20);
    let flags = le_u32(r, 24);
    let attrs = le_u32(r, 28);
    let mtime_ms = le_i64(r, 32);
    let size = le_u64(r, 40);
    let o_end = o_off
        .checked_add(o_len)
        .ok_or_else(|| format!("{} (offset desbordado)", ERR_CORRUPTO))?;
    let f_end = f_off
        .checked_add(f_len)
        .ok_or_else(|| format!("{} (offset desbordado)", ERR_CORRUPTO))?;
    if o_end > orig_blob.len() || f_end > fold_blob.len() || o_len == 0 || f_len == 0 {
        return Err(format!(
            "{} (offset/longitud fuera de límites)",
            ERR_CORRUPTO
        ));
    }
    let orig = &orig_blob[o_off..o_end];
    let fold = &fold_blob[f_off..f_end];
    // Frontera UTF-8 del blob plegado: la ruta plegada debe ser UTF-8 válida.
    if std::str::from_utf8(fold).is_err() {
        return Err(format!("{} (ruta plegada no UTF-8)", ERR_CORRUPTO));
    }
    check_record_shapes(
        orig, fold, name_rel, flags, is_delta, ext_id, ext_count, size, mtime_ms, attrs,
    )?;
    Ok((fold, orig))
}

#[allow(clippy::too_many_arguments)]
fn check_record_shapes(
    orig: &[u8],
    fold: &[u8],
    name_rel: u32,
    flags: u32,
    is_delta: bool,
    ext_id: u32,
    ext_count: usize,
    size: u64,
    mtime_ms: i64,
    attrs: u32,
) -> Result<(), String> {
    if orig.is_empty() || fold.is_empty() {
        return Err(format!("{} (ruta vacía)", ERR_CORRUPTO));
    }
    if orig.len() > MAX_PATH_BYTES || fold.len() > MAX_PATH_BYTES {
        return Err(format!("{} (ruta demasiado larga)", ERR_CORRUPTO));
    }
    if orig[orig.len() - 1] == b'\\' || fold[fold.len() - 1] == b'\\' {
        return Err(format!("{} (ruta con separador final)", ERR_CORRUPTO));
    }
    let os = name_start(orig);
    if os == 0 || os >= orig.len() {
        return Err(format!("{} (ruta original no absoluta)", ERR_CORRUPTO));
    }
    if orig.len() < 3 || orig[1] != b':' || !(orig[0] as char).is_ascii_alphabetic() {
        return Err(format!("{} (ruta original sin unidad local)", ERR_CORRUPTO));
    }
    let ns = name_rel as usize;
    if ns == 0 || ns >= fold.len() {
        return Err(format!("{} (name_rel fuera de rango)", ERR_CORRUPTO));
    }
    if fold[ns - 1] != b'\\' {
        return Err(format!(
            "{} (name_rel no apunta tras separador)",
            ERR_CORRUPTO
        ));
    }
    if fold[ns..].contains(&b'\\') || fold[ns..].contains(&b'/') {
        return Err(format!("{} (nombre plegado con separador)", ERR_CORRUPTO));
    }
    if orig[os..].contains(&b'\\') || orig[os..].contains(&b'/') {
        return Err(format!("{} (nombre original con separador)", ERR_CORRUPTO));
    }
    if flags & !FLAG_KNOWN != 0 {
        return Err(format!("{} (flags desconocidos)", ERR_CORRUPTO));
    }
    if flags & FLAG_TOMBSTONE != 0 {
        if !is_delta {
            return Err(format!("{} (tombstone en base)", ERR_CORRUPTO));
        }
        if flags != FLAG_TOMBSTONE || ext_id != 0 || size != 0 || mtime_ms != 0 || attrs != 0 {
            return Err(format!("{} (tombstone con datos)", ERR_CORRUPTO));
        }
    }
    if ext_id as usize >= ext_count {
        return Err(format!("{} (extensión fuera de rango)", ERR_CORRUPTO));
    }
    Ok(())
}

fn parse_roots_table(raw: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    if raw.len() < 4 {
        return Err(format!("{} (tabla de raíces truncada)", ERR_CORRUPTO));
    }
    let count = le_u32(raw, 0) as usize;
    let mut off = 4usize;
    let mut out = Vec::with_capacity(count.min(64));
    for _ in 0..count {
        if off + 4 > raw.len() {
            return Err(format!("{} (tabla de raíces truncada)", ERR_CORRUPTO));
        }
        let len = le_u32(raw, off) as usize;
        off += 4;
        if off + len > raw.len() || len == 0 {
            return Err(format!("{} (entrada de raíz inválida)", ERR_CORRUPTO));
        }
        let s = &raw[off..off + len];
        platform::validate_wtf8(s).map_err(|e| format!("{} (raíz: {})", ERR_CORRUPTO, e))?;
        if s.len() < 3 || s[1] != b':' || !(s[0] as char).is_ascii_alphabetic() {
            return Err(format!("{} (raíz no absoluta)", ERR_CORRUPTO));
        }
        if s[s.len() - 1] == b'\\' {
            return Err(format!("{} (raíz con separador final)", ERR_CORRUPTO));
        }
        out.push(s.to_vec());
        off += len;
    }
    if off != raw.len() {
        return Err(format!(
            "{} (tabla de raíces con bytes sobrantes)",
            ERR_CORRUPTO
        ));
    }
    Ok(out)
}

fn parse_ext_table(raw: &[u8]) -> Result<Vec<(u32, u32)>, String> {
    if raw.len() < 4 {
        return Err(format!("{} (tabla de extensiones truncada)", ERR_CORRUPTO));
    }
    let count = le_u32(raw, 0) as usize;
    let mut off = 4usize;
    let mut out = Vec::with_capacity(count.min(256));
    for i in 0..count {
        if off + 4 > raw.len() {
            return Err(format!("{} (tabla de extensiones truncada)", ERR_CORRUPTO));
        }
        let len = le_u32(raw, off) as usize;
        off += 4;
        if off + len > raw.len() {
            return Err(format!("{} (extensión fuera de límites)", ERR_CORRUPTO));
        }
        let s = std::str::from_utf8(&raw[off..off + len])
            .map_err(|_| format!("{} (extensión no UTF-8)", ERR_CORRUPTO))?;
        if i == 0 && !s.is_empty() {
            return Err(format!("{} (extension id 0 no vacía)", ERR_CORRUPTO));
        }
        if s.contains('.') || s.contains('\\') || s.contains('/') || s != s.to_lowercase() {
            return Err(format!("{} (extensión mal formada)", ERR_CORRUPTO));
        }
        out.push((off as u32, len as u32));
        off += len;
    }
    if off != raw.len() {
        return Err(format!(
            "{} (tabla de extensiones con bytes sobrantes)",
            ERR_CORRUPTO
        ));
    }
    Ok(out)
}

/// Construye el documento binario completo (base o delta).
pub fn build_image(
    magic: &[u8; 8],
    base_id: &[u8; 16],
    generation: u64,
    timestamp_ms: i64,
    warnings: u64,
    roots: &[Vec<u8>],
    mut records: Vec<BuildRecord>,
) -> Result<Vec<u8>, String> {
    let is_delta = magic == MAGIC_DELTA;
    if *magic != *MAGIC_BASE && *magic != *MAGIC_DELTA {
        return Err("magic de índice interno no válido".into());
    }
    records.sort_by(|a, b| a.key().cmp(&b.key()));
    // Duplicados exactos de clave ⇒ error interno.
    for w in records.windows(2) {
        if w[0].key() == w[1].key() {
            return Err("registro duplicado al construir el índice".into());
        }
    }
    // Extensiones deduplicadas; id 0 = "".
    let mut ext_list: Vec<String> = vec![String::new()];
    let mut ext_map: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    ext_map.insert(String::new(), 0);
    // Tabla de raíces.
    let mut roots_sec = Vec::new();
    roots_sec.extend_from_slice(&(roots.len() as u32).to_le_bytes());
    for r in roots {
        if r.len() > MAX_PATH_BYTES {
            return Err("raíz demasiado larga".into());
        }
        roots_sec.extend_from_slice(&(r.len() as u32).to_le_bytes());
        roots_sec.extend_from_slice(r);
    }
    let mut orig_blob: Vec<u8> = Vec::new();
    let mut fold_blob: Vec<u8> = Vec::new();
    let mut rec_bytes: Vec<u8> = Vec::with_capacity(records.len() * RECORD_LEN);
    for r in &records {
        if r.orig.len() > MAX_PATH_BYTES || r.fold.len() > MAX_PATH_BYTES {
            return Err("ruta demasiado larga para el índice (límite 32768 bytes)".into());
        }
        let orig_off = u32::try_from(orig_blob.len())
            .map_err(|_| "índice demasiado grande (rutas originales)".to_string())?;
        let fold_off = u32::try_from(fold_blob.len())
            .map_err(|_| "índice demasiado grande (rutas plegadas)".to_string())?;
        let ext_id = match ext_map.get(&r.ext) {
            Some(id) => *id,
            None => {
                let id = u32::try_from(ext_list.len())
                    .map_err(|_| "demasiadas extensiones".to_string())?;
                if r.ext.is_empty() || r.ext != r.ext.to_lowercase() || r.ext.contains('.') {
                    return Err(format!("extensión interna inválida: «{}»", r.ext));
                }
                ext_list.push(r.ext.clone());
                ext_map.insert(r.ext.clone(), id);
                id
            }
        };
        let name_rel = name_start(&r.fold) as u32;
        check_record_shapes(
            &r.orig,
            &r.fold,
            name_rel,
            r.flags,
            is_delta,
            ext_id,
            ext_list.len(),
            r.size,
            r.mtime_ms,
            r.attrs,
        )
        .map_err(|e| format!("registro inválido para el índice: {}", e))?;
        orig_blob.extend_from_slice(&r.orig);
        fold_blob.extend_from_slice(&r.fold);
        rec_bytes.extend_from_slice(&orig_off.to_le_bytes());
        rec_bytes.extend_from_slice(&(r.orig.len() as u32).to_le_bytes());
        rec_bytes.extend_from_slice(&fold_off.to_le_bytes());
        rec_bytes.extend_from_slice(&(r.fold.len() as u32).to_le_bytes());
        rec_bytes.extend_from_slice(&name_rel.to_le_bytes());
        rec_bytes.extend_from_slice(&ext_id.to_le_bytes());
        rec_bytes.extend_from_slice(&r.flags.to_le_bytes());
        rec_bytes.extend_from_slice(&r.attrs.to_le_bytes());
        rec_bytes.extend_from_slice(&r.mtime_ms.to_le_bytes());
        rec_bytes.extend_from_slice(&r.size.to_le_bytes());
    }
    let mut ext_sec = Vec::new();
    ext_sec.extend_from_slice(&(ext_list.len() as u32).to_le_bytes());
    for e in &ext_list {
        ext_sec.extend_from_slice(&(e.len() as u32).to_le_bytes());
        ext_sec.extend_from_slice(e.as_bytes());
    }
    // Layout de secciones.
    let roots_off = HEADER_LEN as u64;
    let orig_off = roots_off + roots_sec.len() as u64;
    let fold_off = orig_off + orig_blob.len() as u64;
    let ext_off = fold_off + fold_blob.len() as u64;
    let rec_off = ext_off + ext_sec.len() as u64;
    let total = rec_off + rec_bytes.len() as u64;
    let mut out = Vec::with_capacity(total as usize);
    let mut hdr = Vec::with_capacity(HEADER_LEN);
    hdr.extend_from_slice(magic);
    hdr.extend_from_slice(&VERSION.to_le_bytes());
    hdr.extend_from_slice(&(HEADER_LEN as u32).to_le_bytes());
    hdr.extend_from_slice(&generation.to_le_bytes());
    hdr.extend_from_slice(&timestamp_ms.to_le_bytes());
    hdr.extend_from_slice(&(records.len() as u64).to_le_bytes());
    hdr.extend_from_slice(base_id);
    hdr.extend_from_slice(&warnings.to_le_bytes());
    for (o, l) in [
        (roots_off, roots_sec.len() as u64),
        (orig_off, orig_blob.len() as u64),
        (fold_off, fold_blob.len() as u64),
        (ext_off, ext_sec.len() as u64),
        (rec_off, rec_bytes.len() as u64),
    ] {
        hdr.extend_from_slice(&o.to_le_bytes());
        hdr.extend_from_slice(&l.to_le_bytes());
    }
    // Cuerpo para CRC.
    let mut body = Vec::with_capacity(total as usize - HEADER_LEN);
    body.extend_from_slice(&roots_sec);
    body.extend_from_slice(&orig_blob);
    body.extend_from_slice(&fold_blob);
    body.extend_from_slice(&ext_sec);
    body.extend_from_slice(&rec_bytes);
    let crc_body = crc32fast::hash(&body);
    hdr.extend_from_slice(&crc_body.to_le_bytes());
    let mut hdr_for_crc = hdr.clone();
    hdr_for_crc.extend_from_slice(&0u32.to_le_bytes());
    hdr_for_crc.extend_from_slice(&[0u8; 8]);
    let crc_header = crc32fast::hash(&hdr_for_crc);
    hdr.extend_from_slice(&crc_header.to_le_bytes());
    hdr.extend_from_slice(&[0u8; 8]);
    debug_assert_eq!(hdr.len(), HEADER_LEN);
    out.extend_from_slice(&hdr);
    out.extend_from_slice(&body);
    Ok(out)
}

/// Vista validada de un registro.
#[derive(Clone, Copy, Debug)]
pub struct RecordRef<'a> {
    pub index: usize,
    pub orig: &'a [u8],
    pub fold: &'a [u8],
    pub name_fold: &'a [u8],
    pub ext: &'a str,
    pub flags: u32,
    pub attrs: u32,
    pub mtime_ms: i64,
    pub size: u64,
}

impl<'a> RecordRef<'a> {
    pub fn is_cloud(&self) -> bool {
        self.flags & FLAG_CLOUD != 0
    }
    pub fn is_tombstone(&self) -> bool {
        self.flags & FLAG_TOMBSTONE != 0
    }
    pub fn key(&self) -> (&'a [u8], &'a [u8]) {
        (self.fold, self.orig)
    }
}

/// Documento validado en memoria (mmap solo lectura).
pub struct IndexImage {
    mmap: Mmap,
    pub header: Header,
    pub roots: Vec<Vec<u8>>,
    ext_offsets: Vec<(u32, u32)>,
    pub is_delta: bool,
}

impl IndexImage {
    /// Abre y valida un archivo. Reintenta si el archivo cambió durante la apertura.
    pub fn open(path: &Path, expect_delta: bool) -> Result<IndexImage, String> {
        let mut changed = false;
        for _ in 0..4 {
            let file = std::fs::File::open(path)
                .map_err(|e| format!("No se pudo abrir «{}»: {}.", path.display(), e))?;
            let id_before = {
                use std::os::windows::io::AsRawHandle;
                platform::file_identity_handle(file.as_raw_handle() as _)
            };
            let mm = unsafe {
                Mmap::map(&file).map_err(|e| {
                    format!("No se pudo mapear «{}» en memoria: {}.", path.display(), e)
                })?
            };
            drop(file);
            let img = IndexImage::from_mmap(mm, expect_delta)?;
            let id_after = platform::file_identity(path.as_os_str());
            if let (Some(a), Some(b)) = (id_before, id_after) {
                if a != b {
                    changed = true;
                    continue;
                }
            }
            return Ok(img);
        }
        let _ = changed;
        Err(
            "El índice se está reemplazando en este momento. Inténtalo de nuevo en unos segundos."
                .into(),
        )
    }

    pub fn from_mmap(mmap: Mmap, expect_delta: bool) -> Result<IndexImage, String> {
        let bytes: &[u8] = &mmap;
        let h = validate_image_bytes(bytes)?;
        let expect_magic = if expect_delta {
            MAGIC_DELTA
        } else {
            MAGIC_BASE
        };
        if &h.magic != expect_magic {
            return Err(format!("{} (tipo de índice inesperado)", ERR_CORRUPTO));
        }
        let roots_sec = &bytes[h.roots_off as usize..(h.roots_off + h.roots_len) as usize];
        let orig_blob = &bytes[h.orig_off as usize..(h.orig_off + h.orig_len) as usize];
        let fold_blob = &bytes[h.fold_off as usize..(h.fold_off + h.fold_len) as usize];
        let ext_sec = &bytes[h.ext_off as usize..(h.ext_off + h.ext_len) as usize];
        let rec_sec = &bytes[h.rec_off as usize..(h.rec_off + h.rec_len) as usize];

        let roots = parse_roots_table(roots_sec)?;
        platform::validate_wtf8(orig_blob)
            .map_err(|e| format!("{} (rutas originales: {})", ERR_CORRUPTO, e))?;
        std::str::from_utf8(fold_blob)
            .map_err(|_| format!("{} (rutas plegadas no UTF-8)", ERR_CORRUPTO))?;
        if memchr::memchr(0, fold_blob).is_some() {
            return Err(format!("{} (NUL en rutas plegadas)", ERR_CORRUPTO));
        }
        let ext_offsets = parse_ext_table(ext_sec)?;
        let count = h.count as usize;
        // Validación estructural completa de registros, límites, orden y duplicados.
        // Cada bloque de registros se valida en paralelo (rayon) y después se
        // comprueba el orden entre bloques; el resultado es el mismo que recorrer
        // la sección entera en secuencia.
        let nthreads = rayon::current_num_threads().max(1);
        let chunk_recs = count.div_ceil(nthreads).max(1);
        let ext_count = ext_offsets.len();
        let bloques: Vec<Result<BloqueClaves<'_>, String>> = rec_sec
            .par_chunks(chunk_recs * RECORD_LEN)
            .map(|chunk| {
                let mut first: Option<(&[u8], &[u8])> = None;
                let mut prev: Option<(&[u8], &[u8])> = None;
                for r in chunk.chunks_exact(RECORD_LEN) {
                    let key = validate_record(r, orig_blob, fold_blob, ext_count, expect_delta)?;
                    if let Some(p) = prev {
                        if p >= key {
                            return Err(format!(
                                "{} (registros desordenados o duplicados)",
                                ERR_CORRUPTO
                            ));
                        }
                    } else {
                        first = Some(key);
                    }
                    prev = Some(key);
                }
                Ok(BloqueClaves { first, last: prev })
            })
            .collect();
        let mut prev_last: Option<(&[u8], &[u8])> = None;
        for b in bloques {
            let b = b?;
            if let (Some(pl), Some(fk)) = (prev_last, b.first) {
                if pl >= fk {
                    return Err(format!(
                        "{} (registros desordenados o duplicados)",
                        ERR_CORRUPTO
                    ));
                }
            }
            prev_last = b.last;
        }
        Ok(IndexImage {
            mmap,
            header: h,
            roots,
            ext_offsets,
            is_delta: expect_delta,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.mmap
    }
    pub fn file_len(&self) -> u64 {
        self.mmap.len() as u64
    }
    pub fn count(&self) -> usize {
        self.header.count as usize
    }
    pub fn orig_blob(&self) -> &[u8] {
        let h = &self.header;
        &self.mmap[h.orig_off as usize..(h.orig_off + h.orig_len) as usize]
    }
    pub fn fold_blob(&self) -> &[u8] {
        let h = &self.header;
        &self.mmap[h.fold_off as usize..(h.fold_off + h.fold_len) as usize]
    }
    fn ext_section(&self) -> &[u8] {
        let h = &self.header;
        &self.mmap[h.ext_off as usize..(h.ext_off + h.ext_len) as usize]
    }
    fn rec_bytes(&self, i: usize) -> &[u8] {
        let h = &self.header;
        let base = h.rec_off as usize + i * RECORD_LEN;
        &self.mmap[base..base + RECORD_LEN]
    }

    pub fn ext_by_id(&self, id: u32) -> &str {
        let sec = self.ext_section();
        let (off, len) = self.ext_offsets[id as usize];
        std::str::from_utf8(&sec[off as usize..(off + len) as usize]).unwrap_or("")
    }

    #[inline]
    pub fn record(&self, i: usize) -> RecordRef<'_> {
        let r = self.rec_bytes(i);
        let o_off = le_u32(r, 0) as usize;
        let o_len = le_u32(r, 4) as usize;
        let f_off = le_u32(r, 8) as usize;
        let f_len = le_u32(r, 12) as usize;
        let name_rel = le_u32(r, 16) as usize;
        let ext_id = le_u32(r, 20);
        let flags = le_u32(r, 24);
        let attrs = le_u32(r, 28);
        let mtime_ms = le_i64(r, 32);
        let size = le_u64(r, 40);
        let orig = &self.orig_blob()[o_off..o_off + o_len];
        let fold = &self.fold_blob()[f_off..f_off + f_len];
        RecordRef {
            index: i,
            orig,
            fold,
            name_fold: &fold[name_rel..],
            ext: self.ext_by_id(ext_id),
            flags,
            attrs,
            mtime_ms,
            size,
        }
    }

    #[inline]
    pub fn key(&self, i: usize) -> (&[u8], &[u8]) {
        let r = self.rec_bytes(i);
        let o_off = le_u32(r, 0) as usize;
        let o_len = le_u32(r, 4) as usize;
        let f_off = le_u32(r, 8) as usize;
        let f_len = le_u32(r, 12) as usize;
        let orig = &self.orig_blob()[o_off..o_off + o_len];
        let fold = &self.fold_blob()[f_off..f_off + f_len];
        (fold, orig)
    }

    /// Búsqueda binaria por clave (plegada, original). Devuelve Ok(pos) o Err(punto de inserción).
    pub fn find_key(&self, fold: &[u8], orig: &[u8]) -> Result<usize, usize> {
        let mut lo = 0usize;
        let mut hi = self.count();
        while lo < hi {
            let mid = (lo + hi) / 2;
            let k = self.key(mid);
            match k.cmp(&(fold, orig)) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Ok(mid),
            }
        }
        Err(lo)
    }

    pub fn roots_wtf8(&self) -> &[Vec<u8>] {
        &self.roots
    }
}

/// Recalcula ambos CRC de un documento (utilidad de tests y diagnósticos).
pub fn recompute_crcs(doc: &mut [u8]) {
    if doc.len() < HEADER_LEN {
        return;
    }
    let crc_body = crc32fast::hash(&doc[HEADER_LEN..]);
    doc[144..148].copy_from_slice(&crc_body.to_le_bytes());
    doc[148..152].fill(0);
    let crc_h = crc32fast::hash(&doc[..HEADER_LEN]);
    doc[148..152].copy_from_slice(&crc_h.to_le_bytes());
}
