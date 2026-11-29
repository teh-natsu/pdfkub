#!/usr/bin/env bash
# Stage the PdfKub Nightly-only handoff for the Arch packager.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
source_tree="$1"
work="$2"
destination="$3"
basename="$4"
stage="$work/$basename"

mkdir -p "$work"
cp -R "$source_tree" "$stage"
mkdir "$stage/bin/.pdfkub-nightly"
mv "$stage/bin/pdfkub" "$stage/bin/.pdfkub-nightly/pdfkub"
cp "$here/nightly-arch-launch.sh" "$stage/bin/pdfkub"
chmod 755 "$stage/bin/pdfkub"
# Keep OCR models under share/pdfkub-nightly so the Arch nightly package can install
# side-by-side with stable io.github.teh_natsu.pdfkub without file conflicts on /usr/share/pdfkub.
if [[ -d "$stage/share/pdfkub" ]]; then
  mv "$stage/share/pdfkub" "$stage/share/pdfkub-nightly"
fi
tar -C "$work" -czf "$destination/$basename.tar.gz" "$basename"
echo "wrote $destination/$basename.tar.gz"
