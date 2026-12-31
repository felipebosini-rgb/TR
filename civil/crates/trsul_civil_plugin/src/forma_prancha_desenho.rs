//! Desenho da prancha de fôrma no CAD (Parte 2C2, B2): sugerir, desenhar, refazer e apagar. A janela e os comandos do
//! usuário são da 2C3; aqui ficam as funções e a sonda que as chama.
//!
//! Ordem de `executar` (D12: um grupo só, `TRSul: prancha de fôrma`):
//! (a) `atualizar_mudados` e `garantir` (cada um tem o seu passo de desfazer); (b) `planejar`, só lendo: movimento da
//! peça, vistas, folha pelo `forma_folha::montar`, conferência de layout de mesmo nome e de camada travada. Erro aqui: o
//! desenho não mudou. (c) Um grupo: registro, camadas e estilos, apagar o que é desta prancha (carimbo `FORMA`, no
//! modelo e nas folhas da família), entidades no modelo, folhas, janelas e selo. (d) PDF, com a família `FORMA`.
//!
//! Peça: o movimento vem de `PecaForma::movimento_desde` da marca gravada. `Movida`: os cortes e a frente giram e andam
//! junto, e a marca nova é gravada. `MudouNoLugar` e `Incerta`: os cortes ficam, a marca nova é gravada e há aviso.
//! `NoLugar`: a marca não é regravada (movimentos de 0,9 mm repetidos somariam sem ninguém ver).

use std::collections::{BTreeMap, BTreeSet};

use aco_lista::folha::FormatoFolha;
use aco_lista::forma_cotas::sugerir_cortes;
use aco_lista::forma_folha::{
    CortePedido, DadosDaFolha, Desenho, FolhaDeForma, NotasDaFolha, PedidoDeVistas, VistaPedida,
    calcular_vistas, montar,
};
use aco_lista::forma_vista::{Certeza, Movimento, PecaForma, Referencial};
use ocs_plugin_api::host::{EntityType, Handle, HostApi, TableOperation};

use crate::armadura_3d::criar_em_lotes;
use crate::armadura_concreto::pecas_bim;
use crate::bim::{ids_bim_em_bloco, mensagem_ids_em_bloco};
use crate::canal_escrita::APP_XDATA;
use crate::concreto_comando::{atualizar_mudados, aviso_unidade};
use crate::concreto_registro;
use crate::forma_prancha_entidades::{
    CAMADAS_FORMA, FOLGA_JANELA_MM, Mapa, camada_forma_travada, camadas_que_nao_aparecem,
    com_carimbo_do_desenho, entidades_do_modelo, entidades_do_papel, garantir_camadas_forma,
    garantir_estilos_forma, janela_da_forma, papel_mm,
};
use crate::forma_prancha_registro::{
    CorteGravadoForma, NotasGravadas, PranchaForma, RegistroForma, VistaGravada, VistasGravadas,
    gravar_registro_forma, ler_registro_forma, nome_valido,
};
use crate::forma_registro::{self, FormaPronta};
use crate::prancha_desenho::{camada_da_prancha_travada, peca_em_entidade_da, unir};
use crate::prancha_familia::{
    FORMA, blocos_com_nossas, conferir_folhas_livres, e_nossa, entidades_nossas, folha_da_prancha,
    gerar_pdfs, janelas_movidas, layouts_da_familia, nome_da_folha, tem_entidade_alheia,
    tirar_folhas_que_sobram,
};
use crate::prancha_montar::JanelaMovida;
use crate::prancha_peca::{Modelo, caixa_do_ponto, canto_livre, vertices_do_solido};
use crate::prancha_registro::{SeloObra, slug};
use crate::prancha_selo::{CAMADAS, DadosSelo, FolhaDoSelo, desenhar_selo};
use crate::pulso::com_pulso;

/// Rótulo do grupo de desfazer da prancha de fôrma (D12: um U tira a prancha inteira).
pub(crate) const ROTULO_DESFAZER_FORMA: &str = "TRSul: prancha de fôrma";

/// Pedido de desenhar ou redesenhar uma prancha de fôrma.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PedidoForma {
    pub obra: SeloObra,
    pub prancha: PranchaForma,
    /// `true`: prancha nova (o nome não pode existir). `false`: a prancha já está no registro.
    pub nova: bool,
    pub pdf: bool,
}

/// O que `planejar` decidiu, sem ter mudado o desenho.
struct Plano {
    nome: String,
    prancha: PranchaForma,
    registro: RegistroForma,
    folha: FolhaDeForma,
    familia: Vec<(String, usize, Handle)>,
    movidas: BTreeMap<String, JanelaMovida>,
    avisos: Vec<String>,
    informes: Vec<String>,
}

