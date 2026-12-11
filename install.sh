#!/bin/bash

set -e

# Forge installer. Downloads the release binary for the current platform from
# the OpenForge GitHub releases.
REPO="T-Elites/openforge"

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
BLUE='\033[0;34m'
YELLOW='\033[0;33m'
NC='\033[0m' # No Color

echo -e "${BLUE}Installing Forge...${NC}"

# Check for required dependencies
DOWNLOADER=""
if command -v curl >/dev/null 2>&1; then
    DOWNLOADER="curl"
elif command -v wget >/dev/null 2>&1; then
    DOWNLOADER="wget"
else
    echo -e "${RED}Error: Either curl or wget is required but neither is installed${NC}" >&2
    exit 1
fi

download_file() {
    local url="$1"
    local output="$2"

    if [ "$DOWNLOADER" = "curl" ]; then
        curl -fsSL -o "$output" "$url"
    else
        wget -q -O "$output" "$url"
    fi
}

# Detect architecture
ARCH=$(uname -m)
case $ARCH in
    x86_64 | x64 | amd64)
        ARCH="x86_64"
        ;;
    aarch64 | arm64)
        ARCH="aarch64"
        ;;
    *)
        echo -e "${RED}Unsupported architecture: $ARCH${NC}"
        echo -e "${YELLOW}Supported architectures: x86_64, aarch64${NC}"
        exit 1
        ;;
esac

is_android() {
    if [ -n "$PREFIX" ] && echo "$PREFIX" | grep -q "com.termux"; then
        return 0
    fi
    if [ -n "$ANDROID_ROOT" ] || [ -n "$ANDROID_DATA" ]; then
        return 0
    fi
    if [ -f "/system/build.prop" ]; then
        return 0
    fi
    if command -v getprop >/dev/null 2>&1 && getprop ro.build.version.release >/dev/null 2>&1; then
        return 0
    fi
    return 1
}

get_libc_info() {
    if [ -f "/lib/libc.musl-x86_64.so.1" ] || [ -f "/lib/libc.musl-aarch64.so.1" ]; then
        echo "musl"
        return
    fi

    local ls_binary
    ls_binary=$(command -v ls 2>/dev/null || echo "/bin/ls")

    if command -v ldd >/dev/null 2>&1; then
        if ldd "$ls_binary" 2>&1 | grep -q musl; then
            echo "musl"
            return
        fi

        local ldd_output
        ldd_output=$(ldd --version 2>&1 | head -n 1 || true)
        if echo "$ldd_output" | grep -qiF "musl"; then
            echo "musl"
            return
        fi

        local version
        version=$(echo "$ldd_output" | grep -oE '[0-9]+\.[0-9]+' | head -n 1)
        if [ -z "$version" ] && command -v getconf >/dev/null 2>&1; then
            version=$(getconf GNU_LIBC_VERSION 2>/dev/null | grep -oE '[0-9]+\.[0-9]+' | head -n 1)
        fi
        if [ -n "$version" ]; then
            local major minor version_num
            major=$(echo "$version" | cut -d. -f1)
            minor=$(echo "$version" | cut -d. -f2)
            version_num=$((major * 100 + minor))
            if [ "$version_num" -ge 239 ]; then
                echo "gnu"
            else
                echo "musl"
            fi
            return
        fi
    fi

    echo "gnu"
}

# Detect OS and target triple
OS=$(uname -s | tr '[:upper:]' '[:lower:]')
EXE_SUFFIX=""

if [ "$OS" = "linux" ] && is_android; then
    TARGET="$ARCH-linux-android"
    BINARY_NAME="forge"
    if [ -z "$PREFIX" ]; then
        INSTALL_DIR="$HOME/.local/bin"
    else
        INSTALL_DIR="$PREFIX/bin"
    fi
