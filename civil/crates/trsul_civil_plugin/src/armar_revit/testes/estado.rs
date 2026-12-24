//! Oráculo de estado: sequências sorteadas de armar, rearmar, trocar a receita, apagar, renumerar o IFC e mudar peças,
//! contra um modelo simples (qual peça FÍSICA é dona de cada linha de armação). A peça física do teste tem número
//! próprio, que o produto não vê.
use super::*;
use std::collections::BTreeMap;

/// Peça física do modelo: `uid` é a identidade verdadeira; `id` é o número STEP de agora.
#[derive(Clone)]
struct Fisica {
    uid: usize,
    id: u32,
    nome: String,
    o: V3,
    m: V3,
    /// Janela: posição e largura ao longo do eixo x da parede.
    janela: Option<(f64, f64)>,
}

impl Fisica {
    fn concreto(&self) -> PecaConcreto {
        let aberturas = self
            .janela
            .map(|(x, l)| {
                caixa(
                    [self.o[0] + x, self.o[1] - 0.1, self.o[2] + 1.0],
                    [l, self.m[1] + 0.2, 1.0],
                    0.0,
                )
            })
            .into_iter()
            .collect();
        peca(
            &format!("#{}", self.id),
            &self.nome,
            vec![caixa(self.o, self.m, 0.0)],
            aberturas,
        )
    }
}

/// O que cada passo viola: contado por motivo.
type Falhas = BTreeMap<String, usize>;

/// O caso aceito: a janela avisou que o aço dobra.
const AVISADO: &str = "X ficou com duas armações, e a janela avisou";

struct Mundo {
    h: FakeHost,
    pecas: Vec<Fisica>,
    /// Dona de cada linha de armação: id da linha → uid.
    dona: BTreeMap<u32, usize>,
    falhas: Falhas,
    tracado: Vec<String>,
    prox_uid: usize,
    prox_id: u32,
    nomes_iguais: bool,
    /// A linha da peça BIM armada no começo: nunca muda.
    bim: Vec<String>,
}

impl Mundo {
    fn falha(&mut self, motivo: &str) {
        if !self.falhas.contains_key(motivo) {
            eprintln!("--- {motivo}\n{}", self.tracado.join("\n"));
        }
        *self.falhas.entry(motivo.to_owned()).or_default() += 1;
    }

    fn reimportar(&mut self) {
        let pecas: Vec<PecaConcreto> = self.pecas.iter().map(Fisica::concreto).collect();
        gravar_concreto_dwg(&mut self.h, &pecas).expect("concreto");
        concreto_3d::despachar(&mut self.h);
    }

    fn linhas(&self) -> BTreeMap<u32, DadosPeca> {
        linhas_ifc(&self.h).into_iter().map(|l| (l.id, l)).collect()
    }

    fn mensagens_desde(&self, n: (usize, usize)) -> Vec<String> {
        self.h.infos[n.0..]
            .iter()
            .chain(self.h.erros[n.1..].iter())
            .cloned()
            .collect()
    }

    /// Barras no desenho = barras do registro, e toda linha tem conjunto (nada órfão nem dobrado no desenho).
    fn confere_desenho(&mut self) {
        let registro = conjunto_dwg::ler_registro(&self.h).expect("registro");
        let mut por: BTreeMap<u32, u32> = BTreeMap::new();
        for e in self.h.doc.entities() {
            if let Some(c) = conjunto_dwg::id_do_carimbo(e) {
                *por.entry(c).or_default() += 1;
            }
        }
        let esperado: BTreeMap<u32, u32> = registro
            .conjuntos
            .iter()
            .map(|c| (c.id, c.distribuicao.n))
            .collect();
        if por != esperado {
            self.falha("barras do desenho não batem com o registro");
        }
        if linhas_brutas(&self.h, "|B:") != self.bim {
            self.falha("a linha da peça BIM mudou");
        }
        let linhas = armar_dwg::ler(&self.h).expect("armações").legiveis;
        let sem_linha = registro
            .conjuntos
            .iter()
            .any(|c| linhas.iter().filter(|l| l.contem(c.id)).count() != 1);
        if sem_linha {
            self.falha("conjunto fora de exatamente uma linha");
        }
    }

