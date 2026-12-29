//! Leitor dos dourados das cotas (`tests/dados/forma_cotas/*.txt`), verificador de letras cruzadas
//! por amostra e gerador congruencial de semente fixa. Só `std`: é incluído pelos testes de
//! integração (`forma_cotas_dourado.rs`, `forma_cotas_regras.rs`) e, por `#[path]`, pelos testes
//! internos de `forma_cotas/lugares.rs`.
//!
//! Formato de cada arquivo (cabeçalho do próprio arquivo, gerado por `exporta2b.py`): `C` corte
//! sugerido, `L` locação, `F` folha (escala e z0), `D` desenho, e dentro dele `O` círculo, `K` cadeia,
//! `Q` cota, `N` elevação, `T` traço, `X` letra, `W` Ø, `M` marca, `g`/`h` trechos da marca. Os
//! dourados novos (17) trazem a malha no próprio arquivo: linhas `V`, `S` e `T` de quatro inteiros
//! (`eh_malha`), que este leitor ignora e que `texto_da_malha` devolve para a vista. Linha
//! desconhecida é erro.
#![allow(dead_code, clippy::expect_used, clippy::indexing_slicing)]

/// Corte sugerido (`C`): eixo, plano, da borda, marcado, vazio e trecho (`None` para `- -`).
#[derive(Debug, Clone, PartialEq)]
pub struct SugG {
    /// Eixo: 0, 1 ou 2.
    pub eixo: u8,
    /// Plano, em metros.
    pub plano: f64,
    /// Distância da borda, em metros.
    pub da_borda: f64,
    /// Se vem marcado.
    pub marcado: bool,
    /// Maior vazio, em metros quadrados.
    pub vazio: f64,
    /// Trecho `(de, ate)` em metros, ou `None`.
    pub trecho: Option<(f64, f64)>,
}

/// Ponto de locação (`L`): tipo (`canto` ou `centro`) e ponto, em metros.
#[derive(Debug, Clone, PartialEq)]
pub struct LocG {
    /// Tipo, como no arquivo.
    pub tipo: String,
    /// Ponto, em metros, local.
    pub ponto: [f64; 3],
}

/// Cota (`Q`).
#[derive(Debug, Clone, PartialEq)]
pub struct CotaG {
    /// Eixo.
    pub eixo: u8,
    /// Índice de início.
    pub de: usize,
    /// Índice de fim.
    pub ate: usize,
    /// Medida, em mm.
    pub mm: i64,
    /// Lugar do número: `linha`, `prolongada` ou `chamada`.
    pub lugar: String,
    /// Se é a total.
    pub total: bool,
    /// Texto.
    pub texto: String,
}

/// Elevação (`N`).
#[derive(Debug, Clone, PartialEq)]
pub struct NivelG {
    /// Cota, em metros.
    pub z: f64,
    /// Posição da linha, em mm.
    pub y: f64,
    /// Posição da marca, em mm.
    pub ym: f64,
    /// Texto.
    pub texto: String,
}

/// Letra (`X`): vertical, caixa em mm e texto.
#[derive(Debug, Clone, PartialEq)]
pub struct LetraG {
    /// Se é vertical.
    pub vertical: bool,
    /// Caixa `[x0, y0, x1, y1]`, em mm.
    pub caixa: [f64; 4],
    /// Texto.
    pub texto: String,
}

/// Ø (`W`): livre, contorno em mm e texto.
#[derive(Debug, Clone, PartialEq)]
pub struct DiamG {
    /// Se a letra ficou livre.
    pub livre: bool,
    /// Ponto do contorno, em mm.
    pub contorno: [f64; 2],
    /// Texto.
    pub texto: String,
}

/// Marca de corte (`M`, `g`, `h`).
#[derive(Debug, Clone, PartialEq)]
pub struct MarcaG {
    /// Nome.
    pub nome: String,
    /// Olhar no papel.
    pub olhar: [f64; 2],
    /// Trechos grossos, em mm.
    pub grossos: Vec<[[f64; 2]; 2]>,
    /// Trechos finos, em mm.
    pub finos: Vec<[[f64; 2]; 2]>,
}

