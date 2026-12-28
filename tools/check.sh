#!/usr/bin/env bash
# Every check the code has to pass. Stops at the first one that fails.
#
#   tools/check.sh         formatting, linters, tests, image build (about a minute)
#   tools/check.sh --all   also runs both images in the emulator (many minutes)
#
# Setup: rustup component add clippy rustfmt
#        python3 -m venv .venv && .venv/bin/pip install ruff unicorn
set -u
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"

all=no
case "${1-}" in
    "") ;;
    --all) all=yes ;;
    *) echo "usage: tools/check.sh [--all]" >&2; exit 2 ;;
esac

# Two runs at once would build into the same folders.
mkdir -p target
exec 9> target/check.lock
flock 9

log=target/check.log
step() {
    local name=$1
    shift
    printf '%-24s' "$name"
    if "$@" > "$log" 2>&1; then
        echo ok
    else
        echo FAILED
        echo "--- $*"
        tail -n 60 "$log"
        exit 1
    fi
}

firmware=(cargo clippy --locked --release -p shokado --target thumbv7em-none-eabihf)

step "formatting" cargo fmt --all --check
step "lint: proto" cargo clippy --locked -p shokado-proto --all-targets
step "lint: firmware" "${firmware[@]}"
step "lint: firmware in RAM" "${firmware[@]}" --features ram
step "lint: second chip" cargo clippy --locked --release -p shokado-controller --target thumbv7em-none-eabihf
step "lint: Python" .venv/bin/ruff check tools tests
step "tests" cargo test --locked
step "PC tool" python3 tests/pc_tool.py
step "licences" python3 tools/licenses.py --check

step "image" python3 tools/image.py build
step "second chip" .venv/bin/python tests/controller.py --alone

# Comparing with stock needs the private files, which a fresh clone doesn't have.
if [ "$all" = yes ]; then
    if [ -e private/stock/bento1.bin ]; then
        flock -u 9 # don't make a second run wait many minutes
        step "second chip and stock" .venv/bin/python tests/controller.py
        step "emulator" .venv/bin/python tests/emulate.py
    else
        echo "emulator                SKIPPED: no private/stock/bento1.bin"
    fi
fi
