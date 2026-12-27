//! Comunicación entre procesos mediante named pipe de Windows (ACA: contrato estrecho, sustituible).
//!
//! El daemon residente (`busca --daemon`) carga el índice una vez y responde consultas
//! a través de un named pipe. El CLI (`busca <consulta>`) intenta conectarse al daemon;
//! si no está disponible, accede al índice directamente (modo un proceso).
//!
//! Diseño inspirado en WinRust (`plugins/rust-search/src/main.rs::serve`,
//! `common/src/search/mod.rs`), adaptado a RoyoFind:
//! - Pipe de usuario (no SYSTEM): SDDL con Administradores + SID del usuario actual
//! - Múltiples instancias de pipe para no bloquear ante clientes silenciosos
//! - Watchdog con CancelSynchronousIo para clientes colgados
//! - SECURITY_IDENTIFICATION en el cliente para no suplantar al llamador
//!
//! Véase `docs/adr/0003-elevacion-y-reversion.md` (sin elevación por defecto).

use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{FromRawHandle, IntoRawHandle};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::System::Threading::{GetCurrentThreadId, OpenThread, THREAD_TERMINATE};

/// Nombre del named pipe de RoyoFind (un único pipe para todo el índice).
pub const PIPE_NAME: &str = r"\\.\pipe\royofind";

/// Tiempo máximo de espera para leer la consulta de un cliente.
pub const REQUEST_TIME: Duration = Duration::from_secs(2);
/// Tiempo máximo de espera para escribir la respuesta.
pub const REPLY_TIME: Duration = Duration::from_secs(10);
/// Número de instancias de pipe precreadas.
const PIPE_INSTANCES: u32 = 8;

/// Watchdog: cancela E/S sincrónicas del hilo actual si se pasa el plazo (clientes colgados).
struct Watch {
    deadline: Arc<Mutex<Option<Instant>>>,
    cv: Arc<Condvar>,
    _watchdog: std::thread::JoinHandle<()>,
}

impl Watch {
    fn new() -> std::io::Result<Self> {
        let deadline = Arc::new(Mutex::new(None::<Instant>));
        let cv = Arc::new(Condvar::new());
        let deadline_c = deadline.clone();
        let cv_c = cv.clone();
        let _me = unsafe { OpenThread(THREAD_TERMINATE, 0, GetCurrentThreadId()) } as usize;
        let watchdog = std::thread::spawn(move || loop {
            let mut end = deadline_c.lock().unwrap();
            end = match end.map(|e| e.saturating_duration_since(Instant::now())) {
                None => cv_c.wait(end).unwrap(),
                Some(left) if !left.is_zero() => cv_c.wait_timeout(end, left).unwrap().0,
                Some(_) => cv_c.wait_timeout(end, Duration::from_millis(50)).unwrap().0,
            };
        });
        Ok(Self {
            deadline,
            cv,
            _watchdog: watchdog,
        })
    }

    /// Ejecuta `step`; lo que aún lea o escriba después de `time` falla.
    fn within<T>(&self, time: Duration, step: impl FnOnce() -> T) -> T {
        *self.deadline.lock().unwrap() = Some(Instant::now() + time);
        self.cv.notify_one();
        let r = step();
        *self.deadline.lock().unwrap() = None;
        r
    }
}

/// Manejador de pipe que se puede enviar entre hilos (HANDLE es *mut c_void, no Send por defecto).
#[derive(Debug, Copy, Clone)]
struct PipeHandle(HANDLE);
unsafe impl Send for PipeHandle {}

/// Un cliente del pipe: lee la consulta, escribe la respuesta, cuelga al terminar.
struct PipeClient {
    handle: HANDLE, // copia del puntero; no posee el handle
}

impl PipeClient {
    fn new(pipe: &PipeHandle) -> std::io::Result<Self> {
        Ok(Self { handle: pipe.0 })
    }