else
    case $OS in
        linux)
            if [ "$FORCE_MUSL" = "1" ]; then
                LIBC_SUFFIX="-musl"
            else
                LIBC_SUFFIX="-$(get_libc_info)"
            fi
            TARGET="$ARCH-unknown-linux$LIBC_SUFFIX"
            BINARY_NAME="forge"
            INSTALL_DIR="$HOME/.local/bin"
            ;;
        darwin)
            TARGET="$ARCH-apple-darwin"
            BINARY_NAME="forge"
            INSTALL_DIR="$HOME/.local/bin"
            ;;
        msys* | mingw* | cygwin* | windows*)
            TARGET="$ARCH-pc-windows-msvc"
            BINARY_NAME="forge.exe"
            EXE_SUFFIX=".exe"
            if [ -n "$LOCALAPPDATA" ]; then
                INSTALL_DIR="$LOCALAPPDATA/Programs/Forge"
            else
                INSTALL_DIR="$HOME/.local/bin"
            fi
            ;;
        *)
            echo -e "${RED}Unsupported operating system: $OS${NC}"
            echo -e "${YELLOW}Supported operating systems: Linux, macOS (Darwin), Windows${NC}"
            echo -e "${BLUE}For installation instructions, visit:${NC}"
            echo -e "${BLUE}https://github.com/$REPO#installation${NC}"
            exit 1
            ;;
    esac
fi

echo -e "${BLUE}Detected platform: $TARGET${NC}"

VERSION="${1:-${FORGE_VERSION:-latest}}"
ASSET="forge-$TARGET$EXE_SUFFIX"

if [ "$VERSION" = "latest" ]; then
    DOWNLOAD_URL="https://github.com/$REPO/releases/latest/download/$ASSET"
else
    DOWNLOAD_URL="https://github.com/$REPO/releases/download/$VERSION/$ASSET"
fi

TMP_DIR=$(mktemp -d)
TEMP_BINARY="$TMP_DIR/$BINARY_NAME"

echo -e "${BLUE}Downloading Forge from $DOWNLOAD_URL...${NC}"
if ! download_file "$DOWNLOAD_URL" "$TEMP_BINARY"; then
    echo -e "${RED}Failed to download Forge.${NC}" >&2
    echo -e "${YELLOW}Please check:${NC}" >&2
    echo -e "  - Your internet connection" >&2
    echo -e "  - The version '$VERSION' exists" >&2
    echo -e "  - The target '$TARGET' is supported" >&2
    rm -rf "$TMP_DIR"
    exit 1
fi

if [ ! -d "$INSTALL_DIR" ]; then
    echo -e "${BLUE}Creating installation directory: $INSTALL_DIR${NC}"
    mkdir -p "$INSTALL_DIR"
fi

INSTALL_PATH="$INSTALL_DIR/$BINARY_NAME"
echo -e "${BLUE}Installing to $INSTALL_PATH...${NC}"
mv "$TEMP_BINARY" "$INSTALL_PATH"
chmod +x "$INSTALL_PATH"
rm -rf "$TMP_DIR"

echo ""
if command -v forge >/dev/null 2>&1; then
    echo -e "${GREEN}Forge has been successfully installed!${NC}"
    forge --version 2>/dev/null || true
    echo -e "${BLUE}Run 'forge' to get started.${NC}"
else
    echo -e "${GREEN}Forge has been installed to $INSTALL_PATH${NC}"
    echo ""
    echo -e "${YELLOW}The 'forge' command is not in your PATH yet.${NC}"

    if ! echo "$PATH" | grep -q "$INSTALL_DIR"; then
        echo -e "${BLUE}Add it to your PATH by running:${NC}"
        if [ -n "$ZSH_VERSION" ]; then
            echo -e "  echo 'export PATH=\"$INSTALL_DIR:\$PATH\"' >> ~/.zshrc"
            echo -e "  source ~/.zshrc"
        elif [ -n "$BASH_VERSION" ]; then
            echo -e "  echo 'export PATH=\"$INSTALL_DIR:\$PATH\"' >> ~/.bashrc"
            echo -e "  source ~/.bashrc"
        elif [ -n "$FISH_VERSION" ]; then
            echo -e "  fish_add_path $INSTALL_DIR"
        else
            echo -e "  export PATH=\"$INSTALL_DIR:\$PATH\""
        fi
    else
        echo -e "${BLUE}Restart your shell to pick up the new binary.${NC}"
    fi
fi