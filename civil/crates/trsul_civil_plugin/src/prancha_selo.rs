//! Peças de papel do selo da prancha (Parte 7C1): linhas, polilinhas e textos em mm, sem host.
//!
//! As medidas são as do DWG da empresa (`selo-empresa.md`), no A3 e em mm de papel, origem no canto inferior
//! esquerdo da folha. Nas folhas mais largas que o A3 o selo anda `largura − 420` mm para a direita (A1 421,
//! A2 174), encostado na margem direita; a margem verde e a cyan são as da folha inteira, cada uma com a sua
//! medida. Regras:
//! - Camadas em `CAMADAS` (nome, cor ACI, espessura em centésimos de mm, se plota). `ARM_PRANCHA_JANELA` não plota.
//! - Marcas de dobra (cyan) só no A3. Nas folhas mais largas, a vertical da faixa do selo (verde) fica em
//!   `25 + dx` (A1 em x = 446, A2 em x = 199).
//! - Rótulos em `SELO-01` (1,0 mm, base à esquerda); valores em `SELO-02` (base ao centro, salvo dito).
//! - Campo vazio não gera texto. Campo de uma linha que não cabe na caixa (largura menos 2 mm) reduz a altura
//!   até caber, com piso de 60% da nominal; se nem assim, corta com «…» e avisa com o nome do campo e o texto
//!   inteiro. Largura estimada = 0,9 · altura · letras.
//! - Título (até 3 linhas, 84 mm) e observações (até 10 linhas, 52 mm) quebram por palavra (palavra maior que a
//!   linha é partida). Linha que não cabe no máximo: a última termina em «…», com aviso.
//! - Revisões: até 8 linhas; se houver mais, saem as 8 últimas, com aviso.
//! - `FOLHA k/n` só com mais de uma folha; ESCALA vem pronta de quem chama.

use aco_lista::folha::FormatoFolha;

use crate::prancha_registro::{PranchaGravada, Revisao, SeloObra};

/// Largura do A3, em mm: o selo fica encostado na margem direita, e o deslocamento é a largura da folha menos esta.
const LARGURA_SELO_MM: f64 = 420.0;
/// Largura estimada de uma letra, em alturas de texto.
const FATOR_LETRA: f64 = 0.9;
/// Menor altura de um campo reduzido, em relação à nominal.
const PISO_ALTURA: f64 = 0.6;
/// Folga que a caixa do campo tem a menos para o texto, em mm (um mm de cada lado).
const FOLGA_CAIXA: f64 = 2.0;

/// Camada: série de cor do selo (medida do DWG).
pub(crate) const C_AMARELO: &str = "SELO AMARELO";
/// Camada das linhas vermelhas do selo.
pub(crate) const C_VERMELHO: &str = "SELO VERMELHO";
/// Camada do quadro da folha.
pub(crate) const C_VERDE: &str = "MARGEM VERDE";
/// Camada da borda da folha e das marcas de dobra.
pub(crate) const C_CYAN: &str = "MARGEM CYAN";
/// Camada dos rótulos do selo.
pub(crate) const C_TEXTO_VERMELHO: &str = "SELO TEXTO VERMELHO";
/// Camada dos valores do selo.
pub(crate) const C_TEXTO_BRANCO: &str = "SELO TEXTO BRANCO";
/// Camada das tabelas da prancha.
pub(crate) const C_TABELA: &str = "ARM_PRANCHA_TABELA";
/// Camada das barras e croquis da prancha.
pub(crate) const C_BARRA: &str = "ARM_PRANCHA_BARRA";
/// Camada dos textos da prancha (legenda, detalhes, tabelas).
pub(crate) const C_TEXTO: &str = "ARM_PRANCHA_TEXTO";
/// Camada da janela do corte (não planta).
pub(crate) const C_JANELA: &str = "ARM_PRANCHA_JANELA";

