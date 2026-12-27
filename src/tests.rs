//! Tests unitarios sintéticos (tempfile, nunca el perfil real).

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::config::{Config, ExclusionSet, Paths};
use crate::gui::state as st;
use crate::index::codec::{self, BuildRecord, IndexImage, FLAG_CLOUD, MAGIC_BASE, MAGIC_DELTA};
use crate::index::store::{self, ChangeSet, PublishHooks, SharedSnapshot};
use crate::platform::{self, FileMeta};
use crate::query::{Cmp, Query};
use crate::search::{self, SearchOutput};
use crate::shell::{self, OpenFlowOutcome, OpenKind};
use crate::walk::{self, WalkOptions};

fn rec(path: &str, size: u64, mtime: i64, cloud: bool) -> BuildRecord {
    let orig = path.as_bytes().to_vec();
    let fold = platform::fold_str(path).into_bytes();
    BuildRecord {
        orig,
        fold,
        ext: codec::extension_of(path.as_bytes()),
        flags: if cloud { FLAG_CLOUD } else { 0 },
        attrs: 0x20,
        mtime_ms: mtime,
        size,
    }
}

fn tmp_paths(td: &tempfile::TempDir) -> Paths {
    let base = td.path();
    Paths {
        data_dir: base.join("local").join("RoyoFind"),
        config_dir: base.join("roaming").join("RoyoFind"),
        config_path: base.join("roaming").join("RoyoFind").join("config.toml"),
        ventana_path: base.join("local").join("RoyoFind").join("ventana.toml"),
        profile: base.join("perfil"),
        real_data_dir: base.join("local_real").join("RoyoFind"),
    }
}

/// Construye una base nueva y devuelve el snapshot compartido (sin clones vivos extra).
fn build_index(dir: &Path, recs: Vec<BuildRecord>) -> SharedSnapshot {
    let shared = store::new_shared(None);
    let roots = vec![b"C:\\Datos".to_vec()];
    store::write_full_index(dir, recs, &roots, 0, &shared, &PublishHooks::default()).unwrap();
    shared
}

fn full(
    shared: &SharedSnapshot,
    dir: &Path,
    recs: Vec<BuildRecord>,
    hooks: &PublishHooks,
) -> Result<u64, String> {
    let roots = vec![b"C:\\Datos".to_vec()];
    let s = store::write_full_index(dir, recs, &roots, 0, shared, hooks)?;
    Ok(s.generation)
}

fn apply(shared: &SharedSnapshot, dir: &Path, cs: ChangeSet) -> Result<u64, String> {
    let s = store::apply_changes(dir, shared, cs, 0, &PublishHooks::default())?;
    Ok(s.generation)
}

fn remove_path(cs: &mut ChangeSet, path: &str) {
    let r = rec(path, 0, 0, false);
    cs.remove(&r.orig, &r.fold);
}

fn sq(shared: &SharedSnapshot, q: &str, exacto: bool, difuso: bool) -> SearchOutput {
    let snap = store::shared_get(shared).expect("snapshot");
    let parsed = Query::parse_text(q, exacto, difuso).expect("consulta válida");
    search::search(&snap, &parsed, None)
}

fn sq_json(shared: &SharedSnapshot, q: &str, exacto: bool, difuso: bool) -> String {
    sq(shared, q, exacto, difuso).to_json()
}

fn gen_of(shared: &SharedSnapshot) -> u64 {
    store::shared_get(shared).map(|s| s.generation).unwrap_or(0)
}

fn live_of(shared: &SharedSnapshot) -> u64 {
    store::shared_get(shared).map(|s| s.live_count).unwrap_or(0)
}

// ---------------------------------------------------------------------------
// WTF-8 y plegado
// ---------------------------------------------------------------------------

#[test]
fn wtf8_roundtrip_emoji_y_surrogate_aislado() {
    let s = OsString::from_wide(&[0x0041, 0xD83D, 0xDE00, 0x005C, 0xD800, 0x0062]); // A😀\D800b
    let bytes = platform::os_to_wtf8(&s);
    platform::validate_wtf8(&bytes).unwrap();
    let back = platform::wtf8_to_os(&bytes).unwrap();
    assert_eq!(back, s, "roundtrip WTF-8 exacto con surrogate aislado");
    assert!(platform::wtf8_to_os(&[0xFF, 0x00]).is_err());
    assert!(platform::validate_wtf8(&[0xE0, 0x80, 0x80]).is_err());
    let disp = platform::display_string(&s);
    assert!(disp.contains('\u{FFFD}'));
    assert!(disp.contains('😀'));
    assert!(platform::fold_os(&s).contains('\u{FFFD}'));
}

#[test]
fn plegado_minusculas_acentos_nfc_nfd_y_ene() {
    assert_eq!(platform::fold_str("Instalación"), "instalacion");
    assert_eq!(platform::fold_str("instalacion"), "instalacion");
    assert_eq!(platform::fold_str("Instalacio\u{0301}n"), "instalacion");
    assert_eq!(platform::fold_str("Ñandú"), "nandu");
    assert_eq!(platform::fold_os(std::ffi::OsStr::new("ÜBER")), "uber");
}

// ---------------------------------------------------------------------------
// Codec: roundtrip, corrupción, versión, offsets
// ---------------------------------------------------------------------------

#[test]
fn codec_roundtrip_y_validacion() {
    let td = tempfile::tempdir().unwrap();
    let dir = td.path().join("datos");
    let recs = vec![
        rec("C:\\Datos\\alpha.txt", 10, 1_700_000_000_000, false),
        rec("C:\\Datos\\sub\\PL0001.pdf", 123, 1_700_000_000_001, true),
        rec("C:\\Datos\\sub\\ñandú.jpg", 5, 1_700_000_000_002, false),
    ];
    let bytes = codec::build_image(
        MAGIC_BASE,
        &[1u8; 16],
        1,
        1_700_000_000_000,
        0,
        &[b"C:\\Datos".to_vec()],
        recs,
    )
    .unwrap();
    store::publish_file(&dir, "names.idx", &bytes, &PublishHooks::default()).unwrap();
    {
        let img = IndexImage::open(&dir.join("names.idx"), false).unwrap();
        assert_eq!(img.count(), 3);
        assert_eq!(img.record(0).name_fold, b"alpha.txt");
        let r1 = img.record(1);
        assert_eq!(r1.name_fold, b"nandu.jpg");
        assert!(
            platform::display_string(&platform::wtf8_to_os(r1.orig).unwrap())
                .ends_with("ñandú.jpg")
        );
        assert_eq!(r1.ext, "jpg");
        assert_eq!(r1.size, 5);
        assert!(!r1.is_cloud());
        let r2 = img.record(2);
        assert_eq!(r2.orig, b"C:\\Datos\\sub\\PL0001.pdf");
        assert_eq!(r2.name_fold, b"pl0001.pdf");
        assert_eq!(r2.ext, "pdf");
        assert_eq!(r2.size, 123);
        assert!(r2.is_cloud());
        assert_eq!(r2.mtime_ms, 1_700_000_000_001);
        assert_eq!(
            img.find_key(b"c:\\datos\\sub\\pl0001.pdf", b"C:\\Datos\\sub\\PL0001.pdf"),
            Ok(2)
        );
        assert!(img.find_key(b"zzz", b"C:\\Datos\\zzz").is_err());
    }
}

