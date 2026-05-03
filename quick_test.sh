#!/bin/bash
set -e

echo "Starting ProcGuard daemon..."
./target/release/procguard --config config.toml start &
PID=$!
sleep 2

echo "=== Listing processes ==="
./target/release/procguard --config config.toml control list

echo "=== Checking status of 'test' ==="
./target/release/procguard --config config.toml control status test

echo "=== Tail logs (last 5 lines) ==="
./target/release/procguard --config config.toml control logs test 5

echo "=== Stopping daemon (PID $PID) ==="
kill $PID
wait $PID 2>/dev/null || true
echo "Done."
