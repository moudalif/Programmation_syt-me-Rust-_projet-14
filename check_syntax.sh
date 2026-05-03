#!/bin/bash
# Simple syntax check
echo "Running syntax check..."
for f in src/*.rs; do
    echo "Checking $f..."
    rustc --crate-type lib --emit=metadata -o /dev/null "$f" 2>&1 || exit 1
done
echo "Syntax check passed!"
