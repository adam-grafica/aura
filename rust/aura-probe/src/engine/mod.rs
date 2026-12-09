//! Motor de decisión de Aura en Rust, con paridad exacta sobre el corpus del oráculo .NET.
//!
//! - `governor` es el port de `Governor` + `FluidityGuard`: máquina de estados pura,
//!   determinista y sin reloj propio (recibe el instante en cada tick).
//! - `replay` recalcula el corpus congelado y lo compara campo a campo.
//! - `sampler` arranca un hilo de muestreo a 2 s que publica la última decisión sobre
//!   estado en caché, para el daemon.
//!
//! No hay `unsafe` en el camino de decisión: el actuador del replay es `DryRun` y el
//! sampler solo lee sensores.

#![forbid(unsafe_code)]

pub mod governor;
pub mod live;
pub mod replay;
pub mod sampler;

pub use governor::{
    Decision, DryRunActuator, Fluidity, FluidityGuard, Governor, PowerActuator, PowerProfile,
};
pub use live::LiveActuator;
pub use replay::replay;
pub use sampler::Sampler;
