//! Batería: `GetSystemPowerStatus` + `CallNtPowerInformation` + WMI para la tasa de descarga.
//!
//! `SYSTEM_BATTERY_STATE` expone capacidad de carga completa y restante en mWh,
//! pero NO la capacidad de diseño. Esa solo está disponible vía
//! `IOCTL_BATTERY_QUERY_INFORMATION` (`BATTERY_INFORMATION.DesignedCapacity`),
//! que se consulta una vez al arrancar porque es un valor estático.

use std::mem::size_of;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, GUID_DEVCLASS_BATTERY, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_CREATION_DISPOSITION, FILE_SHARE_MODE,
    FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Power::{
    BATTERY_INFORMATION, BATTERY_QUERY_INFORMATION, BatteryInformation, CallNtPowerInformation,
    GetSystemPowerStatus, IOCTL_BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_TAG,
    SYSTEM_BATTERY_STATE, SYSTEM_POWER_STATUS, SystemBatteryState,
};
use windows::core::{PCWSTR, w};

use crate::sensors::wmi;

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;

/// Todo lo que se puede saber de la batería en una lectura, cada dato por separado.
#[derive(Default, Clone, Copy)]
pub struct BatterySample {
    /// Carga 0–100 (`None` si no hay batería o el dato es 255).
    pub percent: Option<u8>,
    /// Enchufado a la red; `None` si `GetSystemPowerStatus` falló.
    pub ac_online: Option<bool>,
    /// El firmware dice que está cargando.
    pub charging: Option<bool>,
    /// Capacidad de diseño en mWh (solo se puede leer con `IOCTL`).
    pub design_mwh: Option<u32>,
    /// Capacidad real con la batería llena, en mWh.
    pub full_charge_mwh: Option<u32>,
    /// Carga restante en mWh.
    pub remaining_mwh: Option<u32>,
    /// Tasa instantánea de `SYSTEM_BATTERY_STATE`, en mW y en valor absoluto.
    pub rate_mw: Option<u32>,
}

/// Capacidad de diseño en mWh, leída una vez (`SetupAPI` + `IOCTL`, sin elevación).
#[must_use]
pub fn design_capacity_mwh() -> Option<u32> {
    // SAFETY: el conjunto de dispositivos se destruye antes de salir en todas las rutas, cada
    // interfaz se enumera con un índice acotado (0..8) y el detalle se lee en un búfer propio.
    unsafe {
        let hdev = SetupDiGetClassDevsW(
            Some(&GUID_DEVCLASS_BATTERY),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
        .ok()?;

        let mut result = None;

        for index in 0..8u32 {
            let mut did = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(hdev, None, &GUID_DEVCLASS_BATTERY, index, &mut did)
                .is_err()
            {
                break;
            }

            let mut required = 0u32;
            let _ =
                SetupDiGetDeviceInterfaceDetailW(hdev, &did, None, 0, Some(&mut required), None);
            if required == 0 {
                continue;
            }

            let mut buf = vec![0u8; required as usize];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(hdev, &did, Some(detail), required, None, None)
                .is_err()
            {
                continue;
            }

            let path = PCWSTR((*detail).DevicePath.as_ptr());
            if let Ok(handle) = CreateFileW(
                path,
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0),
                None,
                FILE_CREATION_DISPOSITION(3), // OPEN_EXISTING
                FILE_ATTRIBUTE_NORMAL,
                None,
            ) {
                result = query_design_capacity(handle);
                let _ = CloseHandle(handle);
                if result.is_some() {
                    break;
                }
            }
        }

        let _ = SetupDiDestroyDeviceInfoList(hdev);
        result
    }
}

