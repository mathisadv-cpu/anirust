# AniRust

Découvrir et suivre ses animés sous Windows, dans une application native écrite en Rust. Pas de navigateur caché : ni Edge, ni WebView, ni Electron.

![Accueil](docs/accueil.png)

**[Télécharger AniRust-Setup.exe](https://github.com/mathisadv-cpu/anirust/releases/latest/download/AniRust-Setup.exe)** (Windows 10 ou 11, 64 bits, sans droits administrateur)

L'installateur n'est pas signé : Windows peut afficher « Windows a protégé votre ordinateur ». Cliquez sur « Informations complémentaires », puis « Exécuter quand même ».

## Ce que fait l'application

- **Fiches complètes** : notes MyAnimeList et AniList côte à côte, classement, bande-annonce, plateformes (Crunchyroll, Netflix…), personnages et doubleurs, génériques, avis, suites et recommandations.
- **Épisodes** : note de chaque épisode, date, épisodes hors histoire (filler) signalés.
- **Explorer** : recherche et filtres par genre, format, état, saison, année et note, ou un animé au hasard.
- **Calendrier** : les sorties de la semaine à l'heure locale.
- **Ma liste** : progression, note, favoris, notes personnelles, épisodes en retard. Import depuis MyAnimeList (pseudo ou fichier) et AniList, export XML et JSON.
- **Statistiques** : temps passé, répartition des notes, genres et studios.
- **Notifications** quand un nouvel épisode sort, tant que l'application est ouverte.
- **Mises à jour automatiques** : téléchargées en arrière-plan, contrôlées par empreinte SHA-256, installées à la fermeture.

Les pages déjà consultées restent lisibles hors connexion. Les résumés et les avis sont en anglais, comme chez leurs sources.

![Fiche](docs/fiche.png)
![Statistiques](docs/statistiques.png)

## Données

Le catalogue vient d'[AniList](https://anilist.co). Les notes, épisodes et avis MyAnimeList passent par [Tenrai](https://api.tenrai.org/documentation), avec [Jikan](https://jikan.moe) en secours. Aucun compte n'est nécessaire.

Votre liste reste sur votre PC, dans `%APPDATA%\AniRust`. La désinstallation ne l'efface pas.

AniRust est un projet personnel non officiel, sans lien avec MyAnimeList ni AniList. Les affiches et images appartiennent à leurs ayants droit.

## Compiler

```powershell
cargo test
cargo build --release
ISCC.exe installer\anirust.iss
```

`cargo test live -- --ignored` vérifie les vrais services. Pour publier, changez la version dans `Cargo.toml`, puis poussez le tag `vX.Y.Z` : GitHub Actions construit et publie l'installateur.

Licence MIT.
