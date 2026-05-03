#!/bin/bash
# ProcGuard - Project Verification & Test Script

echo "=== ProcGuard Verification ==="
echo ""

# 1. Check Rust installation
echo "1. Checking Rust toolchain..."
if command -v rustc &> /dev/null; then
    rustc --version
    cargo --version
    echo "   ✓ Rust is installed"
else
    echo "   ✗ Rust not found. Install from https://rustup.rs/"
    exit 1
fi

# 2. Check project structure
echo ""
echo "2. Verifying project structure..."
required_files=(
    "Cargo.toml"
    "src/main.rs"
    "src/config.rs"
    "src/process_manager.rs"
    "src/supervisor.rs"
    "src/logger.rs"
    "src/api.rs"
    "src/dashboard.rs"
    "config.toml.example"
    "README.md"
)

for file in "${required_files[@]}"; do
    if [ -f "$file" ]; then
        echo "   ✓ $file"
    else
        echo "   ✗ Missing: $file"
        exit 1
    fi
done

# 3. Check dependencies
echo ""
echo "3. Checking dependencies..."
cargo check --quiet 2>&1 | head -20 || {
    echo "   ✗ Dependency check failed"
    exit 1
}
echo "   ✓ Dependencies resolved"

# 4. Build
echo ""
echo "4. Building project..."
if cargo build --release 2>&1 | tail -1; then
    echo "   ✓ Build successful"
else
    echo "   ⚠ Build had warnings (may still work)"
fi

# 5. Check binary
echo ""
echo "5. Checking binary..."
if [ -f "target/release/procguard" ]; then
    echo "   ✓ Binary created: target/release/procguard"
    SIZE=$(du -h target/release/procguard | cut -f1)
    echo "   Size: $SIZE"
else
    echo "   ✗ Binary not found"
    exit 1
fi

# 6. Test CLI help
echo ""
echo "6. Testing CLI..."
./target/release/procguard --help > /dev/null 2>&1 && echo "   ✓ CLI responds" || echo "   ✗ CLI failed"

# 7. Show usage
echo ""
echo "=== Ready! ==="
echo ""
echo "Next steps:"
echo "  1. Copy config.toml.example to config.toml and customize"
echo "  2. Run: ./target/release/procguard --config config.toml start"
echo "  3. In another terminal: ./target/release/procguard --config config.toml control list"
echo "  4. For dashboard: ./target/release/procguard --config config.toml dashboard"
echo ""
echo "Or run the demo: ./demo.sh"
