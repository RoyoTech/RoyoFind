//! Utilidades de integración: entorno temporal aislado y ejecución de `busca.exe`.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub struct Env {
    pub _td: tempfile::TempDir,
    pub root: PathBuf,
    pub perfil: PathBuf,
    pub local: PathBuf,
    pub roaming: PathBuf,
}

impl Env {
    pub fn new() -> Env {
        let td = tempfile::tempdir().expect("tempdir");
        let root = td.path().to_path_buf();
        let perfil = root.join("perfil");
        let local = root.join("local");
        let roaming = root.join("roaming");
        std::fs::create_dir_all(&perfil).unwrap();
        std::fs::create_dir_all(&local).unwrap();
        std::fs::create_dir_all(&roaming).unwrap();
        Env {
            _td: td,
            root,
            perfil,
            local,
            roaming,
        }
    }

    pub fn data_dir(&self) -> PathBuf {
        self.local.join("RoyoFind")
    }

    pub fn index_path(&self) -> PathBuf {
        self.data_dir().join("names.idx")
    }

    pub fn config_path(&self) -> PathBuf {
        self.roaming.join("RoyoFind").join("config.toml")
    }

    pub fn write_config(&self, content: &str) {
        let p = self.config_path();
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    pub fn file(&self, rel: &str, content: &[u8]) -> PathBuf {
        let p = self.perfil.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, content).unwrap();
        p
    }

    pub fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_busca"));
        c.args(args)
            .env("ROYOFIND_LOCALAPPDATA", &self.local)
            .env("ROYOFIND_APPDATA", &self.roaming)
            .env("ROYOFIND_PERFIL", &self.perfil);
        c
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.cmd(args).output().expect("ejecutar busca")
    }

    pub fn stdout(&self, args: &[&str]) -> String {
        let o = self.run(args);
        String::from_utf8_lossy(&o.stdout).to_string()
    }

    pub fn stderr(&self, args: &[&str]) -> String {
        let o = self.run(args);
        String::from_utf8_lossy(&o.stderr).to_string()
    }

    pub fn code(&self, args: &[&str]) -> i32 {
        self.run(args).status.code().unwrap_or(-1)
    }

    pub fn indexar(&self) {
        let o = self.run(&["indexar"]);
        assert!(
            o.status.success(),
            "indexar falló: {} {}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
    }

    pub fn json(&self, args: &[&str]) -> (i32, serde_json::Value) {
        let mut full = args.to_vec();
        full.push("--json");
        let o = self.run(&full);
        let code = o.status.code().unwrap_or(-1);
        let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap_or_else(|e| {
            panic!(
                "salida no JSON ({:?}): {} / stderr: {}",
                e,
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            )
        });
        (code, v)
    }

    pub fn rutas(&self, args: &[&str]) -> Vec<String> {
        let (_, v) = self.json(args);
        v["resultados"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["ruta"].as_str().unwrap().to_string())
            .collect()
    }
}

pub fn lineas(s: &str) -> Vec<&str> {
    s.lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.is_empty())
        .collect()
}

pub fn file_name_of(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}
