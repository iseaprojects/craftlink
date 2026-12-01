//! Modo consola clásico (`--cli`).

use std::io;

use tokio::sync::{mpsc, watch};

use crate::*;

/// Modo consola clásico. Sólo se entra con `--cli` desde una terminal.
pub(crate) async fn run_cli() -> Result<(), Box<dyn std::error::Error>> {
    print_banner();
    let (cmd_tx, evt_rx, me) = iniciar_steam().await?;
    emit!("Steam: AnonGameServer {}\n", me.raw());

    // Ctrl+C se convierte en la misma señal de parada que usa la ventana al
    // cerrarse, así Host y Cliente tienen un único camino de salida.
    let (stop_tx, stop_rx) = watch::channel(false);
    tokio::spawn(async move {
        match tokio::signal::ctrl_c().await {
            Ok(()) => {
                let _ = stop_tx.send(true);
            }
            Err(e) => {
                emit_err!("Could not listen for Ctrl+C: {e}");
                // Mantener vivo el emisor: si se cae, el bucle creería que
                // alguien pidió parada y se cerraría solo.
                std::future::pending::<()>().await;
            }
        }
    });

    // --- Menú ---------------------------------------------------------------
    emit!("Select a mode:");
    emit!("  [1] Be Host (Create Room)");
    emit!("  [2] Join Room (Paste Host code)");
    let choice = prompt_line("> ").await?;

    // La consola no tiene ventana: se le da un canal de órdenes alimentado por
    // lo que se escriba, para que Host y Cliente usen el mismo bucle que en la
    // GUI (expulsar, bloquear, cambiar el PIN o el modo de ruta).
    let (ordenes_tx, mut ordenes) = mpsc::unbounded_channel::<CmdGui>();

    match choice.as_str() {
        "1" => {
            let pin = prompt_line(t!("Room PIN (optional, Enter = no PIN): ")).await?;
            emit!("Where the world comes from:");
            emit!("  [1] Detect \"Open to LAN\" (automatic)");
            emit!("  [2] Dedicated server / manual port");
            let origen = match prompt_line("> ").await?.as_str() {
                "2" => {
                    let texto = prompt_line(t!("Local TCP port (Enter = 25565): ")).await?;
                    let puerto = if texto.trim().is_empty() {
                        25565
                    } else {
                        match validar_puerto(&texto) {
                            Ok(puerto) => puerto,
                            Err(e) => return Err(io::Error::other(e).into()),
                        }
                    };
                    let texto = prompt_line(t!("Server name (Enter = CraftLink Server): ")).await?;
                    let motd = if texto.trim().is_empty() {
                        t!("CraftLink Server").to_string()
                    } else {
                        texto
                    };
                    OrigenMundo::Manual { puerto, motd }
                }
                _ => OrigenMundo::Lan,
            };
            emit!("[Console] With the room open you can type `ayuda` (or `help`) to see the commands.");
            start_stdin_orders(ordenes_tx.clone());
            run_host(cmd_tx, evt_rx, me, stop_rx, &mut ordenes, pin, origen).await?
        }
        "2" => {
            let raw = prompt_line(t!("Paste the Host code (CL-… or the ID): ")).await?;
            let host = parsear_codigo(&raw)?;
            let pin = prompt_line(t!("PIN (optional, Enter = no PIN): ")).await?;
            emit!("Connection route:");
            for (i, modo) in ModoRuta::TODOS.iter().enumerate() {
                emit!("  [{}] {}", i + 1, modo.etiqueta());
            }
            let modo = match prompt_line("> ").await?.trim() {
                "2" => ModoRuta::Automatico,
                "3" => ModoRuta::SoloDirecto,
                "4" => ModoRuta::ForzarRelay,
                _ => ModoRuta::Inteligente,
            };
            start_stdin_orders(ordenes_tx.clone());
            run_client(cmd_tx, evt_rx, host, me, stop_rx, &mut ordenes, pin, modo).await?;
        }
        other => {
            return Err(io::Error::other(tf!("invalid option: \"{other}\" (use 1 or 2)")).into());
        }
    }

    Ok(())
}
