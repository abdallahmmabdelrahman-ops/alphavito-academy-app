#!/usr/bin/env bash
# Copies one published release (installers, update files, latest.json and android.json) from this repository to the
# public downloads repository, so the app code can stay private. latest.json is rewritten so installed
# apps download the update from the downloads repository too.
# Usage: SRC=owner/app DST=owner/downloads TAG=v1.2.3 SRC_TOKEN=… DST_TOKEN=… bash scripts/mirror-release.sh
# SRC_TOKEN reads SRC's releases; DST_TOKEN writes DST's releases.
set -euo pipefail
: "${SRC:?}" "${DST:?}" "${TAG:?}" "${SRC_TOKEN:?}" "${DST_TOKEN:?}"
src_api() { GH_TOKEN="$SRC_TOKEN" gh api "$@"; }
dst_api() { GH_TOKEN="$DST_TOKEN" gh api "$@"; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

src_rel="$(src_api "repos/$SRC/releases/tags/$TAG")"
name="$(jq -r .name <<<"$src_rel")"
body="$(jq -r '.body // ""' <<<"$src_rel")"
pre="$(jq -r .prerelease <<<"$src_rel")"

# Download every asset.
jq -r '.assets[] | "\(.id)\t\(.name)"' <<<"$src_rel" | while IFS=$'\t' read -r id fname; do
  src_api -H "Accept: application/octet-stream" "repos/$SRC/releases/assets/$id" > "$work/$fname"
done

if [ -f "$work/latest.json" ]; then
  sed -i.bak "s#github.com/$SRC/releases/download/#github.com/$DST/releases/download/#g" "$work/latest.json"
  rm -f "$work/latest.json.bak"
  if grep -q "github.com/$SRC/" "$work/latest.json"; then echo "latest.json still points at $SRC" >&2; exit 1; fi
fi
if [ -f "$work/android.json" ]; then
  sed -i.bak "s#github.com/$SRC/releases/download/#github.com/$DST/releases/download/#g" "$work/android.json"
  rm -f "$work/android.json.bak"
  if grep -q "github.com/$SRC/" "$work/android.json"; then echo "android.json still points at $SRC" >&2; exit 1; fi
fi

# Replace an earlier copy of the same release, if any.
if old_id="$(dst_api "repos/$DST/releases/tags/$TAG" --jq .id 2>/dev/null)" && [ -n "$old_id" ]; then dst_api -X DELETE "repos/$DST/releases/$old_id" >/dev/null; fi

# Mark it as the latest download only when it is also the latest release of the app, so copying an
# older release again never makes the site offer an older version.
make_latest=false
src_latest="$(src_api "repos/$SRC/releases/latest" --jq .tag_name 2>/dev/null || true)"
if [ "$pre" != "true" ] && [ "$src_latest" = "$TAG" ]; then make_latest=true; fi
new_id="$(dst_api -X POST "repos/$DST/releases" -f tag_name="$TAG" -f name="$name" -f body="$body" \
  -F draft=true -F prerelease="$pre" --jq .id)"

for f in "$work"/*; do
  fname="$(basename "$f")"
  enc="$(jq -rn --arg s "$fname" '$s|@uri')"
  dst_api -X POST "https://uploads.github.com/repos/$DST/releases/$new_id/assets?name=$enc" \
    -H "Content-Type: application/octet-stream" --input "$f" --jq .name
done

# Publish only after every file is in place, so latest.json never points at a missing file.
dst_api -X PATCH "repos/$DST/releases/$new_id" -F draft=false -f make_latest="$make_latest" --jq '.html_url'
