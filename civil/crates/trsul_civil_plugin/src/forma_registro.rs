//! Registro da forma da peça de concreto (`FORMA_`), ao lado do `CONCRETO_` (2C1 da prancha de fôrma).
//!
//! Guarda a malha de `aco_lista::forma_vista::MalhaForma` do sólido: vértices, triângulos, face de cada triângulo e
//! a superfície de cada face. Nome `FORMA_<mesmo hash de 16 dígitos do CONCRETO_>`, no dicionário `TRSUL_CIVIL`.
//!
//! Formato (esquema 1). A 1ª entrada é o código 70, `Int16` = 1. Depois vêm só textos (código 1):
//!
//! - `N|<id>` e `S|<handle hex>|<assinatura hex 16>`;
//! - `V|x,y,z;…` (400 vértices por linha) e `T|i,j,k;…` (1000 triângulos por linha);
//! - `F|<face>:<quantos seguidos>;…` (2000 trechos por linha), cobrindo os triângulos na ordem;
//! - superfícies, na ordem das faces: `P|ponto|normal`, `C|centro|eixo|raio|seno|cos`, `E|centro|raio`,
//!   `O|centro|normal|maior|menor`, `X` (sem leitor), e `B|gu|gv|nu|nv|u_nos|v_nos` seguida de uma ou mais
//!   `W|x,y,z,w;…` (300 pontos por linha, `nu·nv` no total);
//! - `A|<aviso>` (uma por aviso).
//!
//! Vetores separados por vírgula; números pelo `Display` do `f64` (texto mais curto que volta ao mesmo valor).
//! Cada linha tem de caber no limite de 65 535 unidades UTF-16 do DWG.

use aco_lista::forma_vista::{MalhaForma, PecaForma, SplineRacional, SuperficieFace};
use civil_base::tol;
use ocs_plugin_api::host::{Handle, HostApi, XRecordEntry, XRecordValue};

use crate::armadura_concreto::{limpar_campo, texto_grande_demais};
use crate::concreto_registro::{self, nome_do_registro};
use crate::concreto_solido::{aviso_de_aproximadas, extrair_forma};
use crate::projeto_dwg::DICIONARIO;

/// Versão do esquema do XRecord da forma.
const VERSAO_ESQUEMA: i16 = 1;
/// Vértices por linha `V|`.
const VERTICES_POR_LINHA: usize = 400;
/// Triângulos por linha `T|`.
const TRIANGULOS_POR_LINHA: usize = 1000;
/// Trechos de face por linha `F|`.
const TRECHOS_POR_LINHA: usize = 2000;
/// Pontos de controle por linha `W|`.
const PONTOS_POR_LINHA: usize = 300;
/// Caracteres do trecho ilegível na mensagem de erro.
const TRECHO_NA_MENSAGEM: usize = 60;

/// A forma de uma peça de concreto: o que o `FORMA_` guarda, mais o sólido que ela veio.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FormaDaPeca {
    /// Nome do concreto (o id do carimbo).
    pub id: String,
    /// Handle do sólido na hora da leitura.
    pub handle: Handle,
    /// Assinatura do sólido na hora da leitura.
    pub assinatura: u64,
    /// Malha da peça, no sistema do desenho.
    pub malha: MalhaForma,
    /// Avisos da leitura (`A|`).
    pub avisos: Vec<String>,
}

/// Nome do XRecord da forma do concreto `id`: o mesmo hash do `CONCRETO_`, com o prefixo `FORMA_`.
pub(crate) fn nome_da_forma(id: &str) -> String {
    nome_do_registro(id).replacen("CONCRETO_", "FORMA_", 1)
}

/// Trecho da linha para a mensagem de erro.
fn trecho(linha: &str) -> String {
    linha.chars().take(TRECHO_NA_MENSAGEM).collect()
}

fn erro_linha(linha: &str, motivo: &str) -> String {
    format!("{motivo} na linha «{}»", trecho(linha))
}

/// Número finito de `texto`.
fn numero(texto: &str, linha: &str) -> Result<f64, String> {
    texto
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| erro_linha(linha, "número inválido"))
}

/// Índice inteiro de `texto`.
fn inteiro(texto: &str, linha: &str) -> Result<usize, String> {
    texto
        .parse::<usize>()
        .map_err(|_| erro_linha(linha, "índice inválido"))
}

/// Vetor de três números separados por vírgula.
fn vetor3(texto: &str, linha: &str) -> Result<[f64; 3], String> {
    let partes: Vec<&str> = texto.split(',').collect();
    match partes.as_slice() {
        [x, y, z] => Ok([numero(x, linha)?, numero(y, linha)?, numero(z, linha)?]),
        _ => Err(erro_linha(linha, "vetor sem três coordenadas")),
    }
}

/// Vetor de quatro números separados por vírgula.
fn vetor4(texto: &str, linha: &str) -> Result<[f64; 4], String> {
    let partes: Vec<&str> = texto.split(',').collect();
    match partes.as_slice() {
        [x, y, z, w] => Ok([
            numero(x, linha)?,
            numero(y, linha)?,
            numero(z, linha)?,
            numero(w, linha)?,
        ]),
        _ => Err(erro_linha(linha, "ponto sem quatro coordenadas")),
    }
}

/// Lista de números separados por vírgula.
fn lista(texto: &str, linha: &str) -> Result<Vec<f64>, String> {
    texto.split(',').map(|t| numero(t, linha)).collect()
}

/// Campos de uma linha separados por `|`, com a quantidade certa.
fn campos<'a>(resto: &'a str, quantos: usize, linha: &str) -> Result<Vec<&'a str>, String> {
    let partes: Vec<&str> = resto.split('|').collect();
    if partes.len() == quantos {
        Ok(partes)
    } else {
        Err(erro_linha(linha, "campos a mais ou a menos"))
    }
}

/// Texto de vértices `x,y,z;…` (400 por linha), em blocos.
fn linhas_de(itens: &[String], por_linha: usize, tag: &str) -> Vec<String> {
    itens
        .chunks(por_linha)
        .map(|bloco| format!("{tag}|{}", bloco.join(";")))
        .collect()
}

/// Trechos de face (`face:quantos`) dos triângulos, na ordem, como texto.
fn trechos_de_face(faces: &[usize]) -> Vec<String> {
    let mut trechos: Vec<(usize, usize)> = Vec::new();
    for &f in faces {
        match trechos.last_mut() {
            Some((face, quantos)) if *face == f => *quantos += 1,
            _ => trechos.push((f, 1)),
        }
    }
    let textos: Vec<String> = trechos.iter().map(|(f, q)| format!("{f}:{q}")).collect();
    linhas_de(&textos, TRECHOS_POR_LINHA, "F")
}