/// Desenho (`D`) com tudo o que vem depois dele até a próxima `F` ou `D`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DesG {
    /// Nome: planta, teto, frente, lateral, A-A, B-B ou C-C.
    pub nome: String,
    /// Círculos (`O`): centro e raio, em metros.
    pub circulos: Vec<([f64; 2], f64)>,
    /// Cadeias (`K`): eixo, posição em metros e tipo.
    pub cadeias: Vec<(u8, f64, String)>,
    /// Cotas (`Q`).
    pub cotas: Vec<CotaG>,
    /// Elevações (`N`).
    pub niveis: Vec<NivelG>,
    /// Traços (`T`): tipo e pontas, em mm.
    pub tracos: Vec<(String, [f64; 2], [f64; 2])>,
    /// Letras (`X`).
    pub letras: Vec<LetraG>,
    /// Ø (`W`).
    pub diametros: Vec<DiamG>,
    /// Marcas (`M`).
    pub marcas: Vec<MarcaG>,
}

/// Folha (`F`): escala, z0 e os desenhos na ordem do arquivo.
#[derive(Debug, Clone, PartialEq)]
pub struct FolhaG {
    /// Escala: 50 ou 100.
    pub escala: f64,
    /// Z da origem de trabalho.
    pub z0: f64,
    /// Desenhos.
    pub desenhos: Vec<DesG>,
}

/// Arquivo inteiro.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dourado {
    /// Cortes sugeridos (`C`), na ordem do arquivo.
    pub sugestoes: Vec<SugG>,
    /// Locações (`L`).
    pub locacoes: Vec<LocG>,
    /// Folhas (`F`).
    pub folhas: Vec<FolhaG>,
}

/// Erro de leitura, com o número da linha.
fn erro(n: usize, texto: &str) -> String {
    format!("linha {n}: {texto}")
}

/// Números de uma lista de campos; erro se faltar algum ou não for número.
fn nums(n: usize, campos: &[&str]) -> Result<Vec<f64>, String> {
    campos
        .iter()
        .map(|c| {
            c.parse::<f64>()
                .map_err(|_| erro(n, &format!("número inválido «{c}»")))
        })
        .collect()
}

/// Uma linha com `k` números e o texto que sobra (o texto pode ter espaços).
fn com_texto(n: usize, resto: &str, k: usize) -> Result<(Vec<f64>, String), String> {
    let mut partes = resto.splitn(k + 1, ' ');
    let mut v = Vec::new();
    for _ in 0..k {
        let p = partes.next().ok_or_else(|| erro(n, "campos a menos"))?;
        v.push(
            p.parse::<f64>()
                .map_err(|_| erro(n, &format!("número inválido «{p}»")))?,
        );
    }
    let texto = partes.next().ok_or_else(|| erro(n, "texto faltando"))?;
    Ok((v, texto.to_string()))
}

