# Source this file: `source scripts/env.sh`
# Puts a user-level Rust toolchain on PATH and, when the system GTK/libadwaita
# development packages are not installed, points pkg-config at a user-level
# extraction of the Ubuntu 24.04 -dev packages (see docs/DECISIONS.md).
[ -d "$HOME/.cargo/bin" ] && case ":$PATH:" in *":$HOME/.cargo/bin:"*) ;; *) export PATH="$HOME/.cargo/bin:$PATH";; esac
if ! PKG_CONFIG_PATH= pkg-config --exists gtk4 2>/dev/null && [ -d "$HOME/.local/gtkdev" ]; then
  _gtkdev="$HOME/.local/gtkdev/usr"
  export PKG_CONFIG_PATH="$_gtkdev/lib/x86_64-linux-gnu/pkgconfig:$_gtkdev/share/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
  unset _gtkdev
fi
