//! Motor de búsqueda de nombres: scan paralelo con `memmem`, ranking determinista
//! literal > aproximado (AC-13) y proyección JSON v1.

use std::cmp::Ordering;
use std::path::PathBuf;

use memchr::memmem;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use rayon::prelude::*;
use serde::Serialize;

use crate::index::codec_v2::{cmp_joined_pair, join_dir_name};
use crate::index::store::{BaseImage, RecordMeta, Snapshot};
use crate::platform;
use crate::query::Query;

pub const JSON_VERSION: u32 = 1;
const CHUNK: usize = 8192;

#[derive(Debug, Clone, Serialize)]
pub struct Resultado {
    pub ruta: String,
    pub nombre: String,
    pub carpeta: String,
    pub extension: String,
    pub tamano_bytes: u64,
    pub modificado_ms: i64,
    pub nube: bool,
    pub coincidencia: &'static str,
    #[serde(skip)]
    pub original: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchOutput {
    pub version: u32,
    pub generacion: u64,
    pub total: u64,
    pub resultados: Vec<Resultado>,
}

impl SearchOutput {
    pub fn to_json(&self) -> String {
        let mut s = serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string());
        s.push('\n');
        s
    }
    pub fn tiene_aproximadas(&self) -> bool {
        self.resultados
            .iter()
            .any(|r| r.coincidencia == "aproximada")
    }
}

struct Hit<'a> {
    dir_fold: &'a [u8],
    name_fold: &'a [u8],
    dir_orig: &'a [u8],
    name_orig: &'a [u8],
    ext: &'a str,
    mtime_ms: i64,
    size: u64,
    cloud: bool,
    fuzzy: bool,
    class_sum: u32,
    pos_sum: u32,
    fuzzy_score: u32,
    index: usize,
    from_delta: bool,
}

fn cmp_hits(a: &Hit<'_>, b: &Hit<'_>) -> Ordering {
    a.fuzzy
        .cmp(&b.fuzzy)
        .then(a.class_sum.cmp(&b.class_sum))
        .then(a.pos_sum.cmp(&b.pos_sum))
        .then(b.fuzzy_score.cmp(&a.fuzzy_score))
        .then(a.name_fold.len().cmp(&b.name_fold.len()))
        .then(b.mtime_ms.cmp(&a.mtime_ms))
        .then_with(|| cmp_joined_pair(a.dir_fold, a.name_fold, b.dir_fold, b.name_fold))
        .then_with(|| cmp_joined_pair(a.dir_orig, a.name_orig, b.dir_orig, b.name_orig))
}

fn is_word_start(hay: &[u8], pos: usize) -> bool {
    if pos == 0 {
        return true;
    }
    let prev = hay[pos - 1];
    !(prev.is_ascii_alphanumeric() || prev >= 0x80 || prev == b'_')
}

/// Busca `needle` dentro de `(dir + sep + name)` evitando asignar salvo si cruza la barra.
#[inline]
fn path_contains(dir: &[u8], name: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if memmem::find(dir, needle).is_some() || memmem::find(name, needle).is_some() {
        return true;
    }
    // Solo si el needle podría cruzar la frontera `dir\name`.
    let joined = join_dir_name(dir, name);
    memmem::find(&joined, needle).is_some()
}

fn filters_match(rec: &RecordMeta<'_>, q: &Query) -> bool {
    if !q.ext_include.is_empty() && !q.ext_include.iter().any(|e| e == rec.ext) {
        return false;
    }
    if q.ext_exclude.iter().any(|e| e == rec.ext) {
        return false;
    }
    for f in &q.sizes {
        if !f.matches(rec.size) {
            return false;
        }
    }
    for f in &q.dates {
        if !f.matches(rec.mtime_ms) {
            return false;
        }
    }
    for r in &q.rutas {
        let needle = r.needle.as_bytes();
        let ok = if q.exacto {
            path_contains(rec.dir_orig, rec.name_orig, needle)
        } else {
            path_contains(rec.dir_fold, rec.name_fold, needle)
        };
        if !ok {
            return false;
        }
    }
    true
}

