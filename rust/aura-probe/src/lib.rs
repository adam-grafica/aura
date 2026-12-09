//! Sensores del daemon Aura en Rust: solo consulta, sin escrituras ni elevación.
//!
//! La separación es deliberada:
//!
//! - `json` y `snapshot` escriben el esquema fijo a mano y son puros (`#![forbid(unsafe_code)]`).
//! - `sensors::cpu_usage` contiene la aritmética de contadores, también pura y comprobable.
//! - los módulos de `sensors` que hablan con Win32 concentran el `unsafe`, con `// SAFETY:`.
//!
#![warn(missing_docs)]

//! El contrato de salida es el mismo bloque `sensors` de `SensorSnapshot` del oráculo .NET:
//! si un campo cambia de tipo o de significado, la paridad está rota.

pub mod actuators;
pub mod corpus;
pub mod engine;
pub mod json;
pub mod sensors;
pub mod snapshot;
