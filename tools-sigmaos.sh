#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# tools-sigmaos.sh - SigmaOS component interconnect tool

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
COMPONENT_NAME="sigmaos-deb-to-pkg"

usage() {
    cat <<USAGE
Usage: $0 <command> [args...]

Commands:
  install     Install this component (cargo install --path .)
  uninstall   Remove this component (cargo uninstall)
  status      Show component status
  info        Show component information
  help        Show this help

Examples:
  $0 install
  $0 status
  $0 info
USAGE
}

cmd_install() {
    echo "Installing $COMPONENT_NAME..."
    (cd "$SCRIPT_DIR" && cargo install --path .)
    echo "Installed $COMPONENT_NAME"
}

cmd_uninstall() {
    echo "Uninstalling $COMPONENT_NAME..."
    cargo uninstall "$COMPONENT_NAME" || echo "$COMPONENT_NAME is not installed via cargo"
}

cmd_status() {
    if command -v "$COMPONENT_NAME" >/dev/null 2>&1; then
        echo "$COMPONENT_NAME is installed"
        "$COMPONENT_NAME" --help 2>/dev/null | head -5 || true
    else
        echo "$COMPONENT_NAME is not installed"
    fi
}

cmd_info() {
    echo "Component: $COMPONENT_NAME"
    echo "Description: .deb to PKGBUILD/pacman package converter."
    echo "Type: rust_component"
    echo "License: GPL-3.0-or-later"
}

main() {
    case "${1:-help}" in
        install)   cmd_install ;;
        uninstall) cmd_uninstall ;;
        status)    cmd_status ;;
        info)      cmd_info ;;
        help|--help|-h) usage ;;
        *) echo "Unknown command: $1" >&2; usage; exit 1 ;;
    esac
}

main "$@"
