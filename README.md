# Gardener

Aplicación de escritorio nativa y ultra ligera escrita en **Rust + GPUI** (el motor gráfico de Zed, sin WebView ni Electron) para gestionar múltiples cuentas de Git y llaves SSH de forma ordenada.

## Características

- **100% nativa y ligera**: acelerada por GPU (Metal en macOS, Vulkan en Linux, DirectX 12 en Windows), sin navegador embebido.
- **Llaves SSH ordenadas**: genera llaves `Ed25519` dentro de `~/.ssh/gardener/` sin ensuciar `~/.ssh/`, con copia de `.pub` en un clic, fingerprint SHA256, `ssh-agent` y prueba directa `ssh -T`.
- **Cambio global + automático por carpeta (`includeIf`)**:
  - Activa cualquier cuenta como global con un clic.
  - Asigna carpetas (ej. `~/Projects/trabajo/`) para que Git cambie automáticamente de identidad (`user.name`, `user.email`) y de llave SSH (`core.sshCommand`).
- **Seguro y no destructivo**: solo escribe dentro de bloques delimitados `# >>> GARDENER MANAGED BLOCK >>>` en `~/.ssh/config` y `~/.gitconfig`, preservando el resto de tu configuración intacta.
- **Multiplataforma**: macOS, Linux y Windows.

## Ejecutar

```bash
cargo run --release
```

Para desarrollo rápido:

```bash
cargo run
```
