//! CPU/RAM: `GetLogicalProcessorInformationEx`, `GlobalMemoryStatusEx`,
//! `GetLastInputInfo` + `GetTickCount64`.

use std::mem::size_of;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};
use windows::Win32::System::Threading::{ALL_PROCESSOR_GROUPS, GetActiveProcessorCount};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

/// Núcleos del equipo. Ambos campos son opcionales porque cada API puede fallar por su cuenta.
#[derive(Default, Clone, Copy)]
pub struct CpuInfo {
    /// Procesadores lógicos (hilos), como los cuenta Windows.
    pub logical: Option<u32>,
    /// Núcleos físicos, sin contar el multithreading.
    pub physical: Option<u32>,
}

/// Devuelve (CPU, RAM total en bytes).
#[must_use]
pub fn hardware() -> (CpuInfo, Option<u64>) {
    (cpu(), ram_total())
}

/// Núcleos lógicos y físicos del equipo.
#[must_use]
pub fn cpu() -> CpuInfo {
    CpuInfo {
        logical: logical_processors(),
        physical: physical_cores(),
    }
}

/// Procesadores lógicos del sistema, con la misma semántica que el oráculo
/// (`GetActiveProcessorCount(ALL_PROCESSOR_GROUPS)`).
///
/// No se usa `available_parallelism`: devuelve lo que permite la máscara de afinidad del
/// proceso, no lo que tiene el equipo. Como este número es el denominador del reparto de CPU del
/// primer plano, con una afinidad restringida daría porcentajes más altos que el oráculo sin que
/// nada falle. Si la API no responde (no debería), se cae a la estimación de la `std`.
fn logical_processors() -> Option<u32> {
    // SAFETY: la función no escribe memoria y acepta el grupo especial; devuelve 0 si no existe.
    let count = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
    if count > 0 {
        return Some(count);
    }

    std::thread::available_parallelism()
        .ok()
        .map(|n| u32::try_from(n.get()).unwrap_or(1))
}

/// Núcleos físicos: un registro por núcleo en la consulta `RelationProcessorCore`.
fn physical_cores() -> Option<u32> {
    let mut buf = vec![0u64; 4096]; // 32 KB, alineado a 8
    let mut len: u32 = (buf.len() * size_of::<u64>()) as u32;
    let ptr = buf
        .as_mut_ptr()
        .cast::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>();

    // SAFETY: el búfer es válido para `len` bytes y la API escribe como mucho esa cantidad.
    // Si no cabe, devuelve error y se descarta el contenido.
    let status =
        unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, Some(ptr), &mut len) };
    if status.is_err() {
        return None;
    }

    let base = ptr.cast::<u8>();
    let mut offset = 0usize;
    let mut cores = 0u32;

    // La API devuelve registros consecutivos con su propio tamaño. Se leen con `read_unaligned`
    // para no construir referencias que dependan de una alineación que solo garantiza el sistema.
    while offset + size_of::<SYSTEM_HEADER>() <= len as usize {
        // SAFETY: quedan al menos `size_of::<SYSTEM_HEADER>()` bytes por leer.
        let header = unsafe { std::ptr::read_unaligned(base.add(offset).cast::<SYSTEM_HEADER>()) };
        let size = header.size as usize;

        // Un registro de tamaño cero o que se sale del búfer sería un error del sistema: se corta
        // en vez de seguir leyendo memoria que no es nuestra.
        if size < size_of::<SYSTEM_HEADER>() || offset + size > len as usize {
            break;
        }

        if header.relationship == RelationProcessorCore.0 {
            cores += 1;
        }
        offset += size;
    }

    (cores > 0).then_some(cores)
}

/// Cabecera común de `SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX`.
#[repr(C)]
struct SYSTEM_HEADER {
    relationship: i32,
    size: u32,
}

/// Memoria física total en bytes.
#[must_use]
pub fn ram_total() -> Option<u64> {
    let mut ms = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: la estructura es local y `dwLength` ya lleva su tamaño, como exige la API.
    unsafe { GlobalMemoryStatusEx(&mut ms) }.ok()?;
    Some(ms.ullTotalPhys)
}

/// Contadores de CPU del equipo, para calcular el uso entre dos muestras.
#[must_use]
pub fn system_times() -> Option<crate::sensors::cpu_usage::CpuTimes> {
    use windows::Win32::System::Threading::GetSystemTimes;

    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();

    // SAFETY: los tres punteros apuntan a locales inicializadas.
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };

    Some(crate::sensors::cpu_usage::CpuTimes {
        idle: to_u64(idle),
        kernel: to_u64(kernel),
        user: to_u64(user),
    })
}

fn to_u64(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// Segundos desde la última entrada del usuario.
#[must_use]
pub fn idle_seconds() -> Option<f64> {
    let mut lii = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: la estructura es local y `cbSize` ya lleva su tamaño, como exige la API.
    let ok = unsafe { GetLastInputInfo(&mut lii) };
    if !ok.as_bool() {
        return None;
    }
    // SAFETY: no recibe parámetros ni escribe memoria; la lectura es atómica.
    let now = unsafe { GetTickCount64() };
    // dwTime es el tick de 32 bits truncado: se compara en aritmética de 32 bits.
    let idle_ms = u64::from((now as u32).wrapping_sub(lii.dwTime));
    Some(idle_ms as f64 / 1000.0)
}
