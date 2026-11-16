#!/usr/bin/env bash
# Make the public BETA Cutting Room tree from one commit of the development repository.
#
#   bash marker/deploy/public-export.sh <dev-repo> <out-dir> [ref]
#
# <dev-repo>  root of the development repository (the folder that holds marker/ and pattern/)
# <out-dir>   folder for the public tree; it is created if missing. Only the paths this script
#             writes are replaced, so <out-dir> can be the public repository's working copy.
# [ref]       commit to export (default HEAD). Uncommitted changes are never exported.
#
# What goes out:
#   marker/, pattern/, LICENSE, tsconfig.base.json   from `git archive` (export-ignore rules in
#                                                    marker/.gitattributes leave internal notes out)
#   README.md, CONTRIBUTING.md, CODE_OF_CONDUCT.md,  from marker/docs/public-root/ (the public root
#   NOTICE, package.json, vitest.config.mts,         files are kept in git there)
#   .gitignore, .gitattributes (LF scripts),
#   docs/images/, .github/workflows/
#   .github/ISSUE_TEMPLATE/                          from marker/deploy/github/
#   SECURITY.md                                      marker/SECURITY.md with links made root-relative
# Nothing is pushed or published.
set -euo pipefail
SRC=${1:?usage: public-export.sh <dev-repo> <out-dir> [ref]}
OUT=${2:?usage: public-export.sh <dev-repo> <out-dir> [ref]}
REF=${3:-HEAD}
git -C "$SRC" rev-parse --verify --quiet "$REF^{commit}" >/dev/null || { echo "Not a commit: $REF" >&2; exit 1; }
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

# Paths this script owns in the public tree.
rm -rf "$OUT/marker" "$OUT/pattern" "$OUT/docs/images" "$OUT/.github/ISSUE_TEMPLATE" "$OUT/.github/workflows"
rm -f "$OUT/LICENSE" "$OUT/tsconfig.base.json" "$OUT/README.md" "$OUT/CONTRIBUTING.md" "$OUT/CODE_OF_CONDUCT.md" \
  "$OUT/NOTICE" "$OUT/package.json" "$OUT/vitest.config.ts" "$OUT/vitest.config.mts" "$OUT/.gitignore" "$OUT/.gitattributes" "$OUT/SECURITY.md"

# Line endings as stored in git (LF), whatever core.autocrlf says on this machine.
GIT=(git -C "$SRC" -c core.autocrlf=false -c core.eol=lf)
"${GIT[@]}" archive "$REF" marker pattern LICENSE tsconfig.base.json | tar -x -C "$OUT"
# The public-root folder is export-ignored, so read it as its own tree from the same commit
# (attributes of the parent folder do not apply to a subtree archive).
mkdir -p "$TMP/root" "$TMP/github"
"${GIT[@]}" archive "$REF:marker/docs/public-root" | tar -x -C "$TMP/root"
"${GIT[@]}" archive "$REF:marker/deploy/github" | tar -x -C "$TMP/github"
ROOT="$TMP/root"
for f in README.md CONTRIBUTING.md CODE_OF_CONDUCT.md NOTICE package.json vitest.config.mts .gitignore .gitattributes; do
  cp "$ROOT/$f" "$OUT/$f"
done
mkdir -p "$OUT/docs" "$OUT/.github"
cp -r "$ROOT/docs/images" "$OUT/docs/images"
cp -r "$ROOT/.github/workflows" "$OUT/.github/workflows"
cp -r "$TMP/github/ISSUE_TEMPLATE" "$OUT/.github/ISSUE_TEMPLATE"
sed 's#](docs/#](marker/docs/#g' "$OUT/marker/SECURITY.md" > "$OUT/SECURITY.md"

# The dependency snapshot is reviewed with the source. npm regenerates the public
# lock from that snapshot, with lifecycle scripts disabled and only the public registry.
cp "$ROOT/dependency-lock.json" "$OUT/package-lock.json"
LOCK_NPM=(npm)
if [ "$(npm --version)" != "11.13.0" ]; then
  LOCK_NPM=(npx --yes --registry=https://registry.npmjs.org --package=npm@11.13.0 npm)
fi
(cd "$OUT" && "${LOCK_NPM[@]}" install --package-lock-only --ignore-scripts --no-audit --no-fund --registry=https://registry.npmjs.org)
cmp "$ROOT/dependency-lock.json" "$OUT/package-lock.json" || { echo "Dependency snapshot needs refresh with npm 11.13.0" >&2; exit 1; }

# Files that must never be in the public tree.
leak=0
for f in marker/docs/CRITIC-1.0.md marker/docs/DOCS8-HANDOFF.md marker/docs/public-root marker/deploy/critic marker/.gitattributes; do
  if [ -e "$OUT/$f" ]; then echo "Must not be exported: $f" >&2; leak=1; fi
done
[ "$leak" = 0 ] || exit 1
# Owner-only files and internal process wording (C12-09, C13-34): fail the export if any appear.
node "$OUT/marker/deploy/export-check.mjs" "$OUT" || { echo "Export checks failed (above)" >&2; exit 1; }
echo "Exported $(git -C "$SRC" rev-parse --short "$REF") to $OUT"