#[test]
fn codec_corrupto_sin_panic() {
    let td = tempfile::tempdir().unwrap();
    let dir = td.path().join("datos");
    let sh = store::new_shared(None);
    let path = dir.join("names.idx");
    let good = codec::build_image(
        MAGIC_BASE,
        &[2u8; 16],
        1,
        10,
        0,
        &[b"C:\\Datos".to_vec()],
        vec![
            rec("C:\\Datos\\a.txt", 1, 10, false),
            rec("C:\\Datos\\b.txt", 2, 20, false),
        ],
    )
    .unwrap();
    store::publish_file(&dir, "names.idx", &good, &PublishHooks::default()).unwrap();
    let h = codec::validate_image_bytes(&good).unwrap();
    // Se sueltan los mmap en proceso para poder corromper el archivo en disco.
    store::shared_set(&sh, None);
    // Truncado
    std::fs::write(&path, &good[..100]).unwrap();
    assert!(IndexImage::open(&path, false).is_err());
    // Magic roto
    let mut bad = good.clone();
    bad[0] = b'X';
    std::fs::write(&path, &bad).unwrap();
    assert!(IndexImage::open(&path, false).is_err());
    // Byte del cuerpo alterado ⇒ CRC
    let mut bad = good.clone();
    let last = bad.len() - 1;
    bad[last] ^= 0x01;
    std::fs::write(&path, &bad).unwrap();
    let e = IndexImage::open(&path, false).err().unwrap();
    assert!(e.contains("corrupto"), "{}", e);
    // Versión desconocida (con CRC de cabecera recalculado)
    let mut bad = good.clone();
    bad[8..12].copy_from_slice(&99u32.to_le_bytes());
    codec::recompute_crcs(&mut bad);
    std::fs::write(&path, &bad).unwrap();
    let e = IndexImage::open(&path, false).err().unwrap();
    assert!(e.contains("versión"), "{}", e);
    // Offset fuera de límites con CRC recalculado
    let mut bad = good.clone();
    let rec_off = h.rec_off as usize;
    bad[rec_off..rec_off + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    codec::recompute_crcs(&mut bad);
    std::fs::write(&path, &bad).unwrap();
    let e = IndexImage::open(&path, false).err().unwrap();
    assert!(e.contains("corrupto") || e.contains("límites"), "{}", e);
    // Registros desordenados con CRC recalculado
    let mut bad = good.clone();
    let r0: Vec<u8> = bad[rec_off..rec_off + 48].to_vec();
    let r1: Vec<u8> = bad[rec_off + 48..rec_off + 96].to_vec();
    bad[rec_off..rec_off + 48].copy_from_slice(&r1);
    bad[rec_off + 48..rec_off + 96].copy_from_slice(&r0);
    codec::recompute_crcs(&mut bad);
    std::fs::write(&path, &bad).unwrap();
    let e = IndexImage::open(&path, false).err().unwrap();
    assert!(
        e.contains("desordenados") || e.contains("corrupto"),
        "{}",
        e
    );
    // Archivo basura
    std::fs::write(&path, b"no soy un indice").unwrap();
    assert!(IndexImage::open(&path, false).is_err());
    // Recuperar escribiendo de nuevo
    assert_eq!(
        full(
            &sh,
            &dir,
            vec![rec("C:\\Datos\\a.txt", 1, 10, false)],
            &PublishHooks::default()
        )
        .unwrap(),
        1
    );
    assert_eq!(live_of(&sh), 1);
}

#[test]
fn codec_delta_tombstone_y_flags() {
    let base_id = [7u8; 16];
    let mut t = rec("C:\\Datos\\a.txt", 1, 10, false);
    t.flags = codec::FLAG_TOMBSTONE;
    t.ext = String::new();
    t.size = 0;
    t.mtime_ms = 0;
    t.attrs = 0;
    let doc = codec::build_image(MAGIC_DELTA, &base_id, 2, 100, 0, &[], vec![t]).unwrap();
    let h = codec::validate_image_bytes(&doc).unwrap();
    assert_eq!(&h.magic, MAGIC_DELTA);
    let mut t2 = rec("C:\\Datos\\b.txt", 1, 10, false);
    t2.flags = codec::FLAG_TOMBSTONE;
    t2.ext = String::new();
    t2.size = 0;
    t2.mtime_ms = 0;
    t2.attrs = 0;
    assert!(codec::build_image(MAGIC_BASE, &base_id, 1, 100, 0, &[], vec![t2]).is_err());
}

// ---------------------------------------------------------------------------
// Config y poda
// ---------------------------------------------------------------------------

#[test]
fn config_defaults_y_etiquetas() {
    let td = tempfile::tempdir().unwrap();
    let paths = tmp_paths(&td);
    let cfg = Config::default();
    assert_eq!(cfg.roots(&paths).len(), 1);
    assert_eq!(cfg.scope_label(&paths), "Todo (perfil)");
    let cfg2 = Config::parse("raices_extra = [\"D:\\\\Proyectos\"]\n", None).unwrap();
    assert_eq!(cfg2.roots(&paths).len(), 2);
    assert_eq!(cfg2.scope_label(&paths), "Todo (perfil y proyectos)");
    let nested = format!("{:?}", paths.profile.join("sub").join("extra"));
    let cfg3 = Config::parse(&format!("raices_extra = [{}]\n", nested), None).unwrap();
    assert_eq!(cfg3.roots(&paths).len(), 1);
    assert!(Config::parse("esto no es toml [[[", None).is_err());
    assert!(Config::parse("raices_extra = [\"relativa\\\\x\"]\n", None).is_err());
    assert!(Config::parse("raices_extra = [\"\\\\\\\\servidor\\\\share\"]\n", None).is_err());
    let cfg4 = Config::parse("extensiones = [\".PDF\", \"DOCX\"]\n", None).unwrap();
    assert_eq!(
        cfg4.extensiones,
        vec!["pdf".to_string(), "docx".to_string()]
    );
    assert!(cfg4.exclusiones_raw.iter().any(|e| e == "AppData"));
    let cfg5 = Config::parse("exclusiones = [\"solo_esto\"]\n", None).unwrap();
    assert_eq!(cfg5.exclusiones_raw, vec!["solo_esto".to_string()]);
}

#[test]
fn config_y_poda_de_exclusiones() {
    let td = tempfile::tempdir().unwrap();
    let paths = tmp_paths(&td);
    let cfg = Config::default();
    let excl = cfg.exclusion_set(&paths);
    let roots = vec![
        PathBuf::from("C:\\Users\\x"),
        PathBuf::from("C:\\Proyectos"),
    ];
    let check = |p: &str, expected: bool| {
        assert_eq!(
            walk::path_is_excluded(&PathBuf::from(p), &roots, &excl),
            expected,
            "{}",
            p
        );
    };
    for name in [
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
        "Cache",
        "Code Cache",
        "GPUCache",
        "cache2",
    ] {
        check(&format!("C:\\Users\\x\\{}", name), true);
        check(&format!("C:\\Users\\x\\{}", name.to_uppercase()), true);
    }
    check("C:\\Users\\x\\AppData\\Local\\Temp", true);
    check(
        "C:\\Proyectos\\.pi\\engineering-team\\worktrees\\run-1",
        true,
    );
    check("C:\\Users\\x\\Descargas\\foto.jpg", false);
    check("C:\\Users\\x\\Dropbox\\informe.pdf", false);
    check("C:\\Users\\x\\oculto\\.secreto", false);
    // Autoexclusión del índice (ruta absoluta)
    let local_root = paths.data_dir.parent().unwrap().to_path_buf();
    let roots2 = vec![local_root, PathBuf::from("C:\\Users\\x")];
    assert!(walk::path_is_excluded(&paths.data_dir, &roots2, &excl));
    assert!(walk::path_is_excluded(
        &paths.data_dir.join("x"),
        &roots2,
        &excl
    ));
    // Una raíz explícita dentro de Temp no se excluye a sí misma
    let mut set = ExclusionSet::default();
    set.add_rule("///");
    let mut comps = Vec::new();
    assert!(!set.is_excluded(&comps, "c:\\temp\\perfil"));
    comps.push("x".to_string());
    assert!(!set.is_excluded(&comps, "c:\\temp\\perfil\\x"));
}

#[test]
fn walker_respeta_exclusiones_extensiones_y_junction() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path().join("perfil");
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::create_dir_all(root.join("node_modules").join("pkg")).unwrap();
    std::fs::create_dir_all(root.join("target").join("debug")).unwrap();
    std::fs::create_dir_all(root.join("Descargas")).unwrap();
    std::fs::create_dir_all(root.join("externo_real")).unwrap();
    std::fs::write(root.join("docs").join("informe.pdf"), b"hola").unwrap();
    std::fs::write(root.join("docs").join("nota.txt"), b"hola").unwrap();
    std::fs::write(root.join("node_modules").join("pkg").join("x.pdf"), b"x").unwrap();
    std::fs::write(root.join("target").join("debug").join("y.pdf"), b"y").unwrap();
    std::fs::write(root.join("Descargas").join("foto.jpg"), b"zz").unwrap();
    std::fs::write(root.join("externo_real").join("unico.pdf"), b"zzz").unwrap();
    let link = root.join("enlace_junction");
    let target = root.join("externo_real");
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(&target)
        .output()
        .unwrap();
    assert!(status.status.success(), "mklink /J falló: {:?}", status);
    let paths = tmp_paths(&td);
    let mut opts = WalkOptions::from_config(
        &Config::default(),
        vec![root.clone()],
        Config::default().exclusion_set(&paths),
    );
    opts.verbose = true;
    let (records, stats) = walk::walk(&opts);
    let mut names: Vec<String> = records
        .iter()
        .map(|r| platform::display_string(&platform::wtf8_to_os(&r.orig).unwrap()))
        .collect();
    names.sort();
    assert!(names.iter().any(|n| n.ends_with("docs\\informe.pdf")));
    assert!(names.iter().any(|n| n.ends_with("docs\\nota.txt")));
    assert!(names.iter().any(|n| n.ends_with("Descargas\\foto.jpg")));
    assert!(names.iter().any(|n| n.ends_with("externo_real\\unico.pdf")));
    assert!(!names.iter().any(|n| n.contains("node_modules")));
    assert!(!names.iter().any(|n| n.contains("\\target\\")));
    assert!(
        !names.iter().any(|n| n.contains("enlace_junction")),
        "no debe seguir la junction"
    );
    assert_eq!(names.iter().filter(|n| n.ends_with("unico.pdf")).count(), 1);
    assert!(stats.pruned >= 1);
    let cfg = Config::parse("extensiones = [\"pdf\"]\n", None).unwrap();
    let opts2 = WalkOptions::from_config(&cfg, vec![root.clone()], cfg.exclusion_set(&paths));
    let (recs2, _) = walk::walk(&opts2);
    assert!(recs2.iter().all(|r| r.ext == "pdf"));
    assert!(recs2.len() >= 2);
}

