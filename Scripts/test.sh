#!/bin/bash
# Runs the unit tests. With only the Command Line Tools installed, swift-testing lives
# outside the default search paths; with Xcode, plain `swift test` works as well.
set -euo pipefail
cd "$(dirname "$0")/.."
CLT=/Library/Developer/CommandLineTools/Library/Developer
if [ -d "$CLT/Frameworks/Testing.framework" ] && [ "$(xcode-select -p)" = "/Library/Developer/CommandLineTools" ]; then
    exec swift test \
        -Xswiftc -F"$CLT/Frameworks" \
        -Xlinker -F"$CLT/Frameworks" \
        -Xlinker -rpath -Xlinker "$CLT/Frameworks" \
        -Xlinker -rpath -Xlinker "$CLT/usr/lib" "$@"
fi
exec swift test "$@"
