//! Entidades da prancha de fôrma no CAD (Parte 2C2, B2): o desenho do `aco_lista::forma_folha` (em mm de papel) posto
//! no modelo na escala real, e a folha (papel, selo e janelas). Quem monta a folha é `forma_folha::montar`; aqui só se
//! traduz para entidades do host.
//!
//! Camadas `FOR_*` (cor 7, espessura em centésimos de mm; as que já existem não mudam). Cada pena tem a sua camada.
//! Estilo de cota `TRS-FOR-<escala>` (um por escala; o nome não tem ponto nem vírgula: `62,5` vira `TRS-FOR-62-5`).
//! Texto no estilo `ARM-PRANCHA`, que a armação já cria. Toda entidade leva o carimbo `FORMA` (classe, versão, nome da
//! prancha) e o texto extra com o `id` do desenho (ou `papel`).
//!
//! Ponto do modelo: `inserção + (folha·(largura do papel + 50) + canto_mm − caixa_mm[0..2] + p)·escala/1000` em x e a
//! mesma coisa em y sem o termo da folha. A folha só anda em x. Textos e hachuras saem na escala do papel, e cota
//! nativa tem a posição do texto imposta (`text_user_positioned`), a 0,1 mm de papel do ponto dado, para longe da linha
//! (regra S1). A linha oculta já vem cortada em traços da folha (T1): aqui cada traço vira uma entidade.

use aco_lista::folha::FormatoFolha;
use aco_lista::forma_folha::{AncoraForma, Desenho, Elemento, PASSO_HACHURA_MM, Pena};
use ocs_plugin_api::host::document::entities::{
    BoundaryPath, Dimension, DimensionLinear, Hatch, HatchPattern, HatchPatternLine, Line,
    LwPolyline, Text, TextHorizontalAlignment, TextVerticalAlignment, Viewport,
    ViewportStatusFlags,
};
use ocs_plugin_api::host::document::types::{Color, LineWeight, Vector2, Vector3};
use ocs_plugin_api::host::{
    EntityType, ExtendedDataRecord, Handle, HostApi, LayerConfig, TableOperation, TextStyleConfig,
};

use crate::prancha_familia::{FORMA, carimbo};
use crate::prancha_selo::CAMADAS;

/// Uma camada da prancha de fôrma: nome, cor ACI, espessura em centésimos de mm e se plota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CamadaForma {
    pub nome: &'static str,
    pub cor: i16,
    pub espessura: i16,
    pub plota: bool,
}

/// Camadas da prancha de fôrma, na ordem de criação. A janela (viewport) não planta.
pub(crate) const CAMADAS_FORMA: [CamadaForma; 9] = [
    CamadaForma {
        nome: "FOR_CORTE",
        cor: 7,
        espessura: 70,
        plota: true,
    },
    CamadaForma {
        nome: "FOR_VISIVEL",
        cor: 7,
        espessura: 35,
        plota: true,
    },
    CamadaForma {
        nome: "FOR_MARCA",
        cor: 7,
        espessura: 35,
        plota: true,
    },
    CamadaForma {
        nome: "FOR_LETRA",
        cor: 7,
        espessura: 25,
        plota: true,
    },
    CamadaForma {
        nome: "FOR_COTA",
        cor: 7,
        espessura: 18,
        plota: true,
    },
    CamadaForma {
        nome: "FOR_OCULTA",
        cor: 7,
        espessura: 18,
        plota: true,
    },
    CamadaForma {
        nome: "FOR_EIXO",
        cor: 7,
        espessura: 18,
        plota: true,
    },
    CamadaForma {
        nome: "FOR_HACHURA",
        cor: 7,
        espessura: 18,
        plota: true,
    },
    CamadaForma {
        nome: "FOR_JANELA",
        cor: 7,
        espessura: 18,
        plota: false,
    },
];