#[test]
fn walker_rutas_largas_unicode_y_emojis() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path().join("perfil");
    std::fs::create_dir_all(&root).unwrap();
    let mut deep = root.clone();
    for i in 0..12 {
        deep = deep.join(format!(
            "carpeta_larga_numero_{:02}_abcdefghijklmnopqrstuvwxyz",
            i
        ));
    }
    std::fs::create_dir_all(&deep).unwrap();
    let long_file = deep.join("documento_final.pdf");
    std::fs::write(&long_file, b"x").unwrap();
    assert!(long_file.as_os_str().len() > 260);
    let emoji_name = OsString::from_wide(&[
        b'n' as u16,
        b'a' as u16,
        b'm' as u16,
        b'e' as u16,
        b'_' as u16,
        0xD83D,
        0xDE00,
        b'.' as u16,
        b't' as u16,
        b'x' as u16,
        b't' as u16,
    ]);
    std::fs::write(root.join(&emoji_name), b"y").unwrap();
    let lone_name = OsString::from_wide(&[
        0xD800,
        b'i' as u16,
        b'n' as u16,
        b'.' as u16,
        b'l' as u16,
        b'o' as u16,
        b'g' as u16,
    ]);
    std::fs::write(root.join(&lone_name), b"z").unwrap();
    let paths = tmp_paths(&td);
    let opts = WalkOptions::from_config(
        &Config::default(),
        vec![root.clone()],
        Config::default().exclusion_set(&paths),
    );
    let (records, stats) = walk::walk(&opts);
    assert_eq!(stats.skipped_long, 0);
    assert!(
        records.iter().any(|r| {
            let s = platform::display_string(&platform::wtf8_to_os(&r.orig).unwrap());
            s.ends_with("documento_final.pdf") && r.orig.len() > 260
        }),
        "debe indexar rutas > 260"
    );
    assert!(
        records
            .iter()
            .any(|r| r.orig.windows(4).any(|w| w == [0xF0, 0x9F, 0x98, 0x80])),
        "emoji en WTF-8"
    );
    assert!(
        records
            .iter()
            .any(|r| r.orig.windows(3).any(|w| w == [0xED, 0xA0, 0x80])),
        "surrogate aislado en WTF-8"
    );
    assert!(records.iter().any(|r| {
        platform::display_string(&platform::wtf8_to_os(&r.orig).unwrap())
            .contains("name_\u{1F600}.txt")
    }));
}

#[test]
fn predicado_atributos_cloud_y_enlaces() {
    use crate::platform::*;
    const REPARSE: u32 = 0x400;
    assert!(is_cloud_placeholder(0x1000, 0));
    assert!(is_cloud_placeholder(0x40000, 0));
    assert!(is_cloud_placeholder(0x400000, 0));
    assert!(!is_cloud_placeholder(0x20, 0));
    assert!(!dir_is_traversable(REPARSE, IO_REPARSE_TAG_SYMLINK));
    assert!(!dir_is_traversable(REPARSE, IO_REPARSE_TAG_MOUNT_POINT));
    assert!(dir_is_traversable(REPARSE, 0x9000001A));
    assert!(dir_is_traversable(REPARSE, 0x9000301A));
    assert!(dir_is_traversable(0x10, 0));
    assert!(!dir_is_traversable(REPARSE, 0x9000701B));
    assert!(is_cloud_reparse_tag(0x9000001A));
    assert!(is_cloud_reparse_tag(0x9000901A));
}

// ---------------------------------------------------------------------------
// Parser de consultas
// ---------------------------------------------------------------------------

#[test]
fn parser_terminos_frases_y_filtros() {
    let q = Query::parse_text("Informe \"de instalación\" ext:pdf,docx -ext:tmp tamano:>1mb fecha:>=2024-01-31 ruta:Proyectos", false, false).unwrap();
    assert_eq!(q.terms.len(), 2);
    assert_eq!(q.terms[0].needle, "informe");
    assert!(!q.terms[0].phrase);
    assert_eq!(q.terms[1].needle, "de instalacion");
    assert!(q.terms[1].phrase);
    assert_eq!(q.ext_include, vec!["pdf", "docx"]);
    assert_eq!(q.ext_exclude, vec!["tmp"]);
    assert_eq!(q.sizes.len(), 1);
    assert_eq!(q.sizes[0].cmp, Cmp::Gt);
    assert_eq!(q.sizes[0].bytes, 1024 * 1024);
    assert_eq!(q.dates.len(), 1);
    assert_eq!(q.dates[0].cmp, Cmp::Ge);
    assert_eq!(q.rutas[0].needle, "proyectos");
    assert!(!q.is_empty());
    assert!(Query::parse_text("\"sin cerrar", false, false).is_err());
    assert!(Query::parse_text("   ", false, false).is_err());
    assert!(Query::parse_text("ext:pdf", false, false)
        .unwrap()
        .terms
        .is_empty());
    assert!(Query::parse_text("\u{0301}", false, false).is_err());
    let q2 = Query::parse_text("tamano:<=500kb tamano:1024 tamano:=2gb", false, false).unwrap();
    assert_eq!(q2.sizes[0].cmp, Cmp::Le);
    assert_eq!(q2.sizes[0].bytes, 500 * 1024);
    assert_eq!(q2.sizes[1].cmp, Cmp::Eq);
    assert_eq!(q2.sizes[1].bytes, 1024);
    assert_eq!(q2.sizes[2].bytes, 2 * 1024 * 1024 * 1024);
    for bad in [
        "tamano:abc",
        "tamano:",
        "tamano:>",
        "tamano:-5",
        "tamano:1tb",
        "tamano:>99999999999999999999gb",
        "ext:",
        "-ext:",
        "fecha:2024-13-01",
        "fecha:ayer",
        "ruta:",
    ] {
        assert!(
            Query::parse_text(bad, false, false).is_err(),
            "debió fallar: {}",
            bad
        );
    }
}

#[test]
fn parser_exacto_y_fechas() {
    let q = Query::parse_text("Instalación", true, false).unwrap();
    assert_eq!(q.terms[0].needle, "Instalación");
    let q = Query::parse_text("Instalación", false, false).unwrap();
    assert_eq!(q.terms[0].needle, "instalacion");
    let q = Query::parse_text("fecha:2024-05-10", false, false).unwrap();
    let f = &q.dates[0];
    assert_eq!(f.cmp, Cmp::Eq);
    assert_eq!(f.next_day_start_ms - f.day_start_ms, 86_400_000);
    assert!(f.matches(f.day_start_ms));
    assert!(!f.matches(f.next_day_start_ms));
    let q = Query::parse_text("fecha:>2024-05-10", false, false).unwrap();
    assert!(!q.dates[0].matches(f.day_start_ms + 1000));
    assert!(q.dates[0].matches(f.next_day_start_ms));
    let q = Query::parse_text("fecha:<2024-05-10", false, false).unwrap();
    assert!(q.dates[0].matches(f.day_start_ms - 1));
    assert!(!q.dates[0].matches(f.day_start_ms));
    let q = Query::from_cli_args(&["Informe de".into(), "ext:pdf".into()], false, false).unwrap();
    assert_eq!(q.terms[0].needle, "informe de");
    assert!(q.terms[0].phrase);
    let q = Query::from_cli_args(&["\"de instalación\"".into()], false, false).unwrap();
    assert_eq!(q.terms[0].needle, "de instalacion");
    assert!(q.terms[0].phrase);
}