/// Lê um dourado de cotas. Linha desconhecida é erro.
pub fn ler(texto: &str) -> Result<Dourado, String> {
    let mut d = Dourado::default();
    let mut desenho: Option<DesG> = None;
    let mut marca_atual: Option<usize> = None;
    for (i, linha) in texto.lines().enumerate() {
        let n = i + 1;
        let linha = linha.trim_end();
        if linha.is_empty() || linha.starts_with('#') || eh_malha(linha) {
            continue;
        }
        let (tag, resto) = linha.split_once(' ').unwrap_or((linha, ""));
        let campos: Vec<&str> = resto.split_whitespace().collect();
        match tag {
            "C" => {
                let c = campos.as_slice();
                if c.len() != 7 {
                    return Err(erro(n, "C com campos errados"));
                }
                let v = nums(n, &[c[0], c[1], c[2], c[4]])?;
                let marcado = c[3] == "1";
                let trecho = if c[5] == "-" {
                    None
                } else {
                    let t = nums(n, &[c[5], c[6]])?;
                    Some((t[0], t[1]))
                };
                d.sugestoes.push(SugG {
                    eixo: v[0] as u8,
                    plano: v[1],
                    da_borda: v[2],
                    marcado,
                    vazio: v[3],
                    trecho,
                });
            }
            "L" => {
                let c = campos.as_slice();
                if c.len() != 4 {
                    return Err(erro(n, "L com campos errados"));
                }
                let v = nums(n, &c[1..])?;
                d.locacoes.push(LocG {
                    tipo: c[0].to_string(),
                    ponto: [v[0], v[1], v[2]],
                });
            }
            "F" => {
                if let Some(x) = desenho.take() {
                    d.folhas
                        .last_mut()
                        .ok_or_else(|| erro(n, "D sem F"))?
                        .desenhos
                        .push(x);
                }
                let v = nums(n, &campos)?;
                d.folhas.push(FolhaG {
                    escala: v[0],
                    z0: v[1],
                    desenhos: Vec::new(),
                });
                marca_atual = None;
            }
            "D" => {
                if let Some(x) = desenho.take() {
                    d.folhas
                        .last_mut()
                        .ok_or_else(|| erro(n, "D sem F"))?
                        .desenhos
                        .push(x);
                }
                desenho = Some(DesG {
                    nome: resto.to_string(),
                    ..DesG::default()
                });
                marca_atual = None;
            }
            _ => {
                let Some(dz) = desenho.as_mut() else {
                    return Err(erro(n, &format!("«{tag}» fora de um desenho")));
                };
                match tag {
                    "O" => {
                        let v = nums(n, &campos)?;
                        dz.circulos.push(([v[0], v[1]], v[2]));
                    }
                    "K" => {
                        let v = nums(n, &campos[..2])?;
                        let tipo = campos.get(2).ok_or_else(|| erro(n, "K sem tipo"))?;
                        dz.cadeias.push((v[0] as u8, v[1], tipo.to_string()));
                    }
                    "Q" => {
                        // eixo de ate mm lugar total texto
                        let p: Vec<&str> = resto.splitn(7, ' ').collect();
                        if p.len() != 7 {
                            return Err(erro(n, "Q com campos errados"));
                        }
                        let v = nums(n, &[p[0], p[1], p[2], p[3], p[5]])?;
                        dz.cotas.push(CotaG {
                            eixo: v[0] as u8,
                            de: v[1] as usize,
                            ate: v[2] as usize,
                            mm: v[3] as i64,
                            lugar: p[4].to_string(),
                            total: v[4] > 0.5,
                            texto: p[6].to_string(),
                        });
                    }
                    "N" => {
                        let (v, texto) = com_texto(n, resto, 3)?;
                        dz.niveis.push(NivelG {
                            z: v[0],
                            y: v[1],
                            ym: v[2],
                            texto,
                        });
                    }
                    "T" => {
                        let tipo = campos.first().ok_or_else(|| erro(n, "T sem tipo"))?;
                        let v = nums(n, &campos[1..])?;
                        dz.tracos
                            .push((tipo.to_string(), [v[0], v[1]], [v[2], v[3]]));
                    }
                    "X" => {
                        let (v, texto) = com_texto(n, resto, 5)?;
                        dz.letras.push(LetraG {
                            vertical: v[0] > 0.5,
                            caixa: [v[1], v[2], v[3], v[4]],
                            texto,
                        });
                    }
                    "W" => {
                        let (v, texto) = com_texto(n, resto, 3)?;
                        dz.diametros.push(DiamG {
                            livre: v[0] > 0.5,
                            contorno: [v[1], v[2]],
                            texto,
                        });
                    }
                    "M" => {
                        let v = nums(n, &campos[1..])?;
                        let nome = campos.first().ok_or_else(|| erro(n, "M sem nome"))?;
                        dz.marcas.push(MarcaG {
                            nome: nome.to_string(),
                            olhar: [v[0], v[1]],
                            grossos: Vec::new(),
                            finos: Vec::new(),
                        });
                        marca_atual = Some(dz.marcas.len() - 1);
                    }
                    "g" | "h" => {
                        let v = nums(n, &campos)?;
                        let seg = [[v[0], v[1]], [v[2], v[3]]];
                        let Some(j) = marca_atual else {
                            return Err(erro(n, "trecho de marca sem M"));
                        };
                        let m = dz.marcas.get_mut(j).ok_or_else(|| erro(n, "marca"))?;
                        if tag == "g" {
                            m.grossos.push(seg);
                        } else {
                            m.finos.push(seg);
                        }
                    }
                    outro => return Err(erro(n, &format!("linha desconhecida «{outro}»"))),
                }
            }
        }
    }
    if let Some(x) = desenho.take() {
        d.folhas
            .last_mut()
            .ok_or_else(|| "D sem F".to_string())?
            .desenhos
            .push(x);
    }
    Ok(d)
}