/// Estilo de texto de letra e cota (o da armação, criado por ela ou aqui).
pub(crate) const ESTILO_TEXTO: &str = "ARM-PRANCHA";
/// Largura de passo da folha (mm de papel), somada à largura do papel para pôr cada folha no modelo.
const FOLGA_ENTRE_FOLHAS_MM: f64 = 50.0;
/// Folga de cada lado da janela em torno da caixa do desenho, em mm de papel (a única definição).
pub(crate) const FOLGA_JANELA_MM: f64 = 1.0;
/// Quanto o texto da cota se afasta da linha de cota em relação ao ponto dado, em mm de papel (regra S1).
const SOBE_TEXTO_COTA_MM: f64 = 0.1;
/// Espessura da letra da cota, em mm de papel.
const ALTURA_TEXTO_COTA_MM: f64 = 2.5;
/// DIMTSZ do tique da cota, em mm de papel. A base desenha o traço de ponta a ponta com 2·DIMTSZ (`dimension_tess.rs`,
/// `tip ± s·u`): 1,25 mm dá o traço de 2,5 mm de ponta a ponta da norma (M9).
const TIQUE_COTA_MM: f64 = 1.25;
/// Ângulo da hachura, em radianos (45 graus).
const ANGULO_HACHURA: f64 = std::f64::consts::FRAC_PI_4;
/// Nome da camada de uma pena.
#[must_use]
pub(crate) fn camada_da_pena(pena: Pena) -> &'static str {
    match pena {
        Pena::Corte => "FOR_CORTE",
        Pena::Visivel => "FOR_VISIVEL",
        Pena::Oculta => "FOR_OCULTA",
        Pena::Cota => "FOR_COTA",
        Pena::Eixo => "FOR_EIXO",
        Pena::Hachura => "FOR_HACHURA",
        Pena::Marca => "FOR_MARCA",
        Pena::Letra => "FOR_LETRA",
    }
}

/// Nome do estilo de cota da escala `escala` (50 vira `TRS-FOR-50`). Sem ponto nem vírgula: a vírgula vira `-`.
#[must_use]
pub(crate) fn nome_do_estilo_de_cota(escala: f64) -> String {
    let texto = format!("{escala}").replace(['.', ','], "-");
    format!("TRS-FOR-{texto}")
}

/// Mapa de um desenho para o modelo: inserção, escala, folha (a partir de 0), canto da caixa no papel, caixa do
/// desenho e largura do papel da folha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Mapa {
    pub insercao: [f64; 2],
    pub escala: f64,
    pub folha: usize,
    pub canto_mm: [f64; 2],
    pub caixa_mm: [f64; 4],
    pub largura_papel_mm: f64,
}

impl Mapa {
    /// Coordenada x do modelo para `x` do desenho (mm de papel na escala 1).
    #[must_use]
    pub(crate) fn x(&self, x: f64) -> f64 {
        let deslocamento = self.folha as f64 * (self.largura_papel_mm + FOLGA_ENTRE_FOLHAS_MM);
        self.insercao[0]
            + (deslocamento + self.canto_mm[0] - self.caixa_mm[0] + x) * self.escala / 1000.0
    }

    /// Coordenada y do modelo para `y` do desenho.
    #[must_use]
    pub(crate) fn y(&self, y: f64) -> f64 {
        self.insercao[1] + (self.canto_mm[1] - self.caixa_mm[1] + y) * self.escala / 1000.0
    }

    /// Ponto do modelo (z = 0) para um ponto do desenho.
    #[must_use]
    pub(crate) fn ponto(&self, p: [f64; 2]) -> Vector3 {
        Vector3::new(self.x(p[0]), self.y(p[1]), 0.0)
    }

    /// Centro da caixa do desenho, no modelo.
    #[must_use]
    pub(crate) fn centro_do_modelo(&self) -> [f64; 2] {
        let cx = (self.caixa_mm[0] + self.caixa_mm[2]) / 2.0;
        let cy = (self.caixa_mm[1] + self.caixa_mm[3]) / 2.0;
        [self.x(cx), self.y(cy)]
    }
}

/// Vetor do ponto (z = 0).
fn v3(p: [f64; 2]) -> Vector3 {
    Vector3::new(p[0], p[1], 0.0)
}