fn literal_match(rec: &RecordMeta<'_>, q: &Query) -> Option<(u32, u32)> {
    if !filters_match(rec, q) {
        return None;
    }
    let hay: &[u8] = if q.exacto {
        rec.name_orig
    } else {
        rec.name_fold
    };
    let mut class_sum = 0u32;
    let mut pos_sum = 0u32;
    for t in &q.terms {
        let needle = t.needle.as_bytes();
        if needle.is_empty() {
            continue;
        }
        let pos = memmem::find(hay, needle)?;
        let class = if hay == needle {
            0
        } else if hay.starts_with(needle) {
            1
        } else if is_word_start(hay, pos) {
            2
        } else {
            3
        };
        class_sum = class_sum.saturating_add(class);
        pos_sum = pos_sum.saturating_add(pos as u32);
    }
    Some((class_sum, pos_sum))
}

struct FuzzyPrep {
    patterns: Vec<Option<Pattern>>, // None para frases (deben ser literales)
}

impl FuzzyPrep {
    fn new(q: &Query) -> FuzzyPrep {
        let patterns = q
            .terms
            .iter()
            .map(|t| {
                if t.phrase || t.needle.is_empty() {
                    None
                } else {
                    Some(Pattern::parse(
                        &t.needle,
                        CaseMatching::Ignore,
                        Normalization::Never,
                    ))
                }
            })
            .collect();
        FuzzyPrep { patterns }
    }

    fn check(
        &self,
        rec: &RecordMeta<'_>,
        q: &Query,
        matcher: &mut Matcher,
        buf: &mut Vec<char>,
    ) -> Option<u32> {
        if !filters_match(rec, q) {
            return None;
        }
        // Descarta coincidencias literales (ya se listan como literales).
        if literal_match(rec, q).is_some() {
            return None;
        }
        // Las frases siguen siendo literales.
        for t in &q.terms {
            if t.phrase && memmem::find(rec.name_fold, t.needle.as_bytes()).is_none() {
                return None;
            }
        }
        let text = std::str::from_utf8(rec.name_fold).ok()?;
        let mut score: u32 = 0;
        for pat in self.patterns.iter().flatten() {
            let hay = Utf32Str::new(text, buf);
            let s = pat.score(hay, matcher)?;
            score = score.saturating_add(s);
        }
        Some(score)
    }
}

fn make_hit<'a>(
    rec: &RecordMeta<'a>,
    fuzzy: bool,
    class_sum: u32,
    pos_sum: u32,
    score: u32,
    from_delta: bool,
) -> Hit<'a> {
    Hit {
        dir_fold: rec.dir_fold,
        name_fold: rec.name_fold,
        dir_orig: rec.dir_orig,
        name_orig: rec.name_orig,
        ext: rec.ext,
        mtime_ms: rec.mtime_ms,
        size: rec.size,
        cloud: rec.is_cloud(),
        fuzzy,
        class_sum,
        pos_sum,
        fuzzy_score: score,
        index: rec.index,
        from_delta,
    }
}

