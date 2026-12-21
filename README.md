<!-- SPDX-FileCopyrightText: 2026 noesya -->
<!-- SPDX-License-Identifier: EUPL-1.2 -->

<div align="center">
  <img src="release/assets/logo.svg" alt="Logo Aronde" width="240">
</div>

# Aronde

Installer, configurer et **vérifier** des outils d'IA souverains — local d'abord, repli sur un cloud souverain — **cadre métier par cadre métier**.

Aronde est **une app pour débutants** : on l'ouvre d'un double-clic, on choisit un métier, on lit sa fiche, on clique sur « Installer ». Chaque étape s'affiche avec son explication avant d'agir ; quand une clé d'accès est nécessaire, une fenêtre la demande et la range dans le trousseau du système. Le même programme reste utilisable en ligne de commande.

Le moteur ne connaît aucun outil : il exécute des étapes décrites dans des recettes TOML et des cadres métiers que l'on peut lire, relire, diffuser et adapter. Ce savoir-faire vit dans un dépôt à part, [**aronde-metiers**](https://github.com/noesya/aronde-metiers) (un dossier par métier : `code/`, `strategie/`…, et `_tools/` pour les recettes) ; Aronde le télécharge au premier lancement et le tient à jour. Tout ce qu'Aronde fait est expliqué en français avant d'être fait, journalisé, et vérifié : **un deuxième passage ne fait rien**.

## Installation

### Grand public — télécharger, double-cliquer

