//! Puente entre la ventana y los modos Host/Invitado.

use tokio::sync::{mpsc, watch};

use crate::*;

/// Modo ventana: arranca Steam y espera la orden de los botones.
pub(crate) async fn run_gui(
    mut ordenes: mpsc::UnboundedReceiver<CmdGui>,
) -> Result<(), Box<dyn std::error::Error>> {
    emit!("CraftLink · Minecraft LAN over Steam P2P");

    let (cmd_tx, evt_rx, me) = match iniciar_steam().await {
        Ok(partes) => partes,
        Err(e) => {
            ui_set(Fase::Error, tf!("Could not connect to Steam: {e}"));
            emit_err!("{e}");
            return Ok(());
        }
    };
    emit!("Steam: AnonGameServer {}", me.raw());
    // El código de sala no se enseña hasta que hay sala: hasta aquí sólo
    // sabemos que Steam respondió.
    ui_set(Fase::Listo, t!("Ready").to_string());

    // El emisor debe seguir vivo: si se suelta, `esperar_parada` interpreta el
    // cierre del canal como una orden de parada.
    let (_stop_tx, stop_rx) = watch::channel(false);

    // Espera la orden que abre sesión. Los interruptores globales de Steam
    // (modo relay) se atienden aquí mismo y se sigue esperando: si no, tocar
    // la casilla antes de empezar cerraría la ventana.
    let resultado: Result<(), Box<dyn std::error::Error>> = match ordenes.recv().await {
        Some(CmdGui::SerHost { pin, origen }) => {
            emit!("[Window] Host mode");
            run_host(cmd_tx, evt_rx, me, stop_rx, &mut ordenes, pin, origen)
                .await
                .map_err(Into::into)
        }
        Some(CmdGui::Unirse { codigo, pin, modo }) => {
            emit!("[Window] Joining {codigo}");
            match parsear_codigo(&codigo) {
                Ok(host) => run_client(cmd_tx, evt_rx, host, me, stop_rx, &mut ordenes, pin, modo)
                    .await
                    .map_err(Into::into),
                Err(e) => Err(e.into()),
            }
        }
        // Moderación o cambio de PIN sin sala abierta: no hay a quién aplicarlo.
        Some(_) => Ok(()),
        None => Ok(()),
    };

    match &resultado {
        Ok(()) => ui_set(
            Fase::Terminado,
            t!("Session ended. You can close the window now."),
        ),
        Err(e) => {
            ui_set(Fase::Error, e.to_string());
            emit_err!("{e}");
        }
    }
    resultado
}
