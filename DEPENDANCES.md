# Dépendances

<!-- SPDX-FileCopyrightText: 2026 noesya -->
<!-- SPDX-License-Identifier: EUPL-1.2 -->

Aronde tient à un budget de dépendances minimal. Chaque crate directe est justifiée ici ; tout ce qui n'y figure pas a été écarté en écrivant soi-même la fonction ou en s'appuyant sur le système.

## Crates retenues

| Crate | Version | Rôle exact | Pourquoi elle, et pas une autre |
|---|---|---|---|
| `serde` | 1 (derive) | désérialisation stricte des recettes et cadres | l'écosystème standard ; sans elle, relire du TOML typé se réécrirait à la main |
| `toml` | 0.8 | lecture des `recipe.toml` et `framework.toml` | le format descriptif du projet ; parser du TOML à la main serait du code à maintenir pour rien |
| `serde_json` | 1, fonctionnalité `preserve_order` | fusion de `opencode.json` | la fusion doit conserver l'ordre des clés et compléter sans écraser ; `preserve_order` (IndexMap) le garantit — la `serde_json` par défaut (BTreeMap) réordonnerait le fichier de l'utilisateur |
| `eframe` (egui) | 0.38 | la fenêtre de l'app | 100 % Rust : un seul programme par système, compilable en croisé depuis un Mac (contrairement à Tauri, qui dépend de la vue web de chaque système) ; accessibilité par AccessKit. C'est de loin la plus grosse dépendance : le prix d'une app pour débutants |
| `egui_commonmark` | 0.27, sans fonctionnalité par défaut (seulement `pulldown_cmark`) | afficher les fiches LISEZMOI (titres, listes, tableaux) dans la fenêtre | les fiches sont en Markdown ; sans chargement d'images ni coloration syntaxique, elle n'ajoute que l'analyseur `pulldown-cmark` |
| `image` | 0.25, seulement `png` | lire le logo (`release/assets/logo.png`) affiché en tête de la fenêtre | déjà tirée par `eframe` (icône de fenêtre) : la déclarer ne compile rien de plus |

## Écartées, et pourquoi

- **`tauri`** (fenêtre en HTML) : plus libre graphiquement, mais il faut la vue web de chaque système à la compilation : la publication Linux et Windows depuis un Mac deviendrait très difficile.
- **`clap`** (interface ligne de commande) : quatre commandes fixes (`list`, `read`, `check`, `install`), deux drapeaux. ~80 lignes de `main.rs` suffisent ; une crate d'analyse d'arguments serait la dépendance la plus lourde du projet pour le plus petit service.
- **`reqwest` / `tokio`** (HTTP) : les requêtes sont rares et séquentielles ; le `curl` du système les porte, avec en-têtes et corps écrits dans des fichiers temporaires à droits 600 — ce qui garantit au passage qu'aucun secret n'apparaît dans la liste des processus. Un runtime asynchrone complet pour quatre appels API ne se justifie pas.
- **`keyring`** (trousseau) : les commandes système `security` (macOS), `secret-tool` (Linux) et le gestionnaire d'identifiants de Windows (PowerShell) font le même travail sans tirer de chaîne de dépendances ; l'écriture par l'entrée standard suffit à la garantie de sobriété demandée.
- **`chrono` / `time`** (horodatage) : deux dates et deux heures par exécution ; l'algorithme « civil from days » fait 20 lignes.
- **`anyhow` / `thiserror`** (erreurs) : les erreurs sont des messages en français destinés à l'utilisateur ; `Result<T, String>` dit exactement cela.
- **`dialoguer` / `inquire` (interactif)** : deux questions (confirmation, saisie masquée) ; dans la fenêtre, une boîte de dialogue ; dans le terminal, `stty -echo` et la lecture standard suffisent.
- **`termcolor` / `anstyle`** : sortie terminal sans couleur, pipeable, lisible partout (les couleurs sont dans la fenêtre).
- **`self_update`** (mise à jour du binaire) : la mise à jour au lancement se fait par le `curl` du système (archive de la plateforme, somme SHA-256 vérifiée dans `checksums.txt`, ancien binaire conservé, remplacement par `tar` / `Expand-Archive`) — la crate imposerait son format d'archive et son client HTTP pour un travail de quatre commandes système.

## Hors du binaire : chaîne de distribution

La diffusion se fait **en local, depuis un Mac**, par `release/release.sh` — pas de CI hébergée. Outils, tous installés hors du dépôt :

- `rustup` : cibles macOS (Silicon, Intel), Linux et Windows ;
- `zig` + `cargo-zigbuild` : compilation croisée vers Linux (glibc 2.17, amd64 et arm64) et Windows (`x86_64-pc-windows-gnu`) sans Docker ni machine virtuelle ;
- `sips` et `iconutil` (système) fabriquent les icônes, `codesign` signe l'app ad hoc (sans compte Apple), `hdiutil` (système) fabrique les DMG, `dpkg-deb` (Homebrew `dpkg`) les `.deb`, `zip` (système) les ZIP, `shasum` les sommes ;
- publication : GitHub CLI (`gh release create`, Homebrew `gh`), dépôt lu dans `src/forge.rs`.

L'app n'est ni signée par un compte Apple Developer ni notariée, ni signée pour Windows : au premier lancement, chaque système demande une confirmation, expliquée dans les LISEZMOI des paquets.

Limite assumée : les tests ne tournent que sur macOS ; le code Linux et Windows est compilé, pas exécuté (la fenêtre, les raccourcis Windows et l'entrée de menu Linux non plus). À vérifier à la main sur ces systèmes avant une version importante.

## Règle pour l'avenir

Toute nouvelle dépendance doit : être justifiée par un cas d'usage impossible à couvrir en quelques lignes de la bibliothèque standard, être sans transitive superflue, et figer sa version majeure ici.