/// Forma de uma peça no papel.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FormaPapel {
    /// Segmento: ponto inicial e final, em mm de papel.
    Linha([f64; 2], [f64; 2]),
    /// Polilinha de pontos em mm de papel; `fechada` liga o último ponto ao primeiro.
    Polilinha {
        pontos: Vec<[f64; 2]>,
        fechada: bool,
    },
    /// Texto em mm de papel.
    Texto {
        ponto: [f64; 2],
        altura: f64,
        angulo: f64,
        valor: String,
        estilo: Estilo,
        ancora: Ancora,
    },
}

/// Estilo de texto: nome do estilo no desenho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Estilo {
    /// Rótulo do selo (`SELO-01`).
    SeloRotulo,
    /// Valor do selo (`SELO-02`).
    SeloValor,
    /// Texto da prancha (`ARM-PRANCHA`).
    Prancha,
}

impl Estilo {
    /// Nome do estilo de texto no desenho.
    #[must_use]
    pub(crate) const fn nome(self) -> &'static str {
        match self {
            Self::SeloRotulo => "SELO-01",
            Self::SeloValor => "SELO-02",
            Self::Prancha => "ARM-PRANCHA",
        }
    }
}

/// Ponto de ancoragem do texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ancora {
    /// Base da linha, na borda esquerda.
    BaseEsquerda,
    /// Base da linha, no centro.
    BaseCentro,
    /// Meio da altura, na borda esquerda.
    MeioEsquerda,
    /// Meio da altura, no centro.
    MeioCentro,
}

/// Uma peça no papel: camada e forma.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PecaPapel {
    pub camada: &'static str,
    pub forma: FormaPapel,
}

/// Camada do desenho da prancha: nome, cor (ACI), espessura (centésimos de mm) e se plota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CamadaPapel {
    pub nome: &'static str,
    pub cor: i16,
    pub espessura: i16,
    pub plota: bool,
}

/// Camadas da prancha, na ordem de criação.
pub(crate) const CAMADAS: [CamadaPapel; 10] = [
    CamadaPapel {
        nome: C_AMARELO,
        cor: 2,
        espessura: 40,
        plota: true,
    },
    CamadaPapel {
        nome: C_VERMELHO,
        cor: 1,
        espessura: 15,
        plota: true,
    },
    CamadaPapel {
        nome: C_VERDE,
        cor: 3,
        espessura: 60,
        plota: true,
    },
    CamadaPapel {
        nome: C_CYAN,
        cor: 4,
        espessura: 9,
        plota: true,
    },
    CamadaPapel {
        nome: C_TEXTO_VERMELHO,
        cor: 1,
        espessura: 15,
        plota: true,
    },
    CamadaPapel {
        nome: C_TEXTO_BRANCO,
        cor: 7,
        espessura: 20,
        plota: true,
    },
    CamadaPapel {
        nome: C_TABELA,
        cor: 1,
        espessura: 15,
        plota: true,
    },
    CamadaPapel {
        nome: C_BARRA,
        cor: 2,
        espessura: 40,
        plota: true,
    },
    CamadaPapel {
        nome: C_TEXTO,
        cor: 7,
        espessura: 20,
        plota: true,
    },
    CamadaPapel {
        nome: C_JANELA,
        cor: 8,
        espessura: 9,
        plota: false,
    },
];

/// O que o selo mostra da prancha: nome, formato, título, desenho, data, observações e revisões. Não depende de
/// onde a prancha veio (armação ou fôrma): quem chama monta esta entrada (`From<&PranchaGravada>`, ou o de outra
/// prancha).
#[derive(Debug, Clone, Copy)]
pub(crate) struct FolhaDoSelo<'a> {
    pub nome: &'a str,
    pub formato: FormatoFolha,
    pub titulo: &'a str,
    pub desenho: &'a str,
    pub data: &'a str,
    pub observacoes: &'a str,
    pub revisoes: &'a [Revisao],
}

