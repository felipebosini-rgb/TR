//! Pulso de progresso para conta longa (regra do passo 4.0: comando que pode passar de 20 s).
//!
//! A conta roda num fio separado; o fio do comando espera o resultado e, a cada 3 s sem resposta,
//! mostra o rótulo e os segundos decorridos na barra de status. No fim limpa o slot.

use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use ocs_plugin_api::host::HostApi;

/// Slot da barra de status do progresso (começa pelo id do plugin).
pub(crate) const SLOT: &str = "br.trsul.civil.progresso";

/// Intervalo entre dois pulsos.
const INTERVALO: Duration = Duration::from_secs(3);

/// Roda `f` num fio separado e espera o resultado, pulsando o progresso. Devolve `None` se o fio
/// não pôde ser criado ou morreu sem resposta (pânico dentro de `f`).
pub(crate) fn com_pulso<T: Send + 'static>(
    host: &mut dyn HostApi,
    rotulo: &str,
    f: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let inicio = Instant::now();
    let (tx, rx) = channel::<T>();
    let criado = std::thread::Builder::new().spawn(move || {
        let _ = tx.send(f());
    });
    if criado.is_err() {
        return None;
    }
    let resultado = loop {
        match rx.recv_timeout(INTERVALO) {
            Ok(valor) => break Some(valor),
            Err(RecvTimeoutError::Timeout) => {
                let segundos = inicio.elapsed().as_secs();
                host.set_status_text(SLOT, Some(&format!("TRSul: {rotulo}... {segundos} s")));
            }
            Err(RecvTimeoutError::Disconnected) => break None,
        }
    };
    host.set_status_text(SLOT, None);
    resultado
}
