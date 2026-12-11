//! Tipos de erro da extensão civil.
//!
//! Sem `String` e sem `f64` nas variantes: todos os tipos são `Copy` e `Eq`.

use std::fmt;

/// Grandeza física ou de projeto a que um erro se refere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grandeza {
    /// Comprimento, em metros.
    Comprimento,
    /// Área, em metros quadrados.
    Area,
    /// Volume, em metros cúbicos.
    Volume,
    /// Ângulo, em radianos.
    Angulo,
    /// Declividade, em m/m.
    Declividade,
    /// Vazão, em m³/s.
    Vazao,
    /// Estaca (distância ao longo do eixo).
    Estaca,
    /// Intervalo de estaqueamento.
    Intervalo,
    /// Talude (horizontal por vertical).
    Talude,
    /// Rugosidade: n de Manning (adimensional) ou rugosidade absoluta (m).
    Rugosidade,
    /// Coeficiente de perda de carga localizada (K, adimensional).
    CoeficienteDePerda,
    /// Viscosidade cinemática, em m²/s.
    Viscosidade,
}

/// Tipo de degeneração geométrica.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Degeneracao {
    /// Segmento de comprimento nulo.
    SegmentoNulo,
    /// Pontos coincidentes dentro da tolerância.
    PontosCoincidentes,
    /// Pontos colineares onde se exigia área.
    Colineares,
    /// Triângulo de área nula.
    TrianguloDegenerado,
    /// Superfície sem triângulos.
    SuperficieVazia,
    /// Vetor nulo, sem direção.
    VetorNulo,
}

/// Consulta fora do domínio onde o resultado existe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ForaDoDominio {
    /// Ponto fora do limite da superfície.
    PontoForaDaSuperficie,
    /// Estaca fora do comprimento do eixo.
    EstacaForaDoEixo,
}

/// Motivo pelo qual uma entrada foi rejeitada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Invalida {
    /// Valor NaN ou infinito.
    NaoFinito(Grandeza),
    /// Valor que deveria ser maior que zero.
    NaoPositivo(Grandeza),
    /// Valor fora da faixa aceita.
    ForaDaFaixa(Grandeza),
    /// Texto de estaca que não segue o formato `E 12+7,350`.
    TextoDeEstaca,
    /// Lista com menos elementos que o mínimo (eixo sem elementos, perfil com menos de 2 PIVs).
    ElementosInsuficientes,
    /// Elementos consecutivos do eixo cujo fim e início não coincidem.
    ElementosDescontinuos,
    /// Arco cujo raio inicial difere do raio final.
    RaiosDiferentes,
    /// Estacas que não crescem estritamente.
    EstacasNaoCrescentes,
    /// Curva vertical que se sobrepõe a outra ou ultrapassa as pontas do perfil.
    CurvaVerticalSobreposta,
    /// Trechos de uma mesma linha (ex.: topo de rocha numa seção) que se sobrepõem em x.
    TrechosSobrepostos,
    /// Texto obrigatório vazio (nome de seção, perfil, zona ou material).
    TextoVazio,
    /// Quantidade de itens acima do limite aceito (ex.: mais de 8 zonas na ensecadeira).
    LimiteExcedido,
    /// Contorno fechado que se cruza (auto-interseção).
    ContornoSeCruza,
}

/// Erro comum a todas as crates de cálculo da extensão civil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErroCivil {
    /// Geometria degenerada.
    Degenerada(Degeneracao),
    /// Consulta fora do domínio.
    ForaDoDominio(ForaDoDominio),
    /// Método iterativo que não convergiu.
    NaoConvergiu {
        /// Iterações executadas antes de desistir.
        iteracoes: u32,
    },
    /// A vazão não cabe na seção até a altura máxima.
    AcimaDaCapacidade,
    /// Nível acima da primeira berma: seção composta fora do alcance do cálculo.
    ForaDoAlcance,
    /// Entrada inválida.
    EntradaInvalida(Invalida),
    /// O talude da seção não encontrou o terreno dentro da faixa de busca.
    TaludeNaoFecha,
    /// Duas seções transversais vizinhas se cruzam em planta (lado de dentro de curva).
    SecoesSeCruzam,
    /// A espessura do revestimento não cabe na geometria da face acabada (as paralelas
    /// deslocadas se dobram sobre si).
    RevestimentoNaoCabe,
    /// Áreas calculadas por caminhos diferentes não fecham entre si (defeito interno ou
    /// geometria fora do previsto); o resultado não é confiável.
    AreaInconsistente,
    /// Trincheira de vedação solicitada sem superfície de topo de rocha no perfil.
    TrincheiraSemRocha,
}