impl<'a> From<&'a PranchaGravada> for FolhaDoSelo<'a> {
    fn from(p: &'a PranchaGravada) -> Self {
        Self {
            nome: &p.nome,
            formato: p.formato,
            titulo: &p.titulo,
            desenho: &p.desenho,
            data: &p.data,
            observacoes: &p.observacoes,
            revisoes: &p.revisoes,
        }
    }
}

/// O que o selo precisa: a obra, a prancha, a escala já escrita, a folha (a partir de 0) e o total de folhas.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DadosSelo<'a> {
    pub obra: &'a SeloObra,
    pub prancha: FolhaDoSelo<'a>,
    pub escala: &'a str,
    pub folha: usize,
    pub total: usize,
}

/// Acumula as peças e os avisos de um selo; `dx` é o deslocamento de tudo que é do selo (`largura − 420`).
struct Saida {
    pecas: Vec<PecaPapel>,
    avisos: Vec<String>,
    dx: f64,
}

/// Desenha o selo e as margens da folha. Devolve as peças e os avisos (texto cortado ou revisões que não
/// couberam).
#[must_use]
pub(crate) fn desenhar_selo(d: &DadosSelo) -> (Vec<PecaPapel>, Vec<String>) {
    let formato = d.prancha.formato;
    let [l, a] = formato.papel_mm();
    let com_marcas_de_dobra = formato == FormatoFolha::A3;
    let dx = l - LARGURA_SELO_MM;
    let mut s = Saida {
        pecas: Vec::new(),
        avisos: Vec::new(),
        dx,
    };
    s.margens(l, a, com_marcas_de_dobra);
    s.linhas_do_selo();
    s.rotulos();
    s.revisoes(d.prancha.revisoes);
    s.valores(d, formato);
    (s.pecas, s.avisos)
}

impl Saida {
    /// Linha no papel, sem deslocamento.
    fn linha(&mut self, camada: &'static str, a: [f64; 2], b: [f64; 2]) {
        self.pecas.push(PecaPapel {
            camada,
            forma: FormaPapel::Linha(a, b),
        });
    }

    /// Linha do selo: `x` é contado a partir da faixa do selo (soma `dx`).
    fn linha_selo(&mut self, camada: &'static str, a: [f64; 2], b: [f64; 2]) {
        let dx = self.dx;
        self.linha(camada, [a[0] + dx, a[1]], [b[0] + dx, b[1]]);
    }

    /// Polilinha no papel.
    fn polilinha(&mut self, camada: &'static str, pontos: Vec<[f64; 2]>, fechada: bool) {
        self.pecas.push(PecaPapel {
            camada,
            forma: FormaPapel::Polilinha { pontos, fechada },
        });
    }

    /// Texto do selo: `ponto` é contado a partir da faixa do selo.
    fn texto_selo(
        &mut self,
        camada: &'static str,
        estilo: Estilo,
        ponto: [f64; 2],
        altura: f64,
        ancora: Ancora,
        valor: &str,
    ) {
        let ponto = [ponto[0] + self.dx, ponto[1]];
        self.pecas.push(PecaPapel {
            camada,
            forma: FormaPapel::Texto {
                ponto,
                altura,
                angulo: 0.0,
                valor: valor.to_owned(),
                estilo,
                ancora,
            },
        });
    }

    /// Margens da folha (cyan), quadro (verde) e a faixa do selo nas folhas mais largas que o A3.
    fn margens(&mut self, l: f64, a: f64, com_marcas_de_dobra: bool) {
        self.polilinha(C_CYAN, vec![[0.0, 0.0], [l, 0.0], [l, a], [0.0, a]], true);
        if com_marcas_de_dobra {
            for x in [130.0, 235.0] {
                self.linha(C_CYAN, [x, 0.0], [x, 10.0]);
                self.linha(C_CYAN, [x, a - 10.0], [x, a]);
            }
        }
        self.polilinha(
            C_VERDE,
            vec![
                [25.0, 10.0],
                [l - 10.0, 10.0],
                [l - 10.0, a - 10.0],
                [25.0, a - 10.0],
            ],
            true,
        );
        let dx = self.dx;
        self.linha(C_VERDE, [25.0 + dx, 45.0], [l - 10.0, 45.0]);
        if !com_marcas_de_dobra {
            self.linha(C_VERDE, [25.0 + dx, 10.0], [25.0 + dx, 45.0]);
        }
    }