// Deduplicación de términos implicados (needed_terms).
#[test]
fn needed_terms_elimina_repetidos_e_implicados() {
    // Duplicados: solo se queda el primero.
    let q = Query::parse_text("a a a", false, false).unwrap();
    assert_eq!(q.terms.len(), 1);
    assert_eq!(q.terms[0].needle, "a");

    // Término contenido en otro: se elimina el contenido.
    let q = Query::parse_text("notepad note", false, false).unwrap();
    assert_eq!(q.terms.len(), 1);
    assert_eq!(q.terms[0].needle, "notepad");

    // Combinación: duplicados + implicados.
    let q = Query::parse_text("informe informe PL0001 PL0001", false, false).unwrap();
    assert_eq!(q.terms.len(), 2);
    assert_eq!(q.terms[0].needle, "informe");
    assert_eq!(q.terms[1].needle, "pl0001");

    // Términos que no se implican entre sí se conservan todos.
    let q = Query::parse_text("informe presupuesto contrato", false, false).unwrap();
    assert_eq!(q.terms.len(), 3);
}

// ---------------------------------------------------------------------------
// Motor: ranking, filtros, JSON v1 y fuzzy
// ---------------------------------------------------------------------------

fn corpus_sintetico() -> Vec<BuildRecord> {
    vec![
        rec("C:\\Datos\\PL0001.pdf", 123, 1_700_000_000_000, false),
        rec("C:\\Datos\\PL0011.pdf", 200, 1_700_000_000_100, false),
        rec(
            "C:\\Datos\\proyectos\\Informe de instalación.pdf",
            2_500_000,
            1_700_000_000_200,
            false,
        ),
        rec(
            "C:\\Datos\\proyectos\\instalacion.docx",
            500,
            1_700_000_000_300,
            false,
        ),
        rec(
            "C:\\Datos\\proyectos\\Presupuesto 2024.xlsx",
            4096,
            1_700_000_000_400,
            true,
        ),
        rec(
            "C:\\Datos\\fotos\\foto ñandú.jpg",
            10_000,
            1_700_000_000_500,
            false,
        ),
        rec(
            "C:\\Datos\\fotos\\pl0001 nota.txt",
            50,
            1_700_000_000_600,
            false,
        ),
    ]
}

#[test]
fn busqueda_and_acentos_exacto_y_filtros() {
    let td = tempfile::tempdir().unwrap();
    let sh = build_index(&td.path().join("datos"), corpus_sintetico());
    let run = |q: &str, exacto: bool, difuso: bool| sq(&sh, q, exacto, difuso);
    let out = run("informe instalacion", false, false);
    assert_eq!(out.total, 1);
    assert_eq!(out.resultados[0].nombre, "Informe de instalación.pdf");
    assert_eq!(run("informe presupuesto", false, false).total, 0);
    assert_eq!(
        run("proyectos", true, false).total,
        0,
        "término solo en carpeta no coincide"
    );
    assert_eq!(run("ruta:proyectos", false, false).total, 3);
    assert_eq!(run("instalacion", false, false).total, 2);
    assert_eq!(run("instalacio\u{0301}n", false, false).total, 2);
    assert_eq!(run("INSTALACIÓN", false, false).total, 2);
    let ex = run("instalacion", true, false);
    assert_eq!(ex.total, 1);
    assert_eq!(ex.resultados[0].nombre, "instalacion.docx");
    let ex2 = run("instalación", true, false);
    assert_eq!(ex2.total, 1);
    assert_eq!(ex2.resultados[0].nombre, "Informe de instalación.pdf");
    assert_eq!(run("\"de instalación\"", false, false).total, 1);
    assert_eq!(run("\"instalación de\"", false, false).total, 0);
    let pdfs = run("ext:pdf", false, false);
    assert_eq!(pdfs.total, 3);
    assert!(pdfs.resultados.iter().all(|r| r.extension == "pdf"));
    let sin_pdf = run("instalacion -ext:pdf", false, false);
    assert_eq!(sin_pdf.total, 1);
    assert_eq!(sin_pdf.resultados[0].extension, "docx");
    let grandes = run("tamano:>1mb", false, false);
    assert_eq!(grandes.total, 1);
    assert_eq!(grandes.resultados[0].nombre, "Informe de instalación.pdf");
    assert_eq!(run("ext:docx tamano:<=1kb", false, false).total, 1);
    assert!(run("fecha:>=2023-11-01", false, false).total >= 7);
    assert_eq!(run("fecha:<2023-01-01", false, false).total, 0);
    assert_eq!(run("ext:pdf,docx", false, false).total, 4);
    let pres = run("presupuesto", false, false);
    assert!(pres.resultados[0].nube);
    assert_eq!(pres.resultados[0].carpeta, "C:\\Datos\\proyectos");
    assert_eq!(run("ext:txt", false, false).total, 1);
}

#[test]
fn ranking_determinista_y_pl0001_vs_pl0011() {
    let td = tempfile::tempdir().unwrap();
    let sh = build_index(&td.path().join("datos"), corpus_sintetico());
    let out = sq(&sh, "PL0001", false, false);
    assert_eq!(out.total, 2);
    assert_eq!(out.resultados[0].nombre, "PL0001.pdf");
    assert_eq!(out.resultados[1].nombre, "pl0001 nota.txt");
    assert!(out.resultados.iter().all(|r| r.coincidencia == "literal"));
    assert!(!out.resultados.iter().any(|r| r.nombre == "PL0011.pdf"));
    let out2 = sq(&sh, "PL0011", false, false);
    assert_eq!(out2.total, 1);
    assert_eq!(out2.resultados[0].nombre, "PL0011.pdf");
    let a = sq_json(&sh, "PL0001", false, false);
    for _ in 0..5 {
        assert_eq!(a, sq_json(&sh, "PL0001", false, false));
    }
    let td2 = tempfile::tempdir().unwrap();
    let recs = vec![
        rec("C:\\D\\xinforme.txt", 1, 300, false),
        rec("C:\\D\\mi informe.txt", 1, 200, false),
        rec("C:\\D\\informe final.txt", 1, 100, false),
        rec("C:\\D\\informe", 1, 50, false),
    ];
    let sh2 = build_index(&td2.path().join("datos"), recs);
    let out = sq(&sh2, "informe", false, false);
    let names: Vec<&str> = out.resultados.iter().map(|r| r.nombre.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "informe",
            "informe final.txt",
            "mi informe.txt",
            "xinforme.txt"
        ]
    );
    let snap = store::shared_get(&sh2).unwrap();
    let q = Query::parse_text("informe", false, false).unwrap();
    let lim = search::search(&snap, &q, Some(2));
    assert_eq!(lim.total, 4);
    assert_eq!(lim.resultados.len(), 2);
}

#[test]
fn fuzzy_fallback_exacto_y_difuso() {
    let td = tempfile::tempdir().unwrap();
    let sh = build_index(
        &td.path().join("datos"),
        vec![
            rec("C:\\Datos\\PL0001.pdf", 123, 1_700_000_000_000, false),
            rec("C:\\Datos\\otro.txt", 1, 1_700_000_000_000, false),
        ],
    );
    let out = sq(&sh, "PL001", false, false);
    assert!(out.total >= 1);
    assert!(out
        .resultados
        .iter()
        .any(|r| r.nombre == "PL0001.pdf" && r.coincidencia == "aproximada"));
    let out = sq(&sh, "PL001", true, false);
    assert_eq!(out.total, 0);
    assert!(out.resultados.is_empty());
    let td2 = tempfile::tempdir().unwrap();
    let sh2 = build_index(
        &td2.path().join("datos"),
        vec![
            rec("C:\\Datos\\PL0001.pdf", 1, 10, false),
            rec("C:\\Datos\\PL0011.pdf", 1, 20, false),
        ],
    );
    let out = sq(&sh2, "PL0001", false, false);
    assert_eq!(out.total, 1);
    assert_eq!(out.resultados[0].nombre, "PL0001.pdf");
    assert_eq!(out.resultados[0].coincidencia, "literal");
    let out = sq(&sh2, "PL001", false, true);
    assert!(out.total >= 2);
    let first_aprox = out
        .resultados
        .iter()
        .position(|r| r.coincidencia == "aproximada")
        .unwrap();
    assert!(out.resultados[..first_aprox]
        .iter()
        .all(|r| r.coincidencia == "literal"));
    assert!(out.resultados[..first_aprox]
        .iter()
        .any(|r| r.nombre == "PL0011.pdf"));
    assert!(out.resultados[first_aprox..]
        .iter()
        .any(|r| r.nombre == "PL0001.pdf"));
    assert_eq!(
        sq(&sh2, "\"PL001 xyz\" PL001", false, true).total,
        0,
        "frases siguen literales en difuso"
    );
    let out = sq(&sh2, "PL001", true, true);
    assert_eq!(out.total, 1);
    assert!(out.resultados.iter().all(|r| r.coincidencia == "literal"));
    assert!(out.resultados.iter().all(|r| r.nombre == "PL0011.pdf"));
}

