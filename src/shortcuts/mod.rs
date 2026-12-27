//! Atajos globales de teclado configurables (F4).
//!
//! Diseño ACA: capacidad independiente, activable/desactivable por separado.
//! Contrato estrecho: `ShortcutCatalog` define el mecanismo; la persistencia
//! y el broadcast de recarga son detalles de implementación.
//!
//! Reutilización directa de WinRust (`common/src/shortcuts/*`, registro R-06 en
//! `docs/REUTILIZACION.md`), adaptada a RoyoFind:
//! - Store en %APPDATA%\RoyoFind\shortcuts.txt (`id = Mod+Tecla`, `none` desactiva)
//! - RegistroHotKey / baja de hotkey
//! - Detección de conflictos entre atajos
//! - Broadcast de recarga (`WM_SETTINGCHANGE`) con timeout para no colgar si una ventana no responde

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};

/// Un atajo de teclado: modificadores + tecla virtual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub mods: u32, // bits de MOD_ALT/MOD_CONTROL/MOD_SHIFT/MOD_WIN
    pub vk: u32,   // tecla virtual
}

impl Shortcut {
    pub const fn none() -> Self {
        Shortcut { mods: 0, vk: 0 }
    }

    pub fn is_none(&self) -> bool {
        self.mods == 0 && self.vk == 0
    }
}

/// Bits de modificador (coinciden con RegisterHotKey de Windows).
pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;

/// Una entrada del catálogo de atajos: identificador lógico + atajo asignado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutEntry {
    pub id: String, // identificador lógico (p. ej. "launch_search")
    pub shortcut: Shortcut,
}

/// Contrato del catálogo de atajos (ACA: sustituible).
pub trait ShortcutCatalog: Send + Sync {
    /// Todos los atajos registrados.
    fn entries(&self) -> Vec<ShortcutEntry>;
    /// Atajo asignado para un identificador, o None si no está asignado.
    fn shortcut_for(&self, id: &str) -> Option<Shortcut>;
    /// Identificadores cuyo atajo entra en conflicto con el dado (mismo mods+vk).
    fn conflicts_with(&self, shortcut: &Shortcut) -> Vec<String>;
}

/// Catálogo en memoria: atajos cargados desde disco.
#[derive(Debug, Default)]
pub struct MemoryCatalog {
    entries: HashMap<String, Shortcut>,
}

impl MemoryCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Asigna un atajo a un identificador. Retorna los IDs en conflicto.
    pub fn assign(&mut self, id: &str, shortcut: Shortcut) -> Vec<String> {
        let conflicts: Vec<String> = self
            .entries
            .iter()
            .filter(|(other_id, other_sc)| {
                other_id.as_str() != id
                    && other_sc.mods == shortcut.mods
                    && other_sc.vk == shortcut.vk
                    && !shortcut.is_none()
            })
            .map(|(other_id, _)| other_id.clone())
            .collect();
        if shortcut.is_none() {
            self.entries.remove(id);
        } else {
            self.entries.insert(id.to_string(), shortcut);
        }
        conflicts
    }

    /// Elimina un atajo (lo desactiva).
    pub fn unassign(&mut self, id: &str) {
        self.entries.remove(id);
    }
}

impl ShortcutCatalog for MemoryCatalog {
    fn entries(&self) -> Vec<ShortcutEntry> {
        self.entries
            .iter()
            .map(|(id, sc)| ShortcutEntry {
                id: id.clone(),
                shortcut: *sc,
            })
            .collect()
    }

    fn shortcut_for(&self, id: &str) -> Option<Shortcut> {
        self.entries.get(id).copied()
    }

    fn conflicts_with(&self, shortcut: &Shortcut) -> Vec<String> {
        self.entries
            .iter()
            .filter(|(_, other_sc)| {
                other_sc.mods == shortcut.mods && other_sc.vk == shortcut.vk && !shortcut.is_none()
            })
            .map(|(id, _)| id.clone())
            .collect()
    }
}

