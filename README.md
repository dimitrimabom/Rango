<p align="center"><img src="brand/banniere.png" alt="Rango : voyez ce qui remplit votre PC, faites de la place"></p>

# Rango

**Rango montre ce qui remplit votre PC Windows, le nettoie, retire les doublons et range vos fichiers.**
Il est gratuit, en français et en anglais, et ne modifie rien sans votre accord.

### Télécharger : [Windows 64 bits](https://github.com/dimitrimabom/Rango/releases/latest/download/Rango-Setup-64bits.exe) · [Windows 32 bits](https://github.com/dimitrimabom/Rango/releases/latest/download/Rango-Setup-32bits.exe)

Windows 10 (version 1809 ou plus) ou Windows 11. La plupart des PC sont en 64 bits. Un doute ? Le [fichier pour tous les PC](https://github.com/dimitrimabom/Rango/releases/latest/download/Rango-Setup.exe) choisit tout seul. [Présentation](https://dimitrimabom.github.io/Rango/) ([English](https://dimitrimabom.github.io/Rango/?lang=en)) · [Toutes les versions](https://github.com/dimitrimabom/Rango/releases)

> 🇬🇧 *Rango is a free Windows app that shows what fills your disk, cleans it, removes duplicate files and tidies loose ones. The app is in English and French. [Read more in English](https://dimitrimabom.github.io/Rango/?lang=en).*

## Ce que fait Rango

![1. Nettoyez ce qui se recrée tout seul](docs/images/nettoyer.png)

![2. Gardez un exemplaire, retirez les copies](docs/images/doublons.png)

![3. Remettez les fichiers à leur place](docs/images/ranger.png)

*Les fichiers visibles sur ces images sont des exemples.*

Il montre aussi vos fichiers les plus lourds, garde l’historique de ce qu’il a fait, et suit la langue et le thème clair ou sombre de Windows. Les deux se choisissent aussi dans les réglages.

## Vos fichiers sont protégés

- **Rien ne part tout seul.** L’analyse ne fait que lire. Chaque action attend votre accord.
- **Vos dossiers exclus ne sont jamais ouverts.** Vous les choisissez au premier lancement.
- **Les doublons et les restes d’installation vont à la Corbeille.** Les doublons se restaurent depuis l’historique tant qu’elle n’est pas vidée.
- **Un rangement s’annule** depuis l’historique, et ne remplace jamais un fichier existant.
- **Les fichiers utilisés par vos montages vidéo restent en place**, ainsi que votre fond d’écran.
- **Rien n’est envoyé sur Internet.** Tout reste sur votre PC.

À savoir : les caches, les rendus de montage et les fichiers temporaires sont **effacés directement**, sans passer par la Corbeille. Rango vous le rappelle avant de commencer.

## Installer

1. Téléchargez la version de votre Windows, puis ouvrez le fichier. Il ne demande pas de droits d’administrateur.
2. Windows peut afficher « Windows a protégé votre ordinateur », car Rango est nouveau et n’a pas encore de signature payante. Cliquez sur **Informations complémentaires**, puis sur **Exécuter quand même**.
3. Choisissez les dossiers à ne pas toucher, puis lancez l’analyse. La première prend une à quelques minutes, les suivantes quelques secondes.

L’empreinte SHA-256 du fichier est dans les notes de chaque version. Pour désinstaller Rango : Paramètres, Applications.

## Vous testez Rango ?

C’est une version jeune. Regardez bien la liste avant de confirmer un nettoyage, et [dites ce qui ne va pas ou ce qui manque](https://github.com/dimitrimabom/Rango/issues/new/choose). Une capture d’écran aide beaucoup.

## Pour les développeurs

Rango est écrit en Rust, avec [Slint](https://slint.dev/) pour l’interface.

- `src/engine/` : le moteur. `clean.rs` contient la liste fermée de ce qui peut être nettoyé, `tests.rs` les essais sur un faux disque.
- `ui/` : le dessin des écrans. `src/ui.rs` : ce que montre chaque écran et ce que fait chaque bouton.
- `src/shell.rs` : dialogues, ouverture des fichiers, aperçus. `src/frame.rs` : la fenêtre.
- `vendor/femtovg` : le moteur de dessin, modifié pour ouvrir plus vite.

```sh
cargo test                 # les essais
cargo run --release        # lancer Rango
sh setup/construire.sh     # l'installateur, 64 et 32 bits (Git Bash et Inno Setup 6.7)
```

Avec `--features essai`, absent de la version livrée, `rango.exe --capture <dossier> <clair|sombre|clair-en|sombre-en>` photographie les écrans avec des données d’exemple, et `rango.exe --moteur <rapport.txt> [dossiers exclus]` lit le vrai disque sans rien modifier. La variable `RANGO_DATA` change le dossier des réglages.

## Licence

[MIT](LICENSE). Interface construite avec Slint, sous sa licence gratuite. Police [Schibsted Grotesk](ui/fonts/OFL.txt) (OFL). femtovg (MIT ou Apache 2.0).

---

<p>
  Développé par<br><br>
  <a href="https://www.altplus.dev/">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="brand/altplus-logo-dark.svg">
      <img src="brand/altplus-logo.svg" alt="altplus" width="140">
    </picture>
  </a>
</p>
