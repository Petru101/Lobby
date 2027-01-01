#!/bin/bash
# Builds data/flashpoint-java.jar (the class is in data/flashpoint-java). Needs a JDK; only
# after changing the class, as the jar is kept in git.
set -e
cd "$(dirname "$0")/../data"
out=$(mktemp -d)
trap 'rm -r "$out"' EXIT
javac --release 8 -Xlint:-options -nowarn -d "$out" flashpoint-java/netscape/javascript/JSObject.java
jar --create --file flashpoint-java.jar --date 2000-01-01T00:00:00Z -C "$out" netscape
