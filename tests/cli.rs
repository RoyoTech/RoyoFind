mod common;

use common::{file_name_of, lineas, Env};

fn corpus() -> Env {
    let env = Env::new();
    env.file("PL0001.pdf", b"contenido uno");
    env.file("PL0011.pdf", b"contenido dos mas largo");
    env.file(
        "documentos\\Informe de instalación.pdf",
        &vec![b'a'; 1_500_000],
    );
    env.file("documentos\\instalacion.docx", b"docx");
    env.file("documentos\\Presupuesto 2024.xlsx", &vec![b'b'; 4096]);
    env.file("fotos\\foto ñandú.jpg", b"jpg");
    env.file("notas\\pl0001 nota.txt", b"nota");
    env
}

#[test]
fn consultas_y_salidas() {
    let env = corpus();
    // Sin índice: error operativo (2), stdout limpio
    let o = env.run(&["PL0001"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    assert!(String::from_utf8_lossy(&o.stderr).contains("no hay índice"));
    // Estado sin índice: 1
    let o = env.run(&["estado"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("Todavía no hay índice"));
    // Indexar
    let o = env.run(&["indexar"]);
    assert_eq!(o.status.code(), Some(0));
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("Índice actualizado: 7 archivos"), "{}", out);
    // Estado completo
    let out = env.stdout(&["estado"]);
    for key in [
        "Raíces:",
        "Registros vivos: 7",
        "Generación: 1",
        "Base:",
        "Actualizado:",
        "Tamaño:",
        "Advertencias:",
    ] {
        assert!(out.contains(key), "falta «{}» en:\n{}", key, out);
    }
    assert!(out.contains(&env.perfil.display().to_string()));
    // Búsqueda simple con --json
    let (code, v) = env.json(&["PL0001"]);
    assert_eq!(code, 0);
    assert_eq!(v["version"], 1);
    assert_eq!(v["generacion"], 1);
    assert_eq!(v["total"], 2);
    let arr = v["resultados"].as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["nombre"], "PL0001.pdf");
    assert_eq!(arr[1]["nombre"], "pl0001 nota.txt");
    assert_eq!(arr[0]["coincidencia"], "literal");
    assert_eq!(arr[0]["extension"], "pdf");
    assert_eq!(arr[0]["nube"], false);
    assert_eq!(arr[0]["carpeta"], env.perfil.display().to_string());
    assert!(arr[1]["carpeta"].as_str().unwrap().ends_with("notas"));
    assert!(
        !arr.iter().any(|r| r["nombre"] == "PL0011.pdf"),
        "PL0001 no confunde PL0011"
    );
    // AND sobre el nombre
    let (_, v) = env.json(&["informe", "instalacion"]);
    assert_eq!(v["total"], 1);
    assert_eq!(v["resultados"][0]["nombre"], "Informe de instalación.pdf");
    let (code, v) = env.json(&["informe", "presupuesto"]);
    assert_eq!(code, 1);
    assert_eq!(v["total"], 0);
    assert_eq!(v["resultados"].as_array().unwrap().len(), 0);
    // Término solo en carpeta no coincide por defecto; ruta: sí
    let (_, v) = env.json(&["documentos"]);
    assert_eq!(v["total"], 0);
    let (_, v) = env.json(&["ruta:documentos"]);
    assert_eq!(v["total"], 3);
    // Acentos NFC/NFD y mayúsculas
    for q in [
        "instalacion",
        "INSTALACION",
        "instalacio\u{0301}n",
        "\"de instalación\"",
    ] {
        let (_, v) = env.json(&[q]);
        assert!(v["total"].as_u64().unwrap() >= 1, "consulta «{}»", q);
    }
    // --exacto: sin plegado ni fuzzy
    let (code, v) = env.json(&["--exacto", "instalacion"]);
    assert_eq!(code, 0);
    assert_eq!(v["total"], 1);
    assert_eq!(v["resultados"][0]["nombre"], "instalacion.docx");
    let (code, v) = env.json(&["--exacto", "instalación"]);
    assert_eq!(code, 0);
    assert_eq!(v["total"], 1);
    assert_eq!(v["resultados"][0]["nombre"], "Informe de instalación.pdf");
    // Frase contigua con comillas (argumento con espacios preserva frase)
    let (_, v) = env.json(&["Informe de"]);
    assert_eq!(v["total"], 1);
    let (code, v) = env.json(&["\"instalación de\""]);
    assert_eq!(code, 1);
    assert_eq!(v["total"], 0);
    // Filtros
    let (_, v) = env.json(&["ext:pdf"]);
    assert_eq!(v["total"], 3);
    let (_, v) = env.json(&["instalacion", "-ext:pdf"]);
    assert_eq!(v["total"], 1);
    assert_eq!(v["resultados"][0]["extension"], "docx");
    let (_, v) = env.json(&["tamano:>1mb"]);
    assert_eq!(v["total"], 1);
    let (_, v) = env.json(&["ext:docx", "tamano:<=1kb"]);
    assert_eq!(v["total"], 1);
    let (_, v) = env.json(&["fecha:>=2020-01-01"]);
    assert!(v["total"].as_u64().unwrap() >= 7);
    let (code, v) = env.json(&["fecha:<2020-01-01"]);
    assert_eq!(code, 1);
    assert_eq!(v["total"], 0);
    let (_, v) = env.json(&["ruta:fotos", "ext:jpg"]);
    assert_eq!(v["total"], 1);
    assert_eq!(v["resultados"][0]["nombre"], "foto ñandú.jpg");
    // Sin resultados: exit 1, stdout vacío y stderr en español (modo rutas)
    let o = env.run(&["zzzz_no_existe"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty());
    assert!(String::from_utf8_lossy(&o.stderr).contains("Sin resultados"));
    // --solo-rutas: una ruta por línea sin adornos
    let o = env.run(&["--solo-rutas", "PL0001"]);
    assert_eq!(o.status.code(), Some(0));
    let so = String::from_utf8_lossy(&o.stdout).to_string();
    let ls = lineas(&so);
    assert_eq!(ls.len(), 2);
    assert_eq!(file_name_of(ls[0]), "PL0001.pdf");
    assert_eq!(file_name_of(ls[1]), "pl0001 nota.txt");
    assert!(ls
        .iter()
        .all(|l| l.starts_with(&env.perfil.display().to_string())));
    // Sin TTY y sin --solo-rutas: también rutas puras
    let o = env.run(&["PL0011"]);
    assert_eq!(o.status.code(), Some(0));
    let so = String::from_utf8_lossy(&o.stdout).to_string();
    let ls = lineas(&so);
    assert_eq!(ls.len(), 1);
    assert_eq!(file_name_of(ls[0]), "PL0011.pdf");
    // Filtro solo (sin términos) es válido
    let (_, v) = env.json(&["ext:xlsx"]);
    assert_eq!(v["total"], 1);
    // Errores de uso: exit 2, stdout limpio, mensaje en español
    for args in [
        vec!["--opcion-rara", "x"],
        vec!["--texto", "hola"],
        vec!["--exacto", "--difuso", "x"],
        vec!["\"comilla sin cerrar"],
        vec![""],
    ] {
        let o = env.run(&args);
        assert_eq!(o.status.code(), Some(2), "args {:?}", args);
        assert!(
            o.stdout.is_empty(),
            "stdout debe quedar limpio en error: {:?}",
            args
        );
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(
            !err.trim().is_empty() && err.to_lowercase().contains("error"),
            "stderr: {}",
            err
        );
    }
    // -- permite buscar palabras reservadas
    let o = env.run(&["--", "zzzz"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty());
    assert!(String::from_utf8_lossy(&o.stderr).contains("Sin resultados"));
    // Ayuda y versión
    let out = env.stdout(&["--ayuda"]);
    assert!(out.contains("RoyoFind"));
    let out = env.stdout(&["--version"]);
    assert!(out.contains("1.0.0"));
}

#[test]
fn contrato_json_v1() {
    let env = Env::new();
    let p = env.file("PL0001.pdf", &[b'x'; 123]);
    env.indexar();
    let o = env.run(&["PL0001", "--json"]);
    assert_eq!(o.status.code(), Some(0));
    let raw = String::from_utf8(o.stdout).unwrap();
    assert!(raw.ends_with('\n'), "una línea con LF final");
    assert_eq!(raw.matches('\n').count(), 1);
    assert!(!raw.starts_with('\u{feff}'), "sin BOM");
    // Orden exacto de campos y tipos
    let prefix = format!(
        "{{\"version\":1,\"generacion\":1,\"total\":1,\"resultados\":[{{\"ruta\":\"{}\",\"nombre\":\"PL0001.pdf\",\"carpeta\":\"{}\",\"extension\":\"pdf\",\"tamano_bytes\":123,\"modificado_ms\":",
        p.display().to_string().replace('\\', "\\\\"),
        env.perfil.display().to_string().replace('\\', "\\\\"),
    );
    assert!(raw.starts_with(&prefix), "JSON inesperado:\n{}", raw);
    assert!(
        raw.contains(",\"nube\":false,\"coincidencia\":\"literal\"}]}\n"),
        "{}",
        raw
    );
    // JSON vacío bien formado
    let o = env.run(&["no_existe_xyz", "--json"]);
    assert_eq!(o.status.code(), Some(1));
    let raw = String::from_utf8(o.stdout).unwrap();
    assert!(
        raw.starts_with("{\"version\":1,\"generacion\":1,\"total\":0,\"resultados\":[]}"),
        "{}",
        raw
    );
    // PL0001 frente a PL0011 y fallback aproximado
    let env2 = Env::new();
    env2.file("PL0011.pdf", b"a");
    env2.indexar();
    // Corpus sin PL0001: "PL001" coincide literalmente con PL0011
    let (_, v) = env2.json(&["PL001"]);
    assert_eq!(v["total"], 1);
    assert_eq!(v["resultados"][0]["coincidencia"], "literal");
    // Corpus solo con PL0001: "PL001" no es literal ⇒ aproximada
    let env3 = Env::new();
    env3.file("PL0001.pdf", b"a");
    env3.indexar();
    let (code, v) = env3.json(&["PL001"]);
    assert_eq!(code, 0);
    assert!(v["total"].as_u64().unwrap() >= 1);
    let approx = v["resultados"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["nombre"] == "PL0001.pdf")
        .expect("debe encontrar PL0001 como subsecuencia");
    assert_eq!(approx["coincidencia"], "aproximada");
    // --exacto nunca ofrece aproximadas
    let (code, v) = env3.json(&["--exacto", "PL001"]);
    assert_eq!(code, 1);
    assert_eq!(v["total"], 0);
    // --difuso: literales primero y aproximadas después
    let env4 = Env::new();
    env4.file("PL0011.pdf", b"a");
    env4.file("PL0001.pdf", b"b");
    env4.indexar();
    let (_, v) = env4.json(&["--difuso", "PL001"]);
    let arr = v["resultados"].as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["nombre"], "PL0011.pdf");
    assert_eq!(arr[0]["coincidencia"], "literal");
    assert_eq!(arr[1]["nombre"], "PL0001.pdf");
    assert_eq!(arr[1]["coincidencia"], "aproximada");
    // En modo rutas con solo aproximadas se avisa por stderr
    let o = env3.run(&["--solo-rutas", "PL001"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&o.stderr).contains("aproximadas"));
}

#[test]
fn configuracion_corrupcion_y_recuperacion() {
    let env = Env::new();
    env.file("a.txt", b"hola");
    env.indexar();
    // Config inválida: diagnóstico y sin sustituir índice (exit 2)
    env.write_config("raices_extra = [\"ruta_relativa\"]\n");
    let o = env.run(&["estado"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    let e = String::from_utf8_lossy(&o.stderr);
    assert!(e.contains("config.toml"), "{}", e);
    let o = env.run(&["a", "--json"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    // Config con raíz extra y extensión
    let extra = env.root.join("proyectos");
    std::fs::create_dir_all(extra.join("sub")).unwrap();
    std::fs::write(extra.join("sub").join("extra.pdf"), b"pdf").unwrap();
    std::fs::write(extra.join("sub").join("ignorado.xyz"), b"xyz").unwrap();
    env.write_config(&format!(
        "raices_extra = [\"{}\"]\nextensiones = [\"pdf\", \"txt\"]\n",
        extra.display().to_string().replace('\\', "\\\\")
    ));
    let o = env.run(&["indexar"]);
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let out = env.stdout(&["estado"]);
    assert!(out.contains(&extra.display().to_string()), "{}", out);
    assert!(out.contains("Registros vivos: 2"), "{}", out);
    let (_, v) = env.json(&["ruta:proyectos"]);
    assert_eq!(v["total"], 1);
    assert_eq!(v["resultados"][0]["nombre"], "extra.pdf");
    // Corrupción del índice: error claro en español, sin panic, luego reindexar recupera
    std::fs::write(env.index_path(), b"esto no es un indice valido").unwrap();
    let o = env.run(&["a", "--json"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    assert!(String::from_utf8_lossy(&o.stderr).contains("corrupto"));
    let o = env.run(&["estado"]);
    assert_eq!(o.status.code(), Some(2));
    // Versión desconocida
    env.indexar();
    let mut bytes = std::fs::read(env.index_path()).unwrap();
    bytes[8..12].copy_from_slice(&77u32.to_le_bytes());
    // Recalcular CRC de cabecera: bytes 148..152 con campo a cero
    bytes[148..152].fill(0);
    // crc32 no disponible en el test de integración: el error de CRC también es válido (corrupto)
    std::fs::write(env.index_path(), &bytes).unwrap();
    let o = env.run(&["a"]);
    assert_eq!(o.status.code(), Some(2));
    // Reindexar reconstruye y vuelve a funcionar
    env.indexar();
    let (code, _) = env.json(&["a"]);
    assert_eq!(code, 0);
    // Argumentos inválidos de subcomandos
    for args in [
        vec!["indexar", "--raro"],
        vec!["vigilar", "--raro"],
        vec!["estado", "extra"],
    ] {
        let o = env.run(&args);
        assert_eq!(o.status.code(), Some(2), "{:?}", args);
        assert!(o.stdout.is_empty());
    }
    // Bench con argumentos inválidos
    let o = env.run(&["bench", "--registros", "abc", "--sintetico"]);
    assert_eq!(o.status.code(), Some(2));
    let o = env.run(&["bench", "--opcion-rara"]);
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn lock_exclusivo_entre_procesos() {
    let env = Env::new();
    env.file("a.txt", b"a");
    env.indexar();
    // Mantener el lock abierto en exclusiva desde otro proceso usando PowerShell (share=0).
    // Si el sistema (p. ej. el antivirus) mantiene un instante el archivo recién
    // creado, PowerShell no consigue el lock: se reintenta con un proceso nuevo.
    let lock_path = env.data_dir().join("lock");
    let ps = format!(
        "$ErrorActionPreference='Stop'; try {{ $f = [System.IO.File]::Open('{}', 'OpenOrCreate', 'ReadWrite', 'None'); Write-Output 'LOCKED'; Start-Sleep -Seconds 15 }} catch {{ Write-Output 'FALLO'; exit 3 }}",
        lock_path.display()
    );
    let mut child = None;
    for _ in 0..10 {
        let mut c = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("powershell");
        let stdout = c.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            use std::io::BufRead;
            let mut line = String::new();
            let mut r = std::io::BufReader::new(stdout);
            let _ = r.read_line(&mut line);
            let _ = tx.send(line);
        });
        match rx.recv_timeout(std::time::Duration::from_secs(15)) {
            Ok(l) if l.trim() == "LOCKED" => {
                child = Some(c);
                break;
            }
            _ => {
                let _ = c.kill();
                let _ = c.wait();
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        }
    }
    let mut child = child.expect("no se pudo tomar el lock de escritor con PowerShell");
    // Esperar a que el lock esté tomado (PowerShell arranca con latencia variable)
    let mut vio_busy = false;
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let o = env.run(&["indexar"]);
        if o.status.code() == Some(2) {
            assert!(o.stdout.is_empty());
            let e = String::from_utf8_lossy(&o.stderr);
            assert!(
                e.contains("otro proceso") || e.contains("Otro proceso"),
                "{}",
                e
            );
            vio_busy = true;
            break;
        }
    }
    assert!(vio_busy, "indexar debió detectar el lock ocupado");
    // Búsqueda (lector) sigue funcionando sin lock
    let (code, _) = env.json(&["a.txt"]);
    assert_eq!(code, 0);
    let _ = child.kill();
    let _ = child.wait();
    // Tras liberar el lock, indexar funciona
    std::thread::sleep(std::time::Duration::from_millis(300));
    let o = env.run(&["indexar"]);
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}
