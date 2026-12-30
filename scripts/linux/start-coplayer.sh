#!/bin/sh
set -eu
package_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
if [ -n "${DISPLAY:-}" ] && [ -z "${GDK_BACKEND:-}" ]; then
    export GDK_BACKEND=x11 COPLAYER_LAUNCHER_X11=1
fi
# Extract-and-run works without installing FUSE or changing SteamOS system files.
export APPIMAGE_EXTRACT_AND_RUN=1
exec "$package_dir/Coplayer-Linux-x86_64.AppImage" --appimage-extract-and-run "$@"
