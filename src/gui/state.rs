//! Estado y helpers puros de la GUI (formato español, resaltado, orden, ventana).

use chrono::{Local, TimeZone};
use serde::{Deserialize, Serialize};

use crate::search::Resultado;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Todo,
    Pdf,
    Word,
    Texto,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Todo, Tab::Pdf, Tab::Word, Tab::Texto];
    pub fn label(self) -> &'static str {
        match self {
            Tab::Todo => "Todo",
            Tab::Pdf => "PDF",
            Tab::Word => "Word",
            Tab::Texto => "Texto",
        }
    }
    /// Filtro de extensión que aporta la pestaña (vacío en `Todo`).
    pub fn ext_filter(self) -> Option<&'static str> {
        match self {
            Tab::Todo => None,
            Tab::Pdf => Some("ext:pdf"),
            Tab::Word => Some("ext:doc,docx"),
            Tab::Texto => Some("ext:txt,md"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    Relevancia,
    NombreAsc,
    NombreDesc,
    TamanoAsc,
    TamanoDesc,
    FechaAsc,
    FechaDesc,
}

impl SortMode {
    pub const ALL: [SortMode; 7] = [
        SortMode::Relevancia,
        SortMode::NombreAsc,
        SortMode::NombreDesc,
        SortMode::TamanoAsc,
        SortMode::TamanoDesc,
        SortMode::FechaAsc,
        SortMode::FechaDesc,
    ];
    pub fn label(self) -> &'static str {
        match self {
            SortMode::Relevancia => "Relevancia",
            SortMode::NombreAsc => "Nombre (A–Z)",
            SortMode::NombreDesc => "Nombre (Z–A)",
            SortMode::TamanoAsc => "Tamaño (menor primero)",
            SortMode::TamanoDesc => "Tamaño (mayor primero)",
            SortMode::FechaAsc => "Modificado (más antiguo)",
            SortMode::FechaDesc => "Modificado (más reciente)",
        }
    }
}

/// Ordena resultados con desempate estable (ruta plegada/bytes originales vía ruta).
pub fn sort_results(results: &mut [Resultado], mode: SortMode) {
    match mode {
        SortMode::Relevancia => {}
        SortMode::NombreAsc => results.sort_by(|a, b| {
            a.nombre
                .to_lowercase()
                .cmp(&b.nombre.to_lowercase())
                .then(a.ruta.to_lowercase().cmp(&b.ruta.to_lowercase()))
                .then(a.ruta.cmp(&b.ruta))
        }),
        SortMode::NombreDesc => results.sort_by(|a, b| {
            b.nombre
                .to_lowercase()
                .cmp(&a.nombre.to_lowercase())
                .then(a.ruta.to_lowercase().cmp(&b.ruta.to_lowercase()))
                .then(a.ruta.cmp(&b.ruta))
        }),
        SortMode::TamanoAsc => results.sort_by(|a, b| {
            a.tamano_bytes
                .cmp(&b.tamano_bytes)
                .then(a.ruta.to_lowercase().cmp(&b.ruta.to_lowercase()))
                .then(a.ruta.cmp(&b.ruta))
        }),
        SortMode::TamanoDesc => results.sort_by(|a, b| {
            b.tamano_bytes
                .cmp(&a.tamano_bytes)
                .then(a.ruta.to_lowercase().cmp(&b.ruta.to_lowercase()))
                .then(a.ruta.cmp(&b.ruta))
        }),
        SortMode::FechaAsc => results.sort_by(|a, b| {
            a.modificado_ms
                .cmp(&b.modificado_ms)
                .then(a.ruta.to_lowercase().cmp(&b.ruta.to_lowercase()))
                .then(a.ruta.cmp(&b.ruta))
        }),
        SortMode::FechaDesc => results.sort_by(|a, b| {
            b.modificado_ms
                .cmp(&a.modificado_ms)
                .then(a.ruta.to_lowercase().cmp(&b.ruta.to_lowercase()))
                .then(a.ruta.cmp(&b.ruta))
        }),
    }
}

/// Formato español de tamaño: `956 KB`, `2,4 MB`, `1,2 GB`, `123 B`.
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{} B", bytes)
    } else if b < MB {
        let v = (b / KB).round() as u64;
        format!("{} KB", v)
    } else if b < GB {
        format!("{:.1} MB", b / MB).replace('.', ",")
    } else {
        format!("{:.1} GB", b / GB).replace('.', ",")
    }
}

/// Miles con punto español: 520000 → `520.000`.
pub fn format_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    let len = s.len();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

pub fn format_date(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(dt) => dt.format("%d/%m/%Y").to_string(),
        None => "—".to_string(),
    }
}

pub fn format_datetime(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(dt) => dt.format("%d/%m/%Y %H:%M:%S").to_string(),
        None => "—".to_string(),
    }
}

/// Elipsis media con `…` para la carpeta contenedora.
pub fn middle_ellipsis(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars || max_chars < 5 {
        return s.to_string();
    }
    let keep = max_chars - 1;
    let left = keep / 2;
    let right = keep - left;
    let mut out = String::new();
    out.extend(chars[..left].iter());
    out.push('…');
    out.extend(chars[chars.len() - right..].iter());
    out
}

/// Pie: `Mostrando N de M · Doble clic para abrir`.
pub fn footer_mostrando(shown: usize, total: u64) -> String {
    format!("Mostrando {} de {} · Doble clic para abrir", shown, total)
}

