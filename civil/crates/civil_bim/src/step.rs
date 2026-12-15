// Adaptado de ConstructCraft (https://github.com/francisreboucas/constructcraft), commit 029a0ae,
// crates/cc_ifc/src/step.rs. Copyright dos autores do ConstructCraft; licença GPL-3.0-or-later.
// Modificado para a extensão civil do TRSul CAD (GPL-3.0): lints do civil e escape \X4\.

//! Escritor mínimo de arquivos STEP (ISO 10303-21), usado pelo exportador IFC.

use std::fmt::Write;

/// Nome da instância de uma entidade na seção de dados (`#n`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id(pub u32);

/// Valor de um atributo de entidade.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Atributo opcional não informado (`$`).
    Null,
    /// Atributo redeclarado como derivado num subtipo (`*`).
    Derived,
    /// Booleano (`.T.` ou `.F.`).
    Bool(bool),
    /// Inteiro.
    Int(i64),
    /// Real, sempre com ponto decimal e sem expoente.
    Real(f64),
    /// Texto entre apóstrofos, com escape automático.
    Str(String),
    /// Literal de enumeração, escrito como `.NOME.`.
    Enum(&'static str),
    /// Literal de enumeração lido de dados; o que não for `A-Z`, `0-9` ou `_` vira `NOTDEFINED`.
    EnumName(String),
    /// Referência a outra instância (`#n`).
    Ref(Id),
    /// Lista entre parênteses.
    List(Vec<Value>),
    /// Valor tipado de atributo SELECT, como `IFCLABEL('x')`.
    Typed(&'static str, Box<Value>),
    /// Valor tipado cujo nome do tipo vem de dados; nome inválido vira `$`.
    TypedName(String, Box<Value>),
}

impl From<f64> for Value {
    fn from(x: f64) -> Self {
        Value::Real(x)
    }
}

impl From<i64> for Value {
    fn from(x: i64) -> Self {
        Value::Int(x)
    }
}

impl From<bool> for Value {
    fn from(x: bool) -> Self {
        Value::Bool(x)
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::Str(s.to_string())
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::Str(s)
    }
}

impl From<Id> for Value {
    fn from(id: Id) -> Self {
        Value::Ref(id)
    }
}

impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(x: Option<T>) -> Self {
        x.map_or(Value::Null, Into::into)
    }
}

impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(items: Vec<T>) -> Self {
        Value::List(items.into_iter().map(Into::into).collect())
    }
}

/// Atributo texto, ou `$` quando vazio.
pub fn opt_str(s: &str) -> Value {
    if s.is_empty() {
        Value::Null
    } else {
        Value::Str(s.to_string())
    }
}

/// Lista de reais, para coordenadas e razões de direção.
pub fn reals(xs: &[f64]) -> Value {
    Value::List(xs.iter().map(|&x| Value::Real(x)).collect())
}

/// Monta a lista de atributos de uma instância de entidade.
#[macro_export]
macro_rules! args {
    ($($v:expr),* $(,)?) => { vec![$($crate::step::Value::from($v)),*] };
}

/// Campos do cabeçalho (`FILE_DESCRIPTION`, `FILE_NAME`, `FILE_SCHEMA`).
#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    /// Textos de `FILE_DESCRIPTION`.
    pub description: Vec<String>,
    /// Nome do arquivo em `FILE_NAME`.
    pub name: String,
    /// Carimbo de data e hora em `FILE_NAME`.
    pub time_stamp: String,
    /// Autores em `FILE_NAME`.
    pub author: Vec<String>,
    /// Organizações em `FILE_NAME`.
    pub organization: Vec<String>,
    /// Versão do pré-processador em `FILE_NAME`.
    pub preprocessor_version: String,
    /// Sistema de origem em `FILE_NAME`.
    pub originating_system: String,
    /// Autorização em `FILE_NAME`.
    pub authorization: String,
    /// Nome do esquema em `FILE_SCHEMA`.
    pub schema: String,
}

/// Acumula instâncias de entidades e serializa a estrutura de troca.
#[derive(Debug, Default)]
pub struct StepWriter {
    data: String,
    count: u32,
}

impl StepWriter {
    /// Cria um escritor vazio.
    pub fn new() -> Self {
        Self::default()
    }

    /// Acrescenta uma instância de `entity` (maiúscula, ex.: `IFCWALL`) e devolve seu `Id`.
    pub fn add(&mut self, entity: &str, args: Vec<Value>) -> Id {
        self.count += 1;
        let id = Id(self.count);
        let _ = write!(self.data, "#{}={}(", id.0, entity);
        write_list(&mut self.data, &args);
        self.data.push_str(");\n");
        id
    }

    /// Número de instâncias acrescentadas.
    pub fn len(&self) -> usize {
        self.count as usize
    }