/// Entradas do XRecord da forma (esquema 1, código 70 e depois textos). Erro se alguma linha passa do limite do DWG.
pub(crate) fn entradas_da_forma(f: &FormaDaPeca) -> Result<Vec<XRecordEntry>, String> {
    let m = &f.malha;
    let mut linhas: Vec<String> = vec![
        format!("N|{}", limpar_campo(&f.id)),
        format!("S|{:x}|{:016x}", u64::from(f.handle), f.assinatura),
    ];
    let vertices: Vec<String> = m
        .vertices
        .iter()
        .map(|[x, y, z]| format!("{x},{y},{z}"))
        .collect();
    linhas.extend(linhas_de(&vertices, VERTICES_POR_LINHA, "V"));
    let triangulos: Vec<String> = m
        .triangulos
        .iter()
        .map(|[i, j, k]| format!("{i},{j},{k}"))
        .collect();
    linhas.extend(linhas_de(&triangulos, TRIANGULOS_POR_LINHA, "T"));
    linhas.extend(trechos_de_face(&m.face_do_triangulo));
    for s in &m.superficies {
        match s {
            SuperficieFace::Plano { ponto, normal } => linhas.push(format!(
                "P|{},{},{}|{},{},{}",
                ponto[0], ponto[1], ponto[2], normal[0], normal[1], normal[2]
            )),
            SuperficieFace::Cone {
                centro,
                eixo,
                raio,
                seno_semi,
                cos_semi,
            } => linhas.push(format!(
                "C|{},{},{}|{},{},{}|{raio}|{seno_semi}|{cos_semi}",
                centro[0], centro[1], centro[2], eixo[0], eixo[1], eixo[2]
            )),
            SuperficieFace::Esfera { centro, raio } => linhas.push(format!(
                "E|{},{},{}|{raio}",
                centro[0], centro[1], centro[2]
            )),
            SuperficieFace::Toro {
                centro,
                normal,
                raio_maior,
                raio_menor,
            } => linhas.push(format!(
                "O|{},{},{}|{},{},{}|{raio_maior}|{raio_menor}",
                centro[0], centro[1], centro[2], normal[0], normal[1], normal[2]
            )),
            SuperficieFace::SemLeitor => linhas.push("X".to_owned()),
            SuperficieFace::Spline(sp) => {
                let u: Vec<String> = sp.u_nos.iter().map(|v| v.to_string()).collect();
                let v: Vec<String> = sp.v_nos.iter().map(|x| x.to_string()).collect();
                linhas.push(format!(
                    "B|{}|{}|{}|{}|{}|{}",
                    sp.grau_u,
                    sp.grau_v,
                    sp.nu,
                    sp.nv,
                    u.join(","),
                    v.join(",")
                ));
                let pontos: Vec<String> = sp
                    .pontos
                    .iter()
                    .map(|[x, y, z, w]| format!("{x},{y},{z},{w}"))
                    .collect();
                linhas.extend(linhas_de(&pontos, PONTOS_POR_LINHA, "W"));
            }
        }
    }
    for aviso in &f.avisos {
        linhas.push(format!("A|{aviso}"));
    }
    let mut entradas = vec![XRecordEntry::int16(70, VERSAO_ESQUEMA)];
    for linha in linhas {
        entradas.push(XRecordEntry::string(1, linha));
    }
    if entradas.iter().any(texto_grande_demais) {
        return Err(format!(
            "forma da peça `{}` grande demais para uma linha do desenho; divida o sólido",
            f.id
        ));
    }
    Ok(entradas)
}

/// Spline lida até o fim: a cabeça (`B|`) e os pontos (`W|`) que faltam.
struct SplineEmLeitura {
    grau_u: usize,
    grau_v: usize,
    nu: usize,
    nv: usize,
    u_nos: Vec<f64>,
    v_nos: Vec<f64>,
    pontos: Vec<[f64; 4]>,
}

/// Campos lidos linha a linha, antes de virar uma `FormaDaPeca`.
#[derive(Default)]
struct Lidos {
    id: Option<String>,
    solido: Option<(Handle, u64)>,
    vertices: Vec<[f64; 3]>,
    triangulos: Vec<[usize; 3]>,
    faces: Vec<usize>,
    superficies: Vec<SuperficieFace>,
    spline: Option<SplineEmLeitura>,
    avisos: Vec<String>,
}

impl Lidos {
    /// Fecha a spline em leitura: confere `nu·nv` pontos e guarda a superfície. `linha` é a linha que fecha (`None` no
    /// fim do registro, sem linha para citar).
    fn fechar_spline(&mut self, linha: Option<&str>) -> Result<(), String> {
        let Some(sp) = self.spline.take() else {
            return Ok(());
        };
        if sp.pontos.len() != sp.nu.saturating_mul(sp.nv) {
            const MOTIVO: &str = "spline com número de pontos diferente de nu·nv";
            return Err(match linha {
                Some(linha) => erro_linha(linha, MOTIVO),
                None => format!("{MOTIVO} no fim do registro"),
            });
        }
        self.superficies
            .push(SuperficieFace::Spline(SplineRacional {
                grau_u: sp.grau_u,
                grau_v: sp.grau_v,
                nu: sp.nu,
                nv: sp.nv,
                u_nos: sp.u_nos,
                v_nos: sp.v_nos,
                pontos: sp.pontos,
            }));
        Ok(())
    }

