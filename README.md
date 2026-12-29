<img src="gardener-icon.png" alt="Gardener icon" width="128">

# Gardener

**A tidy home for your Git identities and SSH keys.**

Gardener is a native, lightweight desktop app built with Rust and GPUI, Zed's graphics engine. Manage multiple Git accounts without a WebView or Electron.

**macOS · Linux · Windows** | **Rust + GPUI** | **GPU accelerated**

---

## What it does

- **Switch accounts globally** with one click.
- **Set folder-specific identities** with Git's `includeIf`: assign a folder and Git switches `user.name`, `user.email`, and `core.sshCommand` automatically.
- **Keep SSH keys organized**: generate Ed25519 keys under `~/.ssh/gardener/`, copy public keys, view SHA256 fingerprints, use `ssh-agent`, and test with `ssh -T`.
- **Preserve your configuration**: Gardener writes only within its `# >>> GARDENER MANAGED BLOCK >>>` blocks in `~/.ssh/config` and `~/.gitconfig`.
- **Run natively** with Metal on macOS, Vulkan on Linux, or DirectX 12 on Windows.

## Get started

Install Rust and Cargo, then run from the repository:

```bash
cargo run --release
```

For a faster development build:

```bash
cargo run
```

### Build the macOS app

On macOS, build the release binary and package the app:

```bash
cargo build --release
bash scripts/build-macos-app.sh
```

The bundle is written to `target/release/Gardener.app`.