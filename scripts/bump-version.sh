#!/usr/bin/env bash
# Raises the patch number of the workspace version (0.1.1 -> 0.1.2) and updates
# Cargo.lock. Every pull request that changes the app runs this once; see AGENTS.md.
set -euo pipefail
cd "$(dirname "$0")/.."
current=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml)
[[ "$current" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]] || { echo "No workspace version in Cargo.toml" >&2; exit 1; }
next="${BASH_REMATCH[1]}.${BASH_REMATCH[2]}.$((BASH_REMATCH[3] + 1))"
sed -i.bak "/^\[workspace.package\]/,/^\[/s/^version = \"$current\"$/version = \"$next\"/" Cargo.toml
rm Cargo.toml.bak
cargo update --workspace --quiet # our crates only in Cargo.lock
echo "$current -> $next"