#[test]
fn contrato_json_v1_exacto() {
    let td = tempfile::tempdir().unwrap();
    let sh = build_index(
        &td.path().join("datos"),
        vec![rec(
            "C:\\Muestra\\PL0001.pdf",
            123,
            1_700_000_000_000,
            false,
        )],
    );
    let expected = r#"{"version":1,"generacion":1,"total":1,"resultados":[{"ruta":"C:\\Muestra\\PL0001.pdf","nombre":"PL0001.pdf","carpeta":"C:\\Muestra","extension":"pdf","tamano_bytes":123,"modificado_ms":1700000000000,"nube":false,"coincidencia":"literal"}]}"#;
    assert_eq!(
        sq_json(&sh, "PL0001", false, false),
        format!("{}\n", expected)
    );
    assert_eq!(
        sq_json(&sh, "noexiste", true, true),
        "{\"version\":1,\"generacion\":1,\"total\":0,\"resultados\":[]}\n"
    );
    let td2 = tempfile::tempdir().unwrap();
    let sh2 = build_index(
        &td2.path().join("datos"),
        vec![rec("C:\\raiz.txt", 1, 5, false)],
    );
    assert_eq!(sq(&sh2, "raiz", false, false).resultados[0].carpeta, "C:\\");
    let td3 = tempfile::tempdir().unwrap();
    let sh3 = build_index(
        &td3.path().join("datos"),
        vec![rec("C:\\D\\nube.pdf", 9, 7, true)],
    );
    let o = sq(&sh3, "nube", false, false);
    assert!(o.resultados[0].nube);
    assert!(o.to_json().contains("\"nube\":true"));
}

// ---------------------------------------------------------------------------
// Almacén: publicación atómica, delta, compactación, lock, fallos
// ---------------------------------------------------------------------------

#[test]
fn delta_overlay_y_compactacion() {
    let td = tempfile::tempdir().unwrap();
    let dir = td.path().join("datos");
    let sh = build_index(&dir, corpus_sintetico());
    assert_eq!(live_of(&sh), 7);
    let id0 = store::base_identity(&dir);
    let mut cs = ChangeSet::default();
    cs.upsert(rec("C:\\Datos\\PL0001.pdf", 999, 1_700_000_900_000, false));
    assert_eq!(apply(&sh, &dir, cs).unwrap(), 2);
    assert_eq!(live_of(&sh), 7);
    assert_eq!(
        store::base_identity(&dir),
        id0,
        "la base no se reescribe por un cambio"
    );
    assert!(store::delta_size(&dir) > 0);
    let out = sq(&sh, "PL0001", false, false);
    let r = out
        .resultados
        .iter()
        .find(|r| r.nombre == "PL0001.pdf")
        .unwrap();
    assert_eq!(r.tamano_bytes, 999);
    let mut cs = ChangeSet::default();
    cs.upsert(rec("C:\\Datos\\nuevo.pdf", 1, 1, false));
    remove_path(&mut cs, "C:\\Datos\\PL0011.pdf");
    assert_eq!(apply(&sh, &dir, cs).unwrap(), 3);
    assert_eq!(live_of(&sh), 7);
    assert_eq!(sq(&sh, "PL0011", false, false).total, 0);
    // Baja del alta anterior ⇒ vuelve al estado de la base para esa clave
    let mut cs = ChangeSet::default();
    remove_path(&mut cs, "C:\\Datos\\nuevo.pdf");
    assert_eq!(apply(&sh, &dir, cs).unwrap(), 4);
    assert_eq!(live_of(&sh), 6);
    assert_eq!(sq(&sh, "nuevo", true, false).total, 0);
    // No-op (clave existente con mismos metadatos que la base) no publica
    let mut cs = ChangeSet::default();
    cs.upsert(rec("C:\\Datos\\PL0010.pdf", 1, 1, false));
    assert_eq!(apply(&sh, &dir, cs).unwrap(), 5);
    assert_eq!(live_of(&sh), 7);
    let mut cs = ChangeSet::default();
    cs.upsert(rec("C:\\Datos\\PL0010.pdf", 1, 1, false));
    let g_antes = gen_of(&sh);
    assert_eq!(
        apply(&sh, &dir, cs).unwrap(),
        g_antes,
        "no-op no debe publicar"
    );
    // Compactación al superar DELTA_MAX_KEYS
    let mut big = ChangeSet::default();
    for i in 0..(store::DELTA_MAX_KEYS + 5) {
        big.upsert(rec(
            &format!("C:\\Datos\\muchos\\f{:05}.txt", i),
            i as u64,
            100,
            false,
        ));
    }
    let gen_compact = apply(&sh, &dir, big).unwrap();
    assert_ne!(
        store::base_identity(&dir),
        id0,
        "la compactación crea base nueva"
    );
    assert_eq!(store::delta_size(&dir), 0);
    assert_eq!(live_of(&sh), 7 + (store::DELTA_MAX_KEYS as u64 + 5));
    assert!(store::shared_get(&sh).unwrap().delta.is_none());
    let g = store::shared_get(&sh).unwrap();
    let base_reloaded_id = g.base_id;
    drop(g);
    let out = sq(&sh, "ext:pdf", false, false);
    assert_eq!(out.total, 3, "pdfs: PL0001, PL0010, Informe");
    let _ = (gen_compact, base_reloaded_id);
}

#[test]
fn publicacion_atomica_reintentos_y_fallos() {
    let td = tempfile::tempdir().unwrap();
    let dir = td.path().join("datos");
    let sh = build_index(&dir, vec![rec("C:\\Datos\\a.txt", 1, 10, false)]);
    let id0 = store::base_identity(&dir);
    let hooks = PublishHooks {
        fail_write_at: None,
        fail_sync: false,
        fail_rename_times: std::sync::atomic::AtomicU32::new(2),
    };
    full(
        &sh,
        &dir,
        vec![rec("C:\\Datos\\b.txt", 2, 20, false)],
        &hooks,
    )
    .unwrap();
    assert_eq!(live_of(&sh), 1);
    assert_ne!(store::base_identity(&dir), id0);
    let hooks = PublishHooks {
        fail_write_at: None,
        fail_sync: false,
        fail_rename_times: std::sync::atomic::AtomicU32::new(50),
    };
    let err = full(
        &sh,
        &dir,
        vec![rec("C:\\Datos\\c.txt", 3, 30, false)],
        &hooks,
    )
    .unwrap_err();
    assert!(err.contains("No se pudo publicar"), "{}", err);
    assert_eq!(
        sq(&sh, "b.txt", true, false).total,
        1,
        "se conserva el índice anterior"
    );
    assert_eq!(sq(&sh, "c.txt", true, false).total, 0);
    let orphans: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(orphans.is_empty(), "sin temporales huérfanos");
    let hooks = PublishHooks {
        fail_write_at: Some(10),
        fail_sync: false,
        fail_rename_times: std::sync::atomic::AtomicU32::new(0),
    };
    let err = full(
        &sh,
        &dir,
        vec![rec("C:\\Datos\\d.txt", 4, 40, false)],
        &hooks,
    )
    .unwrap_err();
    assert!(
        err.contains("escritura") || err.contains("disco"),
        "{}",
        err
    );
    let hooks = PublishHooks {
        fail_write_at: None,
        fail_sync: true,
        fail_rename_times: std::sync::atomic::AtomicU32::new(0),
    };
    let err = full(
        &sh,
        &dir,
        vec![rec("C:\\Datos\\e.txt", 5, 50, false)],
        &hooks,
    )
    .unwrap_err();
    assert!(err.contains("sincronizar"), "{}", err);
    assert_eq!(sq(&sh, "b.txt", true, false).total, 1);
    // Retirar el fallo: vuelve a funcionar
    full(
        &sh,
        &dir,
        vec![rec("C:\\Datos\\f.txt", 6, 60, false)],
        &PublishHooks::default(),
    )
    .unwrap();
    assert_eq!(sq(&sh, "f.txt", true, false).total, 1);
}

#[test]
fn lock_exclusivo_de_escritor() {
    let td = tempfile::tempdir().unwrap();
    let dir = td.path().join("datos");
    match store::acquire_lock(&dir).unwrap() {
        store::LockOutcome::Acquired(guard) => {
            match store::acquire_lock(&dir).unwrap() {
                store::LockOutcome::Busy => {}
                store::LockOutcome::Acquired(_) => panic!("segundo lock no debe adquirirse"),
            }
            drop(guard);
            match store::acquire_lock(&dir).unwrap() {
                store::LockOutcome::Acquired(_) => {}
                store::LockOutcome::Busy => panic!("el lock debe liberarse al soltar"),
            }
        }
        store::LockOutcome::Busy => panic!("primer lock debe adquirirse"),
    }
}

