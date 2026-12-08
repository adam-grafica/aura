//! Escritura de JSON a mano. Se evita serde para no pagar ~200-300 KB
//! de binario ni coste de inicialización: el esquema es fijo y pequeño.

#![forbid(unsafe_code)]

use std::fmt::Write as _;

/// Escapa una cadena para JSON (comillas, barras y controles).
#[must_use]
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

/// Escribe una cadena opcional como valor JSON: `null` o el texto escapado entre comillas.
#[must_use]
pub fn opt_str(v: &Option<String>) -> String {
    match v {
        Some(s) => format!("\"{}\"", escape(s)),
        None => "null".to_string(),
    }
}
