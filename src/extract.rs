//! Extracción de texto de documentos para la búsqueda en contenido.
//!
//! Reutiliza directamente el motor de extracción de WinRust
//! (`common/src/extract.rs` y `common/src/extract/worksheet.rs`, commit
//! `73cb6e783443ab657b5b7c06c7522706a1bf5e4f`, licencia MIT OR Apache-2.0,
//! © 2026 Lemxy), adaptado al contrato de RoyoFind:
//! - conserva el caso original (WinRust lo pasa a minúsculas),
//! - distingue «sin texto», «ilegible» y «error» (no hay falsos negativos silenciosos),
//! - aísla cada extracción en un proceso hijo con timeout (documentos dañados no afectan al motor).
//!
//! Véase `docs/REUTILIZACION.md` (R-01) y `docs/adr/0002-reutilizacion-directa-con-adapter.md`.

use std::{
    ffi::c_void,
    fs,
    io::{Read, Write},
    os::windows::ffi::OsStrExt,
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::core::GUID;
use windows_sys::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    STGM_SHARE_DENY_NONE,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX,
};
use windows_sys::Win32::UI::Shell::SHCreateStreamOnFileEx;

// ---------------------------------------------------------------------------
// Contrato de extracción (ACA: interfaz bien definida, sustituible)
// ---------------------------------------------------------------------------

/// Resultado de extraer el texto de un archivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtractionResult {
    /// Texto extraído, con el caso original preservado (para snippets).
    Text(String),
    /// El archivo es binario o no tiene texto extraíble: no es un error.
    NoText,
    /// El documento está dañado o no se pudo leer: se reintenta en la siguiente sincronización.
    Unreadable,
    /// Error transitorio (compartición, tiempo de espera, E/S): se reintenta.
    Error(String),
}

/// Texto máximo extraído por documento (32 MiB), igual que WinRust.
const MAX_TEXT: usize = 32 << 20;
/// Tamaño máximo de archivo leído en memoria para extracción (64 MiB).
const MAX_FILE_BYTES: u64 = 64 << 20;
/// Evita hidratar archivos online-only de OneDrive/Dropbox al abrirlos (invariante #6).
const FILE_FLAG_OPEN_NO_RECALL: u32 = 0x0010_0000;

/// Lee un archivo sin hidratar placeholders cloud y respetando el tope de memoria.
fn read_no_recall(path: &str) -> Result<Vec<u8>, ExtractionResult> {
    use std::os::windows::fs::OpenOptionsExt;
    if let Ok(Some(meta)) = crate::platform::metadata_of(std::ffi::OsStr::new(path)) {
        if crate::platform::is_cloud_placeholder(meta.attrs, meta.reparse_tag) {
            return Err(ExtractionResult::NoText);
        }
        if meta.size > MAX_FILE_BYTES {
            return Err(ExtractionResult::Error(
                "archivo demasiado grande para extracción de texto".into(),
            ));
        }
    }
    let f = fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_NO_RECALL)
        .open(path)
        .map_err(|_| ExtractionResult::Unreadable)?;
    let mut data = Vec::new();
    f.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|_| ExtractionResult::Unreadable)?;
    if data.len() as u64 > MAX_FILE_BYTES {
        return Err(ExtractionResult::Error(
            "archivo demasiado grande para extracción de texto".into(),
        ));
    }
    Ok(data)
}

// ---------------------------------------------------------------------------
// Punto de entrada del proceso hijo (aislamiento de procesos)
// ---------------------------------------------------------------------------

/// El argumento que convierte a `busca` en el proceso de extracción aislada.
const EXTRACT_FILE_ARG: &str = "--extract-file";
/// Tiempo máximo de espera por extracción (20 s, igual que WinRust).
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(20);

/// Se llama al inicio de `main()`: si el proceso fue invocado con
/// `--extract-file <ruta>`, extrae y escribe el texto a stdout, luego sale.
pub fn serve_extract() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|a| a != EXTRACT_FILE_ARG) {
        return false;
    }
    let Some(path) = args.next().and_then(|p| p.into_string().ok()) else {
        std::process::exit(2);
    };
    // Evitar diálogos de fallo crítico para documentos dañados.
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    }
    match extract_one(&path) {
        ExtractionResult::Text(text) => {
            let _ = std::io::stdout().write_all(text.as_bytes());
        }
        ExtractionResult::NoText => {
            // Sin texto: salir con código 1 (como WinRust, se trata como no legible).
            std::process::exit(1);
        }
        ExtractionResult::Unreadable | ExtractionResult::Error(_) => {
            std::process::exit(1);
        }
    }
    true
}

