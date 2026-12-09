//! Instancia única del daemon con el mutex de Windows, como el `Global\Aura.Agent`
//! del oráculo. Si el mutex ya existe, el proceso se sale sin tocar nada.

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex};
use windows::core::PCWSTR;

/// Handle del mutex que acredita que este proceso es el único daemon.
pub(crate) struct SingleInstance {
    handle: HANDLE,
}

impl SingleInstance {
    /// Intenta crear el mutex. `Ok(None)` significa que ya hay otro daemon.
    pub(crate) fn acquire(name: &str) -> Result<Option<Self>, u32> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();

        // SAFETY: el nombre es una cadena UTF-16 terminada en cero que vive hasta
        // después de la llamada; no se pasa SecurityAttributes (predeterminada).
        let Ok(handle) = (unsafe { CreateMutexW(None, true, PCWSTR(wide.as_ptr())) }) else {
            // SAFETY: solo se lee el último error del hilo; no hay punteros.
            return Err(unsafe { GetLastError() }.0);
        };

        // SAFETY: se consulta el último error inmediatamente después de crear el
        // mutex; `ERROR_ALREADY_EXISTS` significa que otro proceso lo tenía.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // SAFETY: el handle se creó en esta función y no se usa después.
            let _ = unsafe { CloseHandle(handle) };
            return Ok(None);
        }

        Ok(Some(Self { handle }))
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: el handle pertenece a este proceso y el mutex se creó con
        // propiedad inicial; se libera y se cierra exactamente una vez.
        unsafe {
            let _ = ReleaseMutex(self.handle);
            let _ = CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SingleInstance;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_name() -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |value| value.as_nanos());
        format!("Local\\Aura.Test.{}.{nanos}", std::process::id())
    }

    #[test]
    fn a_second_instance_is_rejected_until_the_first_drops() {
        let name = unique_name();
        let first = SingleInstance::acquire(&name).expect("sin error de Win32");
        assert!(first.is_some(), "la primera instancia debe crearse");

        let second = SingleInstance::acquire(&name).expect("sin error de Win32");
        assert!(second.is_none(), "la segunda instancia debe rechazarse");

        drop(first);

        let third = SingleInstance::acquire(&name).expect("sin error de Win32");
        assert!(third.is_some(), "tras soltar, el nombre queda libre");
    }
}