    /// Verdadeiro se nenhuma instância foi acrescentada.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Serializa o arquivo completo: cabeçalho, seção de dados e fim.
    pub fn finish(self, header: &Header) -> String {
        let strings =
            |items: &[String]| Value::List(items.iter().map(|s| Value::Str(s.clone())).collect());
        let mut out = String::with_capacity(self.data.len() + 512);
        out.push_str("ISO-10303-21;\nHEADER;\n");
        let mut line = |name: &str, args: Vec<Value>| {
            out.push_str(name);
            out.push('(');
            write_list(&mut out, &args);
            out.push_str(");\n");
        };
        line(
            "FILE_DESCRIPTION",
            vec![strings(&header.description), "2;1".into()],
        );
        line(
            "FILE_NAME",
            vec![
                header.name.clone().into(),
                header.time_stamp.clone().into(),
                strings(&header.author),
                strings(&header.organization),
                header.preprocessor_version.clone().into(),
                header.originating_system.clone().into(),
                header.authorization.clone().into(),
            ],
        );
        line(
            "FILE_SCHEMA",
            vec![strings(std::slice::from_ref(&header.schema))],
        );
        out.push_str("ENDSEC;\nDATA;\n");
        out.push_str(&self.data);
        out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        out
    }
}

fn write_list(out: &mut String, items: &[Value]) {
    for (i, v) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_value(out, v);
    }
}

/// Nome de tipo IFC: `IFC` seguido de maiúsculas, dígitos e `_`.
pub fn is_type_name(name: &str) -> bool {
    name.strip_prefix("IFC").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    })
}

fn write_value(out: &mut String, v: &Value) {
    match v {
        Value::Null => out.push('$'),
        Value::Derived => out.push('*'),
        Value::Bool(b) => out.push_str(if *b { ".T." } else { ".F." }),
        Value::Int(i) => {
            let _ = write!(out, "{i}");
        }
        Value::Real(x) => out.push_str(&real(*x)),
        Value::Str(s) => encode_string(out, s),
        Value::Enum(e) => {
            let _ = write!(out, ".{e}.");
        }
        Value::EnumName(e) => {
            let valid = !e.is_empty()
                && e.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
            let _ = write!(out, ".{}.", if valid { e.as_str() } else { "NOTDEFINED" });
        }
        Value::Ref(id) => {
            let _ = write!(out, "#{}", id.0);
        }
        Value::List(items) => {
            out.push('(');
            write_list(out, items);
            out.push(')');
        }
        Value::Typed(name, inner) => {
            out.push_str(name);
            out.push('(');
            write_value(out, inner);
            out.push(')');
        }
        Value::TypedName(name, inner) => {
            if is_type_name(name) {
                out.push_str(name);
                out.push('(');
                write_value(out, inner);
                out.push(')');
            } else {
                out.push('$');
            }
        }
    }
}

/// Real STEP: sempre com ponto decimal e nunca em forma de expoente.
///
/// Arredonda a 9 casas decimais para tirar ruído de ponto flutuante. Zero negativo sai como `0.`;
/// valor não finito também sai como `0.` (a validação a montante impede NaN e infinito).
fn real(x: f64) -> String {
    let x = (x * 1e9).round() / 1e9;
    let x = if x.abs() < f64::MIN_POSITIVE || !x.is_finite() {
        0.0
    } else {
        x
    };
    let mut s = format!("{x}");
    if !s.contains('.') {
        s.push('.');
    }
    s
}

