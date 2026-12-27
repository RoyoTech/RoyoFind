//! Formato binario v2 de `names.idx` — índice compacto.
//!
//! A diferencia de v1 (que duplica la ruta completa original + plegada en cada registro),
//! v2 guarda el nombre base una vez y una referencia al directorio padre (dir_id). Las rutas
//! de directorio se almacenan en una tabla separada, eliminando la duplicación masiva que
//! ocurre en carpetas con muchos archivos.
//!
//! Diseño ACA: contrato independiente, sustituible. El formato v1 sigue siendo válido; v2 se
//! adopta mediante bump de versión y migración automática (ver ADR-0004).

use rayon::prelude::*;
use std::path::Path;

pub const MAGIC_V2: &[u8; 8] = b"ROYOIDX2";
pub const VERSION_V2: u32 = 2;
pub const HEADER_LEN_V2: usize = 160;
pub const RECORD_LEN_V2: usize = 48;

pub const FLAG_CLOUD_V2: u32 = 1;
pub const FLAG_TOMBSTONE_V2: u32 = 2;
const FLAG_KNOWN_V2: u32 = FLAG_CLOUD_V2 | FLAG_TOMBSTONE_V2;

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
    pub count: u64, // número de archivos
    pub base_id: [u8; 16],
    pub warnings: u64,
    pub dirs_off: u64, // offset a tabla de directorios
    pub dirs_len: u64,
    pub orig_off: u64, // offset a blobs de nombres base originales (WTF-8)
    pub orig_len: u64,
    pub fold_off: u64, // offset a blobs de nombres base plegados (UTF-8)
    pub fold_len: u64,
    pub ext_off: u64, // offset a tabla de extensiones
    pub ext_len: u64,
    pub rec_off: u64, // offset a tabla de registros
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
            "El índice usa una versión desconocida ({}); esta versión de RoyoFind solo lee la versión {}.",
            h.version, VERSION_V2
        ));
    }
    if h.header_len != HEADER_LEN_V2 as u32 {
        return Err(format!(
            "{} (longitud de cabecera inválida)",
            ERR_CORRUPTO_V2
        ));
    }
    // CRC de cabecera con su propio campo a cero.
    let mut hdr = [0u8; HEADER_LEN_V2];
    hdr.copy_from_slice(&b[..HEADER_LEN_V2]);
    hdr[148..152].fill(0);
    use crc32fast::hash;
    if hash(&hdr) != h.crc_header {
        return Err(format!(
            "{} (checksum de cabecera no coincide)",
            ERR_CORRUPTO_V2
        ));
    }
    if hash(&b[HEADER_LEN_V2..]) != h.crc_body {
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
    Ok(())
}

// ---------------------------------------------------------------------------
// Registro v2 (40 bytes)
// ---------------------------------------------------------------------------

/// Registro preparado por el constructor (aún sin offsets).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildRecordV2 {
    pub dir_id: u32,   // identificador de directorio padre
    pub orig: Vec<u8>, // nombre base original (WTF-8)
    pub fold: Vec<u8>, // nombre base plegado (UTF-8)
    pub ext: String,   // extensión en minúsculas sin punto
    pub flags: u32,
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
    pub flags: u32,
    pub attrs: u32,
    pub mtime_ms: i64,
    pub size: u64,
}

/// Documento validado en memoria (mmap solo lectura).
pub struct IndexImageV2 {
    mmap: memmap2::Mmap,
    pub header: HeaderV2,
    pub dirs: Vec<Vec<u8>>, // rutas de directorio (WTF-8)
    pub ext_offsets: Vec<(u32, u32)>,
}