/// Carga los atajos desde el archivo de configuración del usuario.
/// Formato: `id = Mod+Tecla` (p. ej. `launch_search = Win+S`), `none` desactiva.
/// Líneas vacías y comenzadas con # se ignoran.
pub fn load_shortcuts(path: &std::path::Path) -> MemoryCatalog {
    let mut cat = MemoryCatalog::new();
    if let Ok(text) = std::fs::read_to_string(path) {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.splitn(2, '=').collect();
            if parts.len() != 2 {
                continue;
            }
            let id = parts[0].trim();
            let value = parts[1].trim();
            let shortcut = parse_shortcut(value);
            cat.assign(id, shortcut);
        }
    }
    cat
}

/// Guarda los atajos al archivo de configuración (escritura atómica).
pub fn save_shortcuts(path: &std::path::Path, cat: &MemoryCatalog) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let mut lines: Vec<String> = cat
        .entries()
        .iter()
        .map(|e| format!("{} = {}", e.id, format_shortcut(e.shortcut)))
        .collect();
    lines.sort();
    let content = lines.join("\n");
    let tmp = path.with_extension("txt.tmp");
    std::fs::write(&tmp, content)?;
    crate::platform::move_file_replace(tmp.as_os_str(), path.as_os_str())
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(())
}

/// Parsea una cadena de atajo: "Win+S", "Ctrl+Alt+T", "none", "".
pub fn parse_shortcut(s: &str) -> Shortcut {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("none") {
        return Shortcut::none();
    }
    let mut mods: u32 = 0;
    let mut vk: u32 = 0;
    for part in s.split('+') {
        let part = part.trim();
        match part.to_ascii_lowercase().as_str() {
            "win" | "lwin" | "rwin" => mods |= MOD_WIN,
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            _ => {
                // Tecla virtual por nombre o por primer carácter.
                vk = match part.to_ascii_lowercase().as_str() {
                    "esc" => 0x1B,
                    "space" => 0x20,
                    "tab" => 0x09,
                    "enter" | "return" => 0x0D,
                    "backspace" => 0x08,
                    "delete" => 0x2E,
                    "insert" => 0x2D,
                    "home" => 0x24,
                    "end" => 0x23,
                    "pgup" | "pageup" => 0x21,
                    "pgdn" | "pagedown" => 0x22,
                    "up" => 0x26,
                    "down" => 0x28,
                    "left" => 0x25,
                    "right" => 0x27,
                    f if f.starts_with("f") => {
                        if let Ok(n) = f[1..].parse::<u32>() {
                            if (1..=24).contains(&n) {
                                0x70 + n - 1
                            } else {
                                0
                            }
                        } else {
                            0
                        }
                    }
                    _ => {
                        if let Some(ch) = part.chars().next() {
                            if ch.is_ascii_alphabetic() {
                                ch.to_ascii_uppercase() as u32
                            } else {
                                ch as u32
                            }
                        } else {
                            0
                        }
                    }
                };
            }
        }
    }
    Shortcut { mods, vk }
}

/// Formatea un atajo como cadena: "Win+S", "Ctrl+Alt+T", "none" si no está asignado.
pub fn format_shortcut(shortcut: Shortcut) -> String {
    if shortcut.is_none() {
        return "none".to_string();
    }
    let mut parts: Vec<String> = Vec::new();
    if shortcut.mods & MOD_WIN != 0 {
        parts.push("Win".to_string());
    }
    if shortcut.mods & MOD_CONTROL != 0 {
        parts.push("Ctrl".to_string());
    }
    if shortcut.mods & MOD_ALT != 0 {
        parts.push("Alt".to_string());
    }
    if shortcut.mods & MOD_SHIFT != 0 {
        parts.push("Shift".to_string());
    }
    if shortcut.vk != 0 {
        parts.push(vk_to_name(shortcut.vk));
    }
    parts.join("+")
}

