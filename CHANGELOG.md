# Changelog

## [0.2.0] — 2026-12-28

- Share a maximum of ten installation workers across binary, uv, pnpm and trusted Bash tools for install-all, update-all and bare setup, with serial state publication and independent failures.
- Support optional per-tool existing Python/Node selection through `register --runtime` or YAML `runtime`, without changing shared defaults or downloading runtimes.
- Report safe installation-failure categories and the selected Python while keeping child output and credentials hidden. Preserve wheel-only installation and exact native-build grants.
- Expand bilingual package, alias and command registration guidance, including Graphify and Antigravity.
- Publish the first stable source release; Homebrew packaging follows the immutable source tag. No prebuilt bottles are supplied.
