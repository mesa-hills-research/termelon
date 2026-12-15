#!/bin/sh
# Some runners start with an empty /etc/apt/sources.list.d/ubuntu.sources and apt can't find any
# Ubuntu packages (https://github.com/actions/runner-images/issues/15501). At boot, cloud-init
# normally writes this file from a template. Restore the template from the runner image only if
# the file has no content.
set -eu

sources=/etc/apt/sources.list.d/ubuntu.sources
template=/etc/cloud/templates/sources.list.ubuntu.deb822.tmpl

if [ -f "$sources" ] && [ ! -s "$sources" ]; then
    if [ ! -s "$template" ]; then
        echo "::error::$sources and $template are both empty"
        exit 1
    fi
    sudo cp "$template" "$sources"
    echo "::warning::$sources was empty, so it was copied again from $template"
fi
