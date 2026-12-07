#!/usr/bin/env bash
# CI local da extensão civil (nuvem da thread; depois executor Oracle). Sem GitHub Actions.
set -euo pipefail
cd "$(dirname "$0")"
JOBS="${CIVIL_JOBS:-3}"
BASE_REV="${BASE_REV:-9664d83}"
echo "== $(rustc --version) | base ${BASE_REV}"
git -C .. cat-file -e "${BASE_REV}^{commit}" || { echo "ERRO: BASE_REV ${BASE_REV} ausente (clone raso? rode git fetch --deepen)"; exit 1; }
# Guarda: nada fora de civil/ difere da base fixada (D6)
if ! git -C .. diff --quiet "${BASE_REV}" -- . ':(exclude)civil'; then
  echo "ERRO: arquivos fora de civil/ mudaram"
  git -C .. diff --name-only "${BASE_REV}" -- . ':(exclude)civil'
  exit 1
fi
if [ -n "$(git -C .. ls-files --others --exclude-standard -- . ':(exclude)civil')" ]; then echo "ERRO: arquivos novos fora de civil/"; git -C .. ls-files --others --exclude-standard -- . ':(exclude)civil'; exit 1; fi
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -j "$JOBS" -- -D warnings
cargo test   --workspace --locked -j "$JOBS"
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked -j "$JOBS"
python3 -I scripts/regras.py autoteste
python3 -I scripts/regras.py isolamento
python3 -I scripts/regras.py literais
echo "CI civil: OK"