impl Grandeza {
    fn nome(self) -> &'static str {
        match self {
            Self::Comprimento => "comprimento",
            Self::Area => "área",
            Self::Volume => "volume",
            Self::Angulo => "ângulo",
            Self::Declividade => "declividade",
            Self::Vazao => "vazão",
            Self::Estaca => "estaca",
            Self::Intervalo => "intervalo",
            Self::Talude => "talude",
            Self::Rugosidade => "rugosidade",
            Self::CoeficienteDePerda => "coeficiente de perda",
            Self::Viscosidade => "viscosidade",
        }
    }
}

impl fmt::Display for ErroCivil {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Degenerada(d) => match d {
                Degeneracao::SegmentoNulo => write!(f, "geometria degenerada: segmento nulo"),
                Degeneracao::PontosCoincidentes => {
                    write!(f, "geometria degenerada: pontos coincidentes")
                }
                Degeneracao::Colineares => write!(f, "geometria degenerada: pontos colineares"),
                Degeneracao::TrianguloDegenerado => {
                    write!(f, "geometria degenerada: triângulo degenerado")
                }
                Degeneracao::SuperficieVazia => {
                    write!(f, "geometria degenerada: superfície vazia")
                }
                Degeneracao::VetorNulo => write!(f, "geometria degenerada: vetor nulo"),
            },
            Self::ForaDoDominio(d) => match d {
                ForaDoDominio::PontoForaDaSuperficie => {
                    write!(f, "fora do domínio: ponto fora da superfície")
                }
                ForaDoDominio::EstacaForaDoEixo => {
                    write!(f, "fora do domínio: estaca fora do eixo")
                }
            },
            Self::NaoConvergiu { iteracoes } => {
                write!(f, "o cálculo não convergiu após {iteracoes} iterações")
            }
            Self::AcimaDaCapacidade => {
                write!(f, "a vazão não cabe na seção até a altura máxima")
            }
            Self::ForaDoAlcance => write!(
                f,
                "nível acima da primeira berma: seção composta fora do alcance do cálculo"
            ),
            Self::TaludeNaoFecha => {
                write!(
                    f,
                    "o talude não encontra o terreno dentro da faixa de busca"
                )
            }
            Self::SecoesSeCruzam => write!(f, "seções transversais vizinhas se cruzam em planta"),
            Self::RevestimentoNaoCabe => write!(
                f,
                "a espessura do revestimento não cabe na geometria da face acabada"
            ),
            Self::AreaInconsistente => {
                write!(
                    f,
                    "áreas da seção não fecham entre si: resultado não confiável"
                )
            }
            Self::TrincheiraSemRocha => {
                write!(
                    f,
                    "trincheira de vedação exige superfície de topo de rocha no perfil"
                )
            }
            Self::EntradaInvalida(i) => match i {
                Invalida::NaoFinito(g) => {
                    write!(f, "entrada inválida: {} não é um número finito", g.nome())
                }
                Invalida::NaoPositivo(g) => {
                    write!(f, "entrada inválida: {} deve ser positivo", g.nome())
                }
                Invalida::ForaDaFaixa(g) => {
                    write!(f, "entrada inválida: {} fora da faixa aceita", g.nome())
                }
                Invalida::TextoDeEstaca => {
                    write!(f, "entrada inválida: texto de estaca fora do formato")
                }
                Invalida::ElementosInsuficientes => {
                    write!(f, "entrada inválida: elementos insuficientes")
                }
                Invalida::ElementosDescontinuos => {
                    write!(f, "entrada inválida: elementos consecutivos descontínuos")
                }
                Invalida::RaiosDiferentes => {
                    write!(f, "entrada inválida: raio inicial diferente do raio final")
                }
                Invalida::EstacasNaoCrescentes => {
                    write!(f, "entrada inválida: estacas não crescentes")
                }
                Invalida::CurvaVerticalSobreposta => {
                    write!(
                        f,
                        "entrada inválida: curva vertical sobreposta ou fora do perfil"
                    )
                }
                Invalida::TrechosSobrepostos => {
                    write!(f, "entrada inválida: trechos sobrepostos")
                }
                Invalida::TextoVazio => {
                    write!(f, "entrada inválida: texto obrigatório vazio")
                }
                Invalida::LimiteExcedido => {
                    write!(f, "entrada inválida: limite máximo de elementos excedido")
                }
                Invalida::ContornoSeCruza => {
                    write!(f, "entrada inválida: contorno se cruza")
                }
            },
        }
    }
}