    /// Linhas amarelas e vermelhas do selo.
    fn linhas_do_selo(&mut self) {
        for x in [124.57, 179.79, 235.0, 291.13, 381.87] {
            self.linha_selo(C_AMARELO, [x, 10.0], [x, 45.0]);
        }
        self.linha_selo(C_VERMELHO, [235.0, 15.0], [291.13, 15.0]);
        self.linha_selo(C_VERMELHO, [235.0, 20.0], [291.13, 20.0]);
        self.linha_selo(C_VERMELHO, [235.0, 25.0], [381.87, 25.0]);
        self.linha_selo(C_VERMELHO, [291.13, 35.0], [410.0, 35.0]);
        self.linha_selo(C_VERMELHO, [381.87, 15.0], [410.0, 15.0]);
        self.linha_selo(C_VERMELHO, [263.13, 15.0], [263.13, 25.0]);
        self.linha_selo(C_VERMELHO, [335.66, 25.0], [335.66, 35.0]);
        self.linha_selo(C_VERMELHO, [182.39, 20.0], [232.39, 20.0]);
        for k in 0..9 {
            let y = 13.5 + 3.5 * f64::from(k);
            for (x0, x1) in [
                (25.0, 32.89),
                (34.89, 50.19),
                (52.19, 101.95),
                (103.95, 124.57),
            ] {
                self.linha_selo(C_VERMELHO, [x0, y], [x1, y]);
            }
        }
    }

    /// Rótulos fixos do selo.
    fn rotulos(&mut self) {
        let rotulos: [(&str, f64, f64); 14] = [
            ("OBSERVAÇÕES", 126.03, 42.99),
            ("RESPONSÁVEL TÉCNICO", 180.92, 42.99),
            ("PROJETISTA", 235.52, 23.51),
            ("VISTO", 263.65, 23.51),
            ("DESENHISTA", 235.46, 18.51),
            ("DATA", 263.65, 18.51),
            ("DESENHO", 235.46, 13.51),
            ("CLIENTE", 291.65, 43.51),
            ("PROJETO", 291.65, 33.51),
            ("OBRA", 336.18, 33.51),
            ("TÍTULO", 291.65, 23.51),
            ("ESCALA", 382.39, 43.51),
            ("PRANCHA", 382.39, 33.51),
            ("FORMATO", 382.39, 13.51),
        ];
        for (texto, x, y) in rotulos {
            self.texto_selo(
                C_TEXTO_VERMELHO,
                Estilo::SeloRotulo,
                [x, y],
                1.0,
                Ancora::BaseEsquerda,
                texto,
            );
        }
    }

    /// Cabeçalho e linhas da tabela de revisões. Saem as 8 últimas se houver mais.
    fn revisoes(&mut self, revisoes: &[Revisao]) {
        for (x, texto) in [
            (29.40, "REV."),
            (42.54, "DATA"),
            (77.07, "DESCRIÇÃO"),
            (114.26, "AUTOR"),
        ] {
            self.texto_selo(
                C_TEXTO_BRANCO,
                Estilo::SeloValor,
                [x, 42.58],
                1.5,
                Ancora::BaseCentro,
                texto,
            );
        }
        let total = revisoes.len();
        if total > 8 {
            self.avisos.push(format!(
                "selo: só as 8 últimas revisões cabem ({total} no total)"
            ));
        }
        let inicio = total.saturating_sub(8);
        for (k, r) in revisoes.iter().skip(inicio).enumerate() {
            let y = 39.08 - 3.5 * f64::from(u8::try_from(k).unwrap_or(u8::MAX));
            let colunas: [(&str, &str, f64, f64); 4] = [
                ("revisão REV.", r.numero.as_str(), 29.40, 7.89),
                ("revisão DATA", r.data.as_str(), 42.54, 15.30),
                ("revisão DESCRIÇÃO", r.descricao.as_str(), 77.07, 49.76),
                ("revisão AUTOR", r.autor.as_str(), 114.26, 20.62),
            ];
            for (nome, valor, x, caixa) in colunas {
                self.campo(nome, valor, 1.5, caixa, [x, y], Ancora::BaseCentro);
            }
        }
    }