/// Extrae un archivo en el proceso actual (usado por el proceso hijo y por tests).
fn extract_one(path: &str) -> ExtractionResult {
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let data = match read_no_recall(path) {
        Ok(d) => d,
        Err(res) => return res,
    };
    let text = match ext.as_str() {
        "docx" | "xlsx" | "pptx" => ooxml(&data),
        "pdf" | "doc" | "xls" | "ppt" => filtered(&data, path),
        _ => Some(plain(&data)),
    };
    match text {
        Some(t) if t.is_empty() => ExtractionResult::NoText,
        Some(t) => ExtractionResult::Text(t),
        None => ExtractionResult::Unreadable,
    }
}

/// Extrae el texto de un archivo, aislando la extracción en un proceso hijo con timeout.
/// El proceso hijo es el mismo `busca.exe` invocado con `--extract-file <ruta>`.
pub fn extract_isolated(path: &str) -> ExtractionResult {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(_) => {
            return ExtractionResult::Error("no se pudo obtener la ruta del ejecutable".into())
        }
    };
    let mut cmd = Command::new(&exe);
    cmd.args([EXTRACT_FILE_ARG, path])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => {
            return ExtractionResult::Error("no se pudo iniciar el proceso de extracción".into())
        }
    };
    let pipe = match child.stdout.take() {
        Some(p) => p,
        None => return ExtractionResult::Error("no se pudo abrir la tubería de salida".into()),
    };
    // Leer mientras se ejecuta: un texto largo llenaría la tubería y pararía al hijo.
    // Limitar la lectura a MAX_TEXT para evitar uso descontrolado de memoria.
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = pipe.take(MAX_TEXT as u64).read_to_end(&mut out);
        out
    });
    let end = Instant::now() + EXTRACT_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let out = match reader.join() {
        Ok(o) => o,
        Err(_) => return ExtractionResult::Error("el proceso de extracción no respondió".into()),
    };
    match status {
        Some(s) if s.success() => {
            let text = String::from_utf8_lossy(&out).into_owned();
            if text.is_empty() {
                ExtractionResult::NoText
            } else {
                ExtractionResult::Text(text)
            }
        }
        Some(_) => ExtractionResult::Unreadable, // salida 1: documento sin texto o dañado
        None => ExtractionResult::Error("tiempo de espera agotado en la extracción".into()),
    }
}

// ---------------------------------------------------------------------------
// Texto plano (UTF-8, UTF-16, página de códigos, CP1251)
// ---------------------------------------------------------------------------

