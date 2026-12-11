//! Núcleo del daemon Aura en Rust: sensores, motor de decisión y actuadores.
//!
//! La separación es deliberada:
//!
//! - `json` y `snapshot` escriben el esquema fijo a mano y son puros (`#![forbid(unsafe_code)]`).
//! - `sensors::cpu_usage` contiene la aritmética de contadores, también pura y comprobable.
//! - los módulos de `sensors` solo leen; los de `actuators` escriben con APIs documentadas.
//! - todo el `unsafe` de Win32 se concentra en esos módulos y se documenta con `// SAFETY:`.
//!
#![warn(missing_docs)]

//! El contrato de salida es el mismo bloque `sensors` de `SensorSnapshot` del oráculo .NET:
//! si un campo cambia de tipo o de significado, la paridad está rota.

pub mod actuators;
pub mod corpus;
pub mod daemon;
pub mod engine;
pub mod install;
pub mod json;
pub mod sensors;
pub mod shadow;
pub mod snapshot;
mod time;