/// Alinhamento do texto e ponto de alinhamento (só quando não é o padrão, esquerda na base).
fn alinhamento(ancora: AncoraForma) -> (TextHorizontalAlignment, TextVerticalAlignment) {
    match ancora {
        AncoraForma::BaseEsquerda => (
            TextHorizontalAlignment::Left,
            TextVerticalAlignment::Baseline,
        ),
        AncoraForma::BaseCentro => (
            TextHorizontalAlignment::Center,
            TextVerticalAlignment::Baseline,
        ),
        AncoraForma::MeioCentro => (
            TextHorizontalAlignment::Center,
            TextVerticalAlignment::Middle,
        ),
    }
}

/// Põe só a camada numa entidade (o dono e o carimbo quem põe é `com_dados`).
fn na_camada(mut e: EntityType, camada: &str) -> EntityType {
    e.common_mut().layer = camada.into();
    e
}

/// Põe a camada, o dono e o carimbo `FORMA` numa entidade.
fn com_dados(
    mut e: EntityType,
    dono: Handle,
    camada: &str,
    dados: ExtendedDataRecord,
) -> EntityType {
    e.common_mut().layer = camada.into();
    e.common_mut().owner_handle = dono;
    e.common_mut().extended_data.add_record(dados);
    e
}

/// Carimbo de uma entidade de desenho da prancha `nome`, com o texto extra (id do desenho, ou `papel`).
fn carimbo_de_peca(nome: &str, id: &str) -> ExtendedDataRecord {
    carimbo(&FORMA, false, nome, &[id.to_owned()])
}

/// Padrão da hachura de 45 graus, uma linha, afastada `passo_m` metros (medido na sonda S2).
fn padrao_de_hachura(passo_m: f64) -> HatchPattern {
    let mut padrao = HatchPattern::new("TRS-FOR-45");
    padrao.add_line(HatchPatternLine {
        angle: ANGULO_HACHURA,
        base_point: Vector2::new(0.0, 0.0),
        offset: Vector2::new(
            -passo_m * std::f64::consts::FRAC_1_SQRT_2,
            passo_m * std::f64::consts::FRAC_1_SQRT_2,
        ),
        dash_lengths: Vec::new(),
    });
    padrao
}

/// Caminho de borda de uma hachura: polilinha fechada, de fora (`externo`) ou vazio.
fn caminho(pontos: &[Vector3], externo: bool) -> BoundaryPath {
    use ocs_plugin_api::host::document::entities::{BoundaryEdge, PolylineEdge};
    let mut c = if externo {
        BoundaryPath::external()
    } else {
        BoundaryPath::new()
    };
    c.add_edge(BoundaryEdge::Polyline(PolylineEdge {
        vertices: pontos.to_vec(),
        is_closed: true,
    }));
    c
}

