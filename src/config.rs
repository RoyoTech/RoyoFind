//! Configuración (`%APPDATA%\RoyoFind\config.toml`), rutas de datos y exclusiones.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::platform;

pub const APP_NAME: &str = "RoyoFind";
pub const INDEX_FILE: &str = "names.idx";
pub const DELTA_FILE: &str = "names.delta";
pub const LOCK_FILE: &str = "lock";
pub const STATE_FILE: &str = "estado.tmp";
pub const WINDOW_FILE: &str = "ventana.toml";

/// Exclusiones por defecto (componente o ruta relativa; sin distinguir caja).
pub const DEFAULT_EXCLUSIONS: &[&str] = &[
    "AppData",
    ".git",
    "node_modules",
    "target",
    "vendor",
    ".venv",
    ".rustup",
    ".cargo",
    ".cache",
    ".npm",
    ".bun",
    "$Recycle.Bin",
    "System Volume Information",
    "Temp",
    "AppData\\Local\\Temp",
    "Cache",
    "Code Cache",
    "GPUCache",
    "cache2",
];

/// Reglas que se aplican siempre, aunque la config las quite.
const ALWAYS_RELATIVE: &[&str] = &[".pi\\engineering-team\\worktrees"];

#[derive(Debug, Clone)]
pub struct Paths {
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub config_path: PathBuf,
    pub ventana_path: PathBuf,
    pub profile: PathBuf,
    pub real_data_dir: PathBuf,
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

impl Paths {
    /// Resuelve las rutas del usuario. Variables de prueba `ROYOFIND_LOCALAPPDATA`,
    /// `ROYOFIND_APPDATA` y `ROYOFIND_PERFIL` permiten aislar tests y benchmark.
    pub fn resolve() -> Paths {
        let local = env_path("ROYOFIND_LOCALAPPDATA")
            .or_else(|| env_path("LOCALAPPDATA"))
            .unwrap_or_else(|| PathBuf::from("C:\\"));
        let roaming = env_path("ROYOFIND_APPDATA")
            .or_else(|| env_path("APPDATA"))
            .unwrap_or_else(|| local.clone());
        let profile = env_path("ROYOFIND_PERFIL")
            .or_else(|| env_path("USERPROFILE"))
            .unwrap_or_else(|| PathBuf::from("C:\\"));
        let real_local = env_path("LOCALAPPDATA").unwrap_or_else(|| local.clone());
        let data_dir = local.join(APP_NAME);
        let config_dir = roaming.join(APP_NAME);
        Paths {
            config_path: config_dir.join("config.toml"),
            ventana_path: data_dir.join(WINDOW_FILE),
            config_dir,
            data_dir,
            profile,
            real_data_dir: real_local.join(APP_NAME),
        }
    }

    pub fn index_path(&self) -> PathBuf {
        self.data_dir.join(INDEX_FILE)
    }
    pub fn delta_path(&self) -> PathBuf {
        self.data_dir.join(DELTA_FILE)
    }
    pub fn lock_path(&self) -> PathBuf {
        self.data_dir.join(LOCK_FILE)
    }
    pub fn state_path(&self) -> PathBuf {
        self.data_dir.join(STATE_FILE)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    #[serde(default)]
    raices_extra: Vec<String>,
    #[serde(default)]
    exclusiones: Option<Vec<String>>,
    #[serde(default)]
    extensiones: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub raices_extra: Vec<PathBuf>,
    pub exclusiones_raw: Vec<String>,
    pub extensiones: Vec<String>,
    pub origen: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            raices_extra: Vec::new(),
            exclusiones_raw: DEFAULT_EXCLUSIONS.iter().map(|s| s.to_string()).collect(),
            extensiones: Vec::new(),
            origen: None,
        }
    }
}

impl Config {
    pub fn load(paths: &Paths) -> Result<Config, String> {
        Config::load_from(&paths.config_path)
    }

    pub fn load_from(path: &Path) -> Result<Config, String> {
        if !path.exists() {
            return Ok(Config::default());
        }
        let text = std::fs::read_to_string(path).map_err(|e| {
            format!(
                "No se pudo leer la configuración «{}»: {}. Corrige el archivo o elimínalo para usar los valores por defecto.",
                path.display(),
                e
            )
        })?;
        Config::parse(&text, Some(path.to_path_buf()))
    }

    pub fn parse(text: &str, origen: Option<PathBuf>) -> Result<Config, String> {
        let raw: ConfigFile = toml::from_str(text).map_err(|e| {
            format!(
                "La configuración config.toml no es válida: {}. Revisa %APPDATA%\\RoyoFind\\config.toml; no se ha modificado el índice.",
                e.message()
            )
        })?;
        let mut extras = Vec::new();
        for entry in &raw.raices_extra {
            let p = PathBuf::from(entry);
            let norm = platform::normalize_abs(&p).ok_or_else(|| {
                format!(
                    "Raíz extra no válida en config.toml: «{}». Debe ser una ruta absoluta local (por ejemplo D:\\Proyectos); no se admiten rutas relativas, UNC ni unidades de red.",
                    entry
                )
            })?;
            if platform::drive_is_remote(&norm) {
                return Err(format!(
                    "Raíz extra no admitida en config.toml: «{}» está en una unidad de red, fuera del alcance de RoyoFind v1.",
                    entry
                ));
            }
            extras.push(norm);
        }
        let exclusiones = match raw.exclusiones {
            Some(v) => v,
            None => DEFAULT_EXCLUSIONS.iter().map(|s| s.to_string()).collect(),
        };
        let mut extensiones = Vec::new();
        for e in &raw.extensiones {
            let clean = e.trim().trim_start_matches('.').to_lowercase();
            if clean.is_empty() || clean.contains('\\') || clean.contains('/') {
                return Err(format!(
                    "Extensión no válida en config.toml: «{}». Usa extensiones sin punto, por ejemplo \"pdf\".",
                    e
                ));
            }
            if !extensiones.contains(&clean) {
                extensiones.push(clean);
            }
        }
        Ok(Config {
            raices_extra: extras,
            exclusiones_raw: exclusiones,
            extensiones,
            origen,
        })
    }

