//! Adapter de Windows para el catálogo de aplicaciones.
//! Lee el Menú de Inicio (.lnk) e incluye infraestructura para AppsFolder
//! (Store/MSIX) vía COM, pendiente de completar con la API exacta de `windows`.
//! Detrás del contrato `AppCatalog` (ACA: sustituible, no acopla al núcleo).
//!
//! Reutilización directa de WinRust (`common/src/apps/*`, `common/src/launch/lnk.rs`,
//! registro R-05 en `docs/REUTILIZACION.md`), adaptada a RoyoFind.
//!
//! Requiere la feature `apps` (activa el crate `windows`).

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

        // Menú de Inicio: archivos .lnk bajo Start Menu\Programs (funcional).
        for start_menu in start_menu_paths() {
            for entry in walk_start_menu(&start_menu) {
                if let Some(app) = lnk_to_app(&entry) {
                    apps.push(app);
                }
            }
        }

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

/// Recorre recursivamente el Menú de Inicio buscando .lnk.
fn walk_start_menu(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Ok(read_dir) = std::fs::read_dir(dir) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(walk_start_menu(&path));
            } else if path.extension().is_some_and(|e| e == "lnk") {
                out.push(path);
            }
        }
    }
    out
}

/// Convierte un archivo .lnk en un `App` (sin COM, parseo ligero del nombre de archivo).
fn lnk_to_app(path: &std::path::Path) -> Option<App> {
    let file_name = path.file_name()?.to_string_lossy().to_string();
    let name = file_name.strip_suffix(".lnk")?.to_string();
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
