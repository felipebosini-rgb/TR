//! Leitor dos arquivos dourados das vistas (`tests/dados/forma_vista/*.txt`), em texto puro.
//!
//! Lê TUDO o que o arquivo traz, inclusive `REF`, `D`, `E`, `v`, `o`, `l`, `c`, `f`, `z`, porque a
//! Parte 2 usa. Linha desconhecida é erro. Só `std`: é incluído pelo teste de integração
//! (`forma_vista_peca.rs`) e, por `#[path]`, pelos testes internos de `superficie.rs` e `peca.rs`.
//! Não depende de caminho de crate: quem usa converte `Sup` para `SuperficieFace` do seu lado.
#![allow(dead_code, clippy::expect_used, clippy::indexing_slicing)]

/// Superfície como está no arquivo (`S`), sem conversão.
#[derive(Debug, Clone, PartialEq)]
pub enum Sup {
    /// `S plano ponto(3) normal(3)`.
    Plano { ponto: [f64; 3], normal: [f64; 3] },
    /// `S cone centro(3) eixo(3) raio seno cos`.
    Cone {
        centro: [f64; 3],
        eixo: [f64; 3],
        raio: f64,
        seno_semi: f64,
        cos_semi: f64,
    },
    /// `S esfera centro(3) raio`.
    Esfera { centro: [f64; 3], raio: f64 },
    /// `S toro centro(3) normal(3) raio_maior raio_menor`.
    Toro {
        centro: [f64; 3],
        normal: [f64; 3],
        raio_maior: f64,
        raio_menor: f64,
    },
    /// `S spline grau_u grau_v nu nv`, depois `u_nos`, `v_nos` e `pontos` homogêneos.
    Spline {
        grau_u: usize,
        grau_v: usize,
        nu: usize,
        nv: usize,
        u_nos: Vec<f64>,
        v_nos: Vec<f64>,
        pontos: Vec<[f64; 4]>,
    },
    /// `S sem_leitor`.
    SemLeitor,
}

/// Linha `PECA`: o que o protótipo dá para a peça.
#[derive(Debug, Clone, PartialEq)]
pub struct Esperado {
    /// Volume, em m³.
    pub volume: f64,
    /// Arestas com número de triângulos diferente de 2.
    pub abertas: usize,
    /// Arestas desenhadas (vivas).
    pub vivas: usize,
    /// Maior flecha, em metros.
    pub flecha: f64,
    /// Número de faces aproximadas.
    pub aproximadas: usize,
}

/// Linha `REF`: referencial da peça (`e0`, `e1`, `e2` por linhas) e a face de frente.
#[derive(Debug, Clone, PartialEq)]
pub struct Referencial {
    /// Linhas `e0`, `e1`, `e2`.
    pub eixos: [[f64; 3]; 3],
    /// Número de faces de frente empatadas.
    pub empate: usize,
    /// 1 se a peça é simétrica nos dois sentidos.
    pub simetrica: usize,
    /// Área da face de frente (`None` quando não há face plana vertical).
    pub area: Option<f64>,
}

/// Uma vista (`D`) ou uma seção (`E`) e as linhas que vêm depois dela.
#[derive(Debug, Clone, PartialEq)]
pub struct Vista {
    /// Nome da vista.
    pub nome: String,
    /// `true` para `E` (teste de seção aberta).
    pub secao: bool,
    /// Sentido do olhar.
    pub olhar: [f64; 3],
    /// Plano de corte, se houver.
    pub plano: Option<f64>,
    /// Área do corte, se houver.
    pub area: Option<f64>,
    /// `v`: linhas visíveis (`x1 y1 x2 y2`).
    pub visiveis: Vec<[f64; 4]>,
    /// `o`: linhas ocultas (`x1 y1 x2 y2`).
    pub ocultas: Vec<[f64; 4]>,
    /// `l`: linhas para cotas, com o lado alto (-1, 0 ou 1).
    pub linhas: Vec<([f64; 4], i32)>,
    /// `c`: cadeias de linha oculta contínua.
    pub cadeias: Vec<Vec<[f64; 2]>>,
    /// `f` (fora, `false`) e `z` (vazio da última região, `true`): laços de contorno.
    pub contornos: Vec<(bool, Vec<[f64; 2]>)>,
    /// `u`: cumes (A10), `(ponto, eixo k, sentido s)`.
    pub cumes: Vec<([f64; 2], u8, i32)>,
}

/// Arquivo dourado inteiro.
#[derive(Debug, Clone, PartialEq)]
pub struct Peca {
    /// Vértices `V`, em metros, com as coordenadas do arquivo.
    pub vertices: Vec<[f64; 3]>,
    /// Triângulos `T`.
    pub triangulos: Vec<[usize; 3]>,
    /// Face de cada triângulo (`T a b c face`).
    pub faces: Vec<usize>,
    /// Superfícies `S`, na ordem das faces.
    pub superficies: Vec<Sup>,
    /// Linha `PECA`, se houver.
    pub peca: Option<Esperado>,
    /// Linha `REF`, se houver.
    pub referencial: Option<Referencial>,
    /// Blocos `D` e `E`, na ordem do arquivo.
    pub vistas: Vec<Vista>,
}

