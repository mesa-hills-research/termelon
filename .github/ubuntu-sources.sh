#!/bin/sh
# Some Ubuntu runners start with an empty /etc/apt/sources.list.d/ubuntu.sources, so apt finds no
# Ubuntu packages (https://github.com/actions/runner-images/issues/15501). cloud-init writes that
# file at boot from a template the runner image keeps intact, so this copies the template back. A
# runner whose file has content is left as it is.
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