#[test]
fn snapshot_valido_se_conserva_tras_corrupcion() {
    let td = tempfile::tempdir().unwrap();
    let dir = td.path().join("datos");
    let sh = build_index(&dir, corpus_sintetico());
    // Copia del índice a otro directorio para corromperlo sin tocar el mapa en memoria.
    let dir2 = td.path().join("datos2");
    std::fs::create_dir_all(&dir2).unwrap();
    std::fs::copy(dir.join("names.idx"), dir2.join("names.idx")).unwrap();
    std::fs::write(dir2.join("names.idx"), b"corrupto").unwrap();
    assert!(store::load_snapshot(&dir2).is_err());
    // El snapshot ya en memoria sigue sirviendo búsquedas
    assert_eq!(sq(&sh, "PL0001", false, false).total, 2);
    // Delta huérfano/inválido se ignora y la base sigue siendo válida
    store::shared_set(&sh, None);
    let sh2 = build_index(&dir, corpus_sintetico());
    std::fs::write(dir.join("names.delta"), b"basura de delta").unwrap();
    {
        let loaded = store::load_snapshot(&dir).unwrap().unwrap();
        assert_eq!(loaded.live_count, live_of(&sh2));
        assert!(loaded.delta.is_none());
    }
}

#[test]
fn migracion_automatica_v1_a_v2_preserva_datos_y_delta() {
    let td = tempfile::tempdir().unwrap();
    let dir = td.path().join("datos");
    let hooks = PublishHooks::default();
    let recs = corpus_sintetico();
    let roots = vec![b"C:\\Datos".to_vec()];
    let base_id = [7u8; 16];
    let v1_bytes =
        codec::build_image(MAGIC_BASE, &base_id, 1, 100, 3, &roots, recs.clone()).unwrap();
    store::publish_file(&dir, "names.idx", &v1_bytes, &hooks).unwrap();

    // Añadir un delta v1 sobre la base v1 (un alta nueva).
    let extra = rec("C:\\Datos\\nuevo_v2.txt", 200, 50, false);
    let delta_bytes =
        codec::build_image(MAGIC_DELTA, &base_id, 2, 200, 3, &[], vec![extra]).unwrap();
    store::publish_file(&dir, "names.delta", &delta_bytes, &hooks).unwrap();

    // Abrir como v1 y verificar lectura transparente.
    let snap_v1 = store::load_snapshot(&dir).unwrap().unwrap();
    assert_eq!(snap_v1.base.format_version(), 1);
    assert_eq!(snap_v1.live_count, (recs.len() + 1) as u64);
    let sh = store::new_shared(Some(snap_v1));

    // Migrar automáticamente v1 -> v2.
    let migrated = store::migrate_v1_to_v2(&dir, &sh, &hooks)
        .unwrap()
        .expect("debe migrar de v1 a v2");
    assert_eq!(migrated.base.format_version(), 2);
    assert_eq!(migrated.live_count, (recs.len() + 1) as u64);
    assert!(migrated.delta.is_none());
    assert_eq!(migrated.generation, 3);
    assert_eq!(migrated.roots_wtf8(), roots.as_slice());
    assert_eq!(migrated.warnings, 3);
    assert!(!dir.join("names.delta").exists());

    // Búsqueda idéntica tras la migración, incluyendo el archivo que venía del delta.
    assert_eq!(sq(&sh, "PL0001", false, false).total, 2);
    assert_eq!(sq(&sh, "nuevo_v2", false, false).total, 1);

    // Segunda llamada a migrate_v1_to_v2 debe ser no-op.
    assert!(store::migrate_v1_to_v2(&dir, &sh, &hooks)
        .unwrap()
        .is_none());
}

// ---------------------------------------------------------------------------
// Shell: confirmación cloud y ausencia
// ---------------------------------------------------------------------------

#[test]
fn shell_confirmacion_nube_y_ausente() {
    let td = tempfile::tempdir().unwrap();
    let p = td.path().join("normal.txt");
    std::fs::write(&p, b"hola").unwrap();
    let called = std::cell::RefCell::new(0usize);
    let exec = |_p: &std::ffi::OsStr, _k: OpenKind| -> Result<(), String> {
        *called.borrow_mut() += 1;
        Ok(())
    };
    let out = shell::run_open_flow(&p, OpenKind::Archivo, false, false, &exec).unwrap();
    assert_eq!(out, OpenFlowOutcome::Ejecutado(Ok(())));
    assert_eq!(*called.borrow(), 1);
    let missing = td.path().join("no_existe.txt");
    let out = shell::run_open_flow(&missing, OpenKind::Archivo, false, true, &exec).unwrap();
    assert_eq!(out, OpenFlowOutcome::Ausente);
    assert_eq!(*called.borrow(), 1);
    let out = shell::run_open_flow(&p, OpenKind::Archivo, true, false, &exec).unwrap();
    assert_eq!(out, OpenFlowOutcome::Cancelado);
    assert_eq!(*called.borrow(), 1, "cancelar no debe invocar Shell");
    let out = shell::run_open_flow(&p, OpenKind::Archivo, true, true, &exec).unwrap();
    assert_eq!(out, OpenFlowOutcome::Ejecutado(Ok(())));
    assert_eq!(*called.borrow(), 2);
    let cloud_meta = FileMeta {
        attrs: 0x1000,
        reparse_tag: 0,
        size: 1,
        mtime_ms: 0,
        is_dir: false,
    };
    let plan = shell::plan_from_meta(&p, OpenKind::Archivo, &cloud_meta, false);
    assert!(plan.confirmacion);
    assert!(plan.aviso.unwrap().contains("nube"));
    let normal_meta = FileMeta {
        attrs: 0x20,
        reparse_tag: 0,
        size: 1,
        mtime_ms: 0,
        is_dir: false,
    };
    assert!(!shell::plan_from_meta(&p, OpenKind::Carpeta, &normal_meta, false).confirmacion);
    let plan = shell::plan_open(&p, OpenKind::Carpeta, false)
        .unwrap()
        .unwrap();
    assert_eq!(plan.kind, OpenKind::Carpeta);
    assert!(!plan.confirmacion);
}

// ---------------------------------------------------------------------------
// Helpers de GUI (estado, formato, resaltado, orden, ventana)
// ---------------------------------------------------------------------------

#[test]
fn gui_helpers_formato_y_pie() {
    assert_eq!(st::format_size(123), "123 B");
    assert_eq!(st::format_size(956 * 1024), "956 KB");
    assert_eq!(st::format_size(2_516_582), "2,4 MB");
    assert_eq!(st::format_size(1_288_490_188), "1,2 GB");
    assert_eq!(st::format_thousands(520_000), "520.000");
    assert_eq!(st::format_thousands(37), "37");
    assert_eq!(
        st::footer_mostrando(5, 37),
        "Mostrando 5 de 37 · Doble clic para abrir"
    );
    assert_eq!(
        st::footer_al_dia(520_000),
        "Índice al día · 520.000 archivos"
    );
    assert_eq!(st::footer_actualizando(), "Actualizando índice…");
    assert_eq!(
        st::preparando_texto(1234),
        "Preparando el índice… 1.234 archivos encontrados"
    );
    assert_eq!(
        st::middle_ellipsis("C:\\Proyectos\\Royo\\docs", 12)
            .chars()
            .count(),
        12
    );
    assert!(st::middle_ellipsis("C:\\Proyectos\\Royo\\docs", 12).contains('…'));
    assert_eq!(st::middle_ellipsis("corto", 12), "corto");
    assert_eq!(st::format_date(0).len(), 10);
    assert_eq!(st::format_datetime(0).len(), 19);
    assert_eq!(
        st::Tab::ALL.iter().map(|t| t.label()).collect::<Vec<_>>(),
        vec!["Todo", "PDF", "Word", "Texto"]
    );
    assert_eq!(st::Tab::Pdf.ext_filter(), Some("ext:pdf"));
    assert_eq!(st::Tab::Word.ext_filter(), Some("ext:doc,docx"));
    assert_eq!(st::Tab::Texto.ext_filter(), Some("ext:txt,md"));
    assert_eq!(st::Tab::Todo.ext_filter(), None);
    assert_eq!(
        st::effective_query_text("PL0001", st::Tab::Pdf, None),
        "PL0001 ext:pdf"
    );
    assert_eq!(
        st::effective_query_text("", st::Tab::Todo, Some("D:\\Proyectos")),
        "ruta:\"D:\\Proyectos\""
    );
    assert_eq!(st::icon_kind("pdf"), st::IconKind::Pdf);
    assert_eq!(st::icon_kind("DOCX"), st::IconKind::Word);
    assert_eq!(st::icon_kind("md"), st::IconKind::Texto);
    assert_eq!(st::icon_kind("rs"), st::IconKind::Otro);
}