    fn arma(&mut self, x: usize, receita: Option<usize>, por_barra: bool) {
        let p = self.pecas[x].clone();
        let antes = self.linhas();
        let n = (self.h.infos.len(), self.h.erros.len());
        let alvo = if por_barra {
            let Some(linha) = antes.values().find(|l| self.dona[&l.id] == p.uid) else {
                return;
            };
            self.h
                .doc
                .entities()
                .find(|e| conjunto_dwg::id_do_carimbo(e).is_some_and(|c| linha.contem(c)))
                .map(|e| e.common().handle)
                .expect("barra")
        } else {
            aresta(&self.h, &format!("#{}", p.id), Parte::Solido(0))
        };
        self.tracado.push(format!(
            "arma uid {} (#{}) receita {receita:?} por_barra {por_barra}",
            p.uid, p.id
        ));
        let Some(mut janela) = clicar(&mut self.h, alvo) else {
            if !por_barra {
                self.falha("aresta certa e nenhuma janela");
            }
            return;
        };
        let titulo = self.h.titulos.last().cloned().unwrap_or_default();
        let nome = armar_ifc::nome_curto(&p.nome);
        if !self.nomes_iguais && !titulo.contains(&nome) {
            self.falha("barra da peça X abriu a janela da peça Y");
            return;
        }
        let pares: Vec<(&str, DialogValue)> = match receita {
            Some(r) if p.janela.is_none() => vec![("receita", opcao(r))],
            _ => Vec::new(),
        };
        confirmar(&mut self.h, &mut janela, &pares);
        if let Some(mut outra) = self.h.janela_aberta.take() {
            if self.linhas() != antes {
                self.falha("trocar a receita gravou");
            }
            confirmar(&mut self.h, &mut outra, &[]);
        }
        let mensagens = self.mensagens_desde(n);
        let depois = self.linhas();
        // o que saiu ou mudou tem de ser só da peça clicada
        let mudaram: Vec<u32> = antes
            .iter()
            .filter(|(id, l)| depois.get(id) != Some(*l))
            .map(|(id, _)| *id)
            .collect();
        for id in &mudaram {
            if self.dona[id] != p.uid {
                let viva = self.pecas.iter().any(|q| q.uid == self.dona[id]);
                self.falha(if viva {
                    "armar X tirou o aço de Y (Y ainda no IFC)"
                } else {
                    "armar X tirou o aço de peça que saiu do IFC"
                });
            }
        }
        let novas: Vec<u32> = depois
            .iter()
            .filter(|(id, l)| antes.get(id) != Some(*l))
            .map(|(id, _)| *id)
            .collect();
        if novas.is_empty() {
            return; // recusa (peça curta etc.)
        }
        assert_eq!(novas.len(), 1);
        self.dona.insert(novas[0], p.uid);
        self.dona.retain(|id, _| depois.contains_key(id));
        let minhas = self.dona.values().filter(|u| **u == p.uid).count();
        if minhas > 1 {
            let avisou = mensagens
                .iter()
                .any(|m| m.contains("aço") && m.contains("dobra"));
            self.falha(if avisou {
                AVISADO
            } else {
                "X ficou com duas armações, SEM aviso"
            });
        }
        let linha = &depois[&novas[0]];
        if linha.origem.texto() != format!("#{}.0", p.id) {
            self.falha("origem gravada não é a de agora");
        }
        self.confere_desenho();
    }