    /// Valores do selo: obra, prancha, escala, formato e o título e as observações.
    fn valores(&mut self, d: &DadosSelo, formato: FormatoFolha) {
        let o = d.obra;
        let p = d.prancha;
        let c = Ancora::BaseCentro;
        self.campo(
            "RESPONSÁVEL TÉCNICO (nome)",
            &o.responsavel,
            2.0,
            55.21,
            [207.39, 17.53],
            c,
        );
        self.campo(
            "RESPONSÁVEL TÉCNICO (registro)",
            &o.registro,
            2.0,
            55.21,
            [207.39, 12.88],
            c,
        );
        self.campo("PROJETISTA", &o.projetista, 2.0, 28.0, [249.07, 21.11], c);
        self.campo("VISTO", &o.visto, 2.0, 28.0, [277.13, 21.11], c);
        self.campo("DESENHISTA", &o.desenhista, 2.0, 28.0, [249.07, 16.11], c);
        self.campo("DATA", p.data, 2.0, 28.0, [277.13, 16.11], c);
        self.campo("DESENHO", p.desenho, 2.0, 56.13, [263.13, 11.11], c);
        self.campo("CLIENTE", &o.cliente, 3.1, 90.74, [336.50, 38.38], c);
        self.campo("PROJETO", &o.projeto, 2.0, 44.53, [313.40, 28.20], c);
        self.campo("OBRA", &o.obra, 2.0, 46.21, [358.77, 28.20], c);
        self.campo("ESCALA", d.escala, 2.0, 28.13, [395.93, 39.00], c);
        self.campo("PRANCHA", p.nome, 6.0, 28.13, [395.93, 23.00], c);
        if d.total > 1 {
            let texto = format!("FOLHA {}/{}", d.folha + 1, d.total);
            self.campo("FOLHA", &texto, 2.0, 28.13, [395.93, 17.00], c);
        }
        let [w, h] = formato.papel_mm();
        let texto = format!("{w:.0} x {h:.0} mm");
        self.campo("FORMATO", &texto, 2.0, 28.13, [395.93, 10.90], c);
        self.titulo(p.titulo);
        self.observacoes(p.observacoes);
    }

    /// Campo de uma linha: vazio não gera nada; cabe na caixa (menos a folga) ou é reduzido ou cortado.
    fn campo(
        &mut self,
        nome: &str,
        valor: &str,
        altura: f64,
        caixa: f64,
        ponto: [f64; 2],
        ancora: Ancora,
    ) {
        let v = valor.trim();
        if v.is_empty() {
            return;
        }
        let (texto, alt) = ajustar(nome, v, altura, caixa, &mut self.avisos);
        self.texto_selo(
            C_TEXTO_BRANCO,
            Estilo::SeloValor,
            ponto,
            alt,
            ancora,
            &texto,
        );
    }