    fn aplicar(&mut self, linha: &str) -> Result<(), String> {
        let (tag, resto) = linha.split_once('|').unwrap_or((linha, ""));
        if tag != "W" {
            self.fechar_spline(Some(linha))?;
        }
        match tag {
            "N" if self.id.is_none() => self.id = Some(resto.to_owned()),
            "S" if self.solido.is_none() => {
                let partes = campos(resto, 2, linha)?;
                let [handle, assinatura] = partes.as_slice() else {
                    return Err(erro_linha(linha, "linha S com campos a mais ou a menos"));
                };
                let handle = u64::from_str_radix(handle, 16)
                    .map_err(|_| erro_linha(linha, "handle inválido"))?;
                let assinatura = u64::from_str_radix(assinatura, 16)
                    .map_err(|_| erro_linha(linha, "assinatura inválida"))?;
                self.solido = Some((Handle::new(handle), assinatura));
            }
            "V" => {
                for ponto in resto.split(';').filter(|p| !p.is_empty()) {
                    self.vertices.push(vetor3(ponto, linha)?);
                }
            }
            "T" => {
                for tri in resto.split(';').filter(|p| !p.is_empty()) {
                    let partes: Vec<&str> = tri.split(',').collect();
                    let [i, j, k] = partes.as_slice() else {
                        return Err(erro_linha(linha, "triângulo sem três índices"));
                    };
                    self.triangulos.push([
                        inteiro(i, linha)?,
                        inteiro(j, linha)?,
                        inteiro(k, linha)?,
                    ]);
                }
            }
            "F" => {
                for trecho_face in resto.split(';').filter(|p| !p.is_empty()) {
                    let Some((face, quantos)) = trecho_face.split_once(':') else {
                        return Err(erro_linha(linha, "trecho de face sem «:»"));
                    };
                    let face = inteiro(face, linha)?;
                    let quantos = inteiro(quantos, linha)?;
                    // Antes de reservar qualquer coisa: a contagem não pode passar dos triângulos já lidos (a linha T
                    // vem antes da F). Um número grande não pode pedir memória.
                    let cabem = self
                        .faces
                        .len()
                        .checked_add(quantos)
                        .is_some_and(|total| total <= self.triangulos.len());
                    if !cabem {
                        return Err("faces e triângulos com quantidades diferentes".to_owned());
                    }
                    for _ in 0..quantos {
                        self.faces.push(face);
                    }
                }
            }
            "P" => {
                let partes = campos(resto, 2, linha)?;
                let [ponto, normal] = partes.as_slice() else {
                    return Err(erro_linha(linha, "plano com campos a mais ou a menos"));
                };
                self.superficies.push(SuperficieFace::Plano {
                    ponto: vetor3(ponto, linha)?,
                    normal: vetor3(normal, linha)?,
                });
            }
            "C" => {
                let partes = campos(resto, 5, linha)?;
                let [centro, eixo, raio, seno, cos] = partes.as_slice() else {
                    return Err(erro_linha(linha, "cone com campos a mais ou a menos"));
                };
                self.superficies.push(SuperficieFace::Cone {
                    centro: vetor3(centro, linha)?,
                    eixo: vetor3(eixo, linha)?,
                    raio: numero(raio, linha)?,
                    seno_semi: numero(seno, linha)?,
                    cos_semi: numero(cos, linha)?,
                });
            }
            "E" => {
                let partes = campos(resto, 2, linha)?;
                let [centro, raio] = partes.as_slice() else {
                    return Err(erro_linha(linha, "esfera com campos a mais ou a menos"));
                };
                self.superficies.push(SuperficieFace::Esfera {
                    centro: vetor3(centro, linha)?,
                    raio: numero(raio, linha)?,
                });
            }
            "O" => {
                let partes = campos(resto, 4, linha)?;
                let [centro, normal, maior, menor] = partes.as_slice() else {
                    return Err(erro_linha(linha, "toro com campos a mais ou a menos"));
                };
                self.superficies.push(SuperficieFace::Toro {
                    centro: vetor3(centro, linha)?,
                    normal: vetor3(normal, linha)?,
                    raio_maior: numero(maior, linha)?,
                    raio_menor: numero(menor, linha)?,
                });
            }
            "X" if resto.is_empty() => self.superficies.push(SuperficieFace::SemLeitor),
            "B" => {
                let partes = campos(resto, 6, linha)?;
                let [gu, gv, nu, nv, u, v] = partes.as_slice() else {
                    return Err(erro_linha(linha, "spline com campos a mais ou a menos"));
                };
                self.spline = Some(SplineEmLeitura {
                    grau_u: inteiro(gu, linha)?,
                    grau_v: inteiro(gv, linha)?,
                    nu: inteiro(nu, linha)?,
                    nv: inteiro(nv, linha)?,
                    u_nos: lista(u, linha)?,
                    v_nos: lista(v, linha)?,
                    pontos: Vec::new(),
                });
            }
            "W" => {
                let Some(sp) = self.spline.as_mut() else {
                    return Err(erro_linha(linha, "pontos de spline sem linha B antes"));
                };
                for ponto in resto.split(';').filter(|p| !p.is_empty()) {
                    sp.pontos.push(vetor4(ponto, linha)?);
                }
                if sp.pontos.len() > sp.nu.saturating_mul(sp.nv) {
                    return Err(erro_linha(linha, "pontos de spline a mais"));
                }
            }
            "A" => self.avisos.push(resto.to_owned()),
            "N" | "S" => return Err(format!("linha repetida «{}»", trecho(linha))),
            _ => return Err(erro_linha(linha, "linha desconhecida")),
        }
        Ok(())
    }

    /// Confere a montagem (tamanhos, índices de vértice e de face) e vira a forma.
    fn montar(mut self, id: &str) -> Result<FormaDaPeca, String> {
        self.fechar_spline(None)?;
        let nome = self.id.ok_or("falta a linha N")?;
        if nome != id {
            return Err(format!("a forma é da peça `{nome}`, não de `{id}`"));
        }
        let (handle, assinatura) = self.solido.ok_or("falta a linha S")?;
        if self.faces.len() != self.triangulos.len() {
            return Err("faces e triângulos com quantidades diferentes".to_owned());
        }
        let nv = self.vertices.len();
        if self.triangulos.iter().flatten().any(|&i| i >= nv) {
            return Err("índice de vértice fora da malha".to_owned());
        }
        let ns = self.superficies.len();
        if self.faces.iter().any(|&f| f >= ns) {
            return Err("índice de face fora das superfícies".to_owned());
        }
        Ok(FormaDaPeca {
            id: nome,
            handle,
            assinatura,
            malha: MalhaForma {
                vertices: self.vertices,
                triangulos: self.triangulos,
                face_do_triangulo: self.faces,
                superficies: self.superficies,
            },
            avisos: self.avisos,
        })
    }
}

/// Lê as entradas de um XRecord de forma. Qualquer desvio do formato é erro, com o trecho da linha.
pub(crate) fn registro_de_entradas(
    entradas: &[XRecordEntry],
    id: &str,
) -> Result<FormaDaPeca, String> {
    let Some(primeira) = entradas.first() else {
        return Err("XRecord vazio".to_owned());
    };
    match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(v)) if *v == VERSAO_ESQUEMA => {}
        (70, XRecordValue::Int16(v)) => {
            return Err(format!("esquema {v} diferente do {VERSAO_ESQUEMA}"));
        }
        _ => return Err("sem a versão do esquema (código 70)".to_owned()),
    }
    let mut lidos = Lidos::default();
    for entrada in entradas.iter().skip(1) {
        let (1, XRecordValue::String(linha)) = (entrada.code, &entrada.value) else {
            return Err("entrada que não é texto".to_owned());
        };
        lidos.aplicar(linha)?;
    }
    lidos.montar(id)
}

/// Forma do sólido `alvo` (com a assinatura `assinatura`) se o `FORMA_` dele é válido; `None` se falta, não se lê ou
/// não bate com o sólido.
fn lida_valida(host: &dyn HostApi, id: &str, alvo: Handle, assinatura: u64) -> Option<FormaDaPeca> {
    let entradas = host.read_xrecord(DICIONARIO, &nome_da_forma(id)).ok()?;
    let forma = registro_de_entradas(&entradas, id).ok()?;
    (forma.handle == alvo && forma.assinatura == assinatura).then_some(forma)
}

/// Grava (cria ou troca) o `FORMA_` da peça `id`.
fn gravar(host: &mut dyn HostApi, id: &str, entradas: Vec<XRecordEntry>) -> Result<(), String> {
    let nome = nome_da_forma(id);
    let existe = host.read_xrecord(DICIONARIO, &nome).is_ok();
    let resultado = if existe {
        host.update_xrecord(DICIONARIO, &nome, entradas)
    } else {
        host.create_xrecord(DICIONARIO, &nome, entradas)
    };
    resultado
        .map(|_| ())
        .map_err(|e| format!("não gravou a forma da peça `{id}`: {e}"))
}

/// Forma pronta para a prancha: a forma e a peça que ela monta (`PecaForma`).
#[derive(Debug)]
pub(crate) struct FormaPronta {
    pub forma: FormaDaPeca,
    pub peca: PecaForma,
}