    fn apaga(&mut self, x: usize, por_barra: bool) {
        let p = self.pecas[x].clone();
        let antes = self.linhas();
        let tinha = self.dona.values().filter(|u| **u == p.uid).count();
        self.tracado.push(format!(
            "apaga uid {} (#{}) por_barra {por_barra}",
            p.uid, p.id
        ));
        let sel: Vec<Handle> = if por_barra {
            let Some(linha) = antes.values().find(|l| self.dona[&l.id] == p.uid) else {
                return;
            };
            self.h
                .doc
                .entities()
                .filter(|e| conjunto_dwg::id_do_carimbo(e).is_some_and(|c| linha.contem(c)))
                .map(|e| e.common().handle)
                .take(1)
                .collect()
        } else {
            arestas_da_parte(&self.h, &format!("#{}", p.id), Parte::Solido(0))
        };
        self.h.selecao = sel;
        crate::armar::despachar_apagar(&mut self.h);
        self.h.selecao.clear();
        let depois = self.linhas();
        for id in antes.keys().filter(|id| !depois.contains_key(id)) {
            if self.dona[id] != p.uid {
                self.falha("apagar X tirou o aço de Y");
            }
        }
        self.dona.retain(|id, _| depois.contains_key(id));
        let sobrou = self.dona.values().filter(|u| **u == p.uid).count();
        if tinha == 1 && sobrou == 1 {
            self.falha("apagar X por aresta não achou o aço de X");
        }
        self.confere_desenho();
    }
}

fn mundo(s: &mut Sorteio, nomes_iguais: bool) -> Mundo {
    // Fila de paredes encostadas (topo com topo), pilares soltos iguais e um pilar dentro de uma parede
    let mut pecas = Vec::new();
    let nome = |i: usize| {
        if nomes_iguais {
            "Parede".to_owned()
        } else {
            format!("Peça:tipo:{}", 5000 + i)
        }
    };
    for i in 0..4 {
        let comp = if i % 2 == 0 { 4.0 } else { 3.0 };
        let x: f64 = (0..i).map(|j| if j % 2 == 0 { 4.0 } else { 3.0 }).sum();
        pecas.push(Fisica {
            uid: i,
            id: 101 + i as u32,
            nome: nome(i),
            o: [x, 0.0, 0.0],
            m: [comp, 0.2, 3.0],
            janela: (s.prox() < 0.3).then_some((1.0, 1.0)),
        });
    }
    for i in 4..7 {
        pecas.push(Fisica {
            uid: i,
            id: 101 + i as u32,
            nome: nome(i),
            o: [(i as f64) * 3.0, 5.0, 0.0],
            m: [0.4, 0.4, 3.0],
            janela: None,
        });
    }
    let mut h = FakeHost::default();
    let bim = criar_elemento(&mut h, pilar_bim("PB", -20.0)).expect("pilar BIM");
    let _ = bim;
    let mut w = Mundo {
        h,
        pecas,
        dona: BTreeMap::new(),
        falhas: Falhas::new(),
        tracado: Vec::new(),
        prox_uid: 7,
        prox_id: 200,
        nomes_iguais,
        bim: Vec::new(),
    };
    w.reimportar();
    let solido =
        w.h.doc
            .entities()
            .map(|e| e.common().handle)
            .find(|hd| crate::bim::id_do_carimbo_bim(&w.h, *hd).is_some())
            .expect("sólido BIM");
    armar(&mut w.h, solido, &[]);
    w.bim = linhas_brutas(&w.h, "|B:");
    assert_eq!(w.bim.len(), 1);
    w
}

fn embaralha(s: &mut Sorteio, v: &mut [u32]) {
    for i in (1..v.len()).rev() {
        let j = (s.prox() * (i + 1) as f64) as usize;
        v.swap(i, j);
    }
}

