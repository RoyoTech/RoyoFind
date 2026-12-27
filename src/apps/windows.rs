//! Adapter de Windows para el catálogo de aplicaciones.
//! Lee el Menú de Inicio (.lnk) e incluye infraestructura para AppsFolder
//! (Store/MSIX) vía COM, pendiente de completar con la API exacta de `windows`.
//! Detrás del contrato `AppCatalog` (ACA: sustituible, no acopla al núcleo).
//!
//! Reutilización directa de WinRust (`common/src/apps/*`, `common/src/launch/lnk.rs`),
//! adaptada a RoyoFind (sin seguir symlinks/junctions y con límite de profundidad).

use crate::apps::{App, AppCatalog};
use std::path::PathBuf;
use std::sync::OnceLock;

/// Catálogo de aplicaciones de Windows: AppsFolder (Store/MSIX) y Menú de Inicio.
#[derive(Debug)]
pub struct WindowsCatalog;

impl WindowsCatalog {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WindowsCatalog {
    fn default() -> Self {
        Self::new()
    }
}

impl AppCatalog for WindowsCatalog {
    fn apps(&self) -> Vec<App> {
        let mut apps: Vec<App> = Vec::new();

        // AppsFolder (Store/MSIX) vía COM — stub: infraestructura lista,
        // pendiente de la llamada COM exacta de `windows` 0.62.
        apps.extend(apps_folder_stub());

        // Menú de Inicio: archivos .lnk bajo Start Menu\Programs (sin seguir enlaces).
        for start_menu in start_menu_paths() {
            for entry in walk_start_menu(&start_menu, 0) {
                if let Some(app) = lnk_to_app(&entry) {
                    apps.push(app);
                }
            }
        }
        apps.sort_by(|a, b| a.lower.cmp(&b.lower).then_with(|| a.row.cmp(&b.row)));
        apps.dedup_by(|a, b| a.lower == b.lower);

        apps
    }
}

/// Placeholder para AppsFolder vía COM. Devuelve vacío hasta que se implemente
/// la llamada COM exacta (IShellApplication.NameSpace("shell:AppsFolder")).
fn apps_folder_stub() -> Vec<App> {
    Vec::new()
}

/// Rutas del Menú de Inicio (per usuario y all users).
fn start_menu_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        paths.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(program_data) = std::env::var("PROGRAMDATA") {
        paths.push(PathBuf::from(program_data).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    paths
}

const MAX_MENU_DEPTH: usize = 16;

/// Recorre recursivamente el Menú de Inicio buscando `.lnk` (sin seguir enlaces ni bucles).
fn walk_start_menu(dir: &std::path::Path, depth: usize) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if depth >= MAX_MENU_DEPTH {
        return out;
    }
    if let Ok(read_dir) = std::fs::read_dir(dir) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            match crate::platform::metadata_of(path.as_os_str()) {
                Ok(Some(meta)) if meta.is_dir => {
                    if crate::platform::dir_is_traversable(meta.attrs, meta.reparse_tag) {
                        out.extend(walk_start_menu(&path, depth + 1));
                    }
                }
                Ok(Some(_))
                    if path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("lnk")) =>
                {
                    out.push(path);
                }
                _ => {}
            }
        }
    }
    out
}

/// Convierte un archivo `.lnk` (insensible a mayúsculas) en un `App`.
fn lnk_to_app(path: &std::path::Path) -> Option<App> {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
    {
        return None;
    }
    let name = path.file_stem()?.to_string_lossy().to_string();
    let row = path.to_string_lossy().to_string();
    Some(App::new(name, row))
}

/// Ventana global del catálogo de Windows (inicialización perezosa).
static WINDOWS_CATALOG: OnceLock<WindowsCatalog> = OnceLock::new();

/// Obtiene el catálogo de Windows (inicializado una vez).
pub fn windows_catalog() -> &'static WindowsCatalog {
    WINDOWS_CATALOG.get_or_init(WindowsCatalog::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lnk_to_app_strips_extension() {
        let path = std::path::Path::new(
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Calculator.lnk",
        );
        let app = lnk_to_app(path).unwrap();
        assert_eq!(app.name, "Calculator");
        assert_eq!(app.row, path.to_string_lossy());
    }

    #[test]
    fn app_matches_case_insensitive() {
        let app = App::new("Calc".into(), "calc.exe".into());
        assert!(app.matches("CALC"));
        assert!(app.matches("calc"));
        assert!(!app.matches("excel"));
    }

    #[test]
    fn app_score_ranks_exact_first() {
        let app = App::new("Calculator".into(), "calc.exe".into());
        assert_eq!(app.score("calculator"), Some(0));
        assert_eq!(app.score("calc"), Some(1));
        assert_eq!(app.score("cul"), Some(2)); // contenido en "calculator"
        assert_eq!(app.score("zzz"), None);
    }
}