impl IndexImageV2 {
    /// Abre y valida un archivo v2.
    pub fn open(path: &Path) -> Result<IndexImageV2, String> {
        let file = std::fs::File::open(path)
            .map_err(|e| format!("No se pudo abrir «{}»: {}.", path.display(), e))?;
        let mm = unsafe {
            memmap2::Mmap::map(&file)
                .map_err(|e| format!("No se pudo mapear «{}»: {}.", path.display(), e))?
        };
        drop(file);
        let bytes: &[u8] = &mm;
        let h = read_header_v2(bytes)?;
        validate_header_v2(&h, bytes)?;
        let dirs_sec = &bytes[h.dirs_off as usize..(h.dirs_off + h.dirs_len) as usize];
        let orig_blob = &bytes[h.orig_off as usize..(h.orig_off + h.orig_len) as usize];
        let fold_blob = &bytes[h.fold_off as usize..(h.fold_off + h.fold_len) as usize];
        let ext_sec = &bytes[h.ext_off as usize..(h.ext_off + h.ext_len) as usize];
        let rec_sec = &bytes[h.rec_off as usize..(h.rec_off + h.rec_len) as usize];

        // Tabla de directorios.
        let mut dirs = Vec::new();
        let mut off = 4usize; // después del count
        let count_dirs = le_u32(dirs_sec, 0) as usize;
        for _ in 0..count_dirs {
            if off + 4 > dirs_sec.len() {
                return Err(format!(
                    "{} (tabla de directorios truncada)",
                    ERR_CORRUPTO_V2
                ));
            }
            let l = le_u32(dirs_sec, off) as usize;
            off += 4;
            if off + l > dirs_sec.len() {
                return Err(format!("{} (directorio fuera de límites)", ERR_CORRUPTO_V2));
            }
            dirs.push(dirs_sec[off..off + l].to_vec());
            off += l;
        }

        // Tabla de extensiones.
        let ext_offsets = parse_ext_v2(ext_sec)?;

        // Validación completa de registros en paralelo.
        let count = h.count as usize;
        let nthreads = rayon::current_num_threads().max(1);
        let chunk_recs = count.div_ceil(nthreads).max(1);
        let ext_count = ext_offsets.len();
        let dir_count = dirs.len();
        let bloques: Vec<Result<(), String>> = rec_sec
            .par_chunks(chunk_recs * RECORD_LEN_V2)
            .map(|chunk| {
                for r in chunk.chunks_exact(RECORD_LEN_V2) {
                    validate_record_v2(r, orig_blob, fold_blob, ext_count, dir_count)?;
                }
                Ok(())
            })
            .collect();
        for b in bloques {
            b?;
        }

        Ok(IndexImageV2 {
            mmap: mm,
            header: h,
            dirs,
            ext_offsets,
        })
    }

    pub fn count(&self) -> usize {
        self.header.count as usize
    }

    /// Registro por índice (0..count).
    pub fn record(&self, i: usize) -> RecordRefV2<'_> {
        let h = &self.header;
        let base = h.rec_off as usize + i * RECORD_LEN_V2;
        let r = &self.mmap[base..base + RECORD_LEN_V2];
        let dir_id = le_u32(r, 0);
        let o_off = le_u32(r, 4) as usize;
        let o_len = le_u32(r, 8) as usize;
        let f_off = le_u32(r, 12) as usize;
        let f_len = le_u32(r, 16) as usize;
        let ext_id = le_u32(r, 20);
        let flags = le_u32(r, 24);
        let attrs = le_u32(r, 28);
        let mtime_ms = le_i64(r, 32);
        let size = le_u64(r, 40);
        let orig = &self.orig_blob()[o_off..o_off + o_len];
        let fold = &self.fold_blob()[f_off..f_off + f_len];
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

    fn orig_blob(&self) -> &[u8] {
        let h = &self.header;
        &self.mmap[h.orig_off as usize..(h.orig_off + h.orig_len) as usize]
    }
    fn fold_blob(&self) -> &[u8] {
        let h = &self.header;
        &self.mmap[h.fold_off as usize..(h.fold_off + h.fold_len) as usize]
    }
    fn ext_section(&self) -> &[u8] {
        let h = &self.header;
        &self.mmap[h.ext_off as usize..(h.ext_off + h.ext_len) as usize]
    }

    pub fn ext_by_id(&self, id: u32) -> &str {
        let sec = self.ext_section();
        let (off, len) = self.ext_offsets[id as usize];
        std::str::from_utf8(&sec[off as usize..(off + len) as usize]).unwrap_or("")
    }

