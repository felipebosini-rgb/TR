#!/usr/bin/env bash
# CI local da extensão civil (nuvem da thread; depois executor Oracle). Fluxos no GitHub: .github/workflows/civil-ci.yml (esta CI) e .github/workflows/civil-release.yml (release Windows).
set -euo pipefail
cd "$(dirname "$0")"
JOBS="${CIVIL_JOBS:-3}"
BASE_REV="${BASE_REV:-5b40868}"
echo "== $(rustc --version) | base ${BASE_REV}"
git -C .. cat-file -e "${BASE_REV}^{commit}" || { echo "ERRO: BASE_REV ${BASE_REV} ausente (clone raso? rode git fetch --deepen)"; exit 1; }
# Guarda: nada fora de civil/ (exceto .github/workflows/civil-release.yml da Parte 1B, .github/workflows/civil-ci.yml e src/app/tool_windows.rs, exceção aprovada pelo Felipe em 17/12/2026: janela de diálogo limitada à área útil da tela; crates/ocs_mcp/src/mcp_http.rs, correção pedida pelo Felipe em 22/12/2026: a resposta encerra a conexão; crates/ocs_mcp/src/mcp.rs, idem: cada captura usa a própria pasta temporária; .github/workflows/ci.yml, .github/workflows/mcp-conformance.yml e .github/workflows/web-check.yml, aprovada pelo Felipe em 29/12/2026: a base só é testada quando muda, sem macOS) difere da base fixada (D6)
if ! git -C .. diff --quiet "${BASE_REV}" -- . ':(exclude)civil' ':(exclude).github/workflows/civil-release.yml' ':(exclude).github/workflows/civil-ci.yml' ':(exclude)src/app/tool_windows.rs' ':(exclude)crates/ocs_mcp/src/mcp_http.rs' ':(exclude)crates/ocs_mcp/src/mcp.rs' ':(exclude).github/workflows/ci.yml' ':(exclude).github/workflows/mcp-conformance.yml' ':(exclude).github/workflows/web-check.yml'; then
  echo "ERRO: arquivos fora de civil/ mudaram"
  git -C .. diff --name-only "${BASE_REV}" -- . ':(exclude)civil' ':(exclude).github/workflows/civil-release.yml' ':(exclude).github/workflows/civil-ci.yml' ':(exclude)src/app/tool_windows.rs' ':(exclude)crates/ocs_mcp/src/mcp_http.rs' ':(exclude)crates/ocs_mcp/src/mcp.rs' ':(exclude).github/workflows/ci.yml' ':(exclude).github/workflows/mcp-conformance.yml' ':(exclude).github/workflows/web-check.yml'
  exit 1
fi
if [ -n "$(git -C .. ls-files --others --exclude-standard -- . ':(exclude)civil' ':(exclude).github/workflows/civil-release.yml' ':(exclude).github/workflows/civil-ci.yml' ':(exclude)src/app/tool_windows.rs')" ]; then
  echo "ERRO: arquivos novos fora de civil/"
  git -C .. ls-files --others --exclude-standard -- . ':(exclude)civil' ':(exclude).github/workflows/civil-release.yml' ':(exclude).github/workflows/civil-ci.yml' ':(exclude)src/app/tool_windows.rs'
  exit 1
fi
cargo fmt --check $(python3 -I -c 'import tomllib;print(" ".join("-p "+m.rsplit("/",1)[-1] for m in tomllib.load(open("Cargo.toml","rb"))["workspace"]["members"]))')
cargo clippy --workspace --all-targets --locked -j "$JOBS" -- -D warnings
# Execução local repetida: um IFC velho poderia ser validado no lugar do que o teste deixou de gerar.
rm -rf "${CARGO_TARGET_DIR:-target}/tmp/ifc_validacao"
# Cada teste roda em processo próprio no nextest, então trava (mutex) entre testes não vale; arquivo de teste precisa de nome único por processo.
if cargo nextest --version >/dev/null 2>&1; then
  cargo nextest run --workspace --locked --no-fail-fast --build-jobs "$JOBS"
  cargo test --workspace --locked --doc -j "$JOBS"
elif [ -n "${CI:-}" ]; then
  echo "ERRO: cargo-nextest ausente no CI (cargo install cargo-nextest --locked --version 0.9.151)"; exit 1