    /// Raíces efectivas: perfil + extras normalizadas, sin duplicados ni anidamientos,
    /// sin perder nunca el alcance del perfil.
    pub fn roots(&self, paths: &Paths) -> Vec<PathBuf> {
        let mut cands: Vec<PathBuf> = Vec::new();
        if let Some(p) = platform::normalize_abs(&paths.profile) {
            cands.push(p);
        }
        for e in &self.raices_extra {
            if let Some(p) = platform::normalize_abs(e) {
                cands.push(p);
            }
        }
        roots_dedupe(cands)
    }

    pub fn exclusion_set(&self, paths: &Paths) -> ExclusionSet {
        let mut abs = Vec::new();
        if let Some(d) = platform::normalize_abs(&paths.data_dir) {
            abs.push(platform::lower_path_string(&d));
        }
        if let Some(d) = platform::normalize_abs(&paths.real_data_dir) {
            abs.push(platform::lower_path_string(&d));
        }
        let mut set = ExclusionSet::from_rules(&self.exclusiones_raw, abs);
        set.add_relative_rule("AppData\\Local\\Temp");
        set
    }

    /// Etiqueta del desplegable «Buscar en:» de la GUI.
    pub fn scope_label(&self, paths: &Paths) -> String {
        let roots = self.roots(paths);
        let profile_norm = platform::normalize_abs(&paths.profile);
        let only_profile = match profile_norm {
            Some(p) => roots.len() == 1 && roots[0] == p,
            None => roots.is_empty(),
        };
        if only_profile {
            "Todo (perfil)".to_string()
        } else {
            "Todo (perfil y proyectos)".to_string()
        }
    }

    pub fn has_extension_filter(&self) -> bool {
        !self.extensiones.is_empty()
    }
}

/// Deduplica y elimina raíces anidadas conservando las de menor profundidad.
pub fn roots_dedupe(mut cands: Vec<PathBuf>) -> Vec<PathBuf> {
    cands.sort_by_key(|p| p.components().count());
    let mut kept: Vec<(String, PathBuf)> = Vec::new();
    for p in cands {
        let low = platform::lower_path_string(&p);
        let nested = kept.iter().any(|(k, _)| {
            low == *k
                || (low.starts_with(k.as_str()) && low.as_bytes().get(k.len()) == Some(&b'\\'))
        });
        if !nested {
            kept.push((low, p));
        }
    }
    kept.into_iter().map(|(_, p)| p).collect()
}

/// Conjunto de exclusiones por componente o ruta relativa (sin distinguir caja).
#[derive(Debug, Clone, Default)]
pub struct ExclusionSet {
    pub components: HashSet<String>,
    pub relatives: Vec<Vec<String>>,
    pub absolute_dirs: Vec<String>,
}

impl ExclusionSet {
    pub fn from_rules(rules: &[String], absolute_dirs: Vec<String>) -> ExclusionSet {
        let mut set = ExclusionSet {
            components: HashSet::new(),
            relatives: Vec::new(),
            absolute_dirs,
        };
        for r in rules {
            set.add_rule(r);
        }
        for r in ALWAYS_RELATIVE {
            set.add_relative_rule(r);
        }
        set
    }

    pub fn add_rule(&mut self, rule: &str) {
        let parts: Vec<String> = rule
            .split(['\\', '/'])
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase())
            .collect();
        if parts.is_empty() {
            return;
        }
        if parts.len() == 1 {
            self.components.insert(parts[0].clone());
        } else {
            if !self.relatives.contains(&parts) {
                self.relatives.push(parts);
            }
        }
    }

    pub fn add_relative_rule(&mut self, rule: &str) {
        let parts: Vec<String> = rule
            .split(['\\', '/'])
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase())
            .collect();
        if parts.len() >= 2 && !self.relatives.contains(&parts) {
            self.relatives.push(parts);
        }
    }

    pub fn add_absolute_dir(&mut self, dir: &Path) {
        self.absolute_dirs.push(platform::lower_path_string(dir));
    }

    /// `comps`: componentes de la ruta desde la raíz, ya en minúsculas.
    pub fn is_excluded(&self, comps: &[String], full_lower: &str) -> bool {
        if comps.iter().any(|c| self.components.contains(c)) {
            return true;
        }
        for rule in &self.relatives {
            if rule.len() <= comps.len() && !comps.is_empty() {
                for start in 0..=(comps.len() - rule.len()) {
                    if comps[start..start + rule.len()] == rule[..] {
                        return true;
                    }
                }
            }
        }
        for abs in &self.absolute_dirs {
            if full_lower == abs
                || (full_lower.starts_with(abs.as_str())
                    && full_lower.as_bytes().get(abs.len()) == Some(&b'\\'))
            {
                return true;
            }
        }
        false
    }
}
