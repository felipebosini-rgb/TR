//! Ponto de entrada de `trsul-civil`: lê os argumentos, chama a biblioteca e escreve a saída.
//!
//! É o único arquivo da crate liberado para escrever na saída padrão e na de erro. Usa
//! `write_all` (e não `println!`) para não entrar em pânico se o fluxo estiver fechado.
#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let saida = civil_cli::executar(&args);
    // Pipe fechado (por exemplo `| head`) não é erro do programa: ignora a falha de escrita.
    let _ = std::io::stdout().write_all(saida.stdout.as_bytes());
    let _ = std::io::stderr().write_all(saida.stderr.as_bytes());
    ExitCode::from(saida.codigo)
}