/// Prancha nova para a peça `alvo`, com os cortes sugeridos (só os marcados, letras A, B, C pela ordem), a frente, a
/// marca, as notas e o nome padrão. NÃO grava a prancha. Quem chama mostra os avisos de `obra_padrao`.
pub(crate) fn sugestao(host: &mut dyn HostApi, alvo: Handle) -> Result<PranchaForma, String> {
    atualizar_mudados(host)?;
    let pronta = forma_da_alvo(host, alvo)?;
    let pc = &pronta.peca;
    let r = pc.referencial();
    let origem = pc.origem();
    let sugeridos = sugerir_cortes(pc, &r);
    let mut cortes = Vec::new();
    for c in sugeridos.iter().filter(|c| c.marcado) {
        let plano = c.plano + olhar_dot(c.olhar, origem);
        cortes.push(CorteGravadoForma {
            letra: letra_do_indice(cortes.len()),
            olhar: c.olhar,
            plano,
        });
    }
    let registro = ler_registro_forma(host)?;
    Ok(PranchaForma {
        nome: nome_padrao_forma(&registro),
        concreto: pronta.forma.id.clone(),
        formato: None,
        escala: None,
        titulo: String::new(),
        desenho: String::new(),
        data: String::new(),
        observacoes: String::new(),
        revisoes: Vec::new(),
        vistas: VistasGravadas::default(),
        notas: NotasGravadas::default(),
        cortes,
        frente: [r.e1[0], r.e1[1]],
        marca: pc.marca(),
        insercao: None,
    })
}

/// O que `executar` conseguiu. A mensagem já saiu para o usuário nos três casos.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Feito {
    Desenhada,
    /// Erro antes de qualquer mudança: o desenho está como estava. O motivo volta para quem quiser reabrir a janela.
    Recusada(String),
    /// Erro no meio: o desenho mudou, e só o U volta.
    PelaMetade,
}

/// Desenha ou redesenha a prancha de `pedido`. Mensagens no estilo de `executar_pedido` de armação.
pub(crate) fn executar(host: &mut dyn HostApi, comando: &str, pedido: &PedidoForma) -> Feito {
    let planejado = atualizar_mudados(host)
        .and_then(|_| forma_da_peca(host, &pedido.prancha.concreto))
        .and_then(|(_, pronta)| planejar(host, pedido, &pronta));
    let plano = match planejado {
        Ok(p) => p,
        Err(motivo) => {
            host.push_error(&format!("{comando}: {motivo}"));
            return Feito::Recusada(motivo);
        }
    };
    let mut avisos = plano.avisos.clone();
    let mut mudou = false;
    host.begin_undo_group(ROTULO_DESFAZER_FORMA);
    let feito = desenhar(host, comando, pedido, &plano, &mut mudou, &mut avisos);
    host.end_undo_group();
    if mudou {
        host.set_dirty();
    }
    imprimir_avisos(host, &avisos);
    match feito {
        Err(motivo) => {
            let sufixo = if mudou {
                "; desfaça com U para voltar"
            } else {
                ""
            };
            host.push_error(&format!("{comando}: {motivo}{sufixo}"));
            if mudou {
                Feito::PelaMetade
            } else {
                Feito::Recusada(motivo)
            }
        }
        Ok((formato, desenhos, erro_pdf)) => {
            for informe in &plano.informes {
                host.push_info(&format!("{comando}: {informe}"));
            }
            let verbo = if pedido.nova { "desenhada" } else { "refeita" };
            host.push_info(&format!(
                "{comando}: prancha {} {verbo}: {} folha(s) {}, {desenhos} desenho(s)",
                plano.nome,
                plano.folha.folhas,
                texto_formato(formato)
            ));
            if let Some(erro) = erro_pdf {
                host.push_error(&format!("{comando}: {erro}"));
            }
            Feito::Desenhada
        }
    }
}

/// Refaz a prancha `nome` com o que está gravado: a peça atual (movimento) e o desenho de agora. Devolve `true` se a
/// prancha foi desenhada (quem refaz várias conta os erros).
pub(crate) fn refazer(host: &mut dyn HostApi, comando: &str, nome: &str, pdf: bool) -> bool {
    let registro = match ler_registro_forma(host) {
        Ok(r) => r,
        Err(motivo) => {
            host.push_error(&format!("{comando}: {motivo}"));
            return false;
        }
    };
    let Some(gravada) = registro
        .pranchas
        .iter()
        .find(|p| p.nome.eq_ignore_ascii_case(nome))
        .cloned()
    else {
        host.push_error(&format!("{comando}: a prancha {nome} não existe"));
        return false;
    };
    let pedido = PedidoForma {
        obra: registro.obra.clone(),
        prancha: gravada,
        nova: false,
        pdf,
    };
    executar(host, comando, &pedido) == Feito::Desenhada
}

/// Apaga a prancha `nome`: o registro dela, as entidades com o carimbo dela (modelo e folhas da família) e as folhas sem
/// desenho do usuário. Não toca o sólido, o `CONCRETO_` nem o `FORMA_`. Um grupo só.
pub(crate) fn apagar(host: &mut dyn HostApi, comando: &str, nome: &str) {
    let registro = match ler_registro_forma(host) {
        Ok(r) => r,
        Err(motivo) => {
            host.push_error(&format!("{comando}: {motivo}"));
            return;
        }
    };
    let Some(idx) = registro
        .pranchas
        .iter()
        .position(|p| p.nome.eq_ignore_ascii_case(nome))
    else {
        host.push_error(&format!("{comando}: a prancha {nome} não existe"));
        return;
    };
    let nome_gravado = registro
        .pranchas
        .get(idx)
        .map(|p| p.nome.clone())
        .unwrap_or_default();
    if let Some(camada) = camada_travada(host) {
        host.push_error(&format!(
            "{comando}: camada {camada} travada; destrave e refaça"
        ));
        return;
    }
    let mut novo = registro.clone();
    novo.pranchas.remove(idx);
    let mut avisos: Vec<String> = Vec::new();
    let mut mudou = false;
    host.begin_undo_group(ROTULO_DESFAZER_FORMA);
    let feito = apagar_no_desenho(host, &nome_gravado, &novo, &mut mudou, &mut avisos);
    host.end_undo_group();
    if mudou {
        host.set_dirty();
    }
    imprimir_avisos(host, &avisos);
    match feito {
        Err(motivo) => {
            let sufixo = if mudou {
                "; desfaça com U para voltar"
            } else {
                ""
            };
            host.push_error(&format!("{comando}: {motivo}{sufixo}"));
        }
        Ok(()) => host.push_info(&format!("{comando}: prancha {nome_gravado} apagada")),
    }
}

