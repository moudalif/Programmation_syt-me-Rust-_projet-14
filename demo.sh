#!/bin/bash
# ProcGuard Demo Script
# This script demonstrates basic ProcGuard functionality

set -e

echo "=== ProcGuard Demo ==="
echo ""

# Check if binary exists
if [ ! -f "target/release/procguard" ]; then
    echo "Building ProcGuard..."
    cargo build --release
fi

echo "Creating test configuration..."
cat > /tmp/demo_config.toml << 'EOF'
[global]
log_dir = "/tmp/procguard_demo/logs"
socket_path = "/tmp/procguard_demo.sock"
backoff_max = "30s"

[[process]]
name = "test_api"
cmd = "sh"
args = ["-c", "while true; do echo 'API alive'; sleep 2; done"]
restart = "always"
stop_timeout = 3000

[process.env]
DEMO = "true"

[[process]]
name = "test_worker"
cmd = "sh"
args = ["-c", "echo 'Worker started'; sleep 1; exit 1"]
restart = "on-failure"
stop_timeout = 1000
EOF

# Clean up previous run
rm -rf /tmp/procguard_demo
mkdir -p /tmp/procguard_demo/logs
rm -f /tmp/procguard_demo.sock

echo "Starting ProcGuard daemon..."
echo "  (Press Ctrl+C to stop)"
echo ""

# Start the daemon in background
./target/release/procguard --config /tmp/demo_config.toml start &
PROCGUARD_PID=$!

# Wait for daemon to start
sleep 2

echo "=== Checking process list ==="
./target/release/procguard --config /tmp/demo_config.toml control list
echo ""

echo "=== Checking individual status ==="
./target/release/procguard --config /tmp/demo_config.toml control status test_api
./target/release/procguard --config /tmp/demo_config.toml control status test_worker
echo ""

echo "=== Viewing logs (last 5 lines) ==="
./target/release/procguard --config /tmp/demo_config.toml control logs test_api 5
echo ""

echo "=== Stopping test_api ==="
./target/release/procguard --config /tmp/demo_config.toml control stop test_api
sleep 1
./target/release/procguard --config /tmp/demo_config.toml control list
echo ""

echo "=== Restarting test_api ==="
./target/release/procguard --config /tmp/demo_config.toml control start test_api
sleep 1
./target/release/procguard --config /tmp/demo_config.toml control list
echo ""

echo "=== Test complete ==="
echo "ProcGuard daemon is still running (PID: $PROCGUARD_PID)"
echo "Try these commands:"
echo "  ./target/release/procguard --config /tmp/demo_config.toml control list"
echo "  ./target/release/procguard --config /tmp/demo_config.toml control logs test_api"
echo "  ./target/release/procguard --config /tmp/demo_config.toml dashboard"
echo ""
echo "To stop the daemon: kill $PROCGUARD_PID"
echo "Or use: ./target/release/procguard --config /tmp/demo_config.toml control stop test_api"
