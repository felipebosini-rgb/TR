// Adaptado de ConstructCraft (https://github.com/francisreboucas/constructcraft), commit 029a0ae,
// crates/cc_ifc/src/guid.rs. Copyright dos autores do ConstructCraft; licença GPL-3.0-or-later.
// Modificado para a extensão civil do TRSul CAD (GPL-3.0): lints do civil, sem indexação direta.

//! `IfcGloballyUniqueId`: identificador de 128 bits na forma base64 de 22 caracteres do IFC.

const ALFABETO: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";

/// FNV-1a de 128 bits: estável entre plataformas e versões do compilador.
fn fnv1a_128(partes: &[&[u8]]) -> u128 {
    const OFFSET: u128 = 0x6c62272e07bb014262b821756295c58d;
    const PRIME: u128 = 0x0000000001000000000000000000013b;
    let mut h = OFFSET;
    for parte in partes {
        for &b in *parte {
            h ^= u128::from(b);
            h = h.wrapping_mul(PRIME);
        }
        // Separador, para que ("ab", "c") e ("a", "bc") deem valores diferentes.
        h ^= 0xff;
        h = h.wrapping_mul(PRIME);
    }
    h
}

/// Caractere do alfabeto IFC para o valor de 6 bits `v` (fora da faixa, `0`).
fn caractere(v: u128) -> char {
    ALFABETO
        .get(usize::try_from(v).unwrap_or(0))
        .map_or('0', |&b| char::from(b))
}

/// Codifica 128 bits: 2 bits no primeiro caractere e 6 em cada um dos outros 21.
pub fn encode(n: u128) -> String {
    let mut s = String::with_capacity(22);
    s.push(caractere(n >> 126));
    for i in 0..21 {
        s.push(caractere((n >> (120 - 6 * i)) & 63));
    }
    s
}

/// Decodifica um GlobalId de 22 caracteres (`None` se malformado).
pub fn decode(s: &str) -> Option<u128> {
    let bytes = s.as_bytes();
    if bytes.len() != 22 {
        return None;
    }
    let mut n: u128 = 0;
    for (i, &b) in bytes.iter().enumerate() {
        let v = ALFABETO.iter().position(|&a| a == b)? as u128;
        if i == 0 && v > 3 {
            return None;
        }
        n = (n << if i == 0 { 0 } else { 6 }) | v;
    }
    Some(n)
}

/// GlobalId determinístico do objeto `tag` dentro do projeto identificado por `semente`, para que
/// exportações repetidas mantenham os mesmos ids.
pub fn guid(semente: &str, tag: &str) -> String {
    encode(fnv1a_128(&[semente.as_bytes(), tag.as_bytes()]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_known_values() {
        assert_eq!(encode(0), "0000000000000000000000");
        assert_eq!(encode(u128::MAX), "3$$$$$$$$$$$$$$$$$$$$$");
        assert_eq!(encode(64), "0000000000000000000010");
    }

    #[test]
    fn decode_inverts_encode() {
        for n in [
            0,
            1,
            64,
            u128::MAX,
            0x0123_4567_89ab_cdef_fedc_ba98_7654_3210,
        ] {
            assert_eq!(decode(&encode(n)), Some(n));
        }
        assert_eq!(decode("short"), None);
        assert_eq!(decode("4$$$$$$$$$$$$$$$$$$$$$"), None);
        assert_eq!(decode("000000000000000000000!"), None);
    }

    #[test]
    fn guids_are_stable_and_distinct() {
        let a = guid("p", "element-E1");
        assert_eq!(a.len(), 22);
        assert_eq!(a, guid("p", "element-E1"));
        assert_ne!(a, guid("p", "element-E2"));
        assert_ne!(a, guid("q", "element-E1"));
        assert_ne!(guid("ab", "c"), guid("a", "bc"));
    }

    #[test]
    fn guid_fixado_pelo_fnv1a_de_128_bits() {
        // Valores conferidos por cálculo independente (Python, FNV-1a de 128 bits com o mesmo
        // primo e o separador 0xff): trocar constante, separador ou ordem das partes muda o id.
        assert_eq!(guid("p", "element-E1"), "0qrLzrF9VFr44eq2Iiui5_");
        assert_eq!(guid("p", "x"), "1fyP4Wu7LoTxW6wPwYDSST");
    }
}