/// Primeira camada travada das que a prancha usa: as `FOR_*` e as do selo. Travada, a base recusa apagar o que está
/// nela, e a prancha ficaria pela metade.
fn camada_travada(host: &dyn HostApi) -> Option<String> {
    camada_forma_travada(host).or_else(|| camada_da_prancha_travada(host))
}

/// Corpo de `apagar` com o grupo aberto.
fn apagar_no_desenho(
    host: &mut dyn HostApi,
    nome: &str,
    novo: &RegistroForma,
    mudou: &mut bool,
    avisos: &mut Vec<String>,
) -> Result<(), String> {
    apagar_da_prancha(host, nome, mudou)?;
    for (layout, _, bloco) in layouts_da_familia(&FORMA, host, nome) {
        if tem_entidade_alheia(&FORMA, host, bloco, nome) {
            avisos.push(format!(
                "a folha {layout} não é mais usada, mas tem desenhos seus; apague à mão"
            ));
        } else {
            host.table_operation(TableOperation::LayoutDelete {
                name: layout.clone(),
            })
            .map_err(|e| format!("não apagou a folha {layout}: {e}"))?;
            *mudou = true;
        }
    }
    gravar_registro_forma(host, novo)?;
    *mudou = true;
    Ok(())
}

/// Apaga as entidades com o carimbo `FORMA` desta prancha: no modelo e nos layouts da família. Linha do usuário (sem
/// carimbo) fica. Cópia de entidade nossa em layout alheio ou dentro de um bloco do usuário também fica: é dele (D7).
/// `mudou` vira `true` na primeira remoção feita.
fn apagar_da_prancha(
    host: &mut dyn HostApi,
    nome: &str,
    mudou: &mut bool,
) -> Result<usize, String> {
    let mut velhas: Vec<Handle> = Modelo::new(host.document())
        .entidades()
        .into_iter()
        .map(|e| e.common().handle)
        .filter(|h| e_nossa(&FORMA, host, *h, nome))
        .collect();
    velhas.extend(entidades_nossas(&FORMA, host, nome));
    for lote in velhas.chunks(5000) {
        let resultado = host.remove_entities(lote.to_vec());
        if resultado.iter().any(|ok| *ok) {
            *mudou = true;
        }
        if resultado.len() != lote.len() || resultado.iter().any(|ok| !*ok) {
            return Err(format!(
                "não foi possível apagar as entidades da prancha {nome} (camada travada?)"
            ));
        }
    }
    Ok(velhas.len())
}

/// Sólido da peça `id`: o único com esse nome. Erro com o nome se sumiu ou se há dois. Roda `garantir`.
pub(crate) fn forma_da_peca(
    host: &mut dyn HostApi,
    id: &str,
) -> Result<(Handle, FormaPronta), String> {
    recusar_em_bloco(host, id)?;
    let achados: Vec<Handle> = concreto_registro::handles_livres(host)
        .into_iter()
        .filter(|(_, nome)| nome == id)
        .map(|(h, _)| h)
        .collect();
    match achados.as_slice() {
        [] => Err(format!(
            "o sólido da peça `{id}` sumiu; rode TRS_CONCRETO num sólido com esse nome, ou apague a prancha com TRS_FORMAPRANCHAAPAGAR"
        )),
        [h] => {
            let pronta = forma_registro::garantir(host, *h)?;
            Ok((*h, pronta))
        }
        _ => Err(format!(
            "dois sólidos têm o nome `{id}`; rode TRS_CONCRETO na cópia e dê outro nome"
        )),
    }
}

/// Forma do sólido escolhido para `sugestao`.
fn forma_da_alvo(host: &mut dyn HostApi, alvo: Handle) -> Result<FormaPronta, String> {
    let pronta = forma_registro::garantir(host, alvo)?;
    recusar_em_bloco(host, &pronta.forma.id)?;
    Ok(pronta)
}

/// Recusa a peça `id` cujo sólido está dentro de um bloco, como o quantitativo e o IFC: as coordenadas são as da
/// definição, e a prancha diria que a peça andou.
fn recusar_em_bloco(host: &dyn HostApi, id: &str) -> Result<(), String> {
    if ids_bim_em_bloco(host).iter().any(|b| b == id) {
        return Err(mensagem_ids_em_bloco(&[id.to_owned()]));
    }
    Ok(())
}