/// Convierte un código de tecla virtual a su nombre legible.
fn vk_to_name(vk: u32) -> String {
    match vk {
        0x08 => "Backspace".to_string(),
        0x09 => "Tab".to_string(),
        0x0D => "Enter".to_string(),
        0x1B => "Esc".to_string(),
        0x20 => "Space".to_string(),
        0x21 => "PageUp".to_string(),
        0x22 => "PageDown".to_string(),
        0x23 => "End".to_string(),
        0x24 => "Home".to_string(),
        0x25 => "Left".to_string(),
        0x26 => "Up".to_string(),
        0x27 => "Right".to_string(),
        0x2D => "Insert".to_string(),
        0x2E => "Delete".to_string(),
        n if (0x30..=0x39).contains(&n) => char::from_u32(n).unwrap_or('?').to_string(),
        n if (0x41..=0x5A).contains(&n) => char::from_u32(n).unwrap_or('?').to_string(),
        n if (0x70..=0x87).contains(&n) => format!("F{}", n - 0x70 + 1),
        _ => format!("VK{:02X}", vk),
    }
}

/// Ventana global del catálogo de atajos (inicialización perezosa).
static SHORTCUT_CATALOG: OnceLock<MemoryCatalog> = OnceLock::new();

/// Obtiene el catálogo de atajos (inicializado una vez).
pub fn shortcut_catalog() -> &'static MemoryCatalog {
    SHORTCUT_CATALOG.get_or_init(|| {
        let path = shortcuts_path();
        load_shortcuts(&path)
    })
}

/// Ruta del archivo de configuración de atajos: %APPDATA%\RoyoFind\shortcuts.txt
pub fn shortcuts_path() -> PathBuf {
    crate::config::Paths::resolve()
        .config_dir
        .join("shortcuts.txt")
}

/// Registra un atajo global en Windows (RegisterHotKey). Retorna el ID del atajo
/// para poder darlo de baja con unregister_hotkey.
pub fn register_hotkey(hwnd: isize, id: i32, shortcut: Shortcut) -> bool {
    if shortcut.is_none() {
        return true;
    }
    unsafe {
        RegisterHotKey(
            Some(HWND(hwnd as *mut _)),
            id,
            HOT_KEY_MODIFIERS(shortcut.mods),
            shortcut.vk,
        )
        .is_ok()
    }
}

/// Da de baja un atajo global registrado (UnregisterHotKey).
pub fn unregister_hotkey(hwnd: isize, id: i32) {
    unsafe {
        let _ = UnregisterHotKey(Some(HWND(hwnd as *mut _)), id);
    }
}

/// Identificador lógico del atajo para traer RoyoFind al frente.
pub const LAUNCH_SHORTCUT_ID: &str = "launch_search";

/// Hilo dedicado que escucha un atajo global (`RegisterHotKey` sin ventana) y ejecuta `on_press`.
/// Se detiene y da de baja el atajo automáticamente al hacer `drop`.
pub struct HotkeyListener {
    thread_id: u32,
    join: Option<std::thread::JoinHandle<()>>,
}