/// Entidades de um elemento. `mapa` leva o desenho ao modelo; `papel` = `None` quer dizer o papel (mm já são mm do
/// papel, escala 1). A escala vem do mapa e dá a altura do texto e a hachura.
fn entidades_do_elemento(
    e: &Elemento,
    mapa: &Mapa,
    escala: f64,
    estilo_cota: &str,
    vertical_texto: bool,
) -> Vec<EntityType> {
    match e {
        Elemento::Linha {
            pena,
            pontos,
            fechada,
        } => {
            let mut saida = Vec::new();
            let camada = camada_da_pena(*pena);
            let levados: Vec<[f64; 2]> = pontos
                .iter()
                .map(|p| [mapa.x(p[0]), mapa.y(p[1])])
                .collect();
            if levados.len() == 2 && !*fechada {
                if let (Some(a), Some(b)) = (levados.first(), levados.get(1)) {
                    saida.push(na_camada(
                        EntityType::Line(Line::from_points(v3(*a), v3(*b))),
                        camada,
                    ));
                }
            } else {
                let mut poli = LwPolyline::new();
                for p in &levados {
                    poli.add_point(Vector2::new(p[0], p[1]));
                }
                poli.is_closed = *fechada;
                saida.push(na_camada(EntityType::LwPolyline(poli), camada));
            }
            saida
        }
        Elemento::Cheio { pena, pontos } => {
            // Ponta de seta: um SOLID de 3 pontos (o 4º repete o 3º). Ele sai cheio no PDF (ver o relatório).
            let levados: Vec<Vector3> = pontos
                .iter()
                .map(|p| Vector3::new(mapa.x(p[0]), mapa.y(p[1]), 0.0))
                .collect();
            let (Some(a), Some(b)) = (levados.first(), levados.get(1)) else {
                return Vec::new();
            };
            let c = levados.get(2).copied().unwrap_or(*b);
            let solido = ocs_plugin_api::host::document::entities::Solid::new(*a, *b, c, c);
            vec![na_camada(EntityType::Solid(solido), camada_da_pena(*pena))]
        }
        Elemento::Texto {
            ponto,
            altura,
            vertical,
            ancora,
            valor,
            ..
        } => {
            let ins = mapa.ponto(*ponto);
            let mut texto = Text::with_value(valor.as_str(), ins);
            texto.height = altura * escala / 1000.0;
            texto.style = ESTILO_TEXTO.into();
            if *vertical || vertical_texto {
                texto.rotation = std::f64::consts::FRAC_PI_2;
            }
            let (horizontal, vertical_al) = alinhamento(*ancora);
            let padrao = matches!(horizontal, TextHorizontalAlignment::Left)
                && matches!(vertical_al, TextVerticalAlignment::Baseline);
            if !padrao {
                texto.alignment_point = Some(ins);
            }
            texto.horizontal_alignment = horizontal;
            texto.vertical_alignment = vertical_al;
            vec![na_camada(
                EntityType::Text(texto),
                camada_da_pena(Pena::Letra),
            )]
        }
        Elemento::Hachura { fora, vazios } => {
            let passo_m = PASSO_HACHURA_MM * escala / 1000.0;
            let mut hachura = Hatch::with_pattern(padrao_de_hachura(passo_m));
            hachura.pattern_scale = 1.0;
            hachura.pattern_angle = 0.0;
            let externo: Vec<Vector3> = fora.iter().map(|p| mapa.ponto(*p)).collect();
            hachura.add_path(caminho(&externo, true));
            for vazio in vazios {
                let pts: Vec<Vector3> = vazio.iter().map(|p| mapa.ponto(*p)).collect();
                hachura.add_path(caminho(&pts, false));
            }
            vec![na_camada(
                EntityType::Hatch(Box::new(hachura)),
                "FOR_HACHURA",
            )]
        }
        Elemento::Cota {
            eixo,
            a,
            b,
            linha,
            texto,
            meio,
        } => {
            let pa = mapa.ponto(*a);
            let pb = mapa.ponto(*b);
            let vertical = *eixo == 1;
            let mut d = if vertical {
                DimensionLinear::vertical(pa, pb)
            } else {
                DimensionLinear::horizontal(pa, pb)
            };
            // A linha de cota: y na horizontal, x na vertical. `set_offset` mede a partir do segundo ponto.
            let desloc = if vertical {
                pb.x - (mapa.x(*linha))
            } else {
                mapa.y(*linha) - pb.y
            };
            d.set_offset(desloc);
            d.base.style_name = estilo_cota.to_owned();
            d.base.user_text = Some(texto.clone());
            d.base.text = texto.clone();
            // Posição do texto imposta: o meio da caixa do texto, afastado 0,1 mm de papel da linha (regra S1): para cima
            // na horizontal, para a esquerda na vertical (o texto girado fica à esquerda da linha).
            let sobe = SOBE_TEXTO_COTA_MM * escala / 1000.0;
            let (mx, my) = (mapa.x(meio[0]), mapa.y(meio[1]));
            d.base.text_middle_point = if vertical {
                Vector3::new(mx - sobe, my, 0.0)
            } else {
                Vector3::new(mx, my + sobe, 0.0)
            };
            d.base.text_user_positioned = true;
            if vertical {
                d.base.text_rotation = std::f64::consts::FRAC_PI_2;
            }
            vec![na_camada(
                EntityType::Dimension(Box::new(Dimension::Linear(d))),
                "FOR_COTA",
            )]
        }
    }
}

