//! Actuadores de energía y brillo en Rust, port de los actuadores del oráculo .NET.
//!
//! - `overlay` cambia el perfil de energía de Windows vía `powrprof.dll`.
//! - `brightness` lee y escribe el brillo del panel interno vía WMI.
//! - `eco_qos` limita la velocidad de ejecución de un proceso (`EcoQoS`).
//! - `boost` sube la clase de prioridad del proceso en primer plano.
//! - `remote` mantiene el sistema y la pantalla despiertos con una solicitud de energía.
//! - `snapshot` captura el estado original del sistema y lo restaura.
//!
//! Estos módulos usan FFI: el `unsafe` se concentra aquí y se documenta con `// SAFETY:`.

pub mod autonomous;
pub mod boost;
pub mod brightness;
pub mod eco_qos;
pub mod overlay;
pub mod remote;
pub mod snapshot;

pub use snapshot::ActuatorSnapshot;
