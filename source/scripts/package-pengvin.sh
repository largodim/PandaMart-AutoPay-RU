#!/bin/sh
# Package only the matching, unpacked PandaMart release from a clean source checkout.
set -eu
exec python3 -B "$(dirname "$0")/pengvin_package.py" "$@"