fn erro(n: usize, texto: &str) -> String {
    format!("linha {n}: {texto}")
}

fn numeros(n: usize, campos: &[&str]) -> Result<Vec<f64>, String> {
    campos
        .iter()
        .map(|c| {
            c.parse::<f64>()
                .map_err(|e| erro(n, &format!("número inválido «{c}»: {e}")))
        })
        .collect()
}

fn inteiros(n: usize, campos: &[&str]) -> Result<Vec<usize>, String> {
    campos
        .iter()
        .map(|c| {
            c.parse::<usize>()
                .map_err(|e| erro(n, &format!("inteiro inválido «{c}»: {e}")))
        })
        .collect()
}

fn tres(n: usize, campos: &[&str]) -> Result<[f64; 3], String> {
    match numeros(n, campos)?.as_slice() {
        [a, b, c] => Ok([*a, *b, *c]),
        _ => Err(erro(n, "esperado 3 coordenadas")),
    }
}

fn quatro(n: usize, campos: &[&str]) -> Result<[f64; 4], String> {
    match numeros(n, campos)?.as_slice() {
        [a, b, c, d] => Ok([*a, *b, *c, *d]),
        _ => Err(erro(n, "esperado 4 números")),
    }
}

fn pares(n: usize, campos: &[&str]) -> Result<Vec<[f64; 2]>, String> {
    if !campos.len().is_multiple_of(2) {
        return Err(erro(n, "pontos com número ímpar de coordenadas"));
    }
    Ok(numeros(n, campos)?
        .chunks(2)
        .map(|p| [p[0], p[1]])
        .collect())
}

fn opcional(n: usize, campo: &str) -> Result<Option<f64>, String> {
    if campo == "-" {
        Ok(None)
    } else {
        Ok(Some(numeros(n, &[campo])?[0]))
    }
}

fn superficie(n: usize, t: &[&str]) -> Result<Sup, String> {
    let (tipo, resto) = t.split_first().ok_or_else(|| erro(n, "S sem tipo"))?;
    match *tipo {
        "plano" => {
            let v = numeros(n, resto)?;
            if v.len() != 6 {
                return Err(erro(n, "plano com outro número de campos"));
            }
            Ok(Sup::Plano {
                ponto: [v[0], v[1], v[2]],
                normal: [v[3], v[4], v[5]],
            })
        }
        "cone" => {
            let v = numeros(n, resto)?;
            if v.len() != 9 {
                return Err(erro(n, "cone com outro número de campos"));
            }
            Ok(Sup::Cone {
                centro: [v[0], v[1], v[2]],
                eixo: [v[3], v[4], v[5]],
                raio: v[6],
                seno_semi: v[7],
                cos_semi: v[8],
            })
        }
        "esfera" => {
            let v = numeros(n, resto)?;
            if v.len() != 4 {
                return Err(erro(n, "esfera com outro número de campos"));
            }
            Ok(Sup::Esfera {
                centro: [v[0], v[1], v[2]],
                raio: v[3],
            })
        }
        "toro" => {
            let v = numeros(n, resto)?;
            if v.len() != 8 {
                return Err(erro(n, "toro com outro número de campos"));
            }
            Ok(Sup::Toro {
                centro: [v[0], v[1], v[2]],
                normal: [v[3], v[4], v[5]],
                raio_maior: v[6],
                raio_menor: v[7],
            })
        }
        "spline" => {
            let g = inteiros(n, resto.get(..4).ok_or_else(|| erro(n, "spline curta"))?)?;
            let (grau_u, grau_v, nu, nv) = (g[0], g[1], g[2], g[3]);
            let resto_num = numeros(n, &resto[4..])?;
            let nu_nos = nu + grau_u + 1;
            let nv_nos = nv + grau_v + 1;
            if resto_num.len() != nu_nos + nv_nos + 4 * nu * nv {
                return Err(erro(n, "spline com outro número de campos"));
            }
            let u_nos = resto_num[..nu_nos].to_vec();
            let v_nos = resto_num[nu_nos..nu_nos + nv_nos].to_vec();
            let pontos = resto_num[nu_nos + nv_nos..]
                .chunks(4)
                .map(|p| [p[0], p[1], p[2], p[3]])
                .collect();
            Ok(Sup::Spline {
                grau_u,
                grau_v,
                nu,
                nv,
                u_nos,
                v_nos,
                pontos,
            })
        }
        "sem_leitor" => Ok(Sup::SemLeitor),
        outro => Err(erro(n, &format!("superfície desconhecida «{outro}»"))),
    }
}