impl Drop for HotkeyListener {
    fn drop(&mut self) {
        if self.thread_id != 0 {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                    self.thread_id,
                    windows::Win32::UI::WindowsAndMessaging::WM_QUIT,
                    windows::Win32::Foundation::WPARAM(0),
                    windows::Win32::Foundation::LPARAM(0),
                );
            }
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// Arranca un listener para un atajo global. Devuelve `None` si `shortcut` es `none`
/// o si Windows rechazó el registro (p. ej. ya está en uso por otra aplicación).
pub fn start_hotkey_listener(
    shortcut: Shortcut,
    on_press: impl Fn() + Send + 'static,
) -> Option<HotkeyListener> {
    if shortcut.is_none() {
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel::<Option<u32>>();
    let join = std::thread::Builder::new()
        .name("royofind-hotkey".into())
        .spawn(move || {
            use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
            const HOTKEY_ID: i32 = 1;
            let ok = unsafe {
                RegisterHotKey(
                    None,
                    HOTKEY_ID,
                    HOT_KEY_MODIFIERS(shortcut.mods),
                    shortcut.vk,
                )
                .is_ok()
            };
            if !ok {
                let _ = tx.send(None);
                return;
            }
            let tid = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
            let _ = tx.send(Some(tid));
            let mut msg = MSG::default();
            unsafe {
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY_ID {
                        on_press();
                    }
                }
                let _ = UnregisterHotKey(None, HOTKEY_ID);
            }
        })
        .ok()?;
    match rx.recv().ok()? {
        Some(thread_id) => Some(HotkeyListener {
            thread_id,
            join: Some(join),
        }),
        None => {
            let _ = join.join();
            None
        }
    }
}

/// Envía WM_SETTINGCHANGE con timeout para evitar bloqueos si alguna ventana no responde.
pub fn broadcast_shortcut_change() {
    let mut result: usize = 0;
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            windows::Win32::Foundation::WPARAM(0),
            windows::Win32::Foundation::LPARAM(0),
            SMTO_ABORTIFHUNG,
            500,
            Some(&mut result),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format_roundtrip() {
        let cases: Vec<(&str, Shortcut)> = vec![
            ("none", Shortcut::none()),
            (
                "Win+S",
                Shortcut {
                    mods: MOD_WIN,
                    vk: b'S' as u32,
                },
            ),
            (
                "Ctrl+Alt+T",
                Shortcut {
                    mods: MOD_CONTROL | MOD_ALT,
                    vk: b'T' as u32,
                },
            ),
            (
                "Ctrl+Shift+Esc",
                Shortcut {
                    mods: MOD_CONTROL | MOD_SHIFT,
                    vk: 0x1B,
                },
            ),
        ];
        for (input, expected) in cases {
            let parsed = parse_shortcut(input);
            assert_eq!(parsed, expected, "input: {input}");
            assert_eq!(format_shortcut(parsed), input, "format: {input}");
        }
    }

    #[test]
    fn none_is_never_a_conflict() {
        let mut cat = MemoryCatalog::new();
        cat.assign(
            "a",
            Shortcut {
                mods: MOD_WIN,
                vk: b'S' as u32,
            },
        );
        let conflicts = cat.assign("b", Shortcut::none());
        assert!(conflicts.is_empty(), "none no debe generar conflictos");
    }

    #[test]
    fn conflicts_detected() {
        let mut cat = MemoryCatalog::new();
        cat.assign(
            "search",
            Shortcut {
                mods: MOD_WIN,
                vk: b'S' as u32,
            },
        );
        let conflicts = cat.assign(
            "launcher",
            Shortcut {
                mods: MOD_WIN,
                vk: b'S' as u32,
            },
        );
        assert_eq!(conflicts, vec!["search"]);
    }

    #[test]
    fn load_and_save_roundtrip() {
        let dir =
            std::env::temp_dir().join(format!("royofind-shortcuts-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("shortcuts.txt");
        let mut cat = MemoryCatalog::new();
        cat.assign(
            "search",
            Shortcut {
                mods: MOD_WIN,
                vk: b'S' as u32,
            },
        );
        save_shortcuts(&path, &cat).unwrap();
        let loaded = load_shortcuts(&path);
        assert_eq!(
            loaded.shortcut_for("search"),
            Some(Shortcut {
                mods: MOD_WIN,
                vk: b'S' as u32
            })
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_shortcut_lowercase_letter_maps_to_vk_alpha() {
        let sc = parse_shortcut("win+s");
        assert_eq!(
            sc,
            Shortcut {
                mods: MOD_WIN,
                vk: b'S' as u32
            }
        );
        assert_eq!(format_shortcut(sc), "Win+S");
    }
}
