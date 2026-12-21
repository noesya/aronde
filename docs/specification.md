<!-- SPDX-FileCopyrightText: 2026 noesya -->
<!-- SPDX-License-Identifier: CC-BY-SA-4.0 -->

# Spécification des formats

Aronde est un moteur générique : il ne connaît aucun outil. Il exécute des étapes décrites dans des fichiers TOML — les **recettes** d'outils (`_tools/<id>/recipe.toml`) et les **cadres** métiers (`<id>/framework.toml`), rangés dans le dépôt [`aronde-metiers`](https://codeberg.org/noesya/aronde-metiers). Cette page spécifie ces formats et la sémantique exacte du moteur.

Convention du projet : le **code est en anglais** (moteur Rust, clés des fichiers TOML, variables de substitution, commandes du CLI) ; la **documentation est en français** (cette page, LISEZMOI, valeurs pédagogiques des recettes — les champs `explanation`, `summary`, `description`, `label`).

## Vue d'ensemble

Arborescence du dépôt `aronde-metiers` :

```
<id>/framework.toml                 un cadre métier (code/, strategie/…)
<id>/LISEZMOI.md                    fiche pédagogique
<id>/documents|rules/               contenus du métier
_tools/anythingllm/recipe.toml      recette générique de l'outil
_tools/opencode/recipe.toml
_tools/opencode/templates/*.json    modèles de fusion (templates)
```