/// Letra do corte de índice `k` (0 = A): as de `forma_folha::LETRAS_VALIDAS` (sem I, O e Q, como a folha), depois
/// AA, AB… na mesma base. Conta só os cortes marcados, sem «X» para todos.
pub(crate) fn letra_do_indice(k: usize) -> String {
    let alfabeto: Vec<char> = aco_lista::forma_folha::LETRAS_VALIDAS.chars().collect();
    let base = alfabeto.len();
    let mut n = k + 1;
    let mut letras: Vec<char> = Vec::new();
    while n > 0 {
        let resto = (n - 1) % base;
        letras.push(alfabeto.get(resto).copied().unwrap_or('?'));
        n = (n - 1) / base;
    }
    letras.iter().rev().collect()
}

/// Escala como a folha a escreve (`1:<texto>`): duas casas, sem zeros à direita, vírgula decimal. Igual a
/// `texto_escala` de `forma_folha::desenho`, para que o selo e a folha leiam o mesmo número.
fn texto_escala_do_selo(escala: f64) -> String {
    format!("{escala:.2}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .replace('.', ",")
}

/// Tamanho da janela de um desenho no papel (mm): a caixa do desenho com a folga de cada lado.
fn tamanho_da_janela(caixa_mm: [f64; 4]) -> [f64; 2] {
    [
        (caixa_mm[2] - caixa_mm[0]) + 2.0 * FOLGA_JANELA_MM,
        (caixa_mm[3] - caixa_mm[1]) + 2.0 * FOLGA_JANELA_MM,
    ]
}

/// Centro automático da janela do desenho (mm de papel): o meio da caixa, no canto da folha.
fn centro_automatico(canto_mm: [f64; 2], caixa_mm: [f64; 4]) -> [f64; 2] {
    [
        canto_mm[0] + (caixa_mm[2] - caixa_mm[0]) / 2.0,
        canto_mm[1] + (caixa_mm[3] - caixa_mm[1]) / 2.0,
    ]
}

/// Centro da janela do desenho `id` na folha `k`. A posição que o usuário deu vale só na folha em que ele a pôs; se o
/// desenho caiu noutra folha, volta ao automático e há aviso. Devolve também se a janela segue movida nesta folha.
fn centro_da_janela(
    id: &str,
    k: usize,
    canto_mm: [f64; 2],
    caixa_mm: [f64; 4],
    movidas: &BTreeMap<String, JanelaMovida>,
    avisos: &mut Vec<String>,
) -> ([f64; 2], bool) {
    let automatico = centro_automatico(canto_mm, caixa_mm);
    match movidas.get(id) {
        Some(m) if m.folha == k => (m.centro_mm, true),
        Some(_) => {
            avisos.push(format!(
                "a janela do desenho {id} mudou de folha e voltou ao lugar automático"
            ));
            (automatico, false)
        }
        None => (automatico, false),
    }
}

/// `olhar · origem`, para pôr um plano local no plano do desenho.
pub(crate) fn olhar_dot(olhar: [f64; 3], origem: [f64; 3]) -> f64 {
    olhar[0] * origem[0] + olhar[1] * origem[1] + olhar[2] * origem[2]
}

/// Primeiro nome `P1`, `P2`, … que não está no registro de fôrma (sem diferença de maiúscula).
fn nome_padrao_forma(registro: &RegistroForma) -> String {
    (1..)
        .map(|k| format!("P{k}"))
        .find(|nome| {
            !registro
                .pranchas
                .iter()
                .any(|p| p.nome.eq_ignore_ascii_case(nome))
        })
        .unwrap_or_default()
}

/// Texto do formato da folha, como no desenho de armação.
fn texto_formato(formato: FormatoFolha) -> &'static str {
    match formato {
        FormatoFolha::A1 => "A1",
        FormatoFolha::A2 => "A2",
        FormatoFolha::A3 => "A3",
    }
}

/// Mensagens de aviso sem repetição, com o prefixo `aviso: `.
fn imprimir_avisos(host: &mut dyn HostApi, avisos: &[String]) {
    let mut vistos: BTreeSet<&str> = BTreeSet::new();
    for aviso in avisos {
        if vistos.insert(aviso.as_str()) {
            host.push_info(&format!("aviso: {aviso}"));
        }
    }
}