    /// Título: até 3 linhas de 84 mm, 2,0 mm, a partir de x = 294,87.
    fn titulo(&mut self, valor: &str) {
        let (linhas, cortado) = quebrar(valor, 2.0, 84.0, 3);
        if cortado {
            self.avisos.push(format!(
                "selo: título cortado em 3 linhas; texto inteiro: {valor}"
            ));
        }
        let ys: &[f64] = match linhas.len() {
            0 => return,
            1 => &[18.98],
            2 => &[19.60, 15.60],
            _ => &[19.60, 15.60, 11.60],
        };
        for (texto, y) in linhas.iter().zip(ys) {
            self.texto_selo(
                C_TEXTO_BRANCO,
                Estilo::SeloValor,
                [294.87, *y],
                2.0,
                Ancora::BaseEsquerda,
                texto,
            );
        }
    }

    /// Observações: até 10 linhas de 52 mm, 1,5 mm, de y = 39,08 para baixo, a partir de x = 126,03.
    fn observacoes(&mut self, valor: &str) {
        let (linhas, cortado) = quebrar(valor, 1.5, 52.0, 10);
        if cortado {
            self.avisos.push(format!(
                "selo: observações cortadas em 10 linhas; texto inteiro: {valor}"
            ));
        }
        for (k, texto) in linhas.iter().enumerate() {
            let y = 39.08 - 3.0 * f64::from(u8::try_from(k).unwrap_or(u8::MAX));
            self.texto_selo(
                C_TEXTO_BRANCO,
                Estilo::SeloValor,
                [126.03, y],
                1.5,
                Ancora::BaseEsquerda,
                texto,
            );
        }
    }
}

/// Altura e texto de um campo de uma linha que cabe em `caixa` (menos a folga). Reduz a altura até
/// caber, com piso; se nem assim, corta com «…» e avisa.
fn ajustar(
    nome: &str,
    valor: &str,
    altura: f64,
    caixa: f64,
    avisos: &mut Vec<String>,
) -> (String, f64) {
    let disponivel = caixa - FOLGA_CAIXA;
    let letras = valor.chars().count() as f64;
    if FATOR_LETRA * altura * letras <= disponivel {
        return (valor.to_owned(), altura);
    }
    let altura_ajustada = disponivel / (FATOR_LETRA * letras);
    let piso = PISO_ALTURA * altura;
    if altura_ajustada >= piso {
        return (valor.to_owned(), altura_ajustada);
    }
    let maximo = (disponivel / (FATOR_LETRA * piso)).floor().max(1.0) as usize;
    let mut cortado: String = valor.chars().take(maximo - 1).collect();
    cortado.push('…');
    avisos.push(format!(
        "selo: campo {nome} cortado em «{cortado}»; texto inteiro: {valor}"
    ));
    (cortado, piso)
}

/// Quebra o texto em linhas de até `largura` mm, na altura `altura`, por palavra. Palavra maior que a linha é
/// partida. Passando de `maximo` linhas, as sobras entram na última, cortada com «…»; o booleano diz se houve corte.
fn quebrar(texto: &str, altura: f64, largura: f64, maximo: usize) -> (Vec<String>, bool) {
    let por_linha = (largura / (FATOR_LETRA * altura) + 1e-9).floor().max(1.0) as usize;
    let mut linhas: Vec<String> = Vec::new();
    let mut atual = String::new();
    for palavra in texto.split_whitespace() {
        let letras: Vec<char> = palavra.chars().collect();
        for pedaco in letras.chunks(por_linha) {
            let p: String = pedaco.iter().collect();
            if atual.is_empty() {
                atual = p;
            } else if atual.chars().count() + 1 + p.chars().count() <= por_linha {
                atual.push(' ');
                atual.push_str(&p);
            } else {
                linhas.push(std::mem::take(&mut atual));
                atual = p;
            }
        }
    }
    if !atual.is_empty() {
        linhas.push(atual);
    }
    if linhas.len() <= maximo {
        return (linhas, false);
    }
    let sobra: Vec<String> = linhas.split_off(maximo.saturating_sub(1));
    let mut ultima: String = sobra.join(" ");
    ultima = ultima.chars().take(por_linha.saturating_sub(1)).collect();
    ultima.push('…');
    linhas.push(ultima);
    (linhas, true)
}

#[cfg(test)]
mod testes;