/// # Safety
///
/// `device` debe ser un handle abierto a un dispositivo de batería con acceso de lectura y
/// escritura; la función emite `IOCTL` sobre él. El llamante conserva la propiedad del handle.
unsafe fn query_design_capacity(device: windows::Win32::Foundation::HANDLE) -> Option<u32> {
    // SAFETY: el llamante garantiza el handle. Los búferes son locales, del tamaño exacto que
    // declara cada llamada, y las estructuras van inicializadas antes de recibir la respuesta.
    unsafe {
        let timeout: u32 = 0;
        let mut tag: u32 = 0;
        let mut returned: u32 = 0;
        let ok = DeviceIoControl(
            device,
            IOCTL_BATTERY_QUERY_TAG,
            Some(&timeout as *const u32 as *const core::ffi::c_void),
            size_of::<u32>() as u32,
            Some(&mut tag as *mut u32 as *mut core::ffi::c_void),
            size_of::<u32>() as u32,
            Some(&mut returned),
            None,
        );
        if ok.is_err() || tag == 0 {
            return None;
        }

        let query = BATTERY_QUERY_INFORMATION {
            BatteryTag: tag,
            InformationLevel: BatteryInformation,
            AtRate: 0,
        };
        let mut info = BATTERY_INFORMATION::default();
        let ok = DeviceIoControl(
            device,
            IOCTL_BATTERY_QUERY_INFORMATION,
            Some(&query as *const _ as *const core::ffi::c_void),
            size_of::<BATTERY_QUERY_INFORMATION>() as u32,
            Some(&mut info as *mut _ as *mut core::ffi::c_void),
            size_of::<BATTERY_INFORMATION>() as u32,
            Some(&mut returned),
            None,
        );
        if ok.is_err() || info.DesignedCapacity == 0 {
            return None;
        }
        Some(info.DesignedCapacity)
    }
}

/// Lectura por ciclo: solo APIs de consulta (más baratas y sin handles).
#[must_use]
pub fn read_cached(design_mwh: Option<u32>) -> BatterySample {
    read_with_design(design_mwh)
}

/// Igual que `read`, pero con la capacidad de diseño ya conocida (evita repetir el `IOCTL`).
#[must_use]
pub fn read_with_design(design_mwh: Option<u32>) -> BatterySample {
    let mut sample = BatterySample {
        design_mwh,
        ..Default::default()
    };

    // SAFETY: la estructura es local y se inicializa antes de la llamada, que solo la rellena.
    unsafe {
        let mut sps = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut sps).is_ok() {
            // 255 = desconocido según la documentación.
            sample.percent = if sps.BatteryLifePercent == 255 {
                None
            } else {
                Some(sps.BatteryLifePercent)
            };
            sample.ac_online = match sps.ACLineStatus {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            };
        }

        let mut state = SYSTEM_BATTERY_STATE::default();
        let status = CallNtPowerInformation(
            SystemBatteryState,
            None,
            0,
            Some(&mut state as *mut _ as *mut core::ffi::c_void),
            size_of::<SYSTEM_BATTERY_STATE>() as u32,
        );
        if status.0 == 0 && state.BatteryPresent != 0 {
            sample.full_charge_mwh = nonzero(state.MaxCapacity);
            sample.remaining_mwh = nonzero(state.RemainingCapacity);
            // El campo es ULONG pero el valor va con signo: negativo al descargar. Se toma el valor
            // absoluto como hace el oráculo (Math.Abs), sin él saldría ~4,29e9.
            sample.rate_mw = discharge_rate_mw(state.Rate);
            sample.charging = Some(state.Charging != 0);
        }
    }

    sample
}

fn nonzero(v: u32) -> Option<u32> {
    if v == 0 { None } else { Some(v) }
}

/// Tasa de descarga en mW tal y como la publica el driver: `root\WMI: BatteryStatus`.
///
/// Es la misma fuente que usa el oráculo .NET (`BatteryRateSensor`), no
/// `SYSTEM_BATTERY_STATE.Rate`: medido en este equipo, el firmware actualiza ese contador a
/// saltos y las dos vías no coinciden en el mismo instante. Se devuelve `None` si la batería no
/// está descargando o si el valor no es positivo, igual que el oráculo.
#[must_use]
pub fn wmi_discharge_rate_mw() -> Option<u32> {
    let services = wmi::Services::open(r"ROOT\WMI")?;
    let object = services.first(&wmi::select("DischargeRate, Discharging", "BatteryStatus"))?;

    if !wmi::bool_field(&object, w!("Discharging"))? {
        return None;
    }

    let rate = wmi::u32_field(&object, w!("DischargeRate"))?;
    (rate > 0).then_some(rate)
}

/// Tasa de carga o descarga en mW, en valor absoluto. Cero significa "sin dato".
fn discharge_rate_mw(raw: u32) -> Option<u32> {
    let signed = i32::from_ne_bytes(raw.to_ne_bytes());
    if signed == 0 {
        None
    } else {
        Some(signed.unsigned_abs())
    }
}

/// Alias usado por el bench.
#[must_use]
pub fn read() -> BatterySample {
    read_with_design(None)
}