/// Lê o que o planejamento precisa, sem mudar nada. Erro aqui: o desenho não mudou.
fn planejar(
    host: &mut dyn HostApi,
    pedido: &PedidoForma,
    pronta: &FormaPronta,
) -> Result<Plano, String> {
    let registro = ler_registro_forma(host)?;
    let nome = nome_valido(&pedido.prancha.nome)?;
    // O carimbo das entidades leva o nome como foi gravado: refazer com outra caixa (`p1`) usa o nome gravado (`P1`),
    // senão as entidades antigas não seriam achadas e a prancha sairia duas vezes.
    let (indice, nome) = match registro
        .pranchas
        .iter()
        .enumerate()
        .find(|(_, p)| p.nome.eq_ignore_ascii_case(&nome))
    {
        Some((i, p)) => (Some(i), p.nome.clone()),
        None => (None, nome),
    };
    if pedido.nova {
        // O nome das folhas é o slug: `Fôrma 1` e `forma 1` dariam as mesmas folhas.
        let dela = slug(&nome).to_ascii_lowercase();
        if let Some(outra) = registro
            .pranchas
            .iter()
            .find(|p| slug(&p.nome).to_ascii_lowercase() == dela)
        {
            return Err(format!(
                "já existe a prancha {} (acento e maiúscula não fazem diferença); dê outro nome",
                outra.nome
            ));
        }
    }
    if !pedido.nova && indice.is_none() {
        return Err(format!("a prancha {nome} não existe"));
    }
    if pedido.prancha.concreto != pronta.forma.id {
        return Err("a prancha não é desta peça".to_owned());
    }
    let pc: &PecaForma = &pronta.peca;
    let mut prancha = pedido.prancha.clone();
    prancha.nome = nome.clone();
    let mut avisos: Vec<String> = Vec::new();
    let mut informes: Vec<String> = Vec::new();

    // Movimento desde a marca gravada (D13). Prancha nova: a marca é a de agora.
    if pedido.nova {
        prancha.marca = pc.marca();
    } else {
        let movimentada = trazer_para_agora(pc, &mut prancha);
        avisos.extend(movimentada.avisos);
        informes.extend(movimentada.informes);
    }
    if prancha.insercao.is_none() || pedido.nova {
        prancha.insercao = Some(canto_livre(host));
    }

    // Desenho fora de metro: as medidas saem erradas, e a folha pode nem caber (a causa vai no erro).
    let unidade = aviso_unidade(host).map(|a| a.strip_prefix("aviso: ").unwrap_or(&a).to_owned());

    // Conferências antes de qualquer mudança: layout de mesmo nome, camada travada.
    let ja_gravada = indice.is_some();
    let r = Referencial::com_frente(prancha.frente)
        .map_err(|e| format!("a frente da prancha é inválida: {e}"))?;
    let pedido_vistas = pedido_de_vistas(&prancha, pc)?;
    let pc_clone = pc.clone();
    let r_clone = r.clone();
    let calculado = com_pulso(host, "TRS_FORMA: vistas", move || {
        calcular_vistas(&pc_clone, &r_clone, &pedido_vistas, &mut |_, _| {})
    })
    .ok_or_else(|| "o cálculo das vistas morreu".to_owned())?
    .map_err(|e| format!("vistas inválidas: {e}"))?;
    let dados = dados_da_folha(host, &prancha)?;
    let formato = prancha.formato;
    let escala = prancha.escala;
    let folha =
        montar(pc, &r, &calculado, &dados, formato, escala).map_err(|e| match &unidade {
            Some(u) => format!("a folha não sai: {e}; {u}"),
            None => format!("a folha não sai: {e}"),
        })?;
    avisos.extend(unidade);
    // O lugar gravado pode estar tomado: a folha cresceu, ou um sólido ou outra prancha foi para lá.
    if !pedido.nova
        && let Some(insercao) = prancha.insercao
        && lugar_tomado(host, &nome, &janelas_no_modelo(&folha, insercao))
    {
        prancha.insercao = Some(canto_livre(host));
        avisos.push(format!(
            "a prancha {nome} não cabia mais no lugar dela no Model e foi para um canto livre; o que você desenhou \
             junto dela ficou no lugar antigo"
        ));
    }
    // Avisos da peça e da folha (escala, Ø sem rótulo, corte que não pega, marca sobreposta): saem ao usuário.
    avisos.extend(pronta.forma.avisos.iter().cloned());
    avisos.extend(folha.avisos.iter().cloned());
    conferir_folhas_livres(&FORMA, host, ja_gravada, &nome, folha.folhas)?;
    if let Some(camada) = camada_travada(host) {
        return Err(format!("camada {camada} travada; destrave e refaça"));
    }

    let sumidas = camadas_que_nao_aparecem(host);
    if !sumidas.is_empty() {
        avisos.push(format!(
            "camada desligada ou congelada, não aparece na folha nem no PDF: {}",
            sumidas.join(", ")
        ));
    }

    let familia = layouts_da_familia(&FORMA, host, &nome);
    let movidas = {
        let (m, avisos_j) = janelas_movidas(&FORMA, host, &nome);
        avisos.extend(avisos_j);
        m
    };
    let mut registro_novo = registro.clone();
    // A obra do selo vai com o registro: sem isso o refazer sai com o selo vazio.
    registro_novo.obra = pedido.obra.clone();
    match indice {
        Some(i) => {
            if let Some(slot) = registro_novo.pranchas.get_mut(i) {
                *slot = prancha.clone();
            }
        }
        None => registro_novo.pranchas.push(prancha.clone()),
    }
    Ok(Plano {
        nome,
        prancha,
        registro: registro_novo,
        folha,
        familia,
        movidas,
        avisos,
        informes,
    })
}

/// O que `trazer_para_agora` decidiu: avisos e informes para o usuário. A prancha já está na posição de agora.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Movimentada {
    pub avisos: Vec<String>,
    pub informes: Vec<String>,
    pub marca_nova: bool,
}

