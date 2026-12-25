#!/bin/sh
# Fetch what the checks need into testdata/ (about 1.5 GB): the web platform tests, the
# html5lib tests and, on Windows, Lean. The versions are the ones the README's numbers are for.
set -e
cd "$(dirname "$0")/.." && mkdir -p testdata && cd testdata
WPT=078ddfbdf50e1444e3de9f3f47de93bee84e28c0
H5=c5495c539ca8a79c3c5107f5f14010bcff9a35d5
LEAN=4.37.1

if [ ! -d wpt ]; then
  git clone --filter=blob:none --no-checkout https://github.com/web-platform-tests/wpt.git
  git -C wpt sparse-checkout set acid common css/CSS2 css/compositing css/css-align css/css-backgrounds css/css-box \
    css/css-cascade css/css-color css/css-conditional css/css-content css/css-display css/css-flexbox css/css-fonts \
    css/css-grid css/css-images css/css-inline css/css-lists css/css-logical css/css-masking css/css-nesting \
    css/css-overflow css/css-position css/css-pseudo css/css-sizing css/css-syntax css/css-tables css/css-text \
    css/css-transforms css/css-ui css/css-values css/css-variables css/mediaqueries css/reference css/selectors \
    css/support dom domparsing encoding fonts html/dom html/rendering html/webappapis images interfaces resources \
    url wasm/jsapi
  git -C wpt checkout $WPT
fi
if [ ! -d html5lib-tests ]; then
  git clone https://github.com/html5lib/html5lib-tests.git
  git -C html5lib-tests checkout $H5
fi
# The tree construction tests live in WPT.
if [ ! -d tree-construction ]; then
  git -C wpt archive $WPT html/syntax/parsing/resources | tar x --strip-components=4 --one-top-level=tree-construction
fi
[ -f entities.json ] || curl -fsSLo entities.json https://html.spec.whatwg.org/entities.json
if [ ! -d lean ] && [ "$(uname -o 2>/dev/null)" = Msys ]; then
  mkdir lean
  curl -fsSLo lean/lean.zip "https://github.com/leanprover/lean4/releases/download/v$LEAN/lean-$LEAN-windows.zip"
  (cd lean && unzip -q lean.zip && rm lean.zip)
fi
echo done
