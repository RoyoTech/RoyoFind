mod common;

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use common::Env;

fn start_watcher(env: &Env) -> (Child, Receiver<String>) {
    let mut child = env
        .cmd(&["vigilar"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("lanzar busca vigilar");
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "el watcher no arrancó en 25 s");
        match rx.recv_timeout(remaining) {
            Ok(l) if l.contains("Vigilando cambios") => return (child, rx),
            Ok(_) => {}
            Err(_) => panic!("el watcher terminó antes de estar listo"),
        }
    }
}

fn stop_watcher(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn wait_for<F: Fn(&Env, &serde_json::Value) -> bool>(
    env: &Env,
    args: &[&str],
    pred: F,
    timeout: Duration,
) -> Duration {
    let t0 = Instant::now();
    loop {
        let (_, v) = env.json(args);
        if pred(env, &v) {
            return t0.elapsed();
        }
        if t0.elapsed() > timeout {
            panic!("timeout esperando {:?}; último JSON: {}", args, v);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn frescura_y_rename() {
    let env = Env::new();
    env.file("a.txt", b"a");
    env.file("docs\\b.txt", b"bb");
    env.file("alfa_dir\\interno\\c.txt", b"ccc");
    env.indexar();
    let base_before = std::fs::metadata(env.index_path()).unwrap();
    let (child, _rx) = start_watcher(&env);

    for (args, expected) in [
        (vec!["a.txt"], 1u64),
        (vec!["ruta:alfa_dir"], 1),
        (vec!["ext:txt"], 3),
    ] {
        let (_, v) = env.json(&args);
        assert_eq!(v["total"], expected, "reconciliación inicial {:?}", args);
    }

    // Alta visible en ≤ 2 s
    let p = env.perfil.join("nuevo.pdf");
    std::fs::write(&p, b"12345").unwrap();
    let d = wait_for(
        &env,
        &["nuevo"],
        |_, v| v["total"] == 1,
        Duration::from_secs(20),
    );
    assert!(d < Duration::from_secs(2), "alta tardó {:?}", d);
    let (_, v) = env.json(&["nuevo"]);
    assert_eq!(v["resultados"][0]["tamano_bytes"], 5);

    // Modificación (cambio de tamaño) visible en ≤ 2 s
    std::fs::write(&p, b"1234567890").unwrap();
    let d = wait_for(
        &env,
        &["nuevo"],
        |_, v| v["resultados"][0]["tamano_bytes"] == 10,
        Duration::from_secs(20),
    );
    assert!(d < Duration::from_secs(2), "modificación tardó {:?}", d);

    // Renombre de archivo visible en ≤ 2 s
    let p2 = env.perfil.join("movido.pdf");
    std::fs::rename(&p, &p2).unwrap();
    let d = wait_for(
        &env,
        &["nuevo"],
        |_, v| v["total"] == 0,
        Duration::from_secs(20),
    );
    assert!(
        d < Duration::from_secs(2),
        "baja por renombre tardó {:?}",
        d
    );
    let d = wait_for(
        &env,
        &["movido"],
        |_, v| v["total"] == 1,
        Duration::from_secs(20),
    );
    assert!(
        d < Duration::from_secs(2),
        "alta por renombre tardó {:?}",
        d
    );

    // Baja visible en ≤ 2 s
    std::fs::remove_file(&p2).unwrap();
    let d = wait_for(
        &env,
        &["movido"],
        |_, v| v["total"] == 0,
        Duration::from_secs(20),
    );
    assert!(d < Duration::from_secs(2), "baja tardó {:?}", d);

    // Renombre de directorio: rescan del subárbol, prefijo viejo purgado
    let old_dir = env.perfil.join("alfa_dir");
    let new_dir = env.perfil.join("beta_dir");
    std::fs::rename(&old_dir, &new_dir).unwrap();
    let d = wait_for(
        &env,
        &["ruta:alfa_dir"],
        |_, v| v["total"] == 0,
        Duration::from_secs(20),
    );
    assert!(
        d < Duration::from_secs(2),
        "purga prefijo viejo tardó {:?}",
        d
    );
    let d = wait_for(
        &env,
        &["ruta:beta_dir"],
        |_, v| v["total"] == 1,
        Duration::from_secs(20),
    );
    assert!(d < Duration::from_secs(2), "rescan subárbol tardó {:?}", d);
    let (_, v) = env.json(&["ruta:beta_dir"]);
    assert!(v["resultados"][0]["ruta"]
        .as_str()
        .unwrap()
        .ends_with("beta_dir\\interno\\c.txt"));

    // Sin reescritura completa de la base: names.idx intacto y names.delta presente
    let base_after = std::fs::metadata(env.index_path()).unwrap();
    assert_eq!(
        base_after.len(),
        base_before.len(),
        "names.idx no debe reescribirse por eventos"
    );
    assert_eq!(
        base_after.modified().unwrap(),
        base_before.modified().unwrap(),
        "names.idx no debe tocarse en lotes incrementales"
    );
    let delta = std::fs::metadata(env.data_dir().join("names.delta")).unwrap();
    assert!(delta.len() > 0);

    // Lock de escritor exclusivo mientras vigila
    let o = env.run(&["indexar"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("otro proceso"));
    stop_watcher(child);
}

fn inventory(dir: &Path, out: &mut BTreeMap<String, u64>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let meta = e.metadata().unwrap();
        if meta.is_dir() {
            inventory(&p, out);
        } else {
            out.insert(p.display().to_string(), meta.len());
        }
    }
}

#[test]
fn convergencia_100() {
    let env = Env::new();
    for i in 0..20 {
        env.file(&format!("base_{}.txt", i), b"inicial");
    }
    env.indexar();
    let base_before = std::fs::metadata(env.index_path()).unwrap();
    let (child, _rx) = start_watcher(&env);

    // LCG determinista (semilla fija) para 100 operaciones aleatorias de árbol.
    let mut state: u64 = 0x1234_5678_9ABC_DEF0;
    let mut next = move || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        state >> 33
    };
    let mut files: Vec<String> = (0..20).map(|i| format!("base_{}.txt", i)).collect();
    let mut dirs: Vec<String> = Vec::new();
    let mut serial = 0u32;
    for step in 0..100 {
        let op = next() % 5;
        match op {
            0 => {
                serial += 1;
                let name = format!("gen_{}.txt", serial);
                let content = vec![b'x'; (40 + (next() % 50)) as usize];
                std::fs::write(env.perfil.join(&name), content).unwrap();
                files.push(name);
            }
            1 if !files.is_empty() => {
                let idx = (next() as usize) % files.len();
                let name = files[idx].clone();
                let mut content = std::fs::read(env.perfil.join(&name)).unwrap_or_default();
                content.extend_from_slice(b"mas contenido");
                let _ = std::fs::write(env.perfil.join(&name), content);
            }
            2 if !files.is_empty() => {
                let idx = (next() as usize) % files.len();
                let old = files.swap_remove(idx);
                serial += 1;
                let name = format!("ren_{}.txt", serial);
                if std::fs::rename(env.perfil.join(&old), env.perfil.join(&name)).is_ok() {
                    files.push(name);
                } else if std::fs::metadata(env.perfil.join(&old)).is_ok() {
                    files.push(old);
                }
            }
            3 if !files.is_empty() => {
                let idx = (next() as usize) % files.len();
                let name = files.swap_remove(idx);
                let _ = std::fs::remove_file(env.perfil.join(&name));
            }
            _ => {
                // Directorio con subárbol: crear y a veces renombrar
                if dirs.is_empty() || next() % 2 == 0 {
                    serial += 1;
                    let d = format!("dir_{}", serial);
                    std::fs::create_dir_all(env.perfil.join(&d).join("sub")).unwrap();
                    std::fs::write(env.perfil.join(&d).join("sub").join("hoja.txt"), b"hoja")
                        .unwrap();
                    std::fs::write(env.perfil.join(&d).join("otro.md"), b"otro").unwrap();
                    dirs.push(d);
                } else {
                    let idx = (next() as usize) % dirs.len();
                    let old = dirs.swap_remove(idx);
                    serial += 1;
                    let new = format!("dir_{}", serial);
                    if std::fs::rename(env.perfil.join(&old), env.perfil.join(&new)).is_ok() {
                        dirs.push(new);
                    } else if std::fs::metadata(env.perfil.join(&old)).is_ok() {
                        dirs.push(old);
                    }
                }
            }
        }
        if step % 7 == 0 {
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    let mut expected: BTreeMap<String, u64> = BTreeMap::new();
    inventory(&env.perfil, &mut expected);
    let consulta = format!("ruta:{}", env.perfil.display());
    let t0 = Instant::now();
    loop {
        let (_, v) = env.json(&[&consulta]);
        let mut got: BTreeMap<String, u64> = BTreeMap::new();
        for r in v["resultados"].as_array().unwrap() {
            got.insert(
                r["ruta"].as_str().unwrap().to_string(),
                r["tamano_bytes"].as_u64().unwrap(),
            );
        }
        if got == expected {
            break;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(30),
            "no converge tras 30 s: faltan {:?} sobran {:?}",
            expected
                .keys()
                .filter(|k| !got.contains_key(*k))
                .take(5)
                .collect::<Vec<_>>(),
            got.keys()
                .filter(|k| !expected.contains_key(*k))
                .take(5)
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // La base no se reescribe: solo delta
    let base_after = std::fs::metadata(env.index_path()).unwrap();
    assert_eq!(base_after.len(), base_before.len());
    assert_eq!(
        base_after.modified().unwrap(),
        base_before.modified().unwrap()
    );
    stop_watcher(child);
}

#[test]
fn reinicio_y_recuperacion() {
    let env = Env::new();
    env.file("uno.txt", b"uno");
    env.file("dos.txt", b"dos");
    env.indexar();
    let (child, _rx) = start_watcher(&env);
    env.file("tres.txt", b"tres");
    wait_for(
        &env,
        &["tres"],
        |_, v| v["total"] == 1,
        Duration::from_secs(20),
    );
    // Interrupción abrupta del vigilante
    stop_watcher(child);
    // Cambios pendientes sin vigilante: alta y baja
    env.file("cuatro.txt", b"cuatro");
    std::fs::remove_file(env.perfil.join("uno.txt")).unwrap();
    // Temporal huérfano de una publicación interrumpida
    std::fs::write(env.data_dir().join("names.idx.tmp.99999.0"), b"huerfano").unwrap();
    // Reinicio: reconciliación inicial recupera los cambios pendientes
    let (child2, _rx2) = start_watcher(&env);
    wait_for(
        &env,
        &["cuatro"],
        |_, v| v["total"] == 1,
        Duration::from_secs(20),
    );
    wait_for(
        &env,
        &["uno.txt"],
        |_, v| v["total"] == 0,
        Duration::from_secs(20),
    );
    let (_, v) = env.json(&["ext:txt"]);
    assert_eq!(v["total"], 3, "dos, tres y cuatro");
    // El temporal huérfano se limpió al arrancar bajo lock
    assert!(!env.data_dir().join("names.idx.tmp.99999.0").exists());
    // La generación avanzó: gen 1 (indexar) + gen 2 (tres) + gen 3 (reconciliación)
    let out = env.stdout(&["estado"]);
    assert!(out.contains("Generación: 3"), "{}", out);
    stop_watcher(child2);
}