/// Leva a prancha gravada para a posição de agora da peça (D13): cortes e frente andam com ela e a marca passa a ser
/// a de agora. Sem movimento, não mexe em nada. Usada por `planejar` e pela abertura da edição, que mostra os avisos:
/// depois dela `executar` vê `NoLugar`, e um corte novo clicado na posição de agora não é movido de novo.
pub(crate) fn trazer_para_agora(pc: &PecaForma, prancha: &mut PranchaForma) -> Movimentada {
    let mut avisos: Vec<String> = Vec::new();
    let mut informes: Vec<String> = Vec::new();
    let mut marca_nova = false;
    let mov: Movimento = pc.movimento_desde(&prancha.marca);
    match mov.certeza {
        Certeza::NoLugar => {}
        Certeza::Movida => {
            prancha.cortes = mover_cortes(&prancha.cortes, &mov);
            prancha.frente = mover_frente(prancha.frente, &mov);
            marca_nova = true;
            let graus = mov.sen.atan2(mov.cos).to_degrees();
            let andou = distancia(mov.centro_antes, mov.centro_depois);
            if let Some(fato) = informe_do_movimento(graus, andou) {
                informes.push(format!("{fato}; os cortes foram junto"));
            }
        }
        Certeza::MudouNoLugar => {
            marca_nova = true;
            avisos
                .push("a peça mudou de forma; os cortes ficaram onde estavam, confira".to_owned());
        }
        Certeza::Incerta => {
            marca_nova = true;
            avisos
                .push("a peça mudou de forma e de lugar; confira a posição dos cortes".to_owned());
        }
    }
    if marca_nova {
        prancha.marca = pc.marca();
    }
    Movimentada {
        avisos,
        informes,
        marca_nova,
    }
}

/// Mapa do desenho `d` da folha para o Model.
fn mapa_do_desenho(folha: &FolhaDeForma, d: &Desenho, insercao: [f64; 2]) -> Mapa {
    Mapa {
        insercao,
        escala: folha.escala,
        folha: d.folha,
        canto_mm: d.canto_mm,
        caixa_mm: d.caixa_mm,
        largura_papel_mm: papel_mm(folha.formato)[0],
    }
}

/// O que cada janela da folha mostra no Model, com a prancha em `insercao`: `[x0, y0, x1, y1]`, em metros.
fn janelas_no_modelo(folha: &FolhaDeForma, insercao: [f64; 2]) -> Vec<[f64; 4]> {
    folha
        .desenhos
        .iter()
        .map(|d| {
            let [cx, cy] = mapa_do_desenho(folha, d, insercao).centro_do_modelo();
            let [w, h] = tamanho_da_janela(d.caixa_mm);
            let (mx, my) = (w * folha.escala / 2000.0, h * folha.escala / 2000.0);
            [cx - mx, cy - my, cx + mx, cy + my]
        })
        .collect()
}