#[test]
fn gui_resaltado_orden_y_ventana() {
    assert_eq!(
        st::highlight_ranges("PL0001.pdf", &["pl0001".to_string()]),
        vec![(0, 6)]
    );
    assert_eq!(
        st::highlight_ranges("foo.txt", &["zzz".to_string()]),
        Vec::new()
    );
    let hr = st::highlight_ranges("Informe de instalación.pdf", &["instalacion".to_string()]);
    assert_eq!(hr.len(), 1);
    let bytes = "Informe de instalación.pdf".as_bytes();
    let (a, b) = hr[0];
    assert_eq!(std::str::from_utf8(&bytes[a..b]).unwrap(), "instalación");
    let hr2 = st::highlight_ranges("PL0001 PL0001.pdf", &["pl0001".to_string()]);
    assert_eq!(hr2, vec![(0, 6), (7, 13)]);
    let mk = |nombre: &str, size: u64, mtime: i64| search::Resultado {
        ruta: format!("C:\\D\\{}", nombre),
        nombre: nombre.to_string(),
        carpeta: "C:\\D".to_string(),
        extension: "txt".to_string(),
        tamano_bytes: size,
        modificado_ms: mtime,
        nube: false,
        coincidencia: "literal",
        original: PathBuf::from(format!("C:\\D\\{}", nombre)),
    };
    let mut rs = vec![
        mk("b.txt", 10, 300),
        mk("a.txt", 30, 100),
        mk("c.txt", 20, 200),
    ];
    st::sort_results(&mut rs, st::SortMode::NombreAsc);
    assert_eq!(
        rs.iter().map(|r| r.nombre.as_str()).collect::<Vec<_>>(),
        vec!["a.txt", "b.txt", "c.txt"]
    );
    st::sort_results(&mut rs, st::SortMode::NombreDesc);
    assert_eq!(
        rs.iter().map(|r| r.nombre.as_str()).collect::<Vec<_>>(),
        vec!["c.txt", "b.txt", "a.txt"]
    );
    st::sort_results(&mut rs, st::SortMode::TamanoDesc);
    assert_eq!(
        rs.iter().map(|r| r.nombre.as_str()).collect::<Vec<_>>(),
        vec!["a.txt", "c.txt", "b.txt"]
    );
    st::sort_results(&mut rs, st::SortMode::TamanoAsc);
    assert_eq!(
        rs.iter().map(|r| r.nombre.as_str()).collect::<Vec<_>>(),
        vec!["b.txt", "c.txt", "a.txt"]
    );
    st::sort_results(&mut rs, st::SortMode::FechaDesc);
    assert_eq!(
        rs.iter().map(|r| r.nombre.as_str()).collect::<Vec<_>>(),
        vec!["b.txt", "c.txt", "a.txt"]
    );
    st::sort_results(&mut rs, st::SortMode::FechaAsc);
    assert_eq!(
        rs.iter().map(|r| r.nombre.as_str()).collect::<Vec<_>>(),
        vec!["a.txt", "c.txt", "b.txt"]
    );
    let mut rs2 = vec![mk("z.txt", 5, 1), mk("m.txt", 5, 1)];
    st::sort_results(&mut rs2, st::SortMode::TamanoAsc);
    assert_eq!(rs2[0].nombre, "m.txt");
    let td = tempfile::tempdir().unwrap();
    let vp = td.path().join("ventana.toml");
    assert!(st::load_ventana(&vp).is_none());
    let r = st::WindowRect {
        ancho: 1000.0,
        alto: 700.0,
        x: 50.0,
        y: 60.0,
    };
    st::save_ventana(&vp, r);
    assert_eq!(st::load_ventana(&vp).unwrap(), r);
    let clamped = st::clamp_rect(
        st::WindowRect {
            ancho: 1200.0,
            alto: 800.0,
            x: 5000.0,
            y: -100.0,
        },
        Some((1920.0, 1080.0)),
    );
    assert_eq!(clamped.x, 720.0);
    assert_eq!(clamped.y, 0.0);
    let min = st::clamp_rect(
        st::WindowRect {
            ancho: 100.0,
            alto: 100.0,
            x: 0.0,
            y: 0.0,
        },
        None,
    );
    assert_eq!(min.ancho, 860.0);
    assert_eq!(min.alto, 560.0);
    std::fs::write(&vp, "ancho = NaN\n").unwrap();
    assert!(st::load_ventana(&vp).is_none());
}

// ---------------------------------------------------------------------------
// Watcher: reconciliación, diffs, subárboles y fallos
// ---------------------------------------------------------------------------

fn initial_watch(
    dir: &Path,
    cfg: &Config,
    paths: &Paths,
    shared: &SharedSnapshot,
) -> (u64, walk::WalkStats) {
    let (s, st) = crate::watch::build_initial(
        dir,
        cfg,
        paths,
        shared,
        &PublishHooks::default(),
        false,
        None,
    )
    .unwrap();
    let g = s.generation;
    drop(s);
    (g, st)
}

fn reconcile_watch(
    dir: &Path,
    cfg: &Config,
    paths: &Paths,
    shared: &SharedSnapshot,
) -> (u64, walk::WalkStats) {
    let (s, st) = crate::watch::reconcile_full(
        dir,
        cfg,
        paths,
        shared,
        &PublishHooks::default(),
        false,
        None,
    )
    .unwrap();
    let g = s.generation;
    drop(s);
    (g, st)
}

/// Resuelve rutas y aplica el lote, sin retener mmaps fuera del snapshot compartido.
fn resolve_and_apply(
    dir: &Path,
    raw: &[PathBuf],
    cfg: &Config,
    paths: &Paths,
    shared: &SharedSnapshot,
) -> (u64, u32) {
    let roots = cfg.roots(paths);
    let exclusions = cfg.exclusion_set(paths);
    let mut retries = Vec::new();
    let (changes, denied) = {
        let snap = store::shared_get(shared).unwrap();
        crate::watch::resolve_paths(raw, &snap, cfg, &roots, &exclusions, &mut retries)
    };
    let g = apply(shared, dir, changes).unwrap();
    (g, denied)
}

#[test]
fn watcher_diff_maps_y_reconciliacion() {
    let td = tempfile::tempdir().unwrap();
    let paths = tmp_paths(&td);
    std::fs::create_dir_all(paths.profile.join("docs")).unwrap();
    std::fs::write(paths.profile.join("docs").join("a.txt"), b"aaa").unwrap();
    std::fs::write(paths.profile.join("b.pdf"), b"bb").unwrap();
    let cfg = Config::default();
    let shared = store::new_shared(None);
    let (g, _) = initial_watch(&paths.data_dir, &cfg, &paths, &shared);
    assert_eq!(g, 1);
    assert_eq!(live_of(&shared), 2);
    std::fs::write(paths.profile.join("docs").join("nuevo.md"), b"hola mundo").unwrap();
    std::fs::remove_file(paths.profile.join("b.pdf")).unwrap();
    std::fs::write(paths.profile.join("docs").join("a.txt"), b"aaa mas largo").unwrap();
    let (g2, stats) = reconcile_watch(&paths.data_dir, &cfg, &paths, &shared);
    assert_eq!(g2, 2);
    assert_eq!(stats.files, 2);
    assert_eq!(live_of(&shared), 2);
    assert_eq!(sq(&shared, "nuevo", true, false).total, 1);
    assert_eq!(sq(&shared, "ext:pdf", true, false).total, 0);
    let out = sq(&shared, "a.txt", true, false);
    assert_eq!(out.resultados[0].tamano_bytes, 13);
    // Segunda reconciliación sin cambios: no publica
    let (g3, _) = reconcile_watch(&paths.data_dir, &cfg, &paths, &shared);
    assert_eq!(g3, g2);
    // diff_maps conserva registros bajo prefijos denegados
    let mut current = std::collections::HashMap::new();
    let r = rec("C:\\D\\privado\\x.txt", 1, 1, false);
    current.insert((r.fold.clone(), r.orig.clone()), r);
    let desired = std::collections::HashMap::new();
    let cs = crate::watch::diff_maps(&current, &desired, &["c:\\d\\privado".to_string()]);
    assert!(cs.is_empty(), "no debe borrar bajo directorio inaccesible");
    assert_eq!(crate::watch::diff_maps(&current, &desired, &[]).len(), 1);
}