Les [versions publiées](https://github.com/noesya/aronde/releases) contiennent l'app pour chaque système ; la somme de contrôle de chaque fichier est dans `checksums.txt` :

- **macOS** (puce Apple ou Intel) : ouvrez l'image disque `.dmg` et glissez Aronde dans Applications ;
- **Windows** : dézippez l'archive et double-cliquez sur « Installer-Aronde.bat » : Aronde s'installe sans droits d'administrateur et apparaît dans le menu Démarrer et sur le Bureau ;
- **Linux** (Debian, Ubuntu…) : double-cliquez sur le paquet `.deb` : Aronde apparaît dans le menu des applications.

L'app n'est pas encore signée par Apple ni par Microsoft : au premier lancement, macOS demande de confirmer dans Réglages Système → Confidentialité et sécurité (« Ouvrir quand même »), Windows derrière « Informations complémentaires » → « Exécuter quand même ».

### Pour développer

```sh
cargo install --path .
```

ou `cargo build --release` puis utiliser `target/release/aronde`. Sans argument, `cargo run` ouvre la fenêtre.

En développement, `ARONDE_SCREENSHOT=ecran.png ARONDE_SCREEN=home` (ou `read:<cadre>`, `dry:<cadre>`) ouvre un écran, en enregistre l'image et quitte : de quoi vérifier l'interface sans personne devant (versions de développement seulement).

### Mise à jour automatique

Au lancement (au plus **une fois par jour**, pour ne pas ralentir chaque lancement), Aronde consulte les versions publiées. Si une nouvelle version existe, il le signale (en tête de l'accueil dans l'app), télécharge l'archive de sa plateforme, **vérifie sa somme SHA-256**, conserve l'ancien binaire (`aronde.aronde-<horodatage>`) et met le nouveau à sa place — l'app ou la commande en cours continue, la nouvelle version prend effet au lancement suivant. En cas d'échec réseau ou de somme incorrecte, Aronde continue avec sa version.

Désactivation : `ARONDE_NO_UPDATE=1`. Aucune vérification en développement (binaire sous `target/`). État : « À propos » dans l'app, ou `aronde version`.

### Cadres métiers

Au premier lancement, Aronde télécharge [aronde-metiers](https://github.com/noesya/aronde-metiers) dans `~/.aronde/metiers`, puis vérifie à chaque ouverture de l'app (une fois par jour au plus en ligne de commande, ou sur demande avec « Actualiser ») si la branche `main` a bougé : un nouveau cadre ou une règle corrigée arrive sans nouvelle version du binaire. Pour travailler sur un clone local :

```sh
ARONDE_SOURCES=../aronde-metiers cargo run            # l'app
ARONDE_SOURCES=../aronde-metiers cargo run -- list    # la ligne de commande
```

### Convention de langage

Le **code est en anglais** (moteur Rust, clés des fichiers TOML, variables `{{…}}`, commandes du CLI : `list`, `read`, `check`, `install`, `version`, `help`) ; la **documentation est en français** (LISEZMOI, spécification, valeurs pédagogiques des recettes), comme **tout ce que voit l'utilisateur** (fenêtre, messages du moteur).

## Utilisation

Ouvrez l'app : elle présente les métiers en cartes, avec leur état sur votre machine (« À installer », « Installé », « Outil manquant » quand l'outil n'est pas installé ou pas ouvert). « Découvrir » affiche la fiche du métier ; « Installer » déroule les étapes ; « Ouvrir » lance l'outil du métier (AnythingLLM, OpenCode dans un terminal…), comme sa recette le décrit ; « Voir ce qui serait fait, sans rien modifier » fait une simulation.

En ligne de commande (dans un terminal ; sous macOS, le programme est `/Applications/Aronde.app/Contents/MacOS/aronde`) :

```text
aronde                            ouvrir l'app
aronde list                       cadres métiers disponibles
aronde read <cadre>               fiche pédagogique du cadre (LISEZMOI)
aronde check [<cadre>]            état, étape par étape
aronde open <cadre>               ouvrir l'outil du cadre
aronde install <cadre>            installer et configurer
      [--dry-run]                   tout voir, ne rien modifier
      [--yes]                       ne pas demander confirmation
aronde version                    version, plateforme, état de la mise à jour
```

## Métiers

Les métiers disponibles, leurs fiches et leurs recettes sont décrits dans le dépôt [aronde-metiers](https://github.com/noesya/aronde-metiers), et présentés dans l'app.

## Ce que garantit le moteur

1. **Expliquer avant d'agir** — chaque étape porte son explication en français.
2. **Ne faire que ce qui manque** — on vérifie d'abord ; ce qui est déjà en place n'est pas retouché.
3. **Sauvegarder avant de modifier** — toute cible modifiée est copiée en `<chemin>.aronde-<horodatage>`.
4. **Journaliser** — chaque action (y compris les simulations) est consignée dans `~/.aronde/journal/`.
5. **Protéger les clés** — les clés d'API vivent dans le trousseau du système, passent aux commandes par l'environnement, ne sont jamais affichées ni journalisées.

## Documentation

- Formats des recettes et des cadres, sémantique du moteur : [`docs/specification.md`](docs/specification.md)
- Dépendances (minimales, chacune justifiée) : [`DEPENDANCES.md`](DEPENDANCES.md)
- Icône de l'app : `release/assets/icone-app.svg`, exportée en `release/assets/icone-app.png` (1024 px) ; les scripts de publication en tirent toutes les tailles

## Structure

```
src/                    moteur Rust (gui.rs : la fenêtre ; ui.rs : ce que le moteur
                        attend de la fenêtre ou du terminal ; forge.rs : adresses GitHub ;
                        catalog.rs : copie locale d'aronde-metiers)
release/                tout ce qui sert à publier une version :
  release.sh            construction et publication, en local
  assets/               logo, icônes, fonte (la fonte et l'icône sont aussi
                        embarquées dans l'app)
  platforms/            ce qui est propre à chaque système :
    macos/              Info.plist, LISEZMOI, package.sh (Aronde.app et son DMG)
    windows/            installateur (raccourcis, icône), LISEZMOI
    linux/              raccourci .desktop du menu des applications
  dist/, target/        paquets produits et compilations de publication
                        (ignorés par git)
docs/specification.md   spécification des formats et du moteur
```

Recettes et cadres : dépôt [aronde-metiers](https://github.com/noesya/aronde-metiers).

## Publier une version

Tout se fait en local, depuis un Mac (pas de CI hébergée). Une fois pour toutes :

```sh
brew install rustup zig dpkg gh && rustup-init -y
cargo install --locked cargo-zigbuild
```

Puis, à chaque version : mettre à jour `version` dans `Cargo.toml`, committer, et

```sh
release/release.sh
```

construit et teste, puis range dans `release/dist/` les DMG puce Apple et Intel (avec `Aronde.app` et son icône), le ZIP Windows avec son installateur et son icône, les `.deb` amd64 et arm64 (avec entrée de menu), les archives binaires (lues par la mise à jour automatique) et `checksums.txt`. Pour publier : committer et pousser sur `main`, puis

```sh
release/release.sh --publish
```

qui vérifie que l'arbre est propre et que `HEAD` est sur `origin/main`, construit, crée l'étiquette `vX.Y.Z` sur `HEAD` et la pousse (si elle existe déjà, elle doit pointer sur `HEAD`), puis crée la version sur GitHub (avec le GitHub CLI, `gh auth login` une fois) et y dépose tous les fichiers. Une version déjà publiée n'est jamais écrasée : changez `version` dans `Cargo.toml`. Le code Linux et Windows est compilé par compilation croisée mais n'est testé que sur macOS : voir [`DEPENDANCES.md`](DEPENDANCES.md).

## Licences

- **Code** : EUPL-1.2 ([LICENSE](LICENSE))
- **Contenus des cadres** (dépôt aronde-metiers) : CC BY-SA 4.0
- **Fonte de marque** : Aspekta (Ivo Dolenc), SIL OFL-1.1, embarquée dans l'app (`release/assets/fonts/`)