/// Texto de un archivo plano, sin pasar a minúsculas (se conserva el caso original).
fn plain(data: &[u8]) -> String {
    let be = data.starts_with(b"\xfe\xff");
    if be || data.starts_with(b"\xff\xfe") {
        let unit = if be {
            u16::from_be_bytes
        } else {
            u16::from_le_bytes
        };
        let units: Vec<u16> = data[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| unit(*c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if data[..data.len().min(8192)].contains(&0) {
        return String::new(); // binario con NUL: no es texto
    }
    if let Ok(s) = std::str::from_utf8(data) {
        return s.to_string();
    }
    // No es UTF-8: decodificar con la página de códigos del sistema (sin mezclar CP1251).
    ansi(data, windows_sys::Win32::Globalization::CP_ACP)
}

fn ansi(data: &[u8], page: u32) -> String {
    let mut wide = vec![0u16; data.len()]; // una unidad por byte como máximo
    let n = unsafe {
        windows_sys::Win32::Globalization::MultiByteToWideChar(
            page,
            0,
            data.as_ptr(),
            data.len() as i32,
            wide.as_mut_ptr(),
            wide.len() as i32,
        )
    };
    String::from_utf16_lossy(&wide[..n.max(0) as usize])
}

// ---------------------------------------------------------------------------
// Office Open XML (DOCX, XLSX, PPTX) — lector propio del directorio central del ZIP
// ---------------------------------------------------------------------------

/// Extrae el texto de un documento OOXML a partir de sus bytes ZIP.
fn ooxml(zip: &[u8]) -> Option<String> {
    ooxml_with_budget(zip, MAX_TEXT)
}

fn ooxml_with_budget(zip: &[u8], mut budget: usize) -> Option<String> {
    let end = zip.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let (count, mut at) = (
        le(zip, end.checked_add(10)?, 2)?,
        le(zip, end.checked_add(16)?, 4)?,
    );
    let mut out = String::new();
    let mut parts = Vec::new();
    for _ in 0..count {
        if zip.get(at..at.checked_add(4)?)? != b"PK\x01\x02" {
            return None;
        }
        let method = le(zip, at.checked_add(10)?, 2)?;
        let size = le(zip, at.checked_add(20)?, 4)?;
        let unpacked = le(zip, at.checked_add(24)?, 4)?;
        let name_len = le(zip, at.checked_add(28)?, 2)?;
        let skip =
            le(zip, at.checked_add(30)?, 2)?.checked_add(le(zip, at.checked_add(32)?, 2)?)?;
        let local = le(zip, at.checked_add(42)?, 4)?;
        let name_start = at.checked_add(46)?;
        let name_end = name_start.checked_add(name_len)?;
        let name = std::str::from_utf8(zip.get(name_start..name_end)?).unwrap_or("");
        at = name_end.checked_add(skip)?;
        let sheet = name
            .strip_prefix("xl/worksheets/")
            .is_some_and(|n| n.ends_with(".xml") && !n.contains('/'));
        let wanted = sheet
            || name == "word/document.xml"
            || name == "xl/sharedStrings.xml"
            || (name.starts_with("ppt/slides/slide") && name.ends_with(".xml"));
        if wanted {
            parts.push((sheet, method, size, unpacked, local));
        }
    }
    // Las cadenas compartidas tienen prioridad incluso si la hoja no cabe en el presupuesto.
    parts.sort_by_key(|part| part.0);
    for (sheet, method, size, unpacked, local) in parts {
        if sheet && unpacked > budget {
            continue;
        }
        if zip.get(local..local.checked_add(4)?)? != b"PK\x03\x04" {
            return None;
        }
        let local_name = le(zip, local.checked_add(26)?, 2)?;
        let local_extra = le(zip, local.checked_add(28)?, 2)?;
        let start = local
            .checked_add(30)?
            .checked_add(local_name)?
            .checked_add(local_extra)?;
        let raw = zip.get(start..start.checked_add(size)?)?;
        let xml = match method {
            0 if raw.len() <= budget => raw.to_vec(),
            0 => return None,
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, budget).ok()?,
            _ => continue,
        };
        let left = budget.checked_sub(xml.len())?;
        budget = left;
        let xml = String::from_utf8_lossy(&xml);
        if sheet {
            worksheet::inline_text(&xml, &mut out)?;
        } else {
            strip_tags(&xml, &mut out);
        }
    }
    Some(out)
}

/// Elimina etiquetas XML; el fin de párrafo o celda se convierte en salto de línea.
fn strip_tags(xml: &str, out: &mut String) {
    for (i, piece) in xml.split('<').enumerate() {
        let (tag, text) = if i == 0 {
            ("", piece)
        } else {
            piece.split_once('>').unwrap_or((piece, ""))
        };
        if matches!(tag, "/w:p" | "/a:p" | "/si" | "w:tab/" | "w:br/") {
            out.push('\n');
        }
        out.push_str(&quick_xml::escape::unescape(text).unwrap_or_else(|_| text.into()));
    }
}

fn le(d: &[u8], at: usize, n: usize) -> Option<usize> {
    Some(
        d.get(at..at.checked_add(n)?)?
            .iter()
            .rev()
            .fold(0, |v, &b| v << 8 | b as usize),
    )
}

// ---------------------------------------------------------------------------
// PDF y Office legado a través de los filtros IFilter de Windows
// ---------------------------------------------------------------------------

/// Extrae texto de PDF/DOC/XLS/PPT mediante los filtros IFilter que Windows envía
/// con su propio indexador (Windows.Data.Pdf.dll para PDF).
fn filtered(data: &[u8], path: &str) -> Option<String> {
    // Escribir a un archivo temporal preservando la extensión para que LoadIFilter resuelva el filtro.
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_lowercase()))
        .unwrap_or_default();
    let mut tmp = tempfile::Builder::new().suffix(&ext).tempfile().ok()?;
    use std::io::Write;
    tmp.write_all(data).ok()?;
    let tmp_path = tmp.path().to_string_lossy().to_string();
    filtered_path(&tmp_path)
}

