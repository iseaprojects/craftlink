//! Deja la biblioteca de Steam junto al ejecutable.
//!
//! `steamworks-sys` copia `steam_api*` del SDK a su propio `OUT_DIR`
//! (`target/<perfil>/build/steamworks-sys-*/out/`), que no es donde el cargador
//! la busca al arrancar el binario. Sin este paso, en un clon limpio
//! `cargo run` falla con «no se encuentra steam_api64.dll» (Windows) o
//! «libsteam_api.so: cannot open shared object file» (Linux).
//!
//! Sólo copia; no enlaza ni genera nada. Si no encuentra la biblioteca, avisa y
//! deja que el enlace falle con su propio mensaje.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let Ok(out) = env::var("OUT_DIR") else {
        return;
    };
    let out = PathBuf::from(out);
    // OUT_DIR = target/<perfil>/build/<crate>-<hash>/out
    let Some(perfil) = out.ancestors().nth(3) else {
        return;
    };

    let objetivo = env::var("TARGET").unwrap_or_default();
    let nombre = if objetivo.contains("windows") {
        "steam_api64.dll"
    } else if objetivo.contains("linux") {
        "libsteam_api.so"
    } else {
        return;
    };

    let destino = perfil.join(nombre);
    if destino.is_file() {
        return;
    }

    let Ok(entradas) = fs::read_dir(perfil.join("build")) else {
        return;
    };
    for entrada in entradas.flatten() {
        let candidato = entrada.path().join("out").join(nombre);
        if candidato.is_file() && fs::copy(&candidato, &destino).is_ok() {
            return;
        }
    }

    println!(
        "cargo:warning=no encontré {nombre} en la salida de steamworks-sys; \
         cópiala junto al ejecutable antes de arrancarlo"
    );
}
