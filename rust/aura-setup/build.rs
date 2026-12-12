//! Copia el payload listo para incrustar en el asistente (AuraSetup.exe).
//!
//! El script de paquete compila antes el daemon y el panel, los dispone en
//! el staging y compila este crate con AURA_PAYLOAD_DIR apuntando ahi: el
//! resultado es un unico ejecutable autocontenido. Sin esa variable (build
//! de desarrollo), los payloads quedan vacios y el asistente funciona en
//! modo carpeta junto al payload clasico.

use std::path::{Path, PathBuf};

fn copy_if_present(from: &Path, to: &Path) {
    if from.is_file() {
        let _ = std::fs::copy(from, to);
        println!("cargo:rerun-if-changed={}", from.display());
    } else {
        let _ = std::fs::write(to, b"");
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=AURA_PAYLOAD_DIR");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir.join("../..");

    if let Ok(dir) = std::env::var("AURA_PAYLOAD_DIR") {
        let payload = PathBuf::from(dir);
        copy_if_present(&payload.join("Aura.exe"), &out_dir.join("payload-Aura.exe"));
        copy_if_present(
            &payload.join("panel").join("Aura.Panel.exe"),
            &out_dir.join("payload-Aura.Panel.exe"),
        );
        copy_if_present(&payload.join("aura.ico"), &out_dir.join("payload-aura.ico"));
        copy_if_present(
            &payload.join("guia").join("GUIA-WINDOWS.pdf"),
            &out_dir.join("GUIA-WINDOWS.pdf"),
        );
    } else {
        for name in [
            "payload-Aura.exe",
            "payload-Aura.Panel.exe",
            "payload-aura.ico",
            "GUIA-WINDOWS.pdf",
        ] {
            let _ = std::fs::write(out_dir.join(name), b"");
        }
    }

    copy_if_present(
        &repo_root.join("assets/branding/aura-wizard.bmp"),
        &out_dir.join("aura-wizard.bmp"),
    );
    copy_if_present(
        &repo_root.join("docs/GUIA-WINDOWS.md"),
        &out_dir.join("GUIA-WINDOWS.md"),
    );
    copy_if_present(
        &repo_root.join("assets/guide/energia-bateria.png"),
        &out_dir.join("energia-bateria.png"),
    );
    copy_if_present(
        &repo_root.join("assets/guide/recomendaciones.png"),
        &out_dir.join("recomendaciones.png"),
    );
    copy_if_present(
        &repo_root.join("assets/guide/energia-top.bmp"),
        &out_dir.join("energia-top.bmp"),
    );
    copy_if_present(
        &repo_root.join("assets/guide/energia-bottom.bmp"),
        &out_dir.join("energia-bottom.bmp"),
    );
    copy_if_present(
        &repo_root.join("assets/guide/energia-bateria.bmp"),
        &out_dir.join("energia-bateria.bmp"),
    );
}
