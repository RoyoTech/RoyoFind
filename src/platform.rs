//! Capa Windows: rutas WTF-8, plegado de búsqueda, atributos de archivo,
//! API Shell, portapapeles y consola. Todo el `unsafe` de FFI vive aquí.

#![allow(dead_code)]

use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE, WIN32_ERROR,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FindClose, FindFirstFileExW, FindNextFileW, GetDriveTypeW, GetFileAttributesExW,
    GetFileInformationByHandle, MoveFileExW, WriteFile, BY_HANDLE_FILE_INFORMATION,
    FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL,
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_GENERIC_READ,
    FILE_GENERIC_WRITE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FIND_FIRST_EX_FLAGS,
    FIND_FIRST_EX_LARGE_FETCH, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, OPEN_ALWAYS,
    OPEN_EXISTING, WIN32_FIND_DATAW,
};
use windows_sys::Win32::System::Com::{
    CoCreateGuid, CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED,
};
use windows_sys::Win32::System::Console::{
    AttachConsole, GetConsoleMode, GetStdHandle, WriteConsoleW, ATTACH_PARENT_PROCESS,
    STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows_sys::Win32::UI::Shell::{
    ILFree, SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteExW, SHELLEXECUTEINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub const ERROR_FILE_NOT_FOUND: u32 = 2;
pub const ERROR_PATH_NOT_FOUND: u32 = 3;
pub const ERROR_ACCESS_DENIED: u32 = 5;
pub const ERROR_NO_MORE_FILES: u32 = 18;
pub const ERROR_SHARING_VIOLATION: u32 = 32;
pub const ERROR_LOCK_VIOLATION: u32 = 33;

pub const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
pub const IO_REPARSE_TAG_SYMLINK: u32 = 0xA000_000C;
const IO_REPARSE_TAG_CLOUD: u32 = 0x9000_001A;

pub const CF_UNICODETEXT: u32 = 13;

// ---------------------------------------------------------------------------
// WTF-8 (UTF-8 generalizado que conserva surrogates aislados de UTF-16)
// ---------------------------------------------------------------------------

/// Codifica una `OsStr` de Windows (UTF-16) a WTF-8 reversible.
pub fn os_to_wtf8(s: &OsStr) -> Vec<u8> {
    let units: Vec<u16> = s.encode_wide().collect();
    let mut out = Vec::with_capacity(units.len() + 8);
    let mut i = 0;
    while i < units.len() {
        let u = units[i];
        if (0xD800..=0xDBFF).contains(&u)
            && i + 1 < units.len()
            && (0xDC00..=0xDFFF).contains(&units[i + 1])
        {
            let hi = (u as u32) - 0xD800;
            let lo = (units[i + 1] as u32) - 0xDC00;
            let cp = 0x10000 + (hi << 10) + lo;
            push_utf8(&mut out, cp);
            i += 2;
        } else {
            // Incluye surrogates aislados: se conservan en WTF-8 sin normalizar.
            push_utf8(&mut out, u as u32);
            i += 1;
        }
    }
    out
}

fn push_utf8(out: &mut Vec<u8>, cp: u32) {
    if cp < 0x80 {
        out.push(cp as u8);
    } else if cp < 0x800 {
        out.push(0xC0 | (cp >> 6) as u8);
        out.push(0x80 | (cp & 0x3F) as u8);
    } else if cp < 0x10000 {
        out.push(0xE0 | (cp >> 12) as u8);
        out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
        out.push(0x80 | (cp & 0x3F) as u8);
    } else {
        out.push(0xF0 | (cp >> 18) as u8);
        out.push(0x80 | ((cp >> 12) & 0x3F) as u8);
        out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
        out.push(0x80 | (cp & 0x3F) as u8);
    }
}

/// Decodifica WTF-8 estricto a `OsString` (UTF-16). Rechaza secuencias inválidas.
pub fn wtf8_to_os(bytes: &[u8]) -> Result<OsString, String> {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let n = bytes.len();
    while i < n {
        let b = bytes[i];
        if b < 0x80 {
            units.push(b as u16);
            i += 1;
        } else if (0xC2..=0xDF).contains(&b) {
            if i + 1 >= n || bytes[i + 1] & 0xC0 != 0x80 {
                return Err("secuencia WTF-8 inválida".into());
            }
            let cp = ((b as u32 & 0x1F) << 6) | (bytes[i + 1] as u32 & 0x3F);
            units.push(cp as u16);
            i += 2;
        } else if (0xE0..=0xEF).contains(&b) {
            if i + 2 >= n || bytes[i + 1] & 0xC0 != 0x80 || bytes[i + 2] & 0xC0 != 0x80 {
                return Err("secuencia WTF-8 inválida".into());
            }
            let cp = ((b as u32 & 0x0F) << 12)
                | ((bytes[i + 1] as u32 & 0x3F) << 6)
                | (bytes[i + 2] as u32 & 0x3F);
            if cp < 0x800 {
                return Err("secuencia WTF-8 sobrelarga".into());
            }
            units.push(cp as u16);
            i += 3;
        } else if (0xF0..=0xF4).contains(&b) {
            if i + 3 >= n
                || bytes[i + 1] & 0xC0 != 0x80
                || bytes[i + 2] & 0xC0 != 0x80
                || bytes[i + 3] & 0xC0 != 0x80
            {
                return Err("secuencia WTF-8 inválida".into());
            }
            let cp = ((b as u32 & 0x07) << 18)
                | ((bytes[i + 1] as u32 & 0x3F) << 12)
                | ((bytes[i + 2] as u32 & 0x3F) << 6)
                | (bytes[i + 3] as u32 & 0x3F);
            if !(0x10000..=0x10FFFF).contains(&cp) {
                return Err("secuencia WTF-8 fuera de rango".into());
            }
            let v = cp - 0x10000;
            units.push((0xD800 + (v >> 10)) as u16);
            units.push((0xDC00 + (v & 0x3FF)) as u16);
            i += 4;
        } else {
            return Err("byte inicial WTF-8 inválido".into());
        }
    }
    Ok(OsString::from_wide(&units))
}

/// Valida WTF-8 y ausencia de NUL sin asignar memoria (para validar blobs del índice).
pub fn validate_wtf8(bytes: &[u8]) -> Result<(), String> {
    if memchr::memchr(0, bytes).is_some() {
        return Err("NUL en blob de rutas".into());
    }
    let n = bytes.len();
    let mut i = 0usize;
    while i < n {
        // Salto rápido de tramos ASCII (8 bytes por vuelta).
        while i + 8 <= n {
            let w = u64::from_le_bytes([
                bytes[i],
                bytes[i + 1],
                bytes[i + 2],
                bytes[i + 3],
                bytes[i + 4],
                bytes[i + 5],
                bytes[i + 6],
                bytes[i + 7],
            ]);
            if w & 0x8080_8080_8080_8080 != 0 {
                break;
            }
            i += 8;
        }
        while i < n && bytes[i] < 0x80 {
            i += 1;
        }
        if i >= n {
            break;
        }
        let b = bytes[i];
        if (0xC2..=0xDF).contains(&b) {
            if i + 1 >= n || bytes[i + 1] & 0xC0 != 0x80 {
                return Err("secuencia WTF-8 inválida".into());
            }
            i += 2;
        } else if (0xE0..=0xEF).contains(&b) {
            if i + 2 >= n || bytes[i + 1] & 0xC0 != 0x80 || bytes[i + 2] & 0xC0 != 0x80 {
                return Err("secuencia WTF-8 inválida".into());
            }
            let cp = ((b as u32 & 0x0F) << 12)
                | ((bytes[i + 1] as u32 & 0x3F) << 6)
                | (bytes[i + 2] as u32 & 0x3F);
            if cp < 0x800 {
                return Err("secuencia WTF-8 sobrelarga".into());
            }
            i += 3;
        } else if (0xF0..=0xF4).contains(&b) {
            if i + 3 >= n
                || bytes[i + 1] & 0xC0 != 0x80
                || bytes[i + 2] & 0xC0 != 0x80
                || bytes[i + 3] & 0xC0 != 0x80
            {
                return Err("secuencia WTF-8 inválida".into());
            }
            let cp = ((b as u32 & 0x07) << 18)
                | ((bytes[i + 1] as u32 & 0x3F) << 12)
                | ((bytes[i + 2] as u32 & 0x3F) << 6)
                | (bytes[i + 3] as u32 & 0x3F);
            if !(0x10000..=0x10FFFF).contains(&cp) {
                return Err("secuencia WTF-8 fuera de rango".into());
            }
            i += 4;
        } else {
            return Err("byte inicial WTF-8 inválido".into());
        }
    }
    Ok(())
}

/// Cadena de presentación: UTF-16 con surrogates aislados sustituidos por U+FFFD.
pub fn display_string(s: &OsStr) -> String {
    let mut out = String::new();
    for r in char::decode_utf16(s.encode_wide()) {
        match r {
            Ok(c) => out.push(c),
            Err(_) => out.push('\u{FFFD}'),
        }
    }
    out
}

/// Plegado solo para búsqueda: minúsculas Unicode + NFKD sin marcas.
pub fn fold_os(s: &OsStr) -> String {
    let mut base = String::new();
    for r in char::decode_utf16(s.encode_wide()) {
        match r {
            Ok(c) => base.extend(c.to_lowercase()),
            Err(_) => base.push('\u{FFFD}'),
        }
    }
    base.nfkd().filter(|c| !is_combining_mark(*c)).collect()
}

/// Plegado de texto de consulta (misma función que las rutas).
pub fn fold_str(s: &str) -> String {
    let lower: String = s.chars().flat_map(|c| c.to_lowercase()).collect();
    lower.nfkd().filter(|c| !is_combining_mark(*c)).collect()
}

// ---------------------------------------------------------------------------
// Rutas largas y utilidades
// ---------------------------------------------------------------------------

/// Convierte una ruta absoluta a ruta extendida `\\?\` para las llamadas Win32.
pub fn long_path(path: &OsStr) -> Vec<u16> {
    let wide: Vec<u16> = path.encode_wide().collect();
    let mut out: Vec<u16> = Vec::with_capacity(wide.len() + 8);
    let has_prefix = wide.len() >= 4
        && wide[0] == b'\\' as u16
        && wide[1] == b'\\' as u16
        && wide[2] == b'?' as u16
        && wide[3] == b'\\' as u16;
    if has_prefix {
        out.extend_from_slice(&wide);
    } else if wide.len() >= 2 && wide[0] == b'\\' as u16 && wide[1] == b'\\' as u16 {
        out.extend_from_slice(&[
            b'\\' as u16,
            b'\\' as u16,
            b'?' as u16,
            b'\\' as u16,
            b'U' as u16,
            b'N' as u16,
            b'C' as u16,
            b'\\' as u16,
        ]);
        out.extend_from_slice(&wide[2..]);
    } else {
        out.extend_from_slice(&[b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16]);
        out.extend_from_slice(&wide);
    }
    out.push(0);
    out
}

pub fn wide_nul(s: &OsStr) -> Vec<u16> {
    let mut w: Vec<u16> = s.encode_wide().collect();
    w.push(0);
    w
}

/// Longitud de la ruta sin prefijo técnico (para comprobar límites u32).
pub fn path_len_u32(path: &OsStr) -> Option<u32> {
    let n = os_to_wtf8(path).len();
    u32::try_from(n).ok()
}

// ---------------------------------------------------------------------------
// Atributos de archivo
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct FileMeta {
    pub attrs: u32,
    pub reparse_tag: u32,
    pub size: u64,
    pub mtime_ms: i64,
    pub is_dir: bool,
}

pub fn is_cloud_reparse_tag(tag: u32) -> bool {
    // La máscara 0xFFFF_0FFF agrupa la familia Cloud (CLOUD, CLOUD_1..CLOUD_F).
    (tag & 0xFFFF_0FFF) == IO_REPARSE_TAG_CLOUD
}

/// Un directorio con reparse point se atraviesa solo si pertenece a la familia Cloud.
pub fn dir_is_traversable(attrs: u32, reparse_tag: u32) -> bool {
    if attrs & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        return true;
    }
    is_cloud_reparse_tag(reparse_tag)
}

/// Posible descarga al abrir: placeholder sin hidratar (OFFLINE / RECALL_ON_OPEN /
/// RECALL_ON_DATA_ACCESS en los atributos del directorio).
pub fn is_cloud_placeholder(attrs: u32, _reparse_tag: u32) -> bool {
    attrs
        & (FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        != 0
}

pub fn filetime_to_unix_ms(ft: windows_sys::Win32::Foundation::FILETIME) -> i64 {
    let ticks = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    const EPOCH_DIFF: u64 = 116_444_736_000_000_000;
    if ticks < EPOCH_DIFF {
        -(((EPOCH_DIFF - ticks) / 10_000) as i64)
    } else {
        ((ticks - EPOCH_DIFF) / 10_000) as i64
    }
}

fn meta_from_find_data(d: &WIN32_FIND_DATAW) -> FileMeta {
    FileMeta {
        attrs: d.dwFileAttributes,
        reparse_tag: d.dwReserved0,
        size: ((d.nFileSizeHigh as u64) << 32) | d.nFileSizeLow as u64,
        mtime_ms: filetime_to_unix_ms(d.ftLastWriteTime),
        is_dir: d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0,
    }
}

fn meta_from_attributes(
    d: &windows_sys::Win32::Storage::FileSystem::WIN32_FILE_ATTRIBUTE_DATA,
) -> FileMeta {
    FileMeta {
        attrs: d.dwFileAttributes,
        reparse_tag: 0,
        size: ((d.nFileSizeHigh as u64) << 32) | d.nFileSizeLow as u64,
        mtime_ms: filetime_to_unix_ms(d.ftLastWriteTime),
        is_dir: d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0,
    }
}

/// Metadatos vía `GetFileAttributesExW` (soporta raíces de unidad como `C:\`).
fn metadata_attrs_ex(path: &OsStr) -> Option<FileMeta> {
    let wide = long_path(path);
    unsafe {
        let mut d: windows_sys::Win32::Storage::FileSystem::WIN32_FILE_ATTRIBUTE_DATA =
            std::mem::zeroed();
        if GetFileAttributesExW(
            wide.as_ptr(),
            0, /* GetFileExInfoStandard */
            &mut d as *mut _ as *mut core::ffi::c_void,
        ) == 0
        {
            return None;
        }
        Some(meta_from_attributes(&d))
    }
}

/// Metadatos de una ruta individual sin abrir el archivo (no hidrata placeholders).
pub fn metadata_of(path: &OsStr) -> Result<Option<FileMeta>, u32> {
    let wide = long_path(path);
    unsafe {
        let mut data: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileExW(
            wide.as_ptr(),
            1, // FindExInfoBasic
            &mut data as *mut WIN32_FIND_DATAW as *mut core::ffi::c_void,
            0, // FindExSearchNameMatch
            std::ptr::null(),
            0,
        );
        if h == INVALID_HANDLE_VALUE {
            let e = GetLastError();
            if e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND || e == 21
            /* ERROR_NOT_READY */
            {
                // Las raíces de unidad (C:\) no las devuelve FindFirstFileExW; probar atributos.
                return Ok(metadata_attrs_ex(path));
            }
            return Err(e);
        }
        FindClose(h);
        Ok(Some(meta_from_find_data(&data)))
    }
}

/// Metadatos incluyendo la ortografía real del nombre en disco.
pub fn metadata_with_real_name(path: &OsStr) -> Result<Option<(FileMeta, OsString)>, u32> {
    let wide = long_path(path);
    unsafe {
        let mut data: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileExW(
            wide.as_ptr(),
            1,
            &mut data as *mut WIN32_FIND_DATAW as *mut core::ffi::c_void,
            0,
            std::ptr::null(),
            0,
        );
        if h == INVALID_HANDLE_VALUE {
            let e = GetLastError();
            if e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND || e == 21 {
                return Ok(None);
            }
            return Err(e);
        }
        FindClose(h);
        let end = data
            .cFileName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(data.cFileName.len());
        let name = OsString::from_wide(&data.cFileName[..end]);
        Ok(Some((meta_from_find_data(&data), name)))
    }
}

/// Entrada de directorio durante el recorrido.
pub struct DirEntry {
    pub name: OsString,
    pub meta: FileMeta,
}

/// Enumera un directorio con `FindFirstFileExW` + `FIND_FIRST_EX_LARGE_FETCH`.
pub fn list_dir(path: &OsStr) -> Result<Vec<DirEntry>, u32> {
    let mut pattern = long_path(path);
    // Quitar el NUL final para añadir "\*"
    pattern.pop();
    if !pattern.ends_with(&[b'\\' as u16]) {
        pattern.push(b'\\' as u16);
    }
    pattern.push(b'*' as u16);
    pattern.push(0);
    let mut out = Vec::new();
    unsafe {
        let mut data: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileExW(
            pattern.as_ptr(),
            1, // FindExInfoBasic
            &mut data as *mut WIN32_FIND_DATAW as *mut core::ffi::c_void,
            0,
            std::ptr::null(),
            FIND_FIRST_EX_LARGE_FETCH as FIND_FIRST_EX_FLAGS,
        );
        if h == INVALID_HANDLE_VALUE {
            let e = GetLastError();
            if e == ERROR_FILE_NOT_FOUND || e == ERROR_NO_MORE_FILES {
                return Ok(out);
            }
            return Err(e);
        }
        loop {
            let end = data
                .cFileName
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(data.cFileName.len());
            let name = OsString::from_wide(&data.cFileName[..end]);
            if name != "." && name != ".." {
                out.push(DirEntry {
                    name,
                    meta: meta_from_find_data(&data),
                });
            }
            if FindNextFileW(h, &mut data) == 0 {
                let e = GetLastError();
                if e != ERROR_NO_MORE_FILES {
                    FindClose(h);
                    return Err(e);
                }
                break;
            }
        }
        FindClose(h);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Identidad de archivos (revalidación tras apertura mmap)
// ---------------------------------------------------------------------------

pub fn file_identity_handle(h: HANDLE) -> Option<(u32, u64)> {
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return None;
    }
    unsafe {
        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        if GetFileInformationByHandle(h, &mut info) == 0 {
            return None;
        }
        let idx = ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64;
        Some((info.dwVolumeSerialNumber, idx))
    }
}

pub fn file_identity(path: &OsStr) -> Option<(u32, u64)> {
    let wide = long_path(path);
    unsafe {
        let h = CreateFileW(
            wide.as_ptr(),
            FILE_GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let id = file_identity_handle(h);
        CloseHandle(h);
        id
    }
}

/// Handle RAII de archivo abierto (para mmap/share-delete y para el lock).
pub struct RawHandle(pub HANDLE);

impl Drop for RawHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

impl RawHandle {
    pub fn identity(&self) -> Option<(u32, u64)> {
        file_identity_handle(self.0)
    }
    pub fn as_handle(&self) -> HANDLE {
        self.0
    }
}

/// Abre un archivo existente con lectura, share read/write/delete (compatible con rename atómico).
pub fn open_read_shared(path: &OsStr) -> Result<RawHandle, u32> {
    let wide = long_path(path);
    unsafe {
        let h = CreateFileW(
            wide.as_ptr(),
            FILE_GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return Err(GetLastError());
        }
        Ok(RawHandle(h))
    }
}

/// Crea/abre el lock de escritor exclusivo (share = 0).
pub fn open_exclusive_lock(path: &OsStr) -> Result<RawHandle, u32> {
    let wide = long_path(path);
    unsafe {
        let h = CreateFileW(
            wide.as_ptr(),
            FILE_GENERIC_READ | FILE_GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return Err(GetLastError());
        }
        Ok(RawHandle(h))
    }
}

/// Rename atómico con `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)`.
pub fn move_file_replace(src: &OsStr, dst: &OsStr) -> Result<(), u32> {
    let ws = long_path(src);
    let wd = long_path(dst);
    unsafe {
        let r = MoveFileExW(
            ws.as_ptr(),
            wd.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        );
        if r == 0 {
            Err(GetLastError())
        } else {
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------
// GUID y tiempo
// ---------------------------------------------------------------------------

pub fn new_guid_bytes() -> [u8; 16] {
    unsafe {
        let mut g = windows_sys::core::GUID {
            data1: 0,
            data2: 0,
            data3: 0,
            data4: [0; 8],
        };
        if CoCreateGuid(&mut g) == 0 {
            let mut b = [0u8; 16];
            b[0..4].copy_from_slice(&g.data1.to_le_bytes());
            b[4..6].copy_from_slice(&g.data2.to_le_bytes());
            b[6..8].copy_from_slice(&g.data3.to_le_bytes());
            b[8..16].copy_from_slice(&g.data4);
            if b.iter().any(|&x| x != 0) {
                return b;
            }
        }
    }
    // Respaldo determinista sin panic si CoCreateGuid no estuviera disponible.
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
        .hash(&mut h);
    std::process::id().hash(&mut h);
    let v = h.finish();
    let mut b = [0u8; 16];
    b[0..8].copy_from_slice(&v.to_le_bytes());
    b[8..16].copy_from_slice(&v.rotate_left(17).to_le_bytes());
    if b.iter().all(|&x| x == 0) {
        b[0] = 1;
    }
    b
}

pub fn now_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Shell: abrir archivo / revelar carpeta, portapapeles
// ---------------------------------------------------------------------------

pub fn shell_open(path: &OsStr) -> Result<(), String> {
    let verb = wide_nul(OsStr::new("open"));
    let file = wide_nul(path);
    unsafe {
        let mut sei: SHELLEXECUTEINFOW = std::mem::zeroed();
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = 0x0000_0400 /* SEE_MASK_FLAG_NO_UI */ | 0x0000_0100 /* SEE_MASK_NOASYNC */;
        sei.lpVerb = verb.as_ptr();
        sei.lpFile = file.as_ptr();
        sei.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut sei) == 0 {
            let e = GetLastError();
            return Err(format!(
                "No se pudo abrir el archivo (código {}). Comprueba que existe y que tienes permisos.",
                e
            ));
        }
    }
    Ok(())
}

pub fn shell_reveal(path: &OsStr) -> Result<(), String> {
    let wide = wide_nul(path);
    unsafe {
        let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let mut pidl: *mut windows_sys::Win32::UI::Shell::Common::ITEMIDLIST = std::ptr::null_mut();
        let mut attrs: u32 = 0;
        let hr = SHParseDisplayName(
            wide.as_ptr(),
            std::ptr::null_mut(),
            &mut pidl,
            0,
            &mut attrs,
        );
        if hr < 0 || pidl.is_null() {
            return Err(format!(
                "No se pudo localizar el archivo en el Explorador (código 0x{:08X}).",
                hr as u32
            ));
        }
        let hr2 = SHOpenFolderAndSelectItems(pidl, 0, std::ptr::null(), 0);
        ILFree(pidl);
        if hr2 < 0 {
            return Err(format!(
                "No se pudo abrir el Explorador (código 0x{:08X}).",
                hr2 as u32
            ));
        }
    }
    Ok(())
}

pub fn clipboard_set_text(text: &str) -> Result<(), String> {
    clipboard_set_wide(&text.encode_utf16().collect::<Vec<u16>>())
}

/// Copia la ruta original (UTF-16 exacto, incluidos surrogates aislados) al portapapeles.
pub fn clipboard_set_os(s: &OsStr) -> Result<(), String> {
    let units: Vec<u16> = s.encode_wide().collect();
    clipboard_set_wide(&units)
}

fn clipboard_set_wide(src: &[u16]) -> Result<(), String> {
    let mut units: Vec<u16> = src.to_vec();
    units.push(0);
    let bytes = units.len() * 2;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err("No se pudo acceder al portapapeles.".into());
        }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if h.is_null() {
            CloseClipboard();
            return Err("No se pudo reservar memoria para el portapapeles.".into());
        }
        let p = GlobalLock(h);
        if p.is_null() {
            CloseClipboard();
            return Err("No se pudo escribir en el portapapeles.".into());
        }
        std::ptr::copy_nonoverlapping(units.as_ptr() as *const u8, p as *mut u8, bytes);
        GlobalUnlock(h);
        if SetClipboardData(CF_UNICODETEXT, h).is_null() {
            CloseClipboard();
            return Err("No se pudo publicar el texto en el portapapeles.".into());
        }
        CloseClipboard();
    }
    Ok(())
}

/// Libera memoria COM (usado por SHParseDisplayName si hiciera falta).
pub fn com_task_free(p: *mut core::ffi::c_void) {
    unsafe {
        CoTaskMemFree(p);
    }
}

// ---------------------------------------------------------------------------
// Memoria y CPU del proceso
// ---------------------------------------------------------------------------

pub fn working_set_bytes() -> u64 {
    unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) == 0 {
            return 0;
        }
        pmc.WorkingSetSize as u64
    }
}

pub fn process_cpu_seconds() -> f64 {
    unsafe {
        let mut c = windows_sys::Win32::Foundation::FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut e = c;
        let mut k = c;
        let mut u = c;
        if GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) == 0 {
            return 0.0;
        }
        let kt = ((k.dwHighDateTime as u64) << 32) | k.dwLowDateTime as u64;
        let ut = ((u.dwHighDateTime as u64) << 32) | u.dwLowDateTime as u64;
        (kt + ut) as f64 / 10_000_000.0
    }
}

// ---------------------------------------------------------------------------
// Consola: escritura robusta en app GUI-subsystem con o sin consola padre
// ---------------------------------------------------------------------------

pub struct ConsoleWriter {
    handle: HANDLE,
    is_console: bool,
    owned: Option<RawHandle>,
}

impl ConsoleWriter {
    fn new(std_which: u32, try_attach: bool) -> Self {
        unsafe {
            let mut h = GetStdHandle(std_which);
            let invalid = h.is_null() || h == INVALID_HANDLE_VALUE;
            let mut owned = None;
            if invalid && try_attach {
                AttachConsole(ATTACH_PARENT_PROCESS);
                let name = wide_nul(OsStr::new("CONOUT$"));
                // Abrimos CONOUT$ con share read/write para escribir en la consola padre.
                let ch = CreateFileW(
                    name.as_ptr(),
                    FILE_GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                );
                if ch != INVALID_HANDLE_VALUE && !ch.is_null() {
                    h = ch;
                    owned = Some(RawHandle(ch));
                }
            }
            let mut mode: u32 = 0;
            let is_console =
                !h.is_null() && h != INVALID_HANDLE_VALUE && GetConsoleMode(h, &mut mode) != 0;
            ConsoleWriter {
                handle: h,
                is_console,
                owned,
            }
        }
    }

    pub fn stdout() -> Self {
        Self::new(STD_OUTPUT_HANDLE, true)
    }

    pub fn stderr() -> Self {
        Self::new(STD_ERROR_HANDLE, true)
    }

    pub fn is_console(&self) -> bool {
        self.is_console
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        let _ = &self.owned;
        if self.handle.is_null() || self.handle == INVALID_HANDLE_VALUE {
            return Ok(());
        }
        if self.is_console {
            // WriteConsoleW con conversión UTF-8 → UTF-16.
            let text = String::from_utf8_lossy(bytes);
            let units: Vec<u16> = text.encode_utf16().collect();
            let mut off = 0usize;
            while off < units.len() {
                let chunk = &units[off..];
                let n = chunk.len().min(4096) as u32;
                let mut written: u32 = 0;
                let ok = unsafe {
                    WriteConsoleW(
                        self.handle,
                        chunk.as_ptr(),
                        n,
                        &mut written,
                        std::ptr::null(),
                    )
                };
                if ok == 0 || written == 0 {
                    break;
                }
                off += written as usize;
            }
            Ok(())
        } else {
            let mut off = 0usize;
            while off < bytes.len() {
                let mut written: u32 = 0;
                let chunk = &bytes[off..];
                let n = chunk.len().min(u32::MAX as usize) as u32;
                let ok = unsafe {
                    WriteFile(
                        self.handle,
                        chunk.as_ptr(),
                        n,
                        &mut written,
                        std::ptr::null_mut(),
                    )
                };
                if ok == 0 || written == 0 {
                    return Err(io::Error::other("fallo de escritura en consola"));
                }
                off += written as usize;
            }
            Ok(())
        }
    }
}

impl Write for ConsoleWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.write_all(buf)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Utilidades de rutas
// ---------------------------------------------------------------------------

/// Normaliza una ruta absoluta local: sin separador final, componentes resueltos.
pub fn normalize_abs(path: &Path) -> Option<PathBuf> {
    let s = path.as_os_str();
    if s.is_empty() {
        return None;
    }
    let mut p = PathBuf::new();
    let mut first = true;
    for c in path.components() {
        use std::path::Component::*;
        match c {
            Prefix(pr) => {
                use std::path::Prefix::*;
                match pr.kind() {
                    Disk(_) | VerbatimDisk(_) => {
                        p.push(c.as_os_str());
                        first = false;
                    }
                    _ => return None, // UNC, VerbatimUNC, DeviceNS: fuera de alcance
                }
            }
            RootDir => {
                if first {
                    return None;
                }
                p.push(c.as_os_str());
            }
            CurDir => {}
            ParentDir => return None,
            Normal(part) => {
                if first {
                    return None; // relativa
                }
                p.push(part);
            }
        }
    }
    if p.components().count() < 2 {
        return None;
    }
    Some(p)
}

pub fn path_to_os_string(p: &Path) -> OsString {
    p.as_os_str().to_os_string()
}

/// Representación en minúsculas de la ruta para comparaciones sin distinguir caja.
pub fn lower_path_string(p: &Path) -> String {
    display_string(p.as_os_str()).to_lowercase()
}

/// Unidad de red (DRIVE_REMOTE) fuera del alcance local.
pub fn drive_is_remote(p: &Path) -> bool {
    let wide = wide_nul(p.as_os_str());
    unsafe {
        // DRIVE_REMOTE = 4
        GetDriveTypeW(wide.as_ptr()) == 4
    }
}

pub fn is_dir_attr(attrs: u32) -> bool {
    attrs & FILE_ATTRIBUTE_DIRECTORY != 0
}

pub fn is_hidden_attr(attrs: u32) -> bool {
    attrs & FILE_ATTRIBUTE_HIDDEN != 0
}

pub fn is_archive_attr(attrs: u32) -> bool {
    attrs & FILE_ATTRIBUTE_ARCHIVE != 0
}

pub type WinError = WIN32_ERROR;
