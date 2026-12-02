#!/usr/bin/env bash
find . -type f | grep -v "^./.git" |grep -v "^./target" | xargs sha256sum