/// Todas as entidades do desenho `d` no modelo (sem dono nem carimbo: quem chama põe). A altura do texto e a
/// hachura saem na escala do mapa; o estilo de cota é `TRS-FOR-<escala>`.
#[must_use]
pub(crate) fn entidades_do_modelo(d: &Desenho, mapa: &Mapa, escala: f64) -> Vec<EntityType> {
    let estilo = nome_do_estilo_de_cota(escala);
    d.elementos
        .iter()
        .flat_map(|e| entidades_do_elemento(e, mapa, escala, &estilo, false))
        .collect()
}

/// Entidades do papel (coluna da direita, notas, selo). `mm` do papel são as unidades do desenho do papel: o mapa é a
/// identidade e a escala é 1.
#[must_use]
pub(crate) fn entidades_do_papel(
    elementos: &[Elemento],
    dono: Handle,
    nome: &str,
) -> Vec<EntityType> {
    let mapa = Mapa {
        insercao: [0.0, 0.0],
        escala: 1000.0,
        folha: 0,
        canto_mm: [0.0, 0.0],
        caixa_mm: [0.0, 0.0, 0.0, 0.0],
        largura_papel_mm: 0.0,
    };
    let mut saida = Vec::new();
    for e in elementos {
        // Escala do papel = 1000: a altura do texto e o passo da hachura saem em mm de papel, não em 1/1000 deles.
        for ent in entidades_do_elemento(e, &mapa, 1000.0, "", false) {
            let camada = ent.common().layer.clone();
            saida.push(com_dados(
                ent,
                dono,
                &camada,
                carimbo_de_peca(nome, "papel"),
            ));
        }
    }
    saida
}

/// Entidades de um desenho do modelo com o dono e o carimbo do desenho `id` da prancha `nome`.
#[must_use]
pub(crate) fn com_carimbo_do_desenho(
    entidades: Vec<EntityType>,
    dono: Handle,
    nome: &str,
    id: &str,
) -> Vec<EntityType> {
    entidades
        .into_iter()
        .map(|ent| {
            let camada = ent.common().layer.clone();
            com_dados(ent, dono, &camada, carimbo_de_peca(nome, id))
        })
        .collect()
}

/// Viewport de um corte na folha: centro e tamanho no papel (`centro_mm`, `tamanho_mm`), alvo no modelo, altura da
/// vista (`altura_vista_m`), escala exata, travado. O XDATA leva o corte, a folha, o centro gravado e a marca
/// `movida`, se ela vale.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub(crate) fn janela_da_forma(
    corte: &str,
    dono: Handle,
    nome: &str,
    folha: usize,
    centro_mm: [f64; 2],
    tamanho_mm: [f64; 2],
    alvo_modelo: [f64; 2],
    altura_vista_m: f64,
    movida: bool,
) -> EntityType {
    let mut vp = Viewport::new();
    vp.center = Vector3::new(centro_mm[0], centro_mm[1], 0.0);
    vp.width = tamanho_mm[0];
    vp.height = tamanho_mm[1];
    vp.status = ViewportStatusFlags::default_on();
    vp.status.locked = true;
    vp.view_center = Vector3::ZERO;
    vp.view_target = Vector3::new(alvo_modelo[0], alvo_modelo[1], 0.0);
    vp.view_direction = Vector3::new(0.0, 0.0, 1.0);
    vp.view_height = altura_vista_m;
    let mut extra = vec![
        corte.to_owned(),
        folha.to_string(),
        format!("{:.6}", centro_mm[0]),
        format!("{:.6}", centro_mm[1]),
    ];
    if movida {
        extra.push(crate::prancha_familia::MARCA_MOVIDA.to_owned());
    }
    com_dados(
        EntityType::Viewport(Box::new(vp)),
        dono,
        "FOR_JANELA",
        carimbo(&FORMA, true, nome, &extra),
    )
}

/// Papel da folha de um formato: largura e altura em mm (para o mapa e a janela).
#[must_use]
pub(crate) fn papel_mm(formato: FormatoFolha) -> [f64; 2] {
    formato.papel_mm()
}