    /// Ruta completa del registro: directorio + nombre base.
    pub fn full_path(&self, i: usize) -> Option<Vec<u8>> {
        let rec = self.record(i);
        let dir_path = if (rec.dir_id as usize) < self.dirs.len() {
            self.dirs[rec.dir_id as usize].clone()
        } else {
            Vec::new()
        };
        let mut out = dir_path;
        if !out.is_empty() && !out.ends_with(b"\\") {
            out.push(b'\\');
        }
        out.extend_from_slice(rec.orig);
        Some(out)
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
    let o_len = le_u32(r, 8) as usize;
    let f_off = le_u32(r, 12) as usize;
    let f_len = le_u32(r, 16) as usize;
    let ext_id = le_u32(r, 20);
    let flags = le_u32(r, 24);
    let _attrs = le_u32(r, 28);
    let _mtime_ms = le_i64(r, 32);
    let _size = le_u64(r, 40);

    if dir_id >= dir_count {
        return Err(format!("{} (directorio fuera de rango)", ERR_CORRUPTO_V2));
    }
    let o_end = o_off
        .checked_add(o_len)
        .ok_or_else(|| format!("{} (offset desbordado)", ERR_CORRUPTO_V2))?;
    let f_end = f_off
        .checked_add(f_len)
        .ok_or_else(|| format!("{} (offset desbordado)", ERR_CORRUPTO_V2))?;
    if o_end > orig_blob.len() || f_end > fold_blob.len() || o_len == 0 || f_len == 0 {
        return Err(format!(
            "{} (offset/longitud fuera de límites)",
            ERR_CORRUPTO_V2
        ));
    }
    let orig = &orig_blob[o_off..o_end];
    let fold = &fold_blob[f_off..f_end];
    if std::str::from_utf8(fold).is_err() {
        return Err(format!("{} (nombre plegado no UTF-8)", ERR_CORRUPTO_V2));
    }
    if orig.is_empty() || fold.is_empty() {
        return Err(format!("{} (nombre vacío)", ERR_CORRUPTO_V2));
    }
    if flags & !FLAG_KNOWN_V2 != 0 {
        return Err(format!("{} (flags desconocidos)", ERR_CORRUPTO_V2));
    }
    if ext_id as usize >= ext_count {
        return Err(format!("{} (extensión fuera de rango)", ERR_CORRUPTO_V2));
    }
    Ok(())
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

/// Construye el documento binario v2 completo.
pub fn build_image_v2(
    base_id: &[u8; 16],
    generation: u64,
    timestamp_ms: i64,
    warnings: u64,
    dirs: &[Vec<u8>],
    records: Vec<BuildRecordV2>,
) -> Result<Vec<u8>, String> {
    if *base_id == [0u8; 16] {
        return Err("identificador de base vacío".into());
    }

    // Extensiones deduplicadas; id 0 = "".
    let mut ext_list: Vec<String> = vec![String::new()];
    let mut ext_map: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    ext_map.insert(String::new(), 0);

    // Tabla de directorios.
    let mut dirs_sec: Vec<u8> = Vec::new();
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
        let orig_off = u32::try_from(orig_blob.len()).map_err(|_| "índice demasiado grande")?;
        let fold_off = u32::try_from(fold_blob.len()).map_err(|_| "índice demasiado grande")?;
        let ext_id = match ext_map.get(&r.ext) {
            Some(id) => *id,
            None => {
                let id = u32::try_from(ext_list.len()).map_err(|_| "demasiadas extensiones")?;
                ext_list.push(r.ext.clone());
                ext_map.insert(r.ext.clone(), id);
                id
            }
        };
        orig_blob.extend_from_slice(&r.orig);
        fold_blob.extend_from_slice(&r.fold);
        rec_bytes.extend_from_slice(&r.dir_id.to_le_bytes());
        rec_bytes.extend_from_slice(&orig_off.to_le_bytes());
        rec_bytes.extend_from_slice(&(r.orig.len() as u32).to_le_bytes());
        rec_bytes.extend_from_slice(&fold_off.to_le_bytes());
        rec_bytes.extend_from_slice(&(r.fold.len() as u32).to_le_bytes());
        rec_bytes.extend_from_slice(&ext_id.to_le_bytes());
        rec_bytes.extend_from_slice(&r.flags.to_le_bytes());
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

    let mut out = Vec::with_capacity(total as usize);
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
    let body = [&dirs_sec[..], &orig_blob, &fold_blob, &ext_sec, &rec_bytes].concat();
    let crc_body = crc32fast::hash(&body);
    hdr.extend_from_slice(&crc_body.to_le_bytes());
    let mut hdr_for_crc = hdr.clone();
    hdr_for_crc.extend_from_slice(&0u32.to_le_bytes());
    hdr_for_crc.extend_from_slice(&[0u8; 8]);
    let crc_header = crc32fast::hash(&hdr_for_crc);
    hdr.extend_from_slice(&crc_header.to_le_bytes());
    hdr.extend_from_slice(&[0u8; 8]);

    out.extend_from_slice(&hdr);
    out.extend_from_slice(&dirs_sec);
    out.extend_from_slice(&orig_blob);
    out.extend_from_slice(&fold_blob);
    out.extend_from_slice(&ext_sec);
    out.extend_from_slice(&rec_bytes);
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
    fn record_roundtrip() {
        let dirs = vec![b"C:\\Usuarios\\Juan".to_vec()];
        let records = vec![BuildRecordV2 {
            dir_id: 0,
            orig: b"PL0001.pdf".to_vec(),
            fold: b"pl0001.pdf".to_vec(),
            ext: "pdf".into(),
            flags: 0,
            attrs: 0x20,
            mtime_ms: 1_700_000_000_000,
            size: 1234,
        }];
        let bytes = build_image_v2(&[1u8; 16], 1, 1_700_000_000_000, 0, &dirs, records).unwrap();
        let img = open_test(&bytes).unwrap();
        assert_eq!(img.count(), 1);
        let r0 = img.record(0);
        assert_eq!(r0.ext, "pdf");
        assert_eq!(r0.flags, 0);
        assert_eq!(img.full_path(0).unwrap(), b"C:\\Usuarios\\Juan\\PL0001.pdf");
    }

    #[test]
    fn corrupt_magic_is_rejected() {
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
        let mut bytes = build_image_v2(&[1u8; 16], 1, 0, 0, &dirs, records).unwrap();
        bytes[0] ^= 0xFF;
        let img = open_test(&bytes);
        assert!(img.is_err());
    }
}
