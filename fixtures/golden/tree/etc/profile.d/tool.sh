if [ -d "$HOME/.cargo/bin" ]; then
    PATH="$HOME/.cargo/bin:$PATH"
fi
[ -z "$CACHE" ] && export CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/tool"
