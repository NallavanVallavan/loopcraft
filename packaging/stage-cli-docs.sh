#!/usr/bin/env bash
# Generates loopcraft-cli's shell completions and man pages from its clap definition (RFC-0018 rule 1.9)
# and stages the bash, zsh and fish completions and one man page per command under <share dir>.
#
#   packaging/stage-cli-docs.sh <share dir> <work dir>
#
# <share dir> is usr/share (Linux) or share (FreeBSD). The elvish and PowerShell files are
# generated but not installed: those shells have no standard directory on these systems.
set -euo pipefail

SHARE="${1:?usage: stage-cli-docs.sh <share dir> <work dir>}"
WORK="${2:?usage: stage-cli-docs.sh <share dir> <work dir>}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# The generator runs on the build machine, so a cross build still uses the host toolchain here.
(cd "$ROOT" && cargo run --quiet --locked -p loopcraft-cli --example generate_docs -- "$WORK")

mkdir -p "$SHARE/bash-completion/completions" "$SHARE/zsh/site-functions" \
  "$SHARE/fish/vendor_completions.d" "$SHARE/man/man1"
install -m 644 "$WORK/completions/loopcraft-cli.bash" "$SHARE/bash-completion/completions/loopcraft-cli"
install -m 644 "$WORK/completions/_loopcraft-cli" "$SHARE/zsh/site-functions/_loopcraft-cli"
install -m 644 "$WORK/completions/loopcraft-cli.fish" "$SHARE/fish/vendor_completions.d/loopcraft-cli.fish"
for page in "$WORK"/man/*.1; do
  install -m 644 "$page" "$SHARE/man/man1/$(basename "$page")"
done

# A package that lacks one of these would ship a CLI whose help the shell cannot complete.
for f in bash-completion/completions/loopcraft-cli zsh/site-functions/_loopcraft-cli \
  fish/vendor_completions.d/loopcraft-cli.fish man/man1/loopcraft-cli.1 man/man1/loopcraft-cli-render.1; do
  if [ ! -s "$SHARE/$f" ]; then echo "error: $f is missing from the package" >&2; exit 1; fi
done