Est un cadre tout dossier racine qui contient un `framework.toml`, sauf les dossiers techniques, dont le nom commence par `_` (comme `_tools/`) ou par `.` : un dossier sans ce fichier (un métier en cours d'écriture) n'est pas proposé.

Rien n'est embarqué dans le binaire : Aronde télécharge cette arborescence dans `~/.aronde/metiers` et la tient à jour (voir « Mise à jour des cadres métiers »). La variable d'environnement `ARONDE_SOURCES=/chemin/vers/sources` fait lire une autre arborescence à la place (développement sur un clone d'`aronde-metiers`, cadres maison) : il suffit de reproduire la structure ci-dessus.

## framework.toml

```toml
id = "strategie"          # identifiant (nom du dossier)
name = "Stratégie"       # affiché
summary = "…"             # une ligne, pour « aronde list »
description = "…"         # court paragraphe, affiché à l'installation
license = "CC BY-SA 4.0"  # licence des contenus du cadre

[tool]
id = "anythingllm"        # recette à utiliser (_tools/<id>/)

[tool.params]             # paramètres substitués : {{name}}, {{name_json}}…
workspace_name = "Stratégie — Aronde"
paths = ["{{home}}/…"]    # listes substituables : {{paths_as_json}}

[[tool.documents]]        # documents du métier, chemin relatif au cadre
title = "Méthode 1 — Cadrer le besoin"
path = "documents/1-cadrer-le-besoin.md"
```

Un document est exposé aux boucles (`for_each = "documents"`) avec ses champs `{{item.title}}`, `{{item.path}}` et son contenu chargé `{{item.content}}`.

## recipe.toml

```toml
tool = "anythingllm"     # identifiant (nom du dossier) — doit coller au cadre
name = "AnythingLLM"    # affiché
description = "…"

[prerequisite]            # optionnel : doit réussir, sinon rien ne s'exécute
command = "curl -fsS -o /dev/null http://127.0.0.1:3001/"
command_windows = "curl.exe -fsS -o NUL http://127.0.0.1:3001/"

[[steps]]
id = "workspace"                  # court, pour le journal
explanation = "…"                 # en français, affichée AVANT d'agir
only_if = "macos"                 # optionnel : macos | linux | windows
prerequisite = { … }              # optionnel : doit réussir pour agir
already = { … }                   # optionnel : si elle réussit, on saute
for_each = "documents"            # optionnel : boucle sur un paramètre-liste
[steps.action]                    # sans action : étape informative
type = "request"
url = "http://127.0.0.1:3001/api/v1/workspace/new"
method = "POST"                   # POST par défaut
headers = ["Authorization: Bearer {{keychain:anythingllm}}", "Content-Type: application/json"]
body = "{\"name\": \"{{workspace_name_json}}\"}"
[steps.action.extract]            # optionnel : tirer une valeur de la réponse
from = "workspace/slug"        # chemin JSON, segments séparés par « / »
into = "slug"                  # variable {{slug}} ou champ {{item.field}}
```

### Vérifications (`prerequisite`, `already`)

| Forme | Satisfaite si… |
|---|---|
| `command = "…"` | la commande shell renvoie 0 — **silencieuse** (sorties masquées) |
| `command` + `command_windows = "…"` | idem, la variante Windows (`findstr`, `%VAR%`…) remplace `command` sur Windows |
| `path = "…"` | le fichier (substitué, `~` dilaté) existe |
| `account = "…"` | une clé pour ce compte existe dans le trousseau |

`prerequisite` échoue → l'étape ne s'exécute pas. `already` réussit → l'étape est sautée (« déjà fait »). C'est le mécanisme d'idempotence : un deuxième passage ne fait rien.

Les commandes tournent dans `sh -c` sur Unix, `cmd /S /C` sur Windows ; les clés de trousseau arrivent par l'environnement (`$ARONDE_KEYCHAIN_ACCOUNT` / `%ARONDE_KEYCHAIN_ACCOUNT%`), jamais en argument. `{{system}}` vaut `macos`, `linux` ou `windows`.

### Actions

| `type` | Champs | Effet |
|---|---|---|
| `file` | `source`, `target` | écrit le modèle (cherché dans le dossier du cadre puis celui de l'outil), substitué, à la cible ; **identique ⇒ déjà conforme** |
| `command` | `command` (+ `command_windows`) | exécute en shell, sorties visibles |
| `request` | `url`, `method`, `headers`, `body`, `extract` | requête HTTP via le `curl` du système |
| `json_merge` | `source`, `target` | fusion profonde du JSON dans la cible (voir ci-dessous) ; **aucun changement ⇒ déjà conforme** |
| `keychain` | `account`, `label` | saisie masquée + enregistrement dans le trousseau (si absente) |

### Fusion JSON

Objets : fusion récursive, l'existant prime, ses clés gardent leur place, les nouvelles vont en fin. Listes : les éléments nouveaux sont ajoutés sans doublon. Scalaires : l'existant n'est jamais écrasé. La cible est **sauvegardée** avant modification, et si la fusion ne change rien, l'étape est « déjà conforme » (aucune écriture).

## Substitutions

| Motif | Valeur |
|---|---|
| `{{home}}` | dossier personnel |
| `{{system}}` | `macos` / `linux` / `windows` |
| `{{keychain:compte}}` | clé lue dans le trousseau (caviardée du journal) |
| `{{param}}`, `{{item.field}}` | paramètre du cadre / élément de boucle |
| `{{param_json}}`, `{{item.field_json}}` | idem, échappé pour corps JSON |
| `{{list_as_json}}` | liste sérialisée en tableau JSON |

Dans les commandes, une clé se référence par sa **variable d'environnement** : `"$ARONDE_KEYCHAIN_ANYTHINGLLM"`. Le moteur exporte ainsi toutes les clés déclarées par la recette (via une vérification ou une action `keychain`) : rien n'apparaît ni dans les arguments du processus, ni dans le journal.

## Sémantique du moteur

Pour chaque étape, dans l'ordre :

1. `only_if` ne correspond pas au système → ignorée ;
2. `prerequisite` échoue → **interruption** (les étapes suivantes ne s'exécutent pas ; les étapes déjà faites le restent) ;
3. `already` réussit → sautée, rien n'est refait ;
4. sans `action` → étape informative : l'explication est affichée ;
5. `for_each` → les points 2-3 sont réévalués **par élément** (`{{item.*}}` substitué), l'action aussi ;
6. l'action s'exécute ; un fichier modifié est d'abord copié en `<chemin>.aronde-<horodatage>`.

`--dry-run` : tout est décrit (substitué) et journalisé (mention `DRY RUN`), rien n'est exécuté. `--yes` confirme le départ sans question — mais **jamais** le remplacement d'une clé déjà présente dans le trousseau (demande manuelle, défaut : non).

Codes de retour : `0` complet ou vérifié conforme ; `1` incomplet (prérequis manquant, échec, interruption) ; `2` erreur d'usage.

## Journal

`~/.aronde/journal/AAAA-MM-JJ.log` (créé au besoin), une ligne par événement : `HH:MM:SS<TAB>cadre/outil<TAB>texte`. Horodatage UTC, calculé sans dépendance externe. Toute valeur de trousseau y est caviardée en `[keychain:compte]`.

## Trousseau du système

Service « aronde », un compte par outil (`anythingllm`, `scaleway`…). macOS : `security` (l'écriture passe par l'entrée standard de `security -i` pour rester hors de la liste des processus) ; Linux : `secret-tool` (valeur passée sur l'entrée standard) ; Windows : Gestionnaire d'identifiants (PasswordVault), piloté par un script PowerShell passé sur l'entrée standard de `powershell -Command -`. Toute écriture est **relue et comparée** avant d'être déclarée réussie. La saisie est masquée (`stty -echo` sur Unix, lecture touche à touche sans écho sur Windows), ou lue sur l'entrée standard sans terminal (script).

## Requêtes HTTP

Le `curl` du système (`-fsS`, connexion 5 s, maximum 120 s). En-têtes et corps sont écrits dans des fichiers temporaires à droits `600` sous `~/.aronde/tmp/`, passés par `-H @fichier` et `--data-binary @fichier`, puis effacés : un secret ne figure jamais dans la liste des processus. Une réponse non `2xx` interrompt l'installation avec le message de `curl`.

## Mise à jour au lancement

Délibérée et annoncée (aucune télémétrie : le seul appel réseau hors recettes est la consultation des versions publiées).

- **Cadence** : au plus une vérification par jour, mémorisée dans `~/.aronde/update.txt` (une date `AAAA-MM-JJ`). Échec réseau = silence, la commande demandée s'exécute.
- **Désactivation** : `ARONDE_NO_UPDATE=1`. En développement (binaire sous `target/`), aucune vérification.
- **Déroulé** : la dernière version est lue dans l'étiquette de la dernière version publiée sur Codeberg (`noesya/aronde`, API Forgejo) ; si elle est plus récente, l'archive de la plateforme (`aronde-vX-Y-Z-<système>-<arch>.tar.gz` ou `.zip`) est téléchargée, sa **somme SHA-256 comparée à `checksums.txt`**, l'archive extraite (`tar` / `Expand-Archive`) et le binaire remplacé — l'ancien est conservé en `aronde.aronde-<horodatage>`. La commande en cours continue en version locale ; la nouvelle prend effet au lancement suivant. Somme incorrecte = archive rejetée, Aronde continue.
- **Journal** : mises à jour et échecs consignés dans le journal (`aronde/update`), sans valeur secrète (il n'y en a pas).

`aronde version` affiche version, plateforme, état du mécanisme et origine des cadres métiers.

## Mise à jour des cadres métiers

Les cadres et recettes vivent dans `aronde-metiers` : ils évoluent sans publier de nouveau binaire.

- **Premier lancement** : la branche `main` est téléchargée (archive `.tar.gz` de Codeberg) dans `~/.aronde/metiers`. Sans réseau, Aronde le dit et réessaie au lancement suivant.
- **Ensuite** : au plus une vérification par jour (`~/.aronde/metiers-update.txt`) ; le dernier commit de `main` est comparé à celui de la copie (`~/.aronde/metiers/.aronde-commit`). S'il a changé, l'archive de ce commit est téléchargée, extraite à part, vérifiée (présence de `_tools/`) puis mise à la place de l'ancienne copie. Échec = l'ancienne copie reste.
- **Désactivation** : `ARONDE_NO_UPDATE=1` arrête le rafraîchissement (le premier téléchargement reste nécessaire) ; `ARONDE_SOURCES` remplace la copie.
- **Journal** : consigné sous `aronde/frameworks`.

## Recettes livrées (résumé)

- **AnythingLLM** (`strategie`) : API locale `http://127.0.0.1:3001/api/v1` ; clé au trousseau (compte `anythingllm`, validée par `GET /v1/auth`) ; espace créé par `POST /v1/workspace/new` (extraction de `workspace/slug`) ; consigne posée par `POST /v1/workspace/{slug}/update` (champ `openAiPrompt`, vérifiée par une marque) ; documents téléversés par `POST /v1/document/raw-text` (`textContent`, `metadata.title` requis, `addToWorkspaces` = slugs séparés par des virgules).
- **OpenCode** (`code`) : règles copiées vers `~/.config/opencode/aronde/` ; `instructions` et fournisseur `scaleway` (compatible OpenAI, clé en `{env:SCW_SECRET_KEY}`) fusionnés dans `opencode.json` ; clé Scaleway au trousseau.

## Écrire un cadre tiers

1. Dans un clone d'`aronde-metiers`, créer `<id>/` : `framework.toml`, `LISEZMOI.md`, contenus (Markdown, CC BY-SA 4.0 conseillé).
2. Réutiliser une recette existante ou en écrire une : chaque étape a son explication en français, son `already`, son prérequis.
3. Tester depuis ce clone : `ARONDE_SOURCES=. aronde list`, `check`, puis `install --dry-run`. Une fois poussé sur `main`, le cadre arrive chez tout le monde au lancement suivant.