/// Lê o texto de um dourado inteiro. Erro com o número da linha.
pub fn ler(texto: &str) -> Result<Peca, String> {
    let mut peca = Peca {
        vertices: Vec::new(),
        triangulos: Vec::new(),
        faces: Vec::new(),
        superficies: Vec::new(),
        peca: None,
        referencial: None,
        vistas: Vec::new(),
    };
    for (i, linha) in texto.lines().enumerate() {
        let n = i + 1;
        let t: Vec<&str> = linha.split_whitespace().collect();
        let Some((chave, resto)) = t.split_first() else {
            continue;
        };
        if chave.starts_with('#') {
            continue;
        }
        match *chave {
            "V" => peca.vertices.push(tres(n, resto)?),
            "T" => {
                let v = inteiros(n, resto)?;
                match v.as_slice() {
                    [a, b, c, f] => {
                        peca.triangulos.push([*a, *b, *c]);
                        peca.faces.push(*f);
                    }
                    _ => return Err(erro(n, "T com outro número de campos")),
                }
            }
            "S" => peca.superficies.push(superficie(n, resto)?),
            "PECA" => {
                if resto.len() != 5 {
                    return Err(erro(n, "PECA com outro número de campos"));
                }
                let v = numeros(n, &resto[..1])?;
                let w = numeros(n, &resto[3..4])?;
                let ints = inteiros(n, &[resto[1], resto[2], resto[4]])?;
                peca.peca = Some(Esperado {
                    volume: v[0],
                    abertas: ints[0],
                    vivas: ints[1],
                    flecha: w[0],
                    aproximadas: ints[2],
                });
            }
            "REF" => {
                if resto.len() != 12 {
                    return Err(erro(n, "REF com outro número de campos"));
                }
                let e = numeros(n, &resto[..9])?;
                let ints = inteiros(n, &resto[9..11])?;
                peca.referencial = Some(Referencial {
                    eixos: [[e[0], e[1], e[2]], [e[3], e[4], e[5]], [e[6], e[7], e[8]]],
                    empate: ints[0],
                    simetrica: ints[1],
                    area: opcional(n, resto[11])?,
                });
            }
            "D" => {
                if resto.len() != 6 {
                    return Err(erro(n, "D com outro número de campos"));
                }
                peca.vistas.push(Vista {
                    nome: resto[0].to_owned(),
                    secao: false,
                    olhar: tres(n, &resto[1..4])?,
                    plano: opcional(n, resto[4])?,
                    area: opcional(n, resto[5])?,
                    visiveis: Vec::new(),
                    ocultas: Vec::new(),
                    linhas: Vec::new(),
                    cadeias: Vec::new(),
                    contornos: Vec::new(),
                    cumes: Vec::new(),
                });
            }
            "E" => {
                if resto.len() != 5 {
                    return Err(erro(n, "E com outro número de campos"));
                }
                peca.vistas.push(Vista {
                    nome: resto[0].to_owned(),
                    secao: true,
                    olhar: tres(n, &resto[1..4])?,
                    plano: opcional(n, resto[4])?,
                    area: None,
                    visiveis: Vec::new(),
                    ocultas: Vec::new(),
                    linhas: Vec::new(),
                    cadeias: Vec::new(),
                    contornos: Vec::new(),
                    cumes: Vec::new(),
                });
            }
            "v" | "o" | "l" | "c" | "f" | "z" | "u" => {
                let vista = peca
                    .vistas
                    .last_mut()
                    .ok_or_else(|| erro(n, &format!("«{chave}» antes de D ou E")))?;
                match *chave {
                    "u" => {
                        if resto.len() != 4 {
                            return Err(erro(n, "u com outro número de campos"));
                        }
                        let p = numeros(n, &resto[..2])?;
                        let k = inteiros(n, &resto[2..3])?[0];
                        let k =
                            u8::try_from(k).map_err(|e| erro(n, &format!("eixo inválido: {e}")))?;
                        let s = resto[3]
                            .parse::<i32>()
                            .map_err(|e| erro(n, &format!("sentido inválido: {e}")))?;
                        vista.cumes.push(([p[0], p[1]], k, s));
                    }
                    "v" => vista.visiveis.push(quatro(n, resto)?),
                    "o" => vista.ocultas.push(quatro(n, resto)?),
                    "l" => {
                        if resto.len() != 5 {
                            return Err(erro(n, "l com outro número de campos"));
                        }
                        let v = quatro(n, &resto[..4])?;
                        let alto = resto[4]
                            .parse::<i32>()
                            .map_err(|e| erro(n, &format!("lado alto inválido: {e}")))?;
                        vista.linhas.push((v, alto));
                    }
                    "c" => vista.cadeias.push(pares(n, resto)?),
                    "f" => vista.contornos.push((false, pares(n, resto)?)),
                    _ => vista.contornos.push((true, pares(n, resto)?)),
                }
            }
            outro => return Err(erro(n, &format!("linha desconhecida «{outro}»"))),
        }
    }
    Ok(peca)
}

/// Lê `tests/dados/forma_vista/<nome>.txt` do pacote do `aco_lista`.
pub fn carregar(nome: &str) -> Peca {
    let caminho = format!(
        "{}/tests/dados/forma_vista/{nome}.txt",
        env!("CARGO_MANIFEST_DIR")
    );
    let texto = std::fs::read_to_string(&caminho).expect("arquivo dourado legível");
    ler(&texto).expect("arquivo dourado no formato")
}