/// Linha da malha do dourado (`V x y z`, `S ...` ou `T a b c face`, com inteiros): é da vista, não das
/// cotas.
pub fn eh_malha(linha: &str) -> bool {
    let mut campos = linha.split_whitespace();
    match campos.next() {
        Some("V" | "S") => true,
        Some("T") => campos.next().is_some_and(|c| c.parse::<i64>().is_ok()),
        _ => false,
    }
}

/// Só as linhas da malha do dourado `nome`, para `forma_vista_comum::ler`; `None` se o arquivo não
/// traz malha (os dourados antigos usam `tests/dados/forma_vista/<nome>.txt`).
pub fn texto_da_malha(nome: &str) -> Option<String> {
    let caminho = format!(
        "{}/tests/dados/forma_cotas/{nome}.txt",
        env!("CARGO_MANIFEST_DIR")
    );
    let texto = std::fs::read_to_string(&caminho).expect("arquivo dourado das cotas legível");
    let malha: Vec<&str> = texto.lines().filter(|l| eh_malha(l)).collect();
    if malha.is_empty() {
        None
    } else {
        Some(malha.join("\n"))
    }
}

/// Lê `tests/dados/forma_cotas/<nome>.txt` do pacote do `aco_lista`.
pub fn carregar(nome: &str) -> Dourado {
    let caminho = format!(
        "{}/tests/dados/forma_cotas/{nome}.txt",
        env!("CARGO_MANIFEST_DIR")
    );
    let texto = std::fs::read_to_string(&caminho).expect("arquivo dourado das cotas legível");
    ler(&texto).expect("arquivo dourado das cotas no formato")
}

/// Pares de pontas de todos os segmentos de uma lista de traços, letras e marcas: o que o verificador
/// de letras cruzadas olha (Python `cruza`).
pub fn conflitos(letras: &[[f64; 4]], segs: &[[[f64; 2]; 2]], folga: f64) -> Vec<String> {
    let mut ruim = Vec::new();
    for (i, c) in letras.iter().enumerate() {
        for (j, s) in segs.iter().enumerate() {
            let (a, b) = (s[0], s[1]);
            if a[0].max(b[0]) < c[0] - folga
                || a[0].min(b[0]) > c[2] + folga
                || a[1].max(b[1]) < c[1] - folga
                || a[1].min(b[1]) > c[3] + folga
            {
                continue;
            }
            let passos = ((a[0] - b[0]).hypot(a[1] - b[1]) / 0.05) as usize;
            let n = passos.max(2);
            for k in 0..n {
                let t = k as f64 / (n - 1) as f64;
                let (x, y) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                if x > c[0] - folga && x < c[2] + folga && y > c[1] - folga && y < c[3] + folga {
                    ruim.push(format!("letra {i} tocada pelo segmento {j}"));
                    break;
                }
            }
        }
    }
    for (i, c) in letras.iter().enumerate() {
        for (j, z) in letras.iter().enumerate().skip(i + 1) {
            if c[0] < z[2] && z[0] < c[2] && c[1] < z[3] && z[1] < c[3] {
                ruim.push(format!("letra {i} sobre a letra {j}"));
            }
        }
    }
    ruim
}

/// Gerador congruencial linear de 64 bits, de semente fixa (para os casos sorteados).
#[derive(Debug, Clone)]
pub struct Lcg(u64);

impl Lcg {
    /// Gerador com a semente dada.
    pub fn novo(semente: u64) -> Self {
        Self(
            semente
                .wrapping_mul(2_862_933_555_777_941_757)
                .wrapping_add(3_037_000_493),
        )
    }

    /// Próximo número em `[0, 1)`.
    pub fn proximo(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// Número em `[a, b)`.
    pub fn entre(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.proximo()
    }

    /// Inteiro em `[a, b]`.
    pub fn inteiro(&mut self, a: usize, b: usize) -> usize {
        a + ((self.proximo() * ((b - a + 1) as f64)) as usize).min(b - a)
    }
}