fn filtered_path(path: &str) -> Option<String> {
    const MAX_TEXT_HALF: usize = MAX_TEXT / 2;

    unsafe {
        CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32);
    }
    let mut f: *mut *const FilterVtbl = null_mut();
    let wide: Vec<u16> = Path::new(path)
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    unsafe {
        if LoadIFilter(wide.as_ptr(), null_mut(), &mut f) < 0 || f.is_null() {
            f = pdf_filter(&wide)?;
        }
    }
    if f.is_null() {
        return None;
    }
    unsafe {
        let v = &**f;
        let mut out: Vec<u16> = Vec::new();
        let mut flags = 0u32;
        let mut buf = [0u16; 4096];
        let ok = (v.init)(f, 1 | 2 | 4 | 8 | 16, 0, null_mut(), &mut flags) >= 0;
        while ok && out.len() < MAX_TEXT_HALF {
            let mut chunk = ChunkBuf([0; 32]);
            let hr = (v.get_chunk)(f, &mut chunk);
            if hr == 0x80041707u32 as i32 || hr == 0x80041708u32 as i32 {
                continue; // incrustación/enlace no disponible: solo esa sección
            }
            if hr < 0 {
                break;
            }
            if chunk.0[2] & 1 == 0 {
                continue; // no es texto
            }
            if chunk.0[1] != 0 {
                out.push(b'\n' as u16);
            }
            loop {
                let mut n = buf.len() as u32;
                if (v.get_text)(f, &mut n, buf.as_mut_ptr()) < 0
                    || n == 0
                    || out.len() >= MAX_TEXT_HALF
                {
                    break;
                }
                out.extend_from_slice(&buf[..(n as usize).min(buf.len())]);
            }
        }
        (v.release)(f);
        ok.then(|| String::from_utf16_lossy(&out))
    }
}

#[link(name = "query")]
unsafe extern "system" {
    fn LoadIFilter(
        path: *const u16,
        outer: *mut c_void,
        filter: *mut *mut *const FilterVtbl,
    ) -> i32;
}

type This = *mut *const FilterVtbl;

/// El filtro PDF de Windows recibe un flujo, no una ruta: se crea por CLSID.
unsafe fn pdf_filter(path: &[u16]) -> Option<This> {
    const CLASS: GUID = GUID::from_u128(0x6c337b26_3e38_4f98_813b_fba18bab64f5);
    const UNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
    const WITH_STREAM: GUID = GUID::from_u128(0xb824b49d_22ac_4161_ac8a_9916e8fa3f7f);
    const FILTER: GUID = GUID::from_u128(0x89bcb740_6119_101a_bcb7_00dd010655af);

    #[repr(C)]
    struct Unknown {
        query_interface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        initialize: unsafe extern "system" fn(*mut c_void, *mut c_void, u32) -> i32,
    }

    unsafe {
        let vtbl = |p: *mut c_void| &**(p as *const *const Unknown);
        let (mut object, mut init, mut filter, mut stream) =
            (null_mut(), null_mut(), null_mut(), null_mut());
        if CoCreateInstance(
            &CLASS,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &UNKNOWN,
            &mut object,
        ) < 0
        {
            return None;
        }
        if (vtbl(object).query_interface)(object, &WITH_STREAM, &mut init) >= 0 {
            if SHCreateStreamOnFileEx(
                path.as_ptr(),
                STGM_SHARE_DENY_NONE,
                0,
                0,
                null_mut(),
                &mut stream,
            ) >= 0
            {
                if (vtbl(init).initialize)(init, stream, 0) >= 0 {
                    (vtbl(object).query_interface)(object, &FILTER, &mut filter);
                }
                (vtbl(stream).release)(stream);
            }
            (vtbl(init).release)(init);
        }
        (vtbl(object).release)(object);
        (!filter.is_null()).then_some(filter as This)
    }
}

#[repr(C, align(8))]
struct ChunkBuf([u32; 32]);

#[repr(C)]
struct FilterVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(This) -> u32,
    init: unsafe extern "system" fn(This, u32, u32, *const c_void, *mut u32) -> i32,
    get_chunk: unsafe extern "system" fn(This, *mut ChunkBuf) -> i32,
    get_text: unsafe extern "system" fn(This, *mut u32, *mut u16) -> i32,
}

// ---------------------------------------------------------------------------
// Hojas de cálculo (solo celdas inlineStr, sin fórmulas)
// ---------------------------------------------------------------------------

