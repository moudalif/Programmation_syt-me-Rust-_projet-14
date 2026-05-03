# ProcGuard - Resume technique

## Vue d'ensemble

ProcGuard est un superviseur de processus ecrit en Rust.  
Le projet couvre les fonctions principales attendues pour une supervision locale sous Linux :

- supervision de plusieurs processus,
- redemarrage automatique selon une politique configurable,
- collecte des logs stdout/stderr par processus,
- API de controle locale (socket Unix),
- tableau de bord terminal interactif (TUI),
- mecanismes de protection (backoff exponentiel et circuit breaker).

## Structure du projet

```text
procguard/
├── src/
│   ├── main.rs            Point d'entree CLI
│   ├── config.rs          Parsing TOML + structures de configuration
│   ├── process_manager.rs Cycle de vie des processus
│   ├── supervisor.rs      Boucle de monitoring + strategie de restart
│   ├── logger.rs          Ecriture/rotation des logs
│   ├── api.rs             Serveur de commandes local
│   ├── dashboard.rs       Interface terminal (ratatui)
│   └── lib.rs             Exposition des modules
├── tests/
│   ├── config_tests.rs
│   ├── process_tests.rs
│   └── unit_tests.rs
├── Cargo.toml
├── config.toml.example
└── documentation et scripts utilitaires
```

## Composants principaux

 1) Configuration (`config.rs`)
- Deserialisation TOML avec Serde.
- `ProcessConfig` : `cmd`, `args`, `cwd`, `env`, politique de restart, timeouts.
- `RestartPolicy` : `always`, `on-failure`, `never`.
- `GlobalConfig` : logs, endpoint IPC, backoff, intervalle de supervision.
- Parsing des durees lisibles (`30s`, `1m`, `2h`) via `humantime`.

 2) Gestion des logs (`logger.rs`)
- Ecriture dans :
  - `logs/<nom>.stdout.log`
  - `logs/<nom>.stderr.log`
- Creation automatique du dossier de logs.
- Rotation des fichiers selon la taille et le nombre max.
- Sur Unix, les messages sont aussi relayes vers syslog.

3) Gestionnaire de processus (`process_manager.rs`)
- Lance les processus enfants avec stdout/stderr captures.
- Suit l'etat : nom, PID, statut, uptime, nombre de redemarrages, code de sortie.
- Cree des taches async pour lire stdout et stderr en continu.
- Detecte la fin d'un process et met a jour le statut.
- Arret :
  - Unix : SIGTERM puis SIGKILL apres timeout si necessaire,
  - Windows : `taskkill`.

4) Superviseur (`supervisor.rs`)
- Boucle de surveillance periodique.
- Verifie l'etat des processus et applique la politique de restart.
- Backoff exponentiel avec jitter pour eviter les boucles de redemarrage rapides.
- Circuit breaker pour bloquer temporairement les redemarrages apres trop d'echecs.

 5) API locale (`api.rs`)
- Endpoint local de controle :
  - Unix : socket Unix
  - Windows : TCP local
- Commandes supportees :
  - `list`, `start`, `stop`, `restart`, `status`, `logs`, `snapshot`, `reload`, `help`.
- Reponses en texte simple.

6) Dashboard (`dashboard.rs`)
- TUI plein ecran avec `ratatui` et `crossterm`.
- Affiche statut, uptime, redemarrages, CPU, memoire.
- Navigation clavier : fleches, `H` (aide), `Q` (quitter).

7) CLI (`main.rs`)
- Sous-commandes :
  - `start` : lance le daemon (supervisor + API),
  - `dashboard` : ouvre la TUI,
  - `control <commande>` : envoie une commande au daemon.

## Build et execution

```bash
# Build
cargo build --release

# Lancement du daemon
./target/release/procguard --config config.toml start

# Controle depuis un autre terminal
./target/release/procguard --config config.toml control list
./target/release/procguard --config config.toml control status api
./target/release/procguard --config config.toml control logs api 100

# Dashboard
./target/release/procguard --config config.toml dashboard
```

## Exemple de configuration

```toml
[global]
log_dir = "logs"
socket_path = "/tmp/procguard.sock"
backoff_max = "1m"

[[processes]]
name = "web"
cmd = "bash"
args = ["-lc", "while true; do echo 'web ok'; sleep 2; done"]
cwd = "."
restart = "always"
stop_timeout = 10000
```

## Points d'architecture importants

- Conception asynchrone basee sur Tokio.
- Etat partage securise avec `Arc<Mutex<...>>` et `Arc<RwLock<...>>`.
- Strategie de redemarrage :

```text
backoff = min(1000ms * 2^tentative + jitter, backoff_max)
```

- Sous Unix :
  - `SIGTERM` pour arret propre,
  - `SIGKILL` en secours,
  - `kill(pid, 0)` pour verifier la presence du processus.

## Tests

```bash
cargo test --no-run
cargo test
```

Les tests existants couvrent surtout :
- le parsing de configuration,
- les policies de restart,
- des verifications de base sur le gestionnaire de processus.

## Limites connues

1. Certains scenarios de reload restent basiques.
2. La couverture de tests d'integration peut etre etendue.
3. Le dashboard peut etre enrichi (plus de metriques/historique).
4. Le projet est principalement cible Linux/Unix pour la partie IPC.

## Pistes d'amelioration

1. Renforcer les tests d'integration (crash/restart/reload).
2. Ajouter des checks de sante applicatifs (HTTP, commandes custom).
3. Exporter des metriques pour supervision externe (ex: Prometheus).
4. Mieux gerer l'arret global du daemon (signals, drain complet).

## Etat actuel

Le socle de supervision est en place et exploitable localement sous Linux.  
Pour verifier rapidement :

```bash
cargo build --release
./target/release/procguard --config config.toml start
```
