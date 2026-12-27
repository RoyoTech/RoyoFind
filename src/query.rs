//! Parser de consultas: términos AND sobre el nombre, frases entre comillas,
//! filtros `ext:`, `-ext:`, `tamano:`, `fecha:` y `ruta:`.

use chrono::{Days, Local, NaiveDate, TimeZone};

use crate::platform::fold_str;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
}

#[derive(Debug, Clone)]
pub struct SizeFilter {
    pub cmp: Cmp,
    pub bytes: u64,
}

impl SizeFilter {
    pub fn matches(&self, size: u64) -> bool {
        match self.cmp {
            Cmp::Lt => size < self.bytes,
            Cmp::Le => size <= self.bytes,
            Cmp::Gt => size > self.bytes,
            Cmp::Ge => size >= self.bytes,
            Cmp::Eq => size == self.bytes,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DateFilter {
    pub cmp: Cmp,
    pub day_start_ms: i64,
    pub next_day_start_ms: i64,
}

impl DateFilter {
    pub fn matches(&self, mtime_ms: i64) -> bool {
        match self.cmp {
            Cmp::Eq => mtime_ms >= self.day_start_ms && mtime_ms < self.next_day_start_ms,
            Cmp::Gt => mtime_ms >= self.next_day_start_ms,
            Cmp::Ge => mtime_ms >= self.day_start_ms,
            Cmp::Lt => mtime_ms < self.day_start_ms,
            Cmp::Le => mtime_ms < self.next_day_start_ms,
        }
    }
}

/// Término de búsqueda. `needle` ya está plegado (o es el texto original en `--exacto`).
#[derive(Debug, Clone)]
pub struct Term {
    pub raw: String,
    pub needle: String,
    /// Frase contigua: siempre literal, también en modo difuso.
    pub phrase: bool,
}

#[derive(Debug, Clone)]
pub struct RutaFilter {
    pub raw: String,
    pub needle: String,
}

#[derive(Debug, Clone, Default)]
pub struct Query {
    pub exacto: bool,
    pub difuso: bool,
    pub terms: Vec<Term>,
    pub ext_include: Vec<String>,
    pub ext_exclude: Vec<String>,
    pub sizes: Vec<SizeFilter>,
    pub dates: Vec<DateFilter>,
    pub rutas: Vec<RutaFilter>,
}

impl Query {
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
            && self.ext_include.is_empty()
            && self.ext_exclude.is_empty()
            && self.sizes.is_empty()
            && self.dates.is_empty()
            && self.rutas.is_empty()
    }

    pub fn has_terms(&self) -> bool {
        !self.terms.is_empty()
    }

    /// Consulta desde texto libre (campo de la GUI o cadena única).
    pub fn parse_text(input: &str, exacto: bool, difuso: bool) -> Result<Query, String> {
        let tokens = tokenize(input, false)?;
        Query::from_tokens(tokens, exacto, difuso)
    }

    /// Consulta desde argumentos CLI: cada argumento sin comillas es un término que
    /// conserva sus espacios; con comillas se tokeniza respetando frases.
    pub fn from_cli_args(args: &[String], exacto: bool, difuso: bool) -> Result<Query, String> {
        let mut tokens: Vec<(String, bool)> = Vec::new();
        for a in args {
            if a.contains('"') {
                tokens.extend(tokenize(a, false)?);
            } else if !a.trim().is_empty() {
                tokens.push((a.to_string(), a.chars().any(|c| c.is_whitespace())));
            }
        }
        Query::from_tokens(tokens, exacto, difuso)
    }

    fn from_tokens(
        tokens: Vec<(String, bool)>,
        exacto: bool,
        difuso: bool,
    ) -> Result<Query, String> {
        let mut q = Query {
            exacto,
            difuso,
            ..Default::default()
        };
        for (tok, quoted) in tokens {
            let trimmed = tok.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some((key, val)) = trimmed.split_once(':') {
                let key_low = key.to_lowercase();
                if key_low == "-ext" {
                    q.ext_exclude.extend(parse_ext_list(val)?);
                    continue;
                } else if key_low == "ext" {
                    q.ext_include.extend(parse_ext_list(val)?);
                    continue;
                } else if key_low == "tamano" || key_low == "tamaño" {
                    q.sizes.push(parse_size(val)?);
                    continue;
                } else if key_low == "fecha" {
                    q.dates.push(parse_date(val)?);
                    continue;
                } else if key_low == "ruta" {
                    let v = val.trim();
                    if v.is_empty() {
                        return Err(
                            "El filtro ruta: necesita un valor, por ejemplo ruta:Proyectos.".into(),
                        );
                    }
                    let needle = if exacto { v.to_string() } else { fold_str(v) };
                    q.rutas.push(RutaFilter {
                        raw: v.to_string(),
                        needle,
                    });
                    continue;
                }
            }
            {
                let raw = trimmed.to_string();
                let needle = if exacto { raw.clone() } else { fold_str(&raw) };
                if needle.is_empty() {
                    return Err(format!(
                        "El término «{}» no contiene letras buscables.",
                        raw
                    ));
                }
                let multiword = raw.chars().any(|c| c.is_whitespace());
                q.terms.push(Term {
                    raw,
                    needle,
                    phrase: quoted || multiword,
                });
            }
        }
        // Elimina términos repetidos o implicados por otros (p. ej. "a a a" → "a",
        // "note notepad" → "notepad"). Evita que consultas patológicas
        // como "a a a ... ×2000" bloqueen el motor.
        q.terms = needed_terms(&q.terms);

        if q.is_empty() {
            return Err("La consulta está vacía. Escribe al menos una palabra o un filtro (por ejemplo ext:pdf).".into());
        }
        Ok(q)
    }
}

/// Elimina términos repetidos o implicados por otros términos.
/// Un término implicado es un duplicado o está contenido en otro término (sin prefijo *).
fn needed_terms(terms: &[Term]) -> Vec<Term> {
    let implied = |i: usize, t: &Term| {
        terms.iter().enumerate().any(|(j, o)| {
            j != i
                && if o.needle == t.needle && o.phrase == t.phrase {
                    j < i
                } else {
                    !t.phrase && !t.needle.starts_with('*') && o.needle.contains(&t.needle)
                }
        })
    };
    terms
        .iter()
        .enumerate()
        .filter(|(i, t)| !implied(*i, t))
        .map(|(_, t)| t.clone())
        .collect()
}

fn tokenize(input: &str, _split_plain: bool) -> Result<Vec<(String, bool)>, String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut cur_quoted = false;
    for ch in input.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                cur_quoted = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() || cur_quoted {
                    tokens.push((std::mem::take(&mut cur), cur_quoted));
                    cur_quoted = false;
                }
            }
            c => cur.push(c),
        }
    }
    if in_quotes {
        return Err("Comilla sin cerrar en la consulta. Cierra la frase con \".".into());
    }
    if !cur.is_empty() || cur_quoted {
        tokens.push((cur, cur_quoted));
    }
    Ok(tokens)
}