/// Escanea una fase (literal o aproximada) en paralelo por bloques; devuelve top-K y total.
fn scan_phase<'a>(
    snap: &'a Snapshot,
    q: &Query,
    fuzzy: bool,
    limit: Option<usize>,
) -> (Vec<Hit<'a>>, u64) {
    let prep = if fuzzy { Some(FuzzyPrep::new(q)) } else { None };
    let base: &'a BaseImage = &snap.base;
    let n = base.count();
    let n_chunks = n.div_ceil(CHUNK);
    let prep_ref = &prep;
    let snap_ref = snap;
    let base_results: Vec<(Vec<Hit<'a>>, u64)> = (0..n_chunks)
        .into_par_iter()
        .map(|c| {
            let start = c * CHUNK;
            let end = (start + CHUNK).min(n);
            let mut local: Vec<Hit<'a>> = Vec::new();
            let mut count = 0u64;
            if fuzzy {
                let mut matcher = Matcher::new(Config::DEFAULT);
                let mut buf: Vec<char> = Vec::with_capacity(256);
                for i in start..end {
                    if snap_ref.is_hidden(i) {
                        continue;
                    }
                    let rec = base.record_meta(i);
                    if let Some(score) =
                        prep_ref
                            .as_ref()
                            .unwrap()
                            .check(&rec, q, &mut matcher, &mut buf)
                    {
                        count += 1;
                        local.push(make_hit(&rec, true, 0, 0, score, false));
                    }
                }
            } else {
                for i in start..end {
                    if snap_ref.is_hidden(i) {
                        continue;
                    }
                    let rec = base.record_meta(i);
                    if let Some((cl, ps)) = literal_match(&rec, q) {
                        count += 1;
                        local.push(make_hit(&rec, false, cl, ps, 0, false));
                    }
                }
            }
            (local, count)
        })
        .collect();
    let mut hits: Vec<Hit<'a>> = Vec::new();
    let mut total = 0u64;
    for (mut h, c) in base_results {
        total += c;
        hits.append(&mut h);
    }
    // Registros vivos del delta.
    if let Some(d) = &snap.delta {
        let mut local: Vec<Hit<'a>> = Vec::new();
        let mut matcher = Matcher::new(Config::DEFAULT);
        let mut buf: Vec<char> = Vec::with_capacity(256);
        for &di in &snap.delta_live {
            let rec = RecordMeta::from_v1(d.record(di));
            if fuzzy {
                if let Some(score) =
                    prep_ref
                        .as_ref()
                        .unwrap()
                        .check(&rec, q, &mut matcher, &mut buf)
                {
                    total += 1;
                    local.push(make_hit(&rec, true, 0, 0, score, true));
                }
            } else if let Some((cl, ps)) = literal_match(&rec, q) {
                total += 1;
                local.push(make_hit(&rec, false, cl, ps, 0, true));
            }
        }
        hits.append(&mut local);
    }
    // Top-K acotado: particionar sin ordenar todo, luego ordenar solo el corte.
    if let Some(k) = limit {
        let len = hits.len();
        if k == 0 {
            hits.clear();
        } else if len > k {
            hits.select_nth_unstable_by(k - 1, cmp_hits);
            hits.truncate(k);
        }
        hits.sort_by(cmp_hits);
    } else {
        hits.sort_by(cmp_hits);
    }
    (hits, total)
}

pub fn search(snap: &Snapshot, q: &Query, limit: Option<usize>) -> SearchOutput {
    let (mut hits, total_lit) = scan_phase(snap, q, false, limit);
    let mut total = total_lit;
    let allow_fuzzy = !q.exacto && (q.difuso || total_lit == 0);
    if allow_fuzzy {
        let (fz, total_fz) = scan_phase(snap, q, true, limit);
        total += total_fz;
        if !fz.is_empty() {
            hits.extend(fz);
            hits.sort_by(cmp_hits);
            if let Some(k) = limit {
                hits.truncate(k);
            }
        }
    }
    let resultados: Vec<Resultado> = hits.iter().map(materialize).collect();
    SearchOutput {
        version: JSON_VERSION,
        generacion: snap.generation,
        total,
        resultados,
    }
}

fn materialize(h: &Hit<'_>) -> Resultado {
    let orig_bytes = join_dir_name(h.dir_orig, h.name_orig);
    let orig_os = platform::wtf8_to_os(&orig_bytes).unwrap_or_default();
    let ruta = platform::display_string(&orig_os);
    let nombre = if !h.name_orig.is_empty() {
        platform::display_string(&platform::wtf8_to_os(h.name_orig).unwrap_or_default())
    } else {
        ruta.clone()
    };
    let carpeta = if !h.dir_orig.is_empty() {
        platform::display_string(&platform::wtf8_to_os(h.dir_orig).unwrap_or_default())
    } else {
        String::new()
    };
    Resultado {
        ruta,
        nombre,
        carpeta,
        extension: h.ext.to_string(),
        tamano_bytes: h.size,
        modificado_ms: h.mtime_ms,
        nube: h.cloud,
        coincidencia: if h.fuzzy { "aproximada" } else { "literal" },
        original: PathBuf::from(orig_os),
    }
}

/// Recuento de coincidencias (para estado o tests) sin materializar todo.
pub fn count_matches(snap: &Snapshot, q: &Query) -> u64 {
    let (_, a) = scan_phase(snap, q, false, Some(0));
    let mut total = a;
    if !q.exacto && (q.difuso || a == 0) {
        let (_, b) = scan_phase(snap, q, true, Some(0));
        total += b;
    }
    total
}