/// Verdade quando as caixas têm área em comum (encostar não conta).
fn caixas_se_cobrem(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// Verdade quando alguma das `janelas` novas da prancha `nome` mostraria no Model o que não é dela: uma peça de
/// concreto, um sólido, algo com carimbo do plugin (outra prancha, armação), ou desenho do usuário que não estava na
/// área da prancha. O que o usuário desenhou na área dela é anotação da prancha e não conta (D7).
fn lugar_tomado(host: &dyn HostApi, nome: &str, janelas: &[[f64; 4]]) -> bool {
    let toca = |c: [f64; 4]| janelas.iter().any(|j| caixas_se_cobrem(*j, c));
    let caixa_do_concreto = |pontos: Vec<[f64; 3]>| {
        pontos
            .into_iter()
            .filter_map(caixa_do_ponto)
            .fold(None, |a, c| Some(unir(a, c)))
    };
    let (pecas, _) = pecas_bim(host);
    if pecas
        .iter()
        .flat_map(|p| p.solidos.iter())
        .filter_map(|s| caixa_do_concreto(vertices_do_solido(s)))
        .any(toca)
    {
        return true;
    }
    let modelo = Modelo::new(host.document());
    let (nossas, outras): (Vec<&EntityType>, Vec<&EntityType>) = modelo
        .entidades()
        .into_iter()
        .partition(|e| e_nossa(&FORMA, host, e.common().handle, nome));
    let area = nossas
        .into_iter()
        .filter_map(|e| modelo.caixa(e))
        .fold(None, |a, c| Some(unir(a, c)));
    outras.into_iter().any(|e| {
        let Some(c) = modelo.caixa(e) else {
            return false;
        };
        let do_plugin = host.read_record(e.common().handle, APP_XDATA).is_some();
        let anotacao = !do_plugin
            && !matches!(e, EntityType::Solid3D(_))
            && area.is_some_and(|a| caixas_se_cobrem(a, c));
        toca(c) && !anotacao
    })
}

/// Cortes levados pelo movimento: olhar girado e plano levado (no sistema do desenho).
fn mover_cortes(cortes: &[CorteGravadoForma], mov: &Movimento) -> Vec<CorteGravadoForma> {
    cortes
        .iter()
        .map(|c| CorteGravadoForma {
            letra: c.letra.clone(),
            olhar: mov.direcao(c.olhar),
            plano: mov.plano(c.olhar, c.plano),
        })
        .collect()
}

/// Frente (olhar da frontal, X e Y) levada pelo giro.
fn mover_frente(frente: [f64; 2], mov: &Movimento) -> [f64; 2] {
    let g = mov.direcao([frente[0], frente[1], 0.0]);
    [g[0], g[1]]
}

/// Texto do que a peça fez no movimento, só com o que aparece na casa decimal mostrada (correção 2, item 3).
/// `None` quando nem o giro nem o deslocamento aparecem.
fn informe_do_movimento(graus: f64, andou: f64) -> Option<String> {
    let g = decimal_br(graus, 1);
    let d = decimal_br(andou, 2);
    match (!so_zeros(&g), !so_zeros(&d)) {
        (true, true) => Some(format!("a peça foi girada {g}° e andou {d} m")),
        (true, false) => Some(format!("a peça foi girada {g}°")),
        (false, true) => Some(format!("a peça andou {d} m")),
        (false, false) => None,
    }
}

/// Número com vírgula decimal e `casas` casas, como se lê na folha.
fn decimal_br(x: f64, casas: usize) -> String {
    format!("{:.*}", casas, x).replace('.', ",")
}

/// Verdade quando o texto só tem zeros (com sinal e vírgula): o valor arredonda para zero.
fn so_zeros(s: &str) -> bool {
    s.chars().all(|c| matches!(c, '0' | ',' | '-'))
}

/// Distância entre dois pontos.
fn distancia(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (x, y, z) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
    (x * x + y * y + z * z).sqrt()
}

/// Pedido de vistas da prancha: planta, teto, frontal, lateral e cortes (com o plano em local).
fn pedido_de_vistas(prancha: &PranchaForma, pc: &PecaForma) -> Result<PedidoDeVistas, String> {
    let mut cortes = Vec::new();
    for c in &prancha.cortes {
        let plano = pc
            .plano_local(c.olhar, c.plano)
            .map_err(|e| format!("corte {}: {e}", c.letra))?;
        cortes.push(CortePedido {
            letra: c.letra.clone(),
            olhar: c.olhar,
            plano,
        });
    }
    let vista = |v: &VistaGravada| VistaPedida {
        mostrar: v.mostrar,
        inverter: v.inverter,
        nome: if v.nome.trim().is_empty() {
            None
        } else {
            Some(v.nome.clone())
        },
    };
    Ok(PedidoDeVistas {
        planta: prancha.vistas.planta,
        teto: prancha.vistas.teto,
        frontal: vista(&prancha.vistas.frontal),
        lateral: vista(&prancha.vistas.lateral),
        cortes,
        ocultas: prancha.vistas.ocultas,
    })
}

/// Quantitativos e notas da folha, do `CONCRETO_` já atualizado.
fn dados_da_folha(host: &dyn HostApi, prancha: &PranchaForma) -> Result<DadosDaFolha, String> {
    let reg = concreto_registro::ler(host, &prancha.concreto)?
        .ok_or_else(|| format!("o registro do concreto `{}` não existe", prancha.concreto))?;
    let n = &prancha.notas;
    Ok(DadosDaFolha {
        volume_m3: reg.volume_m3,
        forma_m2: reg.areas.forma_m2(),
        fck_mpa: Some(reg.fck_mpa),
        notas: NotasDaFolha {
            referencia_de_nivel: n.referencia_de_nivel.clone(),
            agressividade: n.agressividade.clone(),
            agua_cimento: n.agua_cimento.clone(),
            modulo: n.modulo.clone(),
            tolerancias: n.tolerancias.clone(),
            livre: n.livre.join("\n"),
        },
        coordenadas: prancha.vistas.coordenadas,
    })
}

/// Corpo de `executar` com o grupo aberto. Devolve formato, número de cortes e erro do PDF.
fn desenhar(
    host: &mut dyn HostApi,
    comando: &str,
    pedido: &PedidoForma,
    plano: &Plano,
    mudou: &mut bool,
    avisos: &mut Vec<String>,
) -> Result<(FormatoFolha, usize, Option<String>), String> {
    // Registro antes das folhas: se algo falha depois, o registro já aponta para a prancha. `mudou` só depois dele.
    gravar_registro_forma(host, &plano.registro)?;
    *mudou = true;
    garantir_camadas_forma(host);
    // O estilo de cota da escala usada (50, 100 ou a que o usuário pôs à mão).
    garantir_estilos_forma(host, &[plano.folha.escala])?;
    garantir_camadas_selo(host);
    garantir_estilos_selo(host)?;

    let folha = &plano.folha;
    let nome = plano.nome.as_str();
    let n = folha.folhas;
    let familia = plano.familia.clone();
    let blocos: Vec<Handle> = familia.iter().map(|(_, _, b)| *b).collect();
    let com_nossas = blocos_com_nossas(&FORMA, host, nome, &blocos);
    apagar_da_prancha(host, nome, mudou)?;
    let obra = pedido.obra.clone();
    let mut nomes_layouts: Vec<String> = Vec::new();
    let mut desenhos_com_folha: BTreeSet<String> = BTreeSet::new();
    for k in 0..n {
        let layout = nome_da_folha(&FORMA, nome, k);
        let bloco = folha_da_prancha(&FORMA, host, nome, k, &familia, folha.formato)?;
        // Desenhos desta folha: modelo primeiro, depois janelas e papel.
        let mut modelo: Vec<EntityType> = Vec::new();
        let mut janelas: Vec<EntityType> = Vec::new();
        for d in folha.desenhos.iter().filter(|d| d.folha == k) {
            let caixa = d.caixa_mm;
            let mapa = mapa_do_desenho(folha, d, plano.prancha.insercao.unwrap_or([0.0, 0.0]));
            let ents = entidades_do_modelo(d, &mapa, folha.escala);
            modelo.extend(com_carimbo_do_desenho(ents, Handle::NULL, nome, &d.id));
            let [w, h] = tamanho_da_janela(caixa);
            let (centro_papel, movida) =
                centro_da_janela(&d.id, k, d.canto_mm, caixa, &plano.movidas, avisos);
            let alvo = mapa.centro_do_modelo();
            let altura = h * folha.escala / 1000.0;
            janelas.push(janela_da_forma(
                &d.id,
                bloco,
                nome,
                k,
                centro_papel,
                [w, h],
                alvo,
                altura,
                movida,
            ));
            desenhos_com_folha.insert(d.id.clone());
        }
        // O modelo não tem layout: o dono das entidades do modelo fica 0 (o host põe no espaço do modelo).
        let criadas_modelo = criar_em_lotes(host, modelo.clone());
        if criadas_modelo != modelo.len() {
            return Err(format!(
                "o desenho recusou {} de {} entidades do modelo",
                modelo.len().saturating_sub(criadas_modelo),
                modelo.len()
            ));
        }
        let mut papel: Vec<EntityType> = Vec::new();
        if k == 0 {
            papel.extend(entidades_do_papel(&folha.papel, bloco, nome));
        }
        let selo = selo_da_folha(&obra, plano, k, n, folha, bloco, nome);
        let (selo_ents, avisos_selo) = selo;
        avisos.extend(avisos_selo);
        papel.extend(selo_ents);
        janelas.extend(papel);
        let total = janelas.len();
        let criadas = criar_em_lotes(host, janelas);
        if criadas != total {
            return Err(format!(
                "o desenho recusou {} de {} entidades da folha {layout}",
                total.saturating_sub(criadas),
                total
            ));
        }
        nomes_layouts.push(layout);
    }
    tirar_folhas_que_sobram(&FORMA, host, nome, n, &familia, &com_nossas, avisos)?;
    let erro_pdf = if pedido.pdf {
        pdf_da_prancha(host, comando, nome, &nomes_layouts)
    } else {
        None
    };
    Ok((folha.formato, desenhos_com_folha.len(), erro_pdf))
}

/// Selo da folha `k` com as peças de `desenhar_selo`, como entidades da família `FORMA`.
fn selo_da_folha(
    obra: &SeloObra,
    plano: &Plano,
    k: usize,
    total: usize,
    folha: &FolhaDeForma,
    dono: Handle,
    nome: &str,
) -> (Vec<EntityType>, Vec<String>) {
    let p = &plano.prancha;
    let escala = format!("1:{}", texto_escala_do_selo(folha.escala));
    let dados = DadosSelo {
        obra,
        prancha: FolhaDoSelo {
            nome: &p.nome,
            formato: folha.formato,
            titulo: &p.titulo,
            desenho: &p.desenho,
            data: &p.data,
            observacoes: &p.observacoes,
            revisoes: &p.revisoes,
        },
        escala: &escala,
        folha: k,
        total,
    };
    let (pecas, avisos) = desenhar_selo(&dados);
    let ents = pecas
        .iter()
        .map(|peca| peca_em_entidade_da(&FORMA, peca, dono, nome))
        .collect();
    (ents, avisos)
}

/// Garante as camadas do selo (`CAMADAS`, as da armação), que faltam. As que existem não mudam.
fn garantir_camadas_selo(host: &mut dyn HostApi) {
    let existentes: BTreeSet<String> = host
        .document()
        .layers
        .iter()
        .map(|l| l.name.to_ascii_uppercase())
        .collect();
    for camada in CAMADAS.iter() {
        if !existentes.contains(&camada.nome.to_ascii_uppercase()) {
            host.add_layer(ocs_plugin_api::host::LayerConfig {
                name: camada.nome.into(),
                color: Some(ocs_plugin_api::host::document::types::Color::from_index(
                    camada.cor,
                )),
                lineweight: Some(
                    ocs_plugin_api::host::document::types::LineWeight::from_value(camada.espessura),
                ),
                plottable: Some(camada.plota),
                ..Default::default()
            });
        }
    }
}

/// Garante os estilos de texto do selo (`SELO-01`, `SELO-02`), como os da armação. Os que existem não mudam.
fn garantir_estilos_selo(host: &mut dyn HostApi) -> Result<(), String> {
    let existentes: BTreeSet<String> = host
        .document()
        .text_styles
        .iter()
        .map(|s| s.name.to_ascii_uppercase())
        .collect();
    for (nome, fonte) in [("SELO-01", "GOTHIC.TTF"), ("SELO-02", "GOTHICB.TTF")] {
        if existentes.contains(nome) {
            continue;
        }
        host.table_operation(TableOperation::TextStyleCreate {
            config: ocs_plugin_api::host::TextStyleConfig {
                name: nome.into(),
                height: Some(0.0),
                width_factor: None,
                font_file: Some(fonte.into()),
                ..Default::default()
            },
        })
        .map_err(|e| format!("não criou o estilo de texto {nome}: {e}"))?;
    }
    Ok(())
}

/// PDF da prancha `nome`, com as camadas de plotagem em preto (a família `FORMA`, sufixo `.forma`).
fn pdf_da_prancha(
    host: &mut dyn HostApi,
    comando: &str,
    nome: &str,
    layouts: &[String],
) -> Option<String> {
    let mut camadas: Vec<&str> = CAMADAS_FORMA
        .iter()
        .filter(|c| c.plota)
        .map(|c| c.nome)
        .collect();
    camadas.extend(CAMADAS.iter().filter(|c| c.plota).map(|c| c.nome));
    let pdfs = vec![(nome.to_owned(), layouts.to_vec())];
    gerar_pdfs(&FORMA, host, comando, &pdfs, &camadas, &[])
}

#[cfg(test)]
pub(crate) mod testes;