fn parse_ext_list(val: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for part in val.split(',') {
        let e = part.trim().trim_start_matches('.').to_lowercase();
        if e.is_empty() {
            return Err(format!(
                "Filtro de extensión no válido: «{}». Usa por ejemplo ext:pdf,docx o -ext:tmp.",
                val
            ));
        }
        if e.contains(' ') || e.contains('\\') || e.contains('/') {
            return Err(format!("Extensión no válida en el filtro: «{}».", part));
        }
        out.push(e);
    }
    Ok(out)
}

fn split_op(v: &str) -> (Cmp, &str) {
    let t = v.trim();
    if let Some(r) = t.strip_prefix(">=") {
        (Cmp::Ge, r)
    } else if let Some(r) = t.strip_prefix("<=") {
        (Cmp::Le, r)
    } else if let Some(r) = t.strip_prefix('>') {
        (Cmp::Gt, r)
    } else if let Some(r) = t.strip_prefix('<') {
        (Cmp::Lt, r)
    } else if let Some(r) = t.strip_prefix('=') {
        (Cmp::Eq, r)
    } else {
        (Cmp::Eq, t)
    }
}

fn parse_size(val: &str) -> Result<SizeFilter, String> {
    let (cmp, rest) = split_op(val);
    let t = rest.trim();
    let err = || {
        format!(
            "Filtro tamano: no válido: «{}». Usa por ejemplo tamano:>1mb, tamano:<=500kb o tamano:=1024.",
            val
        )
    };
    if t.is_empty() {
        return Err(err());
    }
    let digits_end = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    if digits_end == 0 {
        return Err(err());
    }
    let num: u64 = t[..digits_end].parse().map_err(|_| err())?;
    let unit = t[digits_end..].trim().to_lowercase();
    let mult: u64 = match unit.as_str() {
        "" | "b" => 1,
        "k" | "kb" => 1024,
        "m" | "mb" => 1024 * 1024,
        "g" | "gb" => 1024 * 1024 * 1024,
        _ => return Err(err()),
    };
    let bytes = num.checked_mul(mult).ok_or_else(|| {
        format!(
            "El tamaño de «{}» es demasiado grande. Usa un valor menor.",
            val
        )
    })?;
    Ok(SizeFilter { cmp, bytes })
}

fn local_day_ms(date: NaiveDate) -> (i64, i64) {
    let start_naive = date.and_hms_opt(0, 0, 0).unwrap_or_default();
    let next_date = date.checked_add_days(Days::new(1)).unwrap_or(date);
    let next_naive = next_date.and_hms_opt(0, 0, 0).unwrap_or(start_naive);
    let conv = |n: chrono::NaiveDateTime| -> i64 {
        Local
            .from_local_datetime(&n)
            .earliest()
            .or_else(|| Local.from_local_datetime(&n).latest())
            .map(|dt| dt.timestamp_millis())
            .unwrap_or_else(|| n.and_utc().timestamp_millis())
    };
    (conv(start_naive), conv(next_naive))
}

fn parse_date(val: &str) -> Result<DateFilter, String> {
    let (cmp, rest) = split_op(val);
    let t = rest.trim();
    let date = NaiveDate::parse_from_str(t, "%Y-%m-%d").map_err(|_| {
        format!(
            "Filtro fecha: no válido: «{}». Usa el formato AAAA-MM-DD, por ejemplo fecha:>2026-01-01.",
            val
        )
    })?;
    let (day_start_ms, next_day_start_ms) = local_day_ms(date);
    Ok(DateFilter {
        cmp,
        day_start_ms,
        next_day_start_ms,
    })
}
