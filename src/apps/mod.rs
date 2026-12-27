//! Catálogo de aplicaciones para el lanzador rápido (F4).
//!
//! Diseño ACA: el núcleo define un contrato (`AppCatalog`) puro, sin depender
//! de COM ni del crate `windows`. La implementación que lee el Menú de Inicio
//! y el AppsFolder (Store/MSIX) vive detrás de un adapter opcional.
//!
//! Reutilización directa de WinRust (`common/src/apps/*`, registro R-05 en
//! `docs/REUTILIZACION.md`), adaptada al contrato de RoyoFind:
//! - `App` sin dependencias de Windows (nombre, row, iniciales para búsqueda)
//! - `AppCatalog` como contrato sustituible
//! - Ranking por prefijo/iniciales, igual que WinRust

use std::fmt;

/// Una aplicación descubrible: un acceso directo del Menú de Inicio o una
/// entrada del AppsFolder (Store/MSIX).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// Nombre para mostrar.
    pub name: String,
    /// Ruta o `shell:AppsFolder\<id>` que se abre al lanzar.
    pub row: String,
    /// Versión minúscula del nombre, para búsquedas.
    pub lower: String,
    /// Iniciales de cada palabra (p. ej. "visual studio code" -> "vsc").
    pub initials: String,
}

impl App {
    pub fn new(name: String, row: String) -> Self {
        let lower = crate::platform::fold_str(&name);
        let initials = initials(&lower);
        Self {
            name,
            row,
            lower,
            initials,
        }
    }

    /// Coincidencia de búsqueda: el nombre o las iniciales contienen la consulta.
    pub fn matches(&self, q: &str) -> bool {
        let ql = crate::platform::fold_str(q);
        !ql.is_empty() && (self.lower.contains(&ql) || self.initials.contains(&ql))
    }

    /// Puntuación de relevancia: 0 = exacto/iniciales, 1 = prefijo, 2 = contiene.
    pub fn score(&self, q: &str) -> Option<u8> {
        let ql = crate::platform::fold_str(q);
        if ql.is_empty() {
            return None;
        }
        if self.lower == ql || self.initials == ql {
            return Some(0);
        }
        if self.lower.starts_with(&ql) || self.initials.starts_with(&ql) {
            return Some(1);
        }
        if self.lower.contains(&ql) || self.initials.contains(&ql) {
            return Some(2);
        }
        None
    }
}

impl fmt::Display for App {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.name, self.row)
    }
}

/// Iniciales de cada palabra alfanumérica: "visual studio code" -> "vsc".
fn initials(lower: &str) -> String {
    lower
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|w| w.chars().next())
        .collect()
}

/// Contrato del catálogo de aplicaciones (ACA: interfaz bien definida,
/// sustituible, sin dependencia de Windows en el núcleo).
pub trait AppCatalog: Send + Sync {
    /// Todas las aplicaciones conocidas.
    fn apps(&self) -> Vec<App>;
    /// Aplicaciones cuyo nombre o iniciales coinciden con la consulta,
    /// ordenadas por relevancia.
    fn find_apps(&self, q: &str) -> Vec<App> {
        let mut apps: Vec<(u8, App)> = self
            .apps()
            .into_iter()
            .filter_map(|a| a.score(q).map(|s| (s, a)))
            .collect();
        apps.sort_by_key(|(s, _)| *s);
        apps.into_iter().map(|(_, a)| a).collect()
    }
}

/// Catálogo vacío: ninguna aplicación disponible (impl predeterminado para tests
/// y para sistemas sin acceso al AppsFolder).
pub struct EmptyCatalog;

impl AppCatalog for EmptyCatalog {
    fn apps(&self) -> Vec<App> {
        Vec::new()
    }
}

pub mod windows;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_matches_name_and_initials() {
        let app = App::new(
            "Visual Studio Code".into(),
            "shell:AppsFolder\\Microsoft.VisualStudioCode".into(),
        );
        assert!(app.matches("code"));
        assert!(app.matches("vsc"));
        assert!(app.matches("visual studio code"));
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

    #[test]
    fn empty_catalog_returns_nothing() {
        let cat = EmptyCatalog;
        assert!(cat.apps().is_empty());
        assert!(cat.find_apps("calc").is_empty());
    }
}