impl std::error::Error for ErroCivil {}

#[cfg(test)]
mod testes {
    use super::*;
    use std::collections::HashSet;

    const GRANDEZAS: [Grandeza; 12] = [
        Grandeza::Comprimento,
        Grandeza::Area,
        Grandeza::Volume,
        Grandeza::Angulo,
        Grandeza::Declividade,
        Grandeza::Vazao,
        Grandeza::Estaca,
        Grandeza::Intervalo,
        Grandeza::Talude,
        Grandeza::Rugosidade,
        Grandeza::CoeficienteDePerda,
        Grandeza::Viscosidade,
    ];

    fn todas_as_variantes() -> Vec<ErroCivil> {
        let mut v = vec![
            ErroCivil::Degenerada(Degeneracao::SegmentoNulo),
            ErroCivil::Degenerada(Degeneracao::PontosCoincidentes),
            ErroCivil::Degenerada(Degeneracao::Colineares),
            ErroCivil::Degenerada(Degeneracao::TrianguloDegenerado),
            ErroCivil::Degenerada(Degeneracao::SuperficieVazia),
            ErroCivil::Degenerada(Degeneracao::VetorNulo),
            ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
            ErroCivil::ForaDoDominio(ForaDoDominio::EstacaForaDoEixo),
            ErroCivil::NaoConvergiu { iteracoes: 50 },
            ErroCivil::AcimaDaCapacidade,
            ErroCivil::ForaDoAlcance,
            ErroCivil::TaludeNaoFecha,
            ErroCivil::SecoesSeCruzam,
            ErroCivil::RevestimentoNaoCabe,
            ErroCivil::AreaInconsistente,
            ErroCivil::TrincheiraSemRocha,
            ErroCivil::EntradaInvalida(Invalida::TextoDeEstaca),
            ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes),
            ErroCivil::EntradaInvalida(Invalida::ElementosDescontinuos),
            ErroCivil::EntradaInvalida(Invalida::RaiosDiferentes),
            ErroCivil::EntradaInvalida(Invalida::EstacasNaoCrescentes),
            ErroCivil::EntradaInvalida(Invalida::CurvaVerticalSobreposta),
            ErroCivil::EntradaInvalida(Invalida::TrechosSobrepostos),
            ErroCivil::EntradaInvalida(Invalida::TextoVazio),
            ErroCivil::EntradaInvalida(Invalida::LimiteExcedido),
            ErroCivil::EntradaInvalida(Invalida::ContornoSeCruza),
        ];
        for g in GRANDEZAS {
            v.push(ErroCivil::EntradaInvalida(Invalida::NaoFinito(g)));
            v.push(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(g)));
            v.push(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(g)));
        }
        v
    }

    #[test]
    fn display_nao_vazio_e_distinto_por_variante() {
        let todas = todas_as_variantes();
        let textos: HashSet<String> = todas.iter().map(ToString::to_string).collect();
        assert!(todas.iter().all(|e| !e.to_string().trim().is_empty()));
        assert_eq!(textos.len(), todas.len());
    }

    #[test]
    fn nao_convergiu_mostra_iteracoes() {
        let a = ErroCivil::NaoConvergiu { iteracoes: 7 }.to_string();
        let b = ErroCivil::NaoConvergiu { iteracoes: 8 }.to_string();
        assert_ne!(a, b);
        assert!(a.contains('7'));
    }

    #[test]
    fn erro_civil_e_copy_e_eq() {
        fn exige<T: Copy + Eq>() {}
        exige::<ErroCivil>();
        exige::<Grandeza>();
        exige::<Degeneracao>();
        exige::<ForaDoDominio>();
        exige::<Invalida>();
        let e = ErroCivil::NaoConvergiu { iteracoes: 3 };
        let copia = e;
        assert_eq!(e, copia);
        assert_ne!(e, ErroCivil::NaoConvergiu { iteracoes: 4 });
    }

    #[test]
    fn funciona_como_box_dyn_error() {
        fn falha() -> Result<(), Box<dyn std::error::Error>> {
            Err(ErroCivil::Degenerada(Degeneracao::VetorNulo))?
        }
        let r = falha();
        assert!(r.is_err());
        if let Err(e) = r {
            assert_eq!(
                e.to_string(),
                ErroCivil::Degenerada(Degeneracao::VetorNulo).to_string()
            );
            assert!(e.downcast_ref::<ErroCivil>().is_some());
        }
    }
}