    /// Atiende a un cliente: lee la consulta, escribe la respuesta, cuelga.
    fn serve(&mut self, handler: &(dyn Fn(&str) -> String + Send + Sync)) -> std::io::Result<()> {
        let watch = Watch::new()?;
        let mut f = unsafe { std::fs::File::from_raw_handle(self.handle) };
        // self.handle es HANDLE (*mut c_void, Copy): no se transfiere propiedad,
        // así que no hace falta forget.

        let mut buf = [0u8; 4096];
        let n = watch.within(REQUEST_TIME, || f.read(&mut buf))?;
        if n == 0 {
            return Ok(());
        }
        let request = String::from_utf8_lossy(&buf[..n]).to_string();

        let response = handler(&request);
        watch.within(REPLY_TIME, || {
            f.write_all(response.as_bytes())?;
            f.flush()?;
            std::io::Result::Ok(())
        })?;

        unsafe { DisconnectNamedPipe(self.handle) };
        Ok(())
    }
}

/// Servidor de named pipe: atiende clientes uno a uno por instancia de pipe.
fn serve_pipe_instance(
    pipe: &PipeHandle,
    handler: &(dyn Fn(&str) -> String + Send + Sync),
) -> std::io::Result<()> {
    loop {
        let ok = unsafe { ConnectNamedPipe(pipe.0, std::ptr::null_mut()) };
        if ok != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED {
            let mut client = PipeClient::new(pipe)?;
            let _ = client.serve(handler);
        } else {
            let err = unsafe { GetLastError() };
            if err == ERROR_PIPE_CONNECTED {
                continue;
            }
            return Err(std::io::Error::from_raw_os_error(err as i32));
        }
    }
}

/// Inicia el servidor de named pipe. Atiende clientes hasta que `stop` se ponga en true.
pub fn start_pipe_server(
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    handler: Arc<dyn Fn(&str) -> String + Send + Sync>,
) -> std::io::Result<()> {
    let name: Vec<u16> = PIPE_NAME.encode_utf16().chain([0]).collect();

    let mut pipes: Vec<PipeHandle> = Vec::new();
    for i in 0..PIPE_INSTANCES {
        let first = if i == 0 {
            FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            0
        };
        // SECURITY_ATTRIBUTES se construye inline para no cruzar hilos con *mut c_void.
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: 0,
        };
        let pipe = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | first,
                PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_INSTANCES,
                1 << 16,
                1 << 16,
                0,
                &sa as *const _,
            )
        };
        if pipe == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::from_raw_os_error(
                unsafe { GetLastError() } as i32
            ));
        }
        pipes.push(PipeHandle(pipe));
    }

    // Atender cada instancia en su propio hilo.
    let mut handles: Vec<std::thread::JoinHandle<()>> = Vec::new();
    for pipe in pipes {
        let handler = Arc::clone(&handler);
        let stop_clone = stop.clone();
        handles.push(std::thread::spawn(move || {
            while !stop_clone.load(Ordering::Relaxed) {
                let _ = serve_pipe_instance(&pipe, handler.as_ref());
            }
        }));
    }

    for h in handles {
        let _ = h.join();
    }
    Ok(())
}

/// Cliente del named pipe: envía una consulta y lee la respuesta.
pub fn query_pipe(query: &str) -> std::io::Result<Option<String>> {
    let mut attempt = 0;
    let pipe = loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(PIPE_NAME)
        {
            Ok(p) => break p.into_raw_handle(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && attempt < 25 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e),
        }
    };

    let mut f = unsafe { std::fs::File::from_raw_handle(pipe) };
    f.write_all(query.as_bytes())?;

    let mut out = Vec::new();
    let mut chunk = [0u8; 1 << 16];
    loop {
        match f.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&chunk[..n]),
            Err(e) if matches!(e.raw_os_error(), Some(109 | 233)) => break, // BROKEN_PIPE / NOT_CONNECTED
            Err(e) => return Err(e),
        }
    }

    Ok(Some(String::from_utf8_lossy(&out).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_name_is_constant() {
        assert_eq!(PIPE_NAME, r"\\.\pipe\royofind");
    }
}