#[test]
fn watcher_resuelve_altas_bajas_y_renombres() {
    let td = tempfile::tempdir().unwrap();
    let paths = tmp_paths(&td);
    std::fs::create_dir_all(paths.profile.join("docs").join("viejo")).unwrap();
    std::fs::write(
        paths.profile.join("docs").join("viejo").join("f1.txt"),
        b"111",
    )
    .unwrap();
    std::fs::write(paths.profile.join("docs").join("suelto.txt"), b"222").unwrap();
    let cfg = Config::default();
    let shared = store::new_shared(None);
    initial_watch(&paths.data_dir, &cfg, &paths, &shared);
    assert_eq!(live_of(&shared), 2);
    // Alta
    let nuevo = paths.profile.join("docs").join("nuevo.pdf");
    std::fs::write(&nuevo, b"33333").unwrap();
    let (g1, denied) = resolve_and_apply(
        &paths.data_dir,
        std::slice::from_ref(&nuevo),
        &cfg,
        &paths,
        &shared,
    );
    assert_eq!(denied, 0);
    assert_eq!(g1, 2);
    assert_eq!(live_of(&shared), 3);
    assert_eq!(sq(&shared, "nuevo", true, false).total, 1);
    // Baja
    std::fs::remove_file(&nuevo).unwrap();
    let (g2, _) = resolve_and_apply(
        &paths.data_dir,
        std::slice::from_ref(&nuevo),
        &cfg,
        &paths,
        &shared,
    );
    assert_eq!(g2, 3);
    assert_eq!(live_of(&shared), 2);
    assert_eq!(sq(&shared, "nuevo", true, false).total, 0);
    // Renombre de archivo (eventos con nombre viejo y nuevo)
    let viejo = paths.profile.join("docs").join("suelto.txt");
    let renombrado = paths.profile.join("docs").join("renombrado.txt");
    std::fs::rename(&viejo, &renombrado).unwrap();
    let (g3, _) = resolve_and_apply(
        &paths.data_dir,
        &[viejo.clone(), renombrado.clone()],
        &cfg,
        &paths,
        &shared,
    );
    assert_eq!(g3, 4);
    assert_eq!(live_of(&shared), 2);
    assert_eq!(sq(&shared, "suelto", true, false).total, 0);
    assert_eq!(sq(&shared, "renombrado", true, false).total, 1);
    // Renombre de directorio: rescan del subárbol y purga del prefijo anterior
    let viejo_dir = paths.profile.join("docs").join("viejo");
    let nuevo_dir = paths.profile.join("docs").join("nuevo_dir");
    std::fs::rename(&viejo_dir, &nuevo_dir).unwrap();
    std::fs::write(nuevo_dir.join("f2.txt"), b"4444").unwrap();
    let (g4, _) = resolve_and_apply(
        &paths.data_dir,
        &[viejo_dir.clone(), nuevo_dir.clone()],
        &cfg,
        &paths,
        &shared,
    );
    assert_eq!(g4, 5);
    assert_eq!(live_of(&shared), 3);
    assert_eq!(
        sq(&shared, "ruta:viejo", true, false).total,
        0,
        "prefijo anterior purgado"
    );
    let out = sq(&shared, "ruta:nuevo_dir", true, false);
    assert_eq!(out.total, 2);
    assert!(out
        .resultados
        .iter()
        .all(|r| r.carpeta.ends_with("nuevo_dir")));
}

#[test]
fn watcher_busqueda_en_directorio_renombrado() {
    let td = tempfile::tempdir().unwrap();
    let paths = tmp_paths(&td);
    std::fs::create_dir_all(paths.profile.join("dir_a")).unwrap();
    std::fs::write(paths.profile.join("dir_a").join("x.txt"), b"1").unwrap();
    let cfg = Config::default();
    let shared = store::new_shared(None);
    initial_watch(&paths.data_dir, &cfg, &paths, &shared);
    let old = paths.profile.join("dir_a");
    let new = paths.profile.join("dir_b");
    std::fs::rename(&old, &new).unwrap();
    resolve_and_apply(
        &paths.data_dir,
        &[old.clone(), new.clone()],
        &cfg,
        &paths,
        &shared,
    );
    let out = sq(&shared, "ext:txt", true, false);
    assert_eq!(out.total, 1);
    assert!(out.resultados[0].carpeta.ends_with("dir_b"));
    // Archivos bajo exclusión se ignoran
    std::fs::create_dir_all(paths.profile.join("node_modules")).unwrap();
    let nm = paths.profile.join("node_modules").join("x.js");
    std::fs::write(&nm, b"x").unwrap();
    let g_before = gen_of(&shared);
    let (g_after, _) = resolve_and_apply(&paths.data_dir, &[nm], &cfg, &paths, &shared);
    assert_eq!(
        g_after, g_before,
        "eventos en directorios excluidos se ignoran"
    );
}

/// Simula un overflow del buffer del watcher: reconcilia el inventario completo.
#[test]
fn watcher_overflow_reconcilia_completo() {
    let td = tempfile::tempdir().unwrap();
    let paths = tmp_paths(&td);
    std::fs::create_dir_all(paths.profile.join("docs")).unwrap();
    std::fs::write(paths.profile.join("docs").join("a.txt"), b"a").unwrap();
    let cfg = Config::default();
    let shared = store::new_shared(None);
    initial_watch(&paths.data_dir, &cfg, &paths, &shared);
    // Cambios no notificados por eventos (p. ej. buffer desbordado)
    for i in 0..30 {
        std::fs::write(
            paths
                .profile
                .join("docs")
                .join(format!("masivo_{:02}.txt", i)),
            b"x",
        )
        .unwrap();
    }
    std::fs::remove_file(paths.profile.join("docs").join("a.txt")).unwrap();
    let (g, st) = reconcile_watch(&paths.data_dir, &cfg, &paths, &shared);
    assert_eq!(g, 2);
    assert_eq!(st.files, 30);
    assert_eq!(live_of(&shared), 30);
    assert_eq!(sq(&shared, "a.txt", true, false).total, 0);
}

#[test]
fn watcher_permisos_conservan_registros() {
    let td = tempfile::tempdir().unwrap();
    let paths = tmp_paths(&td);
    std::fs::create_dir_all(paths.profile.join("docs")).unwrap();
    std::fs::write(paths.profile.join("docs").join("a.txt"), b"a").unwrap();
    let cfg = Config::default();
    let shared = store::new_shared(None);
    initial_watch(&paths.data_dir, &cfg, &paths, &shared);
    // Simula reconciliación con un directorio denegado: su prefijo conserva registros
    let mut current = std::collections::HashMap::new();
    for r in store::shared_get(&shared).unwrap().live_build_records() {
        current.insert((r.fold.clone(), r.orig.clone()), r);
    }
    let mut desired = std::collections::HashMap::new();
    // Nada visible (como si el perfil entero fallara por permisos)
    let denied = vec!["c:\\temp".to_string()];
    // El prefijo denegado debe corresponder a la ruta plegada del perfil
    let fold_profile = platform::fold_str(&paths.profile.display().to_string());
    let cs = crate::watch::diff_maps(&current, &desired, &[fold_profile]);
    assert!(
        cs.is_empty(),
        "no se borran registros si el recorrido no pudo acceder"
    );
    let cs2 = crate::watch::diff_maps(&current, &desired, &denied);
    assert_eq!(cs2.len(), 1);
    desired.clear();
    let _ = desired;
}

// ---------------------------------------------------------------------------
// Bench: percentiles y generador
// ---------------------------------------------------------------------------

#[test]
fn bench_percentiles_y_corpus_determinista() {
    let vals = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
    assert_eq!(crate::bench::percentile_nearest_rank(&vals, 50.0), 5.0);
    assert_eq!(crate::bench::percentile_nearest_rank(&vals, 95.0), 10.0);
    assert_eq!(crate::bench::percentile_nearest_rank(&vals, 100.0), 10.0);
    assert_eq!(crate::bench::percentile_nearest_rank(&[], 50.0), 0.0);
    let vals2: Vec<f64> = (1..=100).map(|i| i as f64).collect();
    assert_eq!(crate::bench::percentile_nearest_rank(&vals2, 95.0), 95.0);
    assert_eq!(crate::bench::percentile_nearest_rank(&vals2, 50.0), 50.0);
    let a = crate::bench::generate_corpus(50);
    let b = crate::bench::generate_corpus(50);
    assert_eq!(a.len(), 50);
    assert_eq!(a, b, "corpus determinista con semilla 42");
    assert!(a.iter().all(|r| !r.ext.is_empty()));
    assert!(a.iter().any(|r| r.orig.iter().any(|&x| x >= 0x80)));
    assert_eq!(crate::bench::SEED, 42);
    assert_eq!(crate::bench::WARMUPS, 5);
    assert_eq!(crate::bench::SAMPLES, 50);
    let _ = Arc::new(());
}