/// Forma do sólido `alvo` do desenho. Registro válido (mesmo handle e mesma assinatura) que monta a peça sai como está,
/// sem abrir grupo. Senão lê o sólido e grava, num grupo de desfazer só («TRSul: ler a peça `<id>`»). Registro que não
/// monta a peça é relido. `alvo` sem carimbo de concreto livre é erro; `FORMA_` ilegível não é erro: relê e regrava.
/// Erros: dois sólidos com o mesmo id; peça com aresta aberta ou face afastada mais de 1 mm (nada é gravado).
pub(crate) fn garantir(host: &mut dyn HostApi, alvo: Handle) -> Result<FormaPronta, String> {
    let id = concreto_registro::handles_livres(host)
        .into_iter()
        .find(|(h, _)| *h == alvo)
        .map(|(_, id)| id)
        .ok_or_else(|| "rode TRS_CONCRETO neste sólido primeiro".to_owned())?;
    let mesmo_nome = concreto_registro::handles_livres(host)
        .iter()
        .filter(|(_, nome)| *nome == id)
        .count();
    if mesmo_nome > 1 {
        return Err(format!(
            "dois sólidos têm o nome `{id}`; rode TRS_CONCRETO na cópia e dê outro nome"
        ));
    }
    let assinatura = concreto_registro::assinatura_do_handle(host, alvo)
        .ok_or_else(|| "o objeto escolhido não é um sólido 3D".to_owned())?;
    if let Some(forma) = lida_valida(host, &id, alvo, assinatura)
        && let Ok(peca) = PecaForma::nova(&forma.malha)
        && let Ok(pronta) = conferir(forma, peca)
    {
        return Ok(pronta);
    }
    host.begin_undo_group(&format!("TRSul: ler a peça `{id}`"));
    let resultado = reler(host, &id, alvo, assinatura);
    host.end_undo_group();
    resultado
}

/// Confere a peça de uma forma (sem aresta aberta, sem face afastada da superfície mais de 1 mm) e põe o aviso das faces
/// curvas sem fórmula, se ainda não está nos avisos.
fn conferir(mut forma: FormaDaPeca, peca: PecaForma) -> Result<FormaPronta, String> {
    let abertas = peca.arestas_abertas();
    if abertas > 0 {
        return Err(format!(
            "a peça `{}` tem {abertas} arestas abertas; refaça o sólido e rode TRS_CONCRETO de novo",
            forma.id
        ));
    }
    if let Some((face, desvio)) = peca
        .desvio_das_faces_m()
        .iter()
        .enumerate()
        .find(|(_, d)| **d > tol::FACE_DA_MALHA_FOLGADA)
    {
        return Err(format!(
            "a face {face} da peça `{}` se afasta {} m da superfície dela (acima de 1 mm); refaça o sólido e rode TRS_CONCRETO de novo",
            forma.id,
            format!("{desvio:.6}").replace('.', ",")
        ));
    }
    let aproximadas = peca
        .faces_aproximadas()
        .iter()
        .enumerate()
        .filter(|(f, aprox)| **aprox && forma.malha.face_do_triangulo.contains(f))
        .count();
    let ja_avisada = forma
        .avisos
        .iter()
        .any(|a| a.contains("sem fórmula conhecida"));
    if aproximadas > 0 && !ja_avisada {
        forma.avisos.push(aviso_de_aproximadas(aproximadas));
    }
    Ok(FormaPronta { forma, peca })
}

/// Lê o sólido, monta e confere a peça, e só então regrava o `FORMA_` (dentro do grupo que `garantir` abriu). Peça que
/// não monta ou não confere sai em erro sem gravar nada.
fn reler(
    host: &mut dyn HostApi,
    id: &str,
    alvo: Handle,
    assinatura: u64,
) -> Result<FormaPronta, String> {
    let extraida = extrair_forma(host, alvo)?;
    let forma = FormaDaPeca {
        id: id.to_owned(),
        handle: alvo,
        assinatura,
        malha: extraida.malha,
        avisos: extraida.avisos,
    };
    let peca =
        PecaForma::nova(&forma.malha).map_err(|e| format!("a peça `{id}` não monta: {e}"))?;
    let pronta = conferir(forma, peca)?;
    let entradas = entradas_da_forma(&pronta.forma)?;
    gravar(host, id, entradas)?;
    Ok(pronta)
}

/// Apaga o `FORMA_` da peça `id`, se existe. Falha nisso não é erro (o `CONCRETO_` é o que importa).
pub(crate) fn apagar(host: &mut dyn HostApi, id: &str) {
    apagar_nome_da_forma(host, &nome_da_forma(id));
}

/// Apaga o `FORMA_` do mesmo hash de um `CONCRETO_` de nome `nome_concreto`, se existe. Falha não é erro.
pub(crate) fn apagar_do_concreto(host: &mut dyn HostApi, nome_concreto: &str) {
    if let Some(hash) = nome_concreto.strip_prefix("CONCRETO_") {
        apagar_nome_da_forma(host, &format!("FORMA_{hash}"));
    }
}