/// Pie derecho: `Índice al día · 520.000 archivos`.
pub fn footer_al_dia(total_index: u64) -> String {
    format!("Índice al día · {} archivos", format_thousands(total_index))
}

pub fn footer_actualizando() -> &'static str {
    "Actualizando índice…"
}

pub fn preparando_texto(encontrados: u64) -> String {
    format!(
        "Preparando el índice… {} archivos encontrados",
        format_thousands(encontrados)
    )
}

/// Consulta efectiva que se envía al motor: texto del usuario + pestaña + raíz elegida.
pub fn effective_query_text(user_query: &str, tab: Tab, scope_root: Option<&str>) -> String {
    let mut s = user_query.trim().to_string();
    if let Some(ext) = tab.ext_filter() {
        if !s.is_empty() {
            s.push(' ');
        }
        s.push_str(ext);
    }
    if let Some(root) = scope_root {
        if !s.is_empty() {
            s.push(' ');
        }
        s.push_str(&format!("ruta:\"{}\"", root));
    }
    s
}

/// Resaltado: rangos (bytes) del nombre original que coinciden con algún término
/// plegado de la consulta. Para filas visibles únicamente.
pub fn highlight_ranges(name: &str, folded_terms: &[String]) -> Vec<(usize, usize)> {
    if folded_terms.is_empty() {
        return Vec::new();
    }
    // Mapa carácter → rango de bytes plegados y de bytes originales.
    struct Piece {
        fold_start: usize,
        fold_end: usize,
        orig_start: usize,
        orig_end: usize,
    }
    let mut folded = String::new();
    let mut pieces: Vec<Piece> = Vec::new();
    for (orig_idx, ch) in name.char_indices() {
        let f = crate::platform::fold_str(&ch.to_string());
        let fs = folded.len();
        folded.push_str(&f);
        pieces.push(Piece {
            fold_start: fs,
            fold_end: folded.len(),
            orig_start: orig_idx,
            orig_end: orig_idx + ch.len_utf8(),
        });
    }
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for term in folded_terms {
        if term.is_empty() {
            continue;
        }
        let mut from = 0usize;
        while let Some(pos) = folded[from..].find(term.as_str()) {
            let s = from + pos;
            let e = s + term.len();
            // Proyectar el rango plegado a bytes originales.
            let mut os = None;
            let mut oe = None;
            for p in &pieces {
                if p.fold_end <= s || p.fold_start >= e {
                    continue;
                }
                if os.is_none() {
                    os = Some(p.orig_start);
                }
                oe = Some(p.orig_end);
            }
            if let (Some(a), Some(b)) = (os, oe) {
                if b > a {
                    ranges.push((a, b));
                }
            }
            from = e.max(s + 1);
            if from >= folded.len() {
                break;
            }
        }
    }
    ranges.sort();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (a, b) in ranges {
        if let Some(last) = merged.last_mut() {
            if a <= last.1 {
                last.1 = last.1.max(b);
                continue;
            }
        }
        merged.push((a, b));
    }
    merged
}

// ---------------------------------------------------------------------------
// Persistencia de ventana (`ventana.toml`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowRect {
    pub ancho: f32,
    pub alto: f32,
    pub x: f32,
    pub y: f32,
}

pub const DEFAULT_RECT: WindowRect = WindowRect {
    ancho: 960.0,
    alto: 640.0,
    x: 120.0,
    y: 80.0,
};

pub fn load_ventana(path: &std::path::Path) -> Option<WindowRect> {
    let text = std::fs::read_to_string(path).ok()?;
    let r: WindowRect = toml::from_str(&text).ok()?;
    if r.ancho.is_finite()
        && r.alto.is_finite()
        && r.x.is_finite()
        && r.y.is_finite()
        && r.ancho >= 100.0
        && r.alto >= 100.0
    {
        Some(r)
    } else {
        None
    }
}

pub fn save_ventana(path: &std::path::Path, r: WindowRect) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let content = format!(
        "ancho = {:.1}\nalto = {:.1}\nx = {:.1}\ny = {:.1}\n",
        r.ancho, r.alto, r.x, r.y
    );
    let tmp = path.with_extension("toml.tmp");
    if std::fs::write(&tmp, content).is_ok() {
        let _ = crate::platform::move_file_replace(tmp.as_os_str(), path.as_os_str());
    }
}

/// Ajusta la ventana al área visible del monitor (si se conoce).
pub fn clamp_rect(r: WindowRect, monitor: Option<(f32, f32)>) -> WindowRect {
    let mut out = WindowRect {
        ancho: r.ancho.clamp(860.0, 10000.0),
        alto: r.alto.clamp(560.0, 10000.0),
        x: r.x,
        y: r.y,
    };
    if let Some((mw, mh)) = monitor {
        if mw > 0.0 && mh > 0.0 {
            if out.ancho > mw {
                out.ancho = mw;
            }
            if out.alto > mh {
                out.alto = mh;
            }
            let max_x = (mw - out.ancho).max(0.0);
            let max_y = (mh - out.alto).max(0.0);
            out.x = out.x.clamp(0.0, max_x);
            out.y = out.y.clamp(0.0, max_y);
        }
    }
    out
}

/// Categoría visual de icono según extensión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Pdf,
    Word,
    Texto,
    Otro,
}

pub fn icon_kind(ext: &str) -> IconKind {
    match ext.to_lowercase().as_str() {
        "pdf" => IconKind::Pdf,
        "doc" | "docx" | "rtf" | "odt" => IconKind::Word,
        "txt" | "md" | "rst" | "log" => IconKind::Texto,
        _ => IconKind::Otro,
    }
}
