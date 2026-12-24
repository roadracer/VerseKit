#!/usr/bin/env bash
set -euo pipefail

test "$TAG" = "$REF_NAME"
python3 .github/scripts/version_pruefen.py "$TAG"
slug=${TAG#hobokit-}
notes="hobokit/releases/$slug.md"
test -s "$notes"
archive="HoboKit-$slug-windows-x64.zip"
setup="HoboKit-$slug-Setup.exe"
fresh="HoboKit-$slug-linux-x86_64.AppImage"
test -s "candidate/$archive"
test -s "candidate/$setup"
test -s "candidate/$fresh"
files=("$archive" "$setup" "$fresh")

if [[ "$TAG" = hobokit-5.13.3-r2 ]]; then
    # AUR carries the checksum of the previous release, so r2 publishes those exact Linux bytes.
    legacy=VerseKit-x86_64.AppImage
    gh release download v5.13.3 --pattern "$legacy" --dir candidate
    (
        cd candidate
        printf '%s  %s\n' 0696aae8a70359cf86c579f244d77e11f4cee7f0679ae14445a511c64cccd6e6 "$legacy" |
            sha256sum --check --strict -
    )
    files+=("$legacy")
fi

(
    cd candidate
    sha256sum "${files[@]}" > SHA256SUMS.txt
    sha256sum --check --strict SHA256SUMS.txt
)

if ! gh release view "$TAG" --json isDraft >/dev/null 2>&1; then
    gh release create "$TAG" --verify-tag --draft --title "HoboKit ${slug/-r/ r}" --notes-file "$notes"
fi
test "$(gh release view "$TAG" --json isDraft --jq '.isDraft')" = true

back="$(mktemp -d)"
trap 'rm -rf -- "$back"' EXIT
assets="$(gh release view "$TAG" --json assets --jq '.assets[].name')"
for file in "${files[@]}" SHA256SUMS.txt; do
    if ! grep -Fxq -- "$file" <<<"$assets"; then
        gh release upload "$TAG" "candidate/$file"
    fi
    gh release download "$TAG" --pattern "$file" --dir "$back"
    cmp -- "candidate/$file" "$back/$file"
done
test "$(gh release view "$TAG" --json isDraft --jq '.isDraft')" = true
