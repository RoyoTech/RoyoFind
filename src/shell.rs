//! Apertura de archivos y carpetas con la API de Windows sobre la ruta original,
//! con revalidación de metadatos y confirmación previa ante posible descarga cloud.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::platform::{self, FileMeta};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenKind {
    Archivo,
    Carpeta,
}

#[derive(Debug, Clone)]
pub struct OpenPlan {
    pub path: PathBuf,
    pub kind: OpenKind,
    pub confirmacion: bool,
    pub aviso: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenFlowOutcome {
    /// No se invocó Shell (cancelado o ausente).
    Cancelado,
    Ausente,
    Ejecutado(Result<(), String>),
}

pub const AVISO_NUBE: &str =
    "Este archivo está en la nube y abrirlo podría descargarlo a tu equipo. ¿Quieres continuar?";

/// Decide si hace falta confirmación antes de abrir (posible descarga cloud).
pub fn plan_from_meta(
    path: &Path,
    kind: OpenKind,
    meta: &FileMeta,
    registered_cloud: bool,
) -> OpenPlan {
    let cloud_now = platform::is_cloud_placeholder(meta.attrs, meta.reparse_tag);
    let confirmacion = cloud_now || registered_cloud;
    OpenPlan {
        path: path.to_path_buf(),
        kind,
        confirmacion,
        aviso: if confirmacion {
            Some(AVISO_NUBE.to_string())
        } else {
            None
        },
    }
}

/// Revalida la ruta en disco antes de abrir.
pub fn plan_open(
    path: &Path,
    kind: OpenKind,
    registered_cloud: bool,
) -> Result<Option<OpenPlan>, String> {
    match platform::metadata_of(path.as_os_str()) {
        Ok(Some(meta)) => Ok(Some(plan_from_meta(path, kind, &meta, registered_cloud))),
        Ok(None) => Ok(None),
        Err(code) => Err(format!(
            "No se pudo comprobar «{}» (código {}). Puede que el archivo haya desaparecido o no tengas permisos.",
            path.display(),
            code
        )),
    }
}

/// Ejecuta la apertura real mediante ShellExecuteExW / SHOpenFolderAndSelectItems.
pub fn execute(path: &OsStr, kind: OpenKind) -> Result<(), String> {
    match kind {
        OpenKind::Archivo => platform::shell_open(path),
        OpenKind::Carpeta => platform::shell_reveal(path),
    }
}

/// Flujo completo con confirmación inyectable (testeable: cancelar no invoca Shell).
pub fn run_open_flow(
    path: &Path,
    kind: OpenKind,
    registered_cloud: bool,
    confirmado: bool,
    exec: &dyn Fn(&OsStr, OpenKind) -> Result<(), String>,
) -> Result<OpenFlowOutcome, String> {
    match plan_open(path, kind, registered_cloud)? {
        None => Ok(OpenFlowOutcome::Ausente),
        Some(plan) => {
            if plan.confirmacion && !confirmado {
                return Ok(OpenFlowOutcome::Cancelado);
            }
            Ok(OpenFlowOutcome::Ejecutado(exec(
                path.as_os_str(),
                plan.kind,
            )))
        }
    }
}