/// Cria as camadas `FOR_*` que faltam. As que existem não mudam.
pub(crate) fn garantir_camadas_forma(host: &mut dyn HostApi) {
    let existentes: Vec<String> = host
        .document()
        .layers
        .iter()
        .map(|l| l.name.to_ascii_uppercase())
        .collect();
    for c in CAMADAS_FORMA.iter() {
        if !existentes.contains(&c.nome.to_ascii_uppercase()) {
            host.add_layer(LayerConfig {
                name: c.nome.into(),
                color: Some(Color::from_index(c.cor)),
                lineweight: Some(LineWeight::from_value(c.espessura)),
                plottable: Some(c.plota),
                ..Default::default()
            });
        }
    }
}

/// Primeira camada `FOR_*` travada, ou `None`.
#[must_use]
pub(crate) fn camada_forma_travada(host: &dyn HostApi) -> Option<String> {
    let doc = host.document();
    CAMADAS_FORMA
        .iter()
        .find(|c| {
            doc.layers
                .iter()
                .any(|l| l.flags.locked && l.name.eq_ignore_ascii_case(c.nome))
        })
        .map(|c| c.nome.to_owned())
}

/// Camadas da prancha (`FOR_*` e as do selo que plotam) desligadas ou congeladas: o que está nelas não aparece na folha
/// nem no PDF.
#[must_use]
pub(crate) fn camadas_que_nao_aparecem(host: &dyn HostApi) -> Vec<String> {
    let da_forma = CAMADAS_FORMA.iter().filter(|c| c.plota).map(|c| c.nome);
    let do_selo = CAMADAS.iter().filter(|c| c.plota).map(|c| c.nome);
    da_forma
        .chain(do_selo)
        .filter(|nome| {
            host.document()
                .layers
                .iter()
                .any(|l| (l.flags.off || l.flags.frozen) && l.name.eq_ignore_ascii_case(nome))
        })
        .map(str::to_owned)
        .collect()
}

/// Garante o estilo de texto `ARM-PRANCHA` e, para cada escala, o estilo de cota `TRS-FOR-<escala>`. Os que existem não
/// mudam. A cota: escala do desenho em `dimscale`, letra 2,5, tique de 2,5 mm (meia largura 1,25), extensão e
/// afastamento de 1,5, `dimgap` 0,5, texto acima da linha, sem alinhar à horizontal, medida ×100 e texto `ARM-PRANCHA`.
///
/// # Errors
/// O host recusa criar um estilo.
pub(crate) fn garantir_estilos_forma(
    host: &mut dyn HostApi,
    escalas: &[f64],
) -> Result<(), String> {
    let existe_texto = host
        .document()
        .text_styles
        .iter()
        .any(|s| s.name.eq_ignore_ascii_case(ESTILO_TEXTO));
    if !existe_texto {
        host.table_operation(TableOperation::TextStyleCreate {
            config: TextStyleConfig {
                name: ESTILO_TEXTO.into(),
                height: Some(0.0),
                width_factor: Some(0.9),
                font_file: Some("GOTHIC.TTF".into()),
                ..Default::default()
            },
        })
        .map_err(|e| format!("não criou o estilo de texto {ESTILO_TEXTO}: {e}"))?;
    }
    for escala in escalas {
        let nome = nome_do_estilo_de_cota(*escala);
        let existe = host
            .document()
            .dim_styles
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(&nome));
        if existe {
            continue;
        }
        let propriedades = format!(
            "{{\"dimscale\":{},\"dimtxt\":{ALTURA_TEXTO_COTA_MM},\"dimasz\":2.0,\"dimtsz\":{TIQUE_COTA_MM},\"dimexe\":1.5,\"dimexo\":1.5,\"dimgap\":0.5,\"dimtad\":1,\"dimtih\":false,\"dimtoh\":false,\"dimlfac\":100,\"dimdec\":0,\"dimtofl\":true,\"dimtmove\":2,\"dimtxsty\":\"{ESTILO_TEXTO}\"}}",
            escala / 1000.0
        );
        host.table_operation(TableOperation::DimStyleCreate {
            name: nome.clone(),
            copy_from: None,
            properties: propriedades,
        })
        .map_err(|e| format!("não criou o estilo de cota {nome}: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod testes;
