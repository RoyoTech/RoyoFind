//! Comunicación entre procesos mediante named pipe de Windows (ACA: contrato estrecho, sustituible).
//!
//! El daemon residente (`busca --daemon`) carga el índice una vez y responde consultas
//! a través de un named pipe. El CLI (`busca <consulta>`) intenta conectarse al daemon;
//! si no está disponible, accede al índice directamente (modo un proceso).
//!
//! Diseño inspirado en WinRust (`plugins/rust-search/src/main.rs::serve`,
//! `common/src/search/mod.rs`), adaptado a RoyoFind:
//! - Pipe de usuario (sin elevación) con `PIPE_REJECT_REMOTE_CLIENTS`
//! - Múltiples instancias de pipe para no bloquear ante clientes silenciosos
//! - Watchdog con `CancelSynchronousIo` y cierre limpio (sin fugas de hilo ni handle)
//! - `SECURITY_IDENTIFICATION` en el cliente para no suplantar al llamador

use std::io::{Read, Write};
use std::mem::ManuallyDrop;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{FromRawHandle, IntoRawHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::System::Threading::{GetCurrentThreadId, OpenThread, THREAD_TERMINATE};
use windows_sys::Win32::System::IO::CancelSynchronousIo;

/// Nombre del named pipe de RoyoFind (un único pipe para todo el índice).
pub const PIPE_NAME: &str = r"\\.\pipe\royofind";

/// Tiempo máximo de espera para leer la consulta de un cliente.
pub const REQUEST_TIME: Duration = Duration::from_secs(2);
/// Tiempo máximo de espera para escribir la respuesta.
pub const REPLY_TIME: Duration = Duration::from_secs(10);
/// Tamaño máximo de una consulta recibida por el pipe (64 KiB).
const MAX_REQUEST_BYTES: usize = 64 * 1024;
/// Número de instancias de pipe precreadas.
const PIPE_INSTANCES: u32 = 8;

#[derive(Default)]
struct WatchState {
    deadline: Option<Instant>,
    stop: bool,
}

/// Watchdog: cancela E/S sincrónicas del hilo actual si se pasa el plazo (clientes colgados).
/// Al destruirse detiene su hilo auxiliar y cierra el handle del hilo vigilado.
struct Watch {
    state: Arc<(Mutex<WatchState>, Condvar)>,
    thread_handle: usize,
    watchdog: Option<std::thread::JoinHandle<()>>,
}

impl Watch {
    fn new() -> std::io::Result<Self> {
        let state = Arc::new((Mutex::new(WatchState::default()), Condvar::new()));
        let state_c = Arc::clone(&state);
        let me = unsafe { OpenThread(THREAD_TERMINATE, 0, GetCurrentThreadId()) };
        if me.is_null() {
            return Err(std::io::Error::from_raw_os_error(
                unsafe { GetLastError() } as i32
            ));
        }
        let me_addr = me as usize;
        let watchdog = std::thread::spawn(move || {
            let (lock, cv) = &*state_c;
            loop {
                let mut g = lock.lock().unwrap_or_else(|p| p.into_inner());
                if g.stop {
                    break;
                }
                match g.deadline {
                    None => {
                        g = cv.wait(g).unwrap_or_else(|p| p.into_inner());
                        drop(g);
                    }
                    Some(end) => {
                        let now = Instant::now();
                        if now >= end {
                            let _ = unsafe { CancelSynchronousIo(me_addr as HANDLE) };
                            g.deadline = None;
                        } else {
                            let left = end.saturating_duration_since(now);
                            let (g2, _) =
                                cv.wait_timeout(g, left).unwrap_or_else(|p| p.into_inner());
                            drop(g2);
                        }
                    }
                }
            }
        });
        Ok(Self {
            state,
            thread_handle: me_addr,
            watchdog: Some(watchdog),
        })
    }

    /// Ejecuta `step`; si se supera `time`, `CancelSynchronousIo` aborta la E/S pendiente.
    fn within<T>(&self, time: Duration, step: impl FnOnce() -> T) -> T {
        let (lock, cv) = &*self.state;
        {
            let mut g = lock.lock().unwrap_or_else(|p| p.into_inner());
            g.deadline = Some(Instant::now() + time);
            cv.notify_one();
        }
        let r = step();
        {
            let mut g = lock.lock().unwrap_or_else(|p| p.into_inner());
            g.deadline = None;
            cv.notify_one();
        }
        r
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let (lock, cv) = &*self.state;
        {
            let mut g = lock.lock().unwrap_or_else(|p| p.into_inner());
            g.stop = true;
            g.deadline = None;
            cv.notify_one();
        }
        if let Some(j) = self.watchdog.take() {
            let _ = j.join();
        }
        if self.thread_handle != 0 {
            unsafe { CloseHandle(self.thread_handle as HANDLE) };
        }
    }
}

/// Manejador de pipe propietario (cierra el `HANDLE` una sola vez al destruirse).
#[derive(Debug)]
struct PipeHandle(HANDLE);
unsafe impl Send for PipeHandle {}

impl Drop for PipeHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// Atiende una conexión sobre la instancia de pipe sin transferir propiedad del `HANDLE`.
fn serve_client(
    pipe: &PipeHandle,
    handler: &(dyn Fn(&str) -> String + Send + Sync),
) -> std::io::Result<()> {
    let watch = Watch::new()?;
    // ManuallyDrop evita que File::drop cierre pipe.0; PipeHandle es el único propietario.
    let mut f = ManuallyDrop::new(unsafe { std::fs::File::from_raw_handle(pipe.0) });

    let mut req = Vec::new();
    let mut buf = [0u8; 4096];
    let n = watch.within(REQUEST_TIME, || f.read(&mut buf))?;
    if n == 0 {
        unsafe { DisconnectNamedPipe(pipe.0) };
        return Ok(());
    }
    req.extend_from_slice(&buf[..n]);
    // Si el primer read llenó el buffer, comprobar si quedan bytes inmediatos sin bloquear.
    if n == buf.len() {
        while req.len() < MAX_REQUEST_BYTES {
            let mut avail: u32 = 0;
            let ok = unsafe {
                PeekNamedPipe(
                    pipe.0,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut avail,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 || avail == 0 {
                break;
            }
            let want = (avail as usize)
                .min(buf.len())
                .min(MAX_REQUEST_BYTES - req.len());
            let r = watch.within(REQUEST_TIME, || f.read(&mut buf[..want]))?;
            if r == 0 {
                break;
            }
            req.extend_from_slice(&buf[..r]);
        }
    }
    let request = String::from_utf8_lossy(&req).into_owned();

    let response = handler(&request);
    let _ = watch.within(REPLY_TIME, || {
        f.write_all(response.as_bytes())?;
        f.flush()
    });

    unsafe { DisconnectNamedPipe(pipe.0) };
    Ok(())
}

/// Servidor de named pipe: atiende clientes uno a uno por instancia de pipe.
fn serve_pipe_instance(
    pipe: &PipeHandle,
    stop: &AtomicBool,
    handler: &(dyn Fn(&str) -> String + Send + Sync),
) -> std::io::Result<()> {
    while !stop.load(Ordering::Relaxed) {
        let ok = unsafe { ConnectNamedPipe(pipe.0, std::ptr::null_mut()) };
        if ok != 0 {
            if stop.load(Ordering::Relaxed) {
                unsafe { DisconnectNamedPipe(pipe.0) };
                break;
            }
            let _ = serve_client(pipe, handler);
        } else {
            let err = unsafe { GetLastError() };
            if err == ERROR_PIPE_CONNECTED {
                let _ = serve_client(pipe, handler);
            } else if err == ERROR_OPERATION_ABORTED || stop.load(Ordering::Relaxed) {
                break;
            } else {
                return Err(std::io::Error::from_raw_os_error(err as i32));
            }
        }
    }
    Ok(())
}

/// Inicia el servidor de named pipe. Atiende clientes hasta que `stop` se ponga en true.
pub fn start_pipe_server(
    stop: Arc<AtomicBool>,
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

    let mut handles: Vec<std::thread::JoinHandle<()>> = Vec::new();
    for pipe in pipes {
        let handler = Arc::clone(&handler);
        let stop_clone = Arc::clone(&stop);
        handles.push(std::thread::spawn(move || {
            let _ = serve_pipe_instance(&pipe, &stop_clone, handler.as_ref());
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