/// Um reexporte do Revit: as peças mudam (ou não) e os números mudam (ou não).
fn reexporta(w: &mut Mundo, s: &mut Sorteio) {
    let mut texto = String::from("reexporta:");
    for _ in 0..(s.prox() * 3.0) as usize {
        let x = (s.prox() * w.pecas.len() as f64) as usize;
        let q = s.prox();
        let p = &mut w.pecas[x];
        if q < 0.35 {
            p.m[1] = 0.55 - p.m[1]; // engrossa ou volta
            texto += &format!(" uid {} engrossa", p.uid);
        } else if q < 0.55 {
            p.m[2] = 6.2 - p.m[2];
            texto += &format!(" uid {} altura", p.uid);
        } else if q < 0.7 && p.m[0] > 2.0 {
            p.janela = Some((0.5 + s.prox(), 1.0));
            texto += &format!(" uid {} janela", p.uid);
        } else if q < 0.8 {
            p.o[1] += 0.1;
            texto += &format!(" uid {} anda", p.uid);
        } else if q < 0.9 && w.pecas.len() > 4 {
            texto += &format!(" uid {} sai", w.pecas[x].uid);
            w.pecas.remove(x);
        } else {
            let uid = w.prox_uid;
            w.prox_uid += 1;
            w.prox_id += 1;
            let nome = if w.nomes_iguais {
                "Parede".to_owned()
            } else {
                format!("Peça:tipo:{}", 5000 + uid)
            };
            w.pecas.push(Fisica {
                uid,
                id: w.prox_id,
                nome,
                o: [uid as f64 * 3.0, 9.0, 0.0],
                m: [0.4, 0.4, 3.0],
                janela: None,
            });
            texto += &format!(" uid {uid} entra");
        }
    }
    let q = s.prox();
    if q < 0.35 {
        for p in &mut w.pecas {
            p.id += 2; // desloca: os números caem em cima dos de outras peças
        }
        w.prox_id += 2;
        texto += " ids +2";
    } else if q < 0.7 {
        let mut ids: Vec<u32> = w.pecas.iter().map(|p| p.id).collect();
        embaralha(s, &mut ids);
        for (p, id) in w.pecas.iter_mut().zip(ids) {
            p.id = id;
        }
        texto += " ids embaralhados";
    } else if q < 0.85 {
        for p in &mut w.pecas {
            p.id += 1000;
        }
        w.prox_id += 1000;
        texto += " ids +1000";
    }
    w.tracado.push(texto);
    w.reimportar();
}

fn roda(semente: u64, sequencias: usize, passos: usize, nomes_iguais: bool) -> Falhas {
    let mut total = Falhas::new();
    let mut s = Sorteio(semente);
    for _ in 0..sequencias {
        let mut w = mundo(&mut s, nomes_iguais);
        for _ in 0..passos {
            let x = (s.prox() * w.pecas.len() as f64) as usize;
            let q = s.prox();
            if q < 0.40 {
                w.arma(x, None, false);
            } else if q < 0.50 {
                let r = (s.prox() * 4.0) as usize;
                w.arma(x, Some(r), false);
            } else if q < 0.60 {
                w.arma(x, None, true);
            } else if q < 0.70 {
                w.apaga(x, false);
            } else if q < 0.75 {
                w.apaga(x, true);
            } else {
                reexporta(&mut w, &mut s);
            }
        }
        for (k, n) in w.falhas {
            *total.entry(k).or_default() += n;
        }
    }
    total
}

/// 60 sequências de 25 passos, com o nome do Revit (que tem o número do elemento). Nenhum passo tira o aço de outra peça
/// nem dobra o aço calado, o desenho bate com o registro, e a peça BIM não muda. O caso que a janela AVISA (peça que
/// andou quase a largura toda dela, desde a última armação) é aceito, e é raro.
#[test]
fn estado_60_sequencias_ninguem_perde_nem_dobra_aco() {
    let _t = trava();
    let mut falhas = roda(7, 60, 25, false);
    let avisadas = falhas.remove(AVISADO).unwrap_or(0);
    assert!(avisadas <= 2, "{avisadas}");
    assert!(falhas.is_empty(), "{falhas:?}");
}

/// O mesmo com todos os nomes iguais (IFC que não é do Revit): só o lugar separa as peças.
#[test]
fn estado_com_nomes_iguais() {
    let _t = trava();
    let falhas = roda(7, 30, 25, true);
    assert!(falhas.is_empty(), "{falhas:?}");
}

/// Medida longa, à mão: `REV_N` sequências (padrão 600).
#[test]
#[ignore = "medida longa, à mão"]
fn estado_mede() {
    let _t = trava();
    let n = std::env::var("REV_N")
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(600);
    for iguais in [false, true] {
        eprintln!(
            "nomes iguais {iguais}, {n} sequências: {:?}",
            roda(11, n, 25, iguais)
        );
    }
}