fn apagar_nome_da_forma(host: &mut dyn HostApi, nome: &str) {
    if host.read_xrecord(DICIONARIO, nome).is_ok() {
        let _ = host.delete_xrecord(DICIONARIO, nome);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::concreto_solido::fnv1a;

    /// Hash do id, para conferir que o nome da forma segue o do concreto.
    fn hash_do_id(id: &str) -> u64 {
        fnv1a(id.bytes())
    }

    fn forma_de_teste(id: &str) -> FormaDaPeca {
        FormaDaPeca {
            id: id.to_owned(),
            handle: Handle::new(0x2a),
            assinatura: 0xdead_beef_0102_0304,
            malha: MalhaForma {
                vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                triangulos: vec![[0, 1, 2]],
                face_do_triangulo: vec![0],
                superficies: vec![
                    SuperficieFace::Plano {
                        ponto: [0.0, 0.0, 0.0],
                        normal: [0.0, 0.0, 1.0],
                    },
                    SuperficieFace::Esfera {
                        centro: [1.0, 2.0, 3.0],
                        raio: 0.5,
                    },
                    SuperficieFace::Cone {
                        centro: [0.0, 0.0, 0.0],
                        eixo: [0.0, 0.0, 1.0],
                        raio: 1.0,
                        seno_semi: 0.0,
                        cos_semi: 1.0,
                    },
                    SuperficieFace::Toro {
                        centro: [0.0, 0.0, 0.0],
                        normal: [0.0, 0.0, 1.0],
                        raio_maior: 2.0,
                        raio_menor: 0.25,
                    },
                    SuperficieFace::SemLeitor,
                    SuperficieFace::Spline(SplineRacional {
                        grau_u: 1,
                        grau_v: 1,
                        nu: 2,
                        nv: 2,
                        u_nos: vec![0.0, 0.0, 1.0, 1.0],
                        v_nos: vec![0.0, 0.0, 1.0, 1.0],
                        pontos: vec![
                            [0.0, 0.0, 0.0, 1.0],
                            [0.5, 0.0, 0.0, 1.0],
                            [0.0, 0.5, 0.25, 0.5],
                            [0.5, 0.5, 0.5, 0.5],
                        ],
                    }),
                ],
            },
            avisos: vec!["uma parte".to_owned()],
        }
    }

    #[test]
    fn nome_da_forma_usa_o_hash_do_concreto() {
        assert_eq!(
            nome_da_forma("B1"),
            format!("FORMA_{:016x}", hash_do_id("B1"))
        );
        assert!(nome_da_forma("B1").starts_with("FORMA_"));
    }

    #[test]
    fn ida_e_volta_com_cada_superficie() {
        let f = forma_de_teste("B1");
        let entradas = entradas_da_forma(&f).expect("cabe");
        let lido = registro_de_entradas(&entradas, "B1").expect("lê");
        assert_eq!(lido, f);
    }

    #[test]
    fn linha_a_mais_ou_a_menos_e_erro_com_o_trecho() {
        let f = forma_de_teste("B1");
        let entradas = entradas_da_forma(&f).expect("cabe");
        let mut a_mais = entradas.clone();
        a_mais.push(XRecordEntry::string(1, "Q|1".to_owned()));
        assert!(registro_de_entradas(&a_mais, "B1").is_err());
        let mut a_menos = entradas.clone();
        a_menos.remove(3);
        assert!(registro_de_entradas(&a_menos, "B1").is_err());
    }

    #[test]
    fn w_faltando_na_spline_e_erro() {
        let f = forma_de_teste("B1");
        let mut entradas = entradas_da_forma(&f).expect("cabe");
        let ultimo_w = entradas
            .iter()
            .rposition(|e| matches!(&e.value, XRecordValue::String(l) if l.starts_with("W|")))
            .expect("a spline tem linha W");
        entradas.remove(ultimo_w);
        let erro = registro_de_entradas(&entradas, "B1").expect_err("sem o último W");
        assert!(erro.contains("nu·nv"), "{erro}");
    }

    #[test]
    fn indice_de_vertice_e_de_face_fora_sao_erro() {
        let mut f = forma_de_teste("B1");
        f.malha.triangulos = vec![[0, 1, 9]];
        let entradas = entradas_da_forma(&f).expect("cabe");
        assert!(registro_de_entradas(&entradas, "B1").is_err());
        let mut g = forma_de_teste("B1");
        g.malha.face_do_triangulo = vec![7];
        let entradas = entradas_da_forma(&g).expect("cabe");
        assert!(registro_de_entradas(&entradas, "B1").is_err());
    }

    #[test]
    fn id_de_outro_concreto_e_erro() {
        let f = forma_de_teste("B1");
        let entradas = entradas_da_forma(&f).expect("cabe");
        assert!(registro_de_entradas(&entradas, "B2").is_err());
    }

    /// Linhas de texto (sem a versão) das entradas.
    fn linhas_de(entradas: &[XRecordEntry]) -> Vec<String> {
        entradas
            .iter()
            .filter_map(|e| match &e.value {
                XRecordValue::String(s) => Some(s.clone()),
                _ => None,
            })
            .collect()
    }

    /// Troca a primeira linha de texto que começa com `prefixo` por `nova`.
    fn troca(entradas: &mut [XRecordEntry], prefixo: &str, nova: &str) {
        let i = entradas
            .iter()
            .position(|e| matches!(&e.value, XRecordValue::String(s) if s.starts_with(prefixo)))
            .expect("linha a trocar");
        entradas[i] = XRecordEntry::string(1, nova.to_owned());
    }

    fn erro_de(entradas: &[XRecordEntry]) -> String {
        registro_de_entradas(entradas, "B1").expect_err("tinha de dar erro")
    }

    #[test]
    fn linha_desconhecida_cita_so_os_60_primeiros_caracteres() {
        let mut e = entradas_da_forma(&forma_de_teste("B1")).expect("cabe");
        e.push(XRecordEntry::string(1, format!("Q{}", "a".repeat(99))));
        assert_eq!(
            erro_de(&e),
            format!("linha desconhecida na linha «Q{}»", "a".repeat(59))
        );
    }

    #[test]
    fn n_ou_s_repetido_e_erro_de_linha_repetida() {
        let base = entradas_da_forma(&forma_de_teste("B1")).expect("cabe");
        let mut com_n = base.clone();
        com_n.push(XRecordEntry::string(1, "N|B1".to_owned()));
        assert_eq!(erro_de(&com_n), "linha repetida «N|B1»");
        let mut com_s = base.clone();
        com_s.push(XRecordEntry::string(1, "S|2a|0000000000000001".to_owned()));
        let erro = erro_de(&com_s);
        assert!(erro.starts_with("linha repetida «S|"), "{erro}");
    }

    #[test]
    fn x_com_texto_depois_e_linha_desconhecida() {
        let mut e = entradas_da_forma(&forma_de_teste("B1")).expect("cabe");
        troca(&mut e, "X", "X|lixo");
        let erro = erro_de(&e);
        assert!(erro.starts_with("linha desconhecida"), "{erro}");
    }

    #[test]
    fn versao_diferente_da_1_e_erro_com_a_versao() {
        let mut e = entradas_da_forma(&forma_de_teste("B1")).expect("cabe");
        e[0] = XRecordEntry::int16(70, 2);
        assert_eq!(erro_de(&e), "esquema 2 diferente do 1");
    }

    #[test]
    fn xrecord_vazio_e_erro() {
        assert_eq!(
            registro_de_entradas(&[], "B1"),
            Err("XRecord vazio".to_owned())
        );
    }

    #[test]
    fn faces_seguidas_viram_um_trecho_com_a_contagem() {
        let mut f = forma_de_teste("B1");
        f.malha.triangulos = vec![[0, 1, 2], [0, 1, 2], [0, 1, 2]];
        f.malha.face_do_triangulo = vec![0, 0, 1];
        let entradas = entradas_da_forma(&f).expect("cabe");
        assert!(
            linhas_de(&entradas).contains(&"F|0:2;1:1".to_owned()),
            "{:?}",
            linhas_de(&entradas)
        );
        let lido = registro_de_entradas(&entradas, "B1").expect("lê");
        assert_eq!(lido.malha.face_do_triangulo, vec![0, 0, 1]);
    }

    #[test]
    fn contagem_de_face_grande_demais_e_erro_sem_reservar_memoria() {
        // Um número lido da linha não pode reservar memória: a contagem passa dos triângulos já lidos e é recusada.
        let base = entradas_da_forma(&forma_de_teste("B1")).expect("cabe");
        for quantos in ["99999999999", "18446744073709551615"] {
            let mut e = base.clone();
            troca(&mut e, "F|", &format!("F|0:{quantos}"));
            assert_eq!(
                erro_de(&e),
                "faces e triângulos com quantidades diferentes",
                "contagem {quantos}"
            );
        }
    }

    #[test]
    fn trecho_de_face_com_contagem_zero_ou_fora_ou_soma_diferente_e_erro() {
        let base = entradas_da_forma(&forma_de_teste("B1")).expect("cabe");
        let mut zero = base.clone();
        troca(&mut zero, "F|", "F|0:0");
        assert_eq!(
            erro_de(&zero),
            "faces e triângulos com quantidades diferentes"
        );
        let mut fora = base.clone();
        troca(&mut fora, "F|", "F|9:1");
        assert_eq!(erro_de(&fora), "índice de face fora das superfícies");
        let mut soma = base.clone();
        troca(&mut soma, "F|", "F|0:2");
        assert_eq!(
            erro_de(&soma),
            "faces e triângulos com quantidades diferentes"
        );
    }

    #[test]
    fn spline_com_w_partido_em_duas_linhas_le_igual() {
        let f = forma_de_teste("B1");
        let mut e = entradas_da_forma(&f).expect("cabe");
        let i = e
            .iter()
            .position(|x| matches!(&x.value, XRecordValue::String(s) if s.starts_with("W|")))
            .expect("linha W");
        let texto = match &e[i].value {
            XRecordValue::String(s) => s.clone(),
            _ => panic!("W é texto"),
        };
        let pontos: Vec<&str> = texto[2..].split(';').collect();
        assert_eq!(pontos.len(), 4, "a spline da forma de teste tem 4 pontos");
        e[i] = XRecordEntry::string(1, format!("W|{}", pontos[..2].join(";")));
        e.insert(
            i + 1,
            XRecordEntry::string(1, format!("W|{}", pontos[2..].join(";"))),
        );
        assert_eq!(registro_de_entradas(&e, "B1").expect("lê"), f);
    }

    #[test]
    fn spline_sem_o_ultimo_w_no_fim_do_registro_nao_cita_linha_vazia() {
        let mut f = forma_de_teste("B1");
        f.avisos.clear();
        let mut e = entradas_da_forma(&f).expect("cabe");
        let ultimo_w = e
            .iter()
            .rposition(|x| matches!(&x.value, XRecordValue::String(s) if s.starts_with("W|")))
            .expect("linha W");
        e.remove(ultimo_w);
        let erro = erro_de(&e);
        assert!(!erro.contains("«»"), "{erro}");
        assert!(erro.contains("nu·nv"), "{erro}");
    }

    #[test]
    fn spline_com_ponto_a_mais_e_erro_de_pontos_a_mais() {
        let mut e = entradas_da_forma(&forma_de_teste("B1")).expect("cabe");
        let i = e
            .iter()
            .position(|x| matches!(&x.value, XRecordValue::String(s) if s.starts_with("W|")))
            .expect("linha W");
        let texto = match &e[i].value {
            XRecordValue::String(s) => s.clone(),
            _ => panic!("W é texto"),
        };
        e[i] = XRecordEntry::string(1, format!("{texto};1,1,1,1"));
        // A linha tem 58 caracteres: cabe inteira na mensagem.
        let linha = format!("{texto};1,1,1,1");
        assert_eq!(
            erro_de(&e),
            format!("pontos de spline a mais na linha «{linha}»")
        );
    }

    /// Leitor mínimo de um dourado (`aco_lista/tests/dados/forma_vista/<nome>.txt`): V, T (com a face) e S.
    fn malha_do_dourado(nome: &str) -> MalhaForma {
        let caminho = format!(
            "{}/../aco_lista/tests/dados/forma_vista/{nome}.txt",
            env!("CARGO_MANIFEST_DIR")
        );
        let texto = std::fs::read_to_string(&caminho).expect("dourado legível");
        let mut m = MalhaForma {
            vertices: Vec::new(),
            triangulos: Vec::new(),
            face_do_triangulo: Vec::new(),
            superficies: Vec::new(),
        };
        for linha in texto.lines() {
            let t: Vec<&str> = linha.split_whitespace().collect();
            let Some((chave, r)) = t.split_first() else {
                continue;
            };
            match *chave {
                "V" => m.vertices.push(tres_do_dourado(r)),
                "T" => {
                    m.triangulos.push([
                        r[0].parse().expect("índice"),
                        r[1].parse().expect("índice"),
                        r[2].parse().expect("índice"),
                    ]);
                    m.face_do_triangulo.push(r[3].parse().expect("face"));
                }
                "S" => m.superficies.push(superficie_do_dourado(r)),
                _ => {}
            }
        }
        m
    }

    fn numero_do_dourado(s: &str) -> f64 {
        s.parse().expect("número do dourado")
    }

    fn tres_do_dourado(r: &[&str]) -> [f64; 3] {
        [
            numero_do_dourado(r[0]),
            numero_do_dourado(r[1]),
            numero_do_dourado(r[2]),
        ]
    }

    fn superficie_do_dourado(r: &[&str]) -> SuperficieFace {
        let n = |i: usize| numero_do_dourado(r[i]);
        match r[0] {
            "plano" => SuperficieFace::Plano {
                ponto: tres_do_dourado(&r[1..4]),
                normal: tres_do_dourado(&r[4..7]),
            },
            "cone" => SuperficieFace::Cone {
                centro: tres_do_dourado(&r[1..4]),
                eixo: tres_do_dourado(&r[4..7]),
                raio: n(7),
                seno_semi: n(8),
                cos_semi: n(9),
            },
            "esfera" => SuperficieFace::Esfera {
                centro: tres_do_dourado(&r[1..4]),
                raio: n(4),
            },
            "toro" => SuperficieFace::Toro {
                centro: tres_do_dourado(&r[1..4]),
                normal: tres_do_dourado(&r[4..7]),
                raio_maior: n(7),
                raio_menor: n(8),
            },
            "spline" => {
                let inteiro = |i: usize| r[i].parse::<usize>().expect("inteiro");
                let (grau_u, grau_v, nu, nv) = (inteiro(1), inteiro(2), inteiro(3), inteiro(4));
                let (nu_nos, nv_nos) = (nu + grau_u + 1, nv + grau_v + 1);
                let u_nos: Vec<f64> = (0..nu_nos).map(|k| n(5 + k)).collect();
                let v_nos: Vec<f64> = (0..nv_nos).map(|k| n(5 + nu_nos + k)).collect();
                let inicio = 5 + nu_nos + nv_nos;
                let pontos = r[inicio..]
                    .chunks(4)
                    .map(|p| {
                        [
                            numero_do_dourado(p[0]),
                            numero_do_dourado(p[1]),
                            numero_do_dourado(p[2]),
                            numero_do_dourado(p[3]),
                        ]
                    })
                    .collect();
                SuperficieFace::Spline(SplineRacional {
                    grau_u,
                    grau_v,
                    nu,
                    nv,
                    u_nos,
                    v_nos,
                    pontos,
                })
            }
            "sem_leitor" => SuperficieFace::SemLeitor,
            outro => panic!("superfície desconhecida «{outro}» no dourado"),
        }
    }

    /// Todos os números da forma, em bits (e os inteiros), para a igualdade bit a bit.
    fn bits_da_forma(f: &FormaDaPeca) -> Vec<u64> {
        let b = |xs: &[f64]| -> Vec<u64> { xs.iter().map(|x| x.to_bits()).collect() };
        let m = &f.malha;
        let mut v = vec![u64::from(f.handle), f.assinatura];
        for p in &m.vertices {
            v.extend(b(p));
        }
        for t in &m.triangulos {
            v.extend(t.iter().map(|&i| i as u64));
        }
        v.extend(m.face_do_triangulo.iter().map(|&x| x as u64));
        for s in &m.superficies {
            match s {
                SuperficieFace::Plano { ponto, normal } => {
                    v.push(1);
                    v.extend(b(ponto));
                    v.extend(b(normal));
                }
                SuperficieFace::Cone {
                    centro,
                    eixo,
                    raio,
                    seno_semi,
                    cos_semi,
                } => {
                    v.push(2);
                    v.extend(b(centro));
                    v.extend(b(eixo));
                    v.extend(b(&[*raio, *seno_semi, *cos_semi]));
                }
                SuperficieFace::Esfera { centro, raio } => {
                    v.push(3);
                    v.extend(b(centro));
                    v.extend(b(&[*raio]));
                }
                SuperficieFace::Toro {
                    centro,
                    normal,
                    raio_maior,
                    raio_menor,
                } => {
                    v.push(4);
                    v.extend(b(centro));
                    v.extend(b(normal));
                    v.extend(b(&[*raio_maior, *raio_menor]));
                }
                SuperficieFace::SemLeitor => v.push(5),
                SuperficieFace::Spline(sp) => {
                    v.push(6);
                    v.extend([sp.grau_u, sp.grau_v, sp.nu, sp.nv].map(|x| x as u64));
                    v.extend(b(&sp.u_nos));
                    v.extend(b(&sp.v_nos));
                    for p in &sp.pontos {
                        v.extend(b(p));
                    }
                }
            }
        }
        v
    }

    #[test]
    fn ida_e_volta_com_a_malha_da_tomada_e_da_ancora_bit_a_bit() {
        for nome in ["tomada", "ancora"] {
            let f = FormaDaPeca {
                id: nome.to_owned(),
                handle: Handle::new(0x2a),
                assinatura: 0x0123_4567_89ab_cdef,
                malha: malha_do_dourado(nome),
                avisos: vec!["um aviso".to_owned()],
            };
            let entradas = entradas_da_forma(&f).expect("cabe");
            for linha in linhas_de(&entradas) {
                let unidades = linha.encode_utf16().count();
                assert!(
                    unidades <= 65_535,
                    "{nome}: linha com {unidades} unidades UTF-16"
                );
            }
            let lido = registro_de_entradas(&entradas, nome).expect("lê");
            assert_eq!(bits_da_forma(&lido), bits_da_forma(&f), "{nome}: bit a bit");
            assert_eq!(lido.id, f.id);
            assert_eq!(lido.handle, f.handle);
            assert_eq!(lido.assinatura, f.assinatura);
            assert_eq!(lido.avisos, f.avisos);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes_garantir {
    use super::*;
    use crate::bim::APP_XDATA_BIM;
    use crate::concreto_solido::testes_forma::{caixa_em_ordem, cubo_suavizado_forma, host_com};
    use crate::teste_host::FakeHost;
    use civil_bim::TipoElementoBim;
    use ocs_plugin_api::host::{EntityType, ExtendedDataRecord, XDataValue};

    /// `garantir` como par (forma, releu), para os testes de leitura. «Releu» é o que abriu o grupo de leitura.
    fn gar(host: &mut FakeHost, h: Handle) -> Result<(FormaDaPeca, bool), String> {
        host.eventos.clear();
        let pronta = garantir(host, h)?;
        let releu = host
            .eventos
            .iter()
            .any(|e| e.starts_with("begin:TRSul: ler a peça"));
        Ok((pronta.forma, releu))
    }

    /// Carimba o sólido com o concreto `id` (o que `TRS_CONCRETO` faz).
    fn carimbar(host: &mut FakeHost, h: Handle, id: &str) {
        let mut reg = ExtendedDataRecord::new(APP_XDATA_BIM);
        reg.add_value(XDataValue::String(id.to_owned()));
        reg.add_value(XDataValue::String(
            TipoElementoBim::SolidoLivre.rotulo().to_owned(),
        ));
        assert!(host.write_record(h, reg));
    }

    /// Host com a caixa carimbada como `B1`.
    fn host_carimbado() -> (FakeHost, Handle) {
        let (mut host, h) = host_com(&caixa_em_ordem());
        carimbar(&mut host, h, "B1");
        (host, h)
    }

    #[test]
    fn sem_carimbo_pede_trs_concreto() {
        let (mut host, h) = host_com(&caixa_em_ordem());
        let erro = gar(&mut host, h).expect_err("sem carimbo");
        assert!(
            erro.contains("rode TRS_CONCRETO neste sólido primeiro"),
            "{erro}"
        );
    }

    #[test]
    fn primeira_vez_relê_e_grava_e_a_segunda_nao_relê() {
        let (mut host, h) = host_carimbado();
        let (forma, releu) = gar(&mut host, h).expect("primeira leitura");
        assert!(releu);
        assert_eq!(forma.id, "B1");
        // `gar` zera os eventos a cada chamada: conta o grupo da leitura da peça antes da segunda.
        let abriu = host
            .eventos
            .iter()
            .filter(|e| e.starts_with("begin:TRSul: ler a peça"))
            .count();
        assert_eq!(abriu, 1, "um grupo só, na primeira leitura");
        assert!(host.read_xrecord(DICIONARIO, &nome_da_forma("B1")).is_ok());
        let (de_novo, releu_de_novo) = gar(&mut host, h).expect("segunda leitura");
        assert!(!releu_de_novo, "registro válido não relê");
        assert_eq!(de_novo, forma);
    }

    #[test]
    fn assinatura_diferente_do_registro_faz_reler() {
        let (mut host, h) = host_carimbado();
        let (forma, _) = gar(&mut host, h).expect("primeira leitura");
        let velha = FormaDaPeca {
            assinatura: forma.assinatura ^ 1,
            ..forma
        };
        gravar(&mut host, "B1", entradas_da_forma(&velha).expect("cabe")).expect("grava");
        let (_, releu) = gar(&mut host, h).expect("relê");
        assert!(releu);
    }

    #[test]
    fn forma_ilegivel_nao_e_erro_relê_e_regrava() {
        let (mut host, h) = host_carimbado();
        gar(&mut host, h).expect("primeira leitura");
        let lixo = vec![
            XRecordEntry::int16(70, VERSAO_ESQUEMA),
            XRecordEntry::string(1, "Q|???".to_owned()),
        ];
        host.update_xrecord(DICIONARIO, &nome_da_forma("B1"), lixo)
            .expect("troca por lixo");
        let (_, releu) = gar(&mut host, h).expect("relê");
        assert!(releu);
        let (_, de_novo) = gar(&mut host, h).expect("de novo");
        assert!(!de_novo, "depois de regravar, não relê");
    }

    #[test]
    fn handle_diferente_do_registro_faz_reler() {
        let (mut host, h) = host_carimbado();
        let (forma, _) = gar(&mut host, h).expect("primeira leitura");
        let velha = FormaDaPeca {
            handle: Handle::new(u64::from(forma.handle) ^ 1),
            ..forma
        };
        gravar(&mut host, "B1", entradas_da_forma(&velha).expect("cabe")).expect("grava");
        let (_, releu) = gar(&mut host, h).expect("relê");
        assert!(releu, "outro handle: relê o sólido");
    }

    #[test]
    fn registro_com_plano_sem_normal_e_relido() {
        // Registro que se lê mas não monta a peça (`PecaForma::nova` recusa): relê do sólido e regrava.
        let (mut host, h) = host_carimbado();
        let (forma, _) = gar(&mut host, h).expect("primeira leitura");
        let mut ruim = forma.clone();
        ruim.malha.superficies[0] = SuperficieFace::Plano {
            ponto: [0.0; 3],
            normal: [0.0; 3],
        };
        gravar(&mut host, "B1", entradas_da_forma(&ruim).expect("cabe")).expect("grava");
        let (_, releu) = gar(&mut host, h).expect("relê");
        assert!(releu, "peça que não monta relê");
        let (_, de_novo) = gar(&mut host, h).expect("de novo");
        assert!(!de_novo, "depois de regravar, não relê");
    }

    #[test]
    fn malha_que_nao_fecha_nao_grava_a_forma() {
        // O sólido dá uma malha com um triângulo a menos: a leitura recusa e nada é gravado.
        let (mut host, h) = host_com(&caixa_em_ordem());
        carimbar(&mut host, h, "B1");
        let mut aberta = cubo_suavizado_forma();
        aberta.faces.pop();
        host.malha_suavizada = Some(aberta);
        let erro = gar(&mut host, h).expect_err("malha aberta");
        assert!(erro.contains("arestas abertas"), "{erro}");
        assert!(
            host.read_xrecord(DICIONARIO, &nome_da_forma("B1")).is_err(),
            "nada gravado"
        );
    }

    #[test]
    fn registro_com_face_afastada_mais_de_um_milimetro_e_relido() {
        let (mut host, h) = host_carimbado();
        let (forma, _) = gar(&mut host, h).expect("primeira leitura");
        let mut torta = forma.clone();
        // Fundo da caixa (triângulos em z = 0) com o plano em z = 2 mm.
        torta.malha.superficies[0] = SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.002],
            normal: [0.0, 0.0, -1.0],
        };
        gravar(&mut host, "B1", entradas_da_forma(&torta).expect("cabe")).expect("grava");
        let (lida, releu) = gar(&mut host, h).expect("relê do sólido");
        assert!(releu, "o sólido está bom: o registro ruim é relido");
        assert_eq!(lida, forma);
        assert!(!gar(&mut host, h).expect("de novo").1, "ficou regravado");
    }

    #[test]
    fn registro_com_aresta_aberta_e_relido() {
        let (mut host, h) = host_carimbado();
        let (forma, _) = gar(&mut host, h).expect("primeira leitura");
        let mut aberta = forma.clone();
        aberta.malha.triangulos.pop();
        aberta.malha.face_do_triangulo.pop();
        gravar(&mut host, "B1", entradas_da_forma(&aberta).expect("cabe")).expect("grava");
        let (lida, releu) = gar(&mut host, h).expect("relê do sólido");
        assert!(releu, "o sólido está bom: o registro ruim é relido");
        assert_eq!(lida, forma);
    }

    #[test]
    fn face_curva_sem_formula_tem_um_aviso_so() {
        let avisos = |f: &FormaDaPeca| {
            f.avisos
                .iter()
                .filter(|a| a.contains("sem fórmula conhecida"))
                .count()
        };
        // Registro sem o aviso: entra uma vez.
        let (mut host, h) = host_carimbado();
        let (forma, _) = gar(&mut host, h).expect("primeira leitura");
        let mut sem_aviso = forma.clone();
        sem_aviso.malha.superficies[0] = SuperficieFace::SemLeitor;
        sem_aviso.avisos.clear();
        gravar(
            &mut host,
            "B1",
            entradas_da_forma(&sem_aviso).expect("cabe"),
        )
        .expect("grava");
        let (lida, _) = gar(&mut host, h).expect("lê");
        assert_eq!(avisos(&lida), 1, "o aviso entra uma vez");
        // Registro com o aviso: não se repete.
        let (mut host2, h2) = host_carimbado();
        let (primeira, _) = gar(&mut host2, h2).expect("primeira leitura");
        let mut com_aviso = primeira.clone();
        com_aviso.malha.superficies[0] = SuperficieFace::SemLeitor;
        com_aviso.avisos = vec![
            "1 face(s) curva(s) sem fórmula conhecida: confira as linhas delas na prancha"
                .to_owned(),
        ];
        gravar(
            &mut host2,
            "B1",
            entradas_da_forma(&com_aviso).expect("cabe"),
        )
        .expect("grava");
        let (de_novo, _) = gar(&mut host2, h2).expect("lê");
        assert_eq!(avisos(&de_novo), 1, "não repete o que já há");
    }

    #[test]
    fn conferir_aceita_o_desvio_igual_ao_limite_e_so_avisa_face_com_triangulo() {
        let (mut host, h) = host_carimbado();
        let (forma, _) = gar(&mut host, h).expect("primeira leitura");
        assert!(
            forma.avisos.is_empty(),
            "caixa sem aviso: {:?}",
            forma.avisos
        );
        // Fundo a exatamente 1 mm: passa. `SemLeitor` a mais, sem triângulo: não avisa.
        let mut limite = forma.clone();
        limite.malha.superficies[0] = SuperficieFace::Plano {
            ponto: [0.0, 0.0, tol::FACE_DA_MALHA_FOLGADA],
            normal: [0.0, 0.0, -1.0],
        };
        limite.malha.superficies.push(SuperficieFace::SemLeitor);
        let peca = PecaForma::nova(&limite.malha).expect("peça");
        let pronta = conferir(limite, peca).expect("no limite passa");
        assert!(pronta.forma.avisos.is_empty(), "{:?}", pronta.forma.avisos);
    }

    #[test]
    fn dois_solidos_com_o_mesmo_id_sao_erro() {
        let (mut host, h) = host_carimbado();
        let copia = match host.document().get_entity(h) {
            Some(EntityType::Solid3D(s)) => s.clone(),
            _ => panic!("o sólido da caixa"),
        };
        let outro = host.add_entity(EntityType::Solid3D(copia));
        carimbar(&mut host, outro, "B1");
        let erro = gar(&mut host, h).expect_err("id repetido");
        assert!(
            erro.contains(
                "dois sólidos têm o nome `B1`; rode TRS_CONCRETO na cópia e dê outro nome"
            ),
            "{erro}"
        );
    }

    #[test]
    fn ida_e_volta_com_a_malha_da_caixa() {
        let (mut host, h) = host_carimbado();
        let (forma, _) = gar(&mut host, h).expect("leitura");
        let entradas = entradas_da_forma(&forma).expect("cabe");
        assert_eq!(registro_de_entradas(&entradas, "B1").expect("lê"), forma);
    }
}