mod worksheet;

#[cfg(test)]
mod tests {
    use super::*;

    /// Crea un ZIP minimal con una parte desflatada, como lo escribe Office.
    fn zip(name: &str, body: &[u8]) -> Vec<u8> {
        let z = miniz_oxide::deflate::compress_to_vec(body, 6);
        let le2 = |v: usize| (v as u16).to_le_bytes();
        let le4 = |v: usize| (v as u32).to_le_bytes();
        let mut out = [
            &b"PK\x03\x04"[..],
            &[0; 22],
            &le2(name.len()),
            &le2(0),
            name.as_bytes(),
            &z,
        ]
        .concat();
        let dir = out.len();
        out.extend(
            [
                &b"PK\x01\x02"[..],
                &[0; 6],
                &le2(8),
                &[0; 8],
                &le4(z.len()),
                &le4(body.len()),
                &le2(name.len()),
                &[0; 12],
                &le4(0),
                name.as_bytes(),
            ]
            .concat(),
        );
        out.extend(
            [
                &b"PK\x05\x06"[..],
                &[0; 4],
                &le2(1),
                &le2(1),
                &le4(out.len() - dir),
                &le4(dir),
                &le2(0),
            ]
            .concat(),
        );
        out
    }

    #[test]
    fn texto_plano_utf8_y_utf16() {
        assert_eq!(plain("Hola PL0001".as_bytes()), "Hola PL0001");
        assert_eq!(plain(b"\xff\xfeH\0i\0"), "Hi");
        assert_eq!(plain(b"\xfe\xff\0H\0i"), "Hi");
    }

    #[test]
    fn archivo_binario_sin_texto() {
        assert_eq!(plain(b"MZ\0\x90\x00texto"), "");
        assert_eq!(
            extract_one(
                &std::env::temp_dir()
                    .join("no-existe-xyz.bin")
                    .to_string_lossy()
            ),
            ExtractionResult::Unreadable
        );
    }

    #[test]
    fn docx_extrae_palabras_partidas_en_varias_celdas() {
        let doc = zip(
            "word/document.xml",
            "<w:p><w:r><w:t>Informe</w:t></w:r><w:r><w:t> PL0001 </w:t></w:r></w:p>".as_bytes(),
        );
        assert_eq!(ooxml(&doc).unwrap(), "Informe PL0001 \n");
        assert_eq!(ooxml(b"no es un zip"), None);
        assert_eq!(ooxml(&doc[..doc.len() - 30]), None);
    }

    #[test]
    fn xlsx_excluye_formulas_y_usa_shared_strings() {
        let shared = b"<sst><si><t>CompartidoPL0001</t></si></sst>";
        let sheet = b"<worksheet><sheetData><row><c t='inlineStr'><is><t>EnLineaPL0001</t></is></c><c><f>SUMA(A1:A9)</f><v>12345</v></c></row></sheetData></worksheet>";
        use std::io::Cursor;
        use zip::write::SimpleFileOptions;
        use zip::ZipWriter;
        let mut book = ZipWriter::new(Cursor::new(Vec::new()));
        let parts: &[(&[u8], &[u8])] = &[
            (b"xl/sharedStrings.xml", shared),
            (b"xl/worksheets/sheet1.xml", sheet),
        ];
        for (name, part) in parts {
            book.start_file(
                std::str::from_utf8(name).unwrap(),
                SimpleFileOptions::default(),
            )
            .unwrap();
            book.write_all(part).unwrap();
        }
        let zip_bytes = book.finish().unwrap().into_inner();
        assert_eq!(
            ooxml(&zip_bytes).unwrap(),
            "CompartidoPL0001\nEnLineaPL0001\n"
        );
    }

    #[test]
    fn caso_original_preservado_para_snippets() {
        let doc = zip(
            "word/document.xml",
            "<w:p><w:r><w:t>Informe PL0001</w:t></w:r></w:p>".as_bytes(),
        );
        let texto = ooxml(&doc).unwrap();
        assert!(texto.contains("Informe PL0001"), "caso original: {texto:?}");
    }

    #[test]
    fn docx_corrupto_devuelve_unreadable() {
        let doc = zip(
            "word/document.xml",
            "<w:p><w:t>Bueno</w:t></w:p>".as_bytes(),
        );
        let truncado = &doc[..doc.len() / 2];
        assert_eq!(ooxml(truncado), None);
    }
}
