mod common;

use common::Env;

#[test]
fn esquema_bench_pequeno() {
    let env = Env::new();
    let o = env.run(&["bench", "--sintetico", "--registros", "2000", "--json"]);
    assert_eq!(
        o.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    let raw = String::from_utf8(o.stdout).unwrap();
    let v: serde_json::Value = serde_json::from_str(raw.trim()).expect("JSON de bench válido");
    assert_eq!(v["version"], 1);
    assert_eq!(v["registros"], 2000);
    assert_eq!(v["semilla"], 42);
    assert_eq!(v["muestras"], 50);
    assert!(v["indice_bytes"].as_u64().unwrap() > 0);
    assert!(v["rss_bytes"].as_u64().unwrap() > 0);
    for m in ["motor_ms", "cli_ms"] {
        let p50 = v[m]["p50"].as_f64().expect("p50 numérico");
        let p95 = v[m]["p95"].as_f64().expect("p95 numérico");
        assert!(p50.is_finite() && p95.is_finite(), "{}", m);
        assert!(p50 >= 0.0 && p95 >= 0.0, "{}", m);
        assert!(p50 <= p95 + 1e-9, "{}: p50 {} > p95 {}", m, p50, p95);
    }
    assert!(v["generacion_ms"]
        .as_f64()
        .expect("generacion_ms")
        .is_finite());
    // No debe tocar el índice real del usuario: el directorio aislado sigue sin names.idx
    assert!(!env.index_path().exists());
    // Salida humana (sin --json) también funciona
    let o = env.run(&["bench", "--sintetico", "--registros", "500"]);
    assert_eq!(o.status.code(), Some(0));
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("RoyoFind — benchmark sintético"));
    assert!(out.contains("Motor (ms)"));
}
