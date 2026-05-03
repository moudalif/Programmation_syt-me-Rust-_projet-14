Guide Linux (Ubuntu) de A a Z

Ce guide permet de lancer le projet sur Ubuntu, y compris via WSL2 sur windows.

1) Prerequis systeme Linux (Ubuntu)

Mettre a jour les paquets:

```bash
sudo apt update
```

Installer les outils de build:

```bash
sudo apt install -y build-essential curl pkg-config libssl-dev
```

 2) Installer Rust

Installer rustup:

```bash
curl https://sh.rustup.rs -sSf | sh
```

Charger Rust dans la session:

```bash
source "$HOME/.cargo/env"
```

Verifier:

```bash
rustc --version
cargo --version
```

 3) Recuperer le projet

### Cas WSL2 (projet sur disque Windows)

```bash
cd "/mnt/c/Users/X/Downloads/projet 14/projet 14"
```

### Cas Ubuntu natif

```bash
cd "/chemin/vers/projet 14/projet 14"
```

4) Verifier la configuration

Le fichier `config.toml` doit etre compatible Linux:
- `socket_path = "/tmp/procguard.sock"`
- chaque process utilise `bash` (pas `powershell`)
- `cwd` pointe vers un dossier existant

Extrait minimal attendu:

```toml
[global]
socket_path = "/tmp/procguard.sock"

[[processes]]
name = "api"
cmd = "bash"
args = ["-lc", "while true; do echo 'api heartbeat'; sleep 2; done"]
```

5) Compiler

```bash
cargo build --release
```

Executable:

```bash
./target/release/procguard
```

6) Lancer ProcGuard

Dans un premier terminal:

```bash
./target/release/procguard --config config.toml start
```

7) Piloter l'application

Dans un deuxieme terminal:

```bash
./target/release/procguard --config config.toml control list
./target/release/procguard --config config.toml control status api
./target/release/procguard --config config.toml control logs api 50
```

8) Ouvrir le dashboard

Dans un troisieme terminal:

```bash
./target/release/procguard --config config.toml dashboard
```

9) Arret propre

```bash
./target/release/procguard --config config.toml control stop api
./target/release/procguard --config config.toml control stop worker
```

Puis fermer le terminal du daemon.

10) Depannage rapide

Si socket deja present:

```bash
rm -f /tmp/procguard.sock
```

Si un process ne demarre pas:
- verifier `cmd`, `args`, `cwd` dans `config.toml`
- verifier les logs dans le dossier `logs`
- verifier la commande manuellement (exemple `bash -lc "..."`)

## Etat de verification de ce projet

Verification effectuee localement:
- `cargo check`: OK
- `cargo build --release`: OK
- `config.toml`: adapte Linux (bash + socket Unix)