else
  echo "AVISO: cargo-nextest não instalado; rodando cargo test (cargo install cargo-nextest --locked --version 0.9.151)"
  cargo test --workspace --locked -j "$JOBS"
fi
if python3 -I -c 'import ifcopenshell, _pytest' 2>/dev/null; then
  printf '%s\0' "${CARGO_TARGET_DIR:-target}"/tmp/ifc_validacao/*.ifc "${CARGO_TARGET_DIR:-target}"/tmp/ifc_validacao/conjuntos/*.ifc | xargs -0 -n 1 -P "$JOBS" python3 -I scripts/validar_ifc.py
elif [ -n "${CI:-}" ]; then
  echo "ERRO: IfcOpenShell ausente no CI (pip install ifcopenshell==0.9.0.post1 pytest; o pytest é exigido pelas regras EXPRESS)"; exit 1
else
  echo "IFC: validação pulada (pip install ifcopenshell==0.9.0.post1 pytest; o pytest é exigido pelas regras EXPRESS)"
fi
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked -j "$JOBS"
python3 -I scripts/regras.py autoteste
python3 -I scripts/regras.py isolamento
python3 -I scripts/regras.py literais
python3 -I scripts/regras.py lock
python3 -I empacotamento/teste_empacotamento.py
cargo clippy -p trsul_civil_plugin --features sondas --all-targets --locked -j "$JOBS" -- -D warnings
AMOSTRAS_XLSX="$(mktemp -d)"
trap 'rm -rf "$AMOSTRAS_XLSX"' EXIT
TRSUL_XLSX_AMOSTRAS="$AMOSTRAS_XLSX" cargo test -p trsul_civil_plugin --locked -j "$JOBS" --lib amostras_xlsx_para_conferencia
python3 -I scripts/conferir_xlsx.py --autoteste
python3 -I scripts/conferir_xlsx.py "$AMOSTRAS_XLSX"
if [ -n "${OCS_BIN:-}" ]; then
  cargo build -p trsul_civil_plugin --locked -j "$JOBS"
  python3 -I scripts/plugin_carga.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so"
  python3 -I scripts/plugin_ensecadeira3d.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so" --cli "${CARGO_TARGET_DIR:-target}/debug/trsul-civil"
  python3 -I scripts/plugin_projeto.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so"
  cargo build -p civil_cli --locked -j "$JOBS"
  python3 -I scripts/plugin_landxml.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so" --cli "${CARGO_TARGET_DIR:-target}/debug/trsul-civil"
  python3 -I scripts/plugin_canal.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so" --cli "${CARGO_TARGET_DIR:-target}/debug/trsul-civil"
  python3 -I scripts/plugin_canal_completo.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so" --cli "${CARGO_TARGET_DIR:-target}/debug/trsul-civil"
  python3 -I scripts/plugin_paineis.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so" --cli "${CARGO_TARGET_DIR:-target}/debug/trsul-civil"
  python3 -I scripts/plugin_exportar.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so" --cli "${CARGO_TARGET_DIR:-target}/debug/trsul-civil"
  python3 -I scripts/plugin_aceite.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so" --cli "${CARGO_TARGET_DIR:-target}/debug/trsul-civil"
  python3 -I scripts/plugin_nativo.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so" --cli "${CARGO_TARGET_DIR:-target}/debug/trsul-civil"
  python3 -I scripts/plugin_pranchas.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so" --cli "${CARGO_TARGET_DIR:-target}/debug/trsul-civil"
  python3 -I scripts/plugin_acessos.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so" --cli "${CARGO_TARGET_DIR:-target}/debug/trsul-civil"
  python3 -I scripts/plugin_cava.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so" --cli "${CARGO_TARGET_DIR:-target}/debug/trsul-civil"
  python3 -I scripts/plugin_armaduras.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so"
  python3 -I scripts/plugin_concreto.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so"
  python3 -I scripts/plugin_forma.py --bin "$OCS_BIN" --lib "${CARGO_TARGET_DIR:-target}/debug/libtrsul_civil_plugin.so"
else
  echo "plugin: carga no CAD pulada (defina OCS_BIN com o executável da base)"
fi
echo "CI civil: OK"