/// Texto entre apóstrofos. `'` vira `''` e `\` vira `\\`. Quebra de linha (`\n`, `\r`) vira espaço.
/// Caractere fora do ASCII imprimível (32 a 126) vai em `\X2\HHHH\X0\`, com quatro dígitos
/// hexadecimais; caractere fora do plano básico (acima de U+FFFF) vai em `\X4\HHHHHHHH\X0\`.
fn encode_string(out: &mut String, s: &str) {
    out.push('\'');
    let mut bloco_x2 = false;
    for c in s.chars() {
        let c = if c == '\n' || c == '\r' { ' ' } else { c };
        let cp = u32::from(c);
        if (32..=126).contains(&cp) {
            if bloco_x2 {
                out.push_str("\\X0\\");
                bloco_x2 = false;
            }
            match c {
                '\'' => out.push_str("''"),
                '\\' => out.push_str("\\\\"),
                _ => out.push(c),
            }
        } else if cp <= 0xFFFF {
            if !bloco_x2 {
                out.push_str("\\X2\\");
                bloco_x2 = true;
            }
            let _ = write!(out, "{cp:04X}");
        } else {
            if bloco_x2 {
                out.push_str("\\X0\\");
                bloco_x2 = false;
            }
            let _ = write!(out, "\\X4\\{cp:08X}\\X0\\");
        }
    }
    if bloco_x2 {
        out.push_str("\\X0\\");
    }
    out.push('\'');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(v: Value) -> String {
        let mut s = String::new();
        write_value(&mut s, &v);
        s
    }

    #[test]
    fn reals_have_a_decimal_point() {
        assert_eq!(real(1.0), "1.");
        assert_eq!(real(-0.0), "0.");
        assert_eq!(real(0.15), "0.15");
        assert_eq!(real(0.1 + 0.2), "0.3");
        assert_eq!(real(0.00001), "0.00001");
        assert_eq!(real(-2.5), "-2.5");
        assert_eq!(real(7_500_123.456), "7500123.456");
        assert_eq!(real(f64::NAN), "0.");
    }

    #[test]
    fn strings_are_escaped() {
        assert_eq!(value("It's a \\ test".into()), "'It''s a \\\\ test'");
        assert_eq!(value("Térreo".into()), "'T\\X2\\00E9\\X0\\rreo'");
        assert_eq!(value("Elevação".into()), "'Eleva\\X2\\00E700E3\\X0\\o'");
        assert_eq!(value("😀".into()), "'\\X4\\0001F600\\X0\\'");
        assert_eq!(value("a\nb".into()), "'a b'");
    }

    #[test]
    fn writes_instances_and_header() {
        let mut w = StepWriter::new();
        let p = w.add("IFCCARTESIANPOINT", args![reals(&[0.0, 1.0, 2.5])]);
        let ty = Value::Typed("IFCLABEL", Box::new("x".into()));
        w.add(
            "IFCTEST",
            args![
                p,
                Value::Null,
                Value::Derived,
                Value::Enum("BOTH"),
                true,
                3i64,
                ty,
                vec![p, p]
            ],
        );
        let header = Header {
            description: vec!["ViewDefinition [X]".into()],
            name: "a.ifc".into(),
            time_stamp: "2026-01-01T00:00:00".into(),
            author: vec![String::new()],
            organization: vec![String::new()],
            preprocessor_version: "pp".into(),
            originating_system: "os".into(),
            authorization: String::new(),
            schema: "IFC4".into(),
        };
        let text = w.finish(&header);
        assert!(text.starts_with(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [X]'),'2;1');\n"
        ));
        assert!(text.contains("FILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n"));
        assert!(
            text.contains("FILE_NAME('a.ifc','2026-01-01T00:00:00',(''),"),
            "{text}"
        );
        assert!(text.contains("#1=IFCCARTESIANPOINT((0.,1.,2.5));\n"));
        assert!(text.contains("#2=IFCTEST(#1,$,*,.BOTH.,.T.,3,IFCLABEL('x'),(#1,#1));\n"));
        assert!(text.ends_with("ENDSEC;\nEND-ISO-10303-21;\n"));
    }

    #[test]
    fn contador_de_instancias() {
        let mut w = StepWriter::new();
        assert!(w.is_empty());
        assert_eq!(w.len(), 0);
        let id = w.add("IFCTEST", args![1.0]);
        assert_eq!(id, Id(1));
        assert!(!w.is_empty());
        assert_eq!(w.len(), 1);
        w.add("IFCTEST", args![2.0]);
        assert_eq!(w.len(), 2);
    }

    #[test]
    fn escritor_novo_comeca_sem_dados() {
        let header = Header {
            description: Vec::new(),
            name: String::new(),
            time_stamp: String::new(),
            author: Vec::new(),
            organization: Vec::new(),
            preprocessor_version: String::new(),
            originating_system: String::new(),
            authorization: String::new(),
            schema: "IFC4".into(),
        };
        let texto = StepWriter::new().finish(&header);
        assert!(
            texto.ends_with("ENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n"),
            "{texto}"
        );
    }

    #[test]
    fn nome_de_tipo_exige_prefixo_ifc_e_maiusculas() {
        assert!(is_type_name("IFCWALL"));
        assert!(is_type_name("IFCBUILDINGELEMENTPROXY"));
        assert!(is_type_name("IFC2X3"));
        assert!(is_type_name("IFC_TESTE"));
        assert!(!is_type_name("IFC"));
        assert!(!is_type_name("IFCwall"));
        assert!(!is_type_name("WALL"));
    }

    #[test]
    fn texto_vazio_vira_nulo_e_none_vira_nulo() {
        assert!(matches!(opt_str(""), Value::Null));
        assert!(matches!(opt_str("a"), Value::Str(ref s) if s == "a"));
        assert!(matches!(Value::from(None::<f64>), Value::Null));
        assert_eq!(value(Value::from(Some(2.5))), "2.5");
        assert_eq!(value(Value::from(false)), ".F.");
        assert_eq!(value(Value::from(true)), ".T.");
    }

    #[test]
    fn quebra_de_linha_vira_espaco() {
        assert_eq!(value("a\rb".into()), "'a b'");
        assert_eq!(value("a\nb".into()), "'a b'");
    }
}
