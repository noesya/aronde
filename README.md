<!-- SPDX-FileCopyrightText: 2026 noesya -->
<!-- SPDX-License-Identifier: EUPL-1.2 -->

<div align="center">
  <img src="assets/logo.svg" alt="Logo Aronde" width="240">
</div>

# Aronde

Installer, configurer et **vérifier** des outils d'IA souverains — local d'abord, repli sur un cloud souverain — **cadre métier par cadre métier**.

Le moteur ne connaît aucun outil : il exécute des étapes décrites dans des recettes TOML et des cadres métiers que l'on peut lire, relire, diffuser et adapter. Ce savoir-faire vit dans un dépôt à part, [**aronde-metiers**](https://codeberg.org/noesya/aronde-metiers) (un dossier par métier : `code/`, `strategie/`…, et `_tools/` pour les recettes) ; Aronde le télécharge au premier lancement et le tient à jour. Tout ce qu'Aronde fait est expliqué en français avant d'être fait, journalisé, et vérifié : **un deuxième passage ne fait rien**.

## Installation

### Grand public — télécharger, double-cliquer

Les [versions publiées](https://codeberg.org/noesya/aronde/releases) contiennent un installateur par système ; la somme de contrôle de chaque fichier est dans `checksums.txt` :

- **macOS** (Silicone ou Intel) : ouvrez l'image disque `.dmg`, double-cliquez sur « Install-Aronde.command » — le binaire est copié dans `~/.local/bin`, ajouté au chemin de votre Terminal ;
- **Windows** : dézippez l'archive, double-cliquez sur « Install-Aronde.bat », rouvrez une invite de commandes ;
- **Linux** (Debian, Ubuntu…) : double-cliquez sur le paquet `.deb`, ou `sudo apt install ./aronde-v*.deb`.

Une fois installé : `aronde list`.

### En ligne de commande

```sh
cargo install --path .
```

ou `cargo build --release` puis utiliser `target/release/aronde`.

### Mise à jour automatique

Au lancement (au plus **une fois par jour**, pour ne pas ralentir chaque commande), Aronde consulte les versions publiées. Si une nouvelle version existe, il annonce la mise à jour, télécharge l'archive de sa plateforme, **vérifie sa somme SHA-256**, conserve l'ancien binaire (`aronde.aronde-<horodatage>`) et met le nouveau à sa place — la commande en cours s'exécute toujours, la nouvelle version prend effet au lancement suivant. En cas d'échec réseau ou de somme incorrecte, Aronde continue avec sa version.

Désactivation : `ARONDE_NO_UPDATE=1`. Aucune vérification en développement (binaire sous `target/`). État : `aronde version`.

### Cadres métiers

Au premier lancement, Aronde télécharge [aronde-metiers](https://codeberg.org/noesya/aronde-metiers) dans `~/.aronde/metiers`, puis vérifie au plus une fois par jour si la branche `main` a bougé : un nouveau cadre ou une règle corrigée arrive sans nouvelle version du binaire. Pour travailler sur un clone local :

```sh
ARONDE_SOURCES=../aronde-metiers cargo run -- list
```

### Convention de langage

Le **code est en anglais** (moteur Rust, clés des fichiers TOML, variables `{{…}}`, commandes du CLI : `list`, `read`, `check`, `install`, `version`, `help`) ; la **documentation est en français** (LISEZMOI, spécification, valeurs pédagogiques des recettes).

## Utilisation

```text
aronde list                       cadres métiers disponibles
aronde read <cadre>               fiche pédagogique du cadre (LISEZMOI)
aronde check [<cadre>]            état, étape par étape
aronde install <cadre>            installer et configurer
      [--dry-run]                   tout voir, ne rien modifier
      [--yes]                       ne pas demander confirmation
aronde version                    version, plateforme, état de la mise à jour
```

## Cadres livrés

| Cadre | Outil | Ce qu'Aronde met en place |
|---|---|---|
| `strategie` | AnythingLLM (local) | par l'API locale : un espace avec une consigne et quatre méthodes en documents (cadrer, signaux faibles, scénarios, feuille de route) |
| `code` | OpenCode | règles NIG, RGAA, RGESN, Opquast, OWASP chargées via la clé `instructions` ; Scaleway déclaré en fusionnant `opencode.json` sans perdre l'existant ni l'ordre des clés |

(État d'`aronde-metiers` à la séparation des dépôts ; la liste à jour est dans ce dépôt, ou via `aronde list`.)

Fiches pédagogiques : `aronde read strategie`, `aronde read code`.

## Ce que garantit le moteur

1. **Expliquer avant d'agir** — chaque étape porte son explication en français.
2. **Ne faire que ce qui manque** — on vérifie d'abord ; ce qui est déjà en place n'est pas retouché.
3. **Sauvegarder avant de modifier** — toute cible modifiée est copiée en `<chemin>.aronde-<horodatage>`.
4. **Journaliser** — chaque action (y compris les simulations) est consignée dans `~/.aronde/journal/`.
5. **Protéger les clés** — les clés d'API vivent dans le trousseau du système, passent aux commandes par l'environnement, ne sont jamais affichées ni journalisées.

## Documentation

- Formats des recettes et des cadres, sémantique du moteur : [`docs/specification.md`](docs/specification.md)
- Dépendances (minimales, chacune justifiée) : [`DEPENDANCES.md`](DEPENDANCES.md)
- Éléments graphiques et fonte : [`assets/MARQUE.md`](assets/MARQUE.md)

## Structure

```
src/                    moteur Rust (catalog.rs : copie locale d'aronde-metiers)
installer/              installateurs humains embarqués dans les paquets
scripts/release.sh      construction et publication des versions, en local
docs/specification.md   spécification des formats et du moteur
assets/                 logo, icône, marque
```

Recettes et cadres : dépôt [aronde-metiers](https://codeberg.org/noesya/aronde-metiers).

## Publier une version

Tout se fait en local, depuis un Mac (pas de CI hébergée). Une fois pour toutes :

```sh
brew install rustup zig dpkg && rustup-init -y
cargo install --locked cargo-zigbuild
```

Puis, à chaque version : mettre à jour `version` dans `Cargo.toml`, committer, et

```sh
scripts/release.sh
```

construit et teste, puis range dans `dist/` les DMG Silicone et Intel, le ZIP Windows avec installateur, les `.deb` amd64 et arm64, les archives binaires (lues par la mise à jour automatique) et `checksums.txt`. Pour publier : créer et pousser l'étiquette `vX.Y.Z`, puis

```sh
CODEBERG_TOKEN=… scripts/release.sh --publish
```

qui crée la version sur Codeberg et y dépose tous les fichiers. Le code Linux et Windows est compilé par compilation croisée mais n'est testé que sur macOS : voir [`DEPENDANCES.md`](DEPENDANCES.md).

## Licences

- **Code** : EUPL-1.2 ([LICENSE](LICENSE))
- **Contenus des cadres** (dépôt aronde-metiers) : CC BY-SA 4.0
- **Fonte de marque** : Aspekta (Ivo Dolenc), SIL OFL-1.1
