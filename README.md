<p align="center"><img src="assets/icon.svg" width="112" alt=""></p>
<h1 align="center">Filon</h1>
<p align="center">Trouve ce que ton PC a intérêt à miner, mesure-le pour de vrai, puis mine vers ton propre portefeuille.</p>
<p align="center"><a href="https://github.com/mathisadv-cpu/filon/releases/latest"><b>Télécharger pour Windows</b></a> · <a href="CHANGELOG.md">Nouveautés de chaque version</a></p>

![Le classement de Filon pour une RX 9070 XT](assets/filon.png)

## Ce que fait Filon

**Il reconnaît ton matériel.** Carte graphique, processeur et disques sont détectés au premier lancement. Le classement s'affiche tout de suite, électricité déduite.

**Il compare large.** 528 cryptos et 143 algorithmes, des plus connues aux plus petites. 178 cartes graphiques NVIDIA, AMD et Intel, 1 535 processeurs. Tout se trie dans les deux sens : rentabilité, algorithme, puissance, consommation, paiement minimum, fiabilité…

**Il mesure.** Le benchmark teste chaque mineur compatible, sans pool ni portefeuille, puis retient le plus rapide sur ta machine. Tu peux aussi saisir ton propre hashrate.

**Il mine.** Colle ton adresse, choisis le pool le plus utilisé, un autre, ou le tien. Les gains vont directement du pool à ton portefeuille. Filon ne prend aucune commission.

**Il montre ce qui bloque.** Le paiement minimum de chaque pool est affiché en euros avec le temps qu'il te faudra pour l'atteindre.

![Les pools d'une crypto avec leur paiement minimum](assets/pools.png)

## Installation

1. Télécharge le fichier `-setup.exe` de la [dernière version](https://github.com/mathisadv-cpu/filon/releases/latest) et lance-le. Aucun droit administrateur n'est nécessaire.
2. L'installateur n'est pas signé : Windows peut afficher « Windows a protégé votre ordinateur ». Clique sur Informations complémentaires, puis Exécuter quand même.
3. Avant de miner, ouvre Réglages et ajoute l'exclusion Windows Defender. Sans elle, Windows supprime souvent les mineurs.

Windows 10 ou 11, 64 bits.

## Comment les gains sont calculés

```
pièces par jour = ton hashrate ÷ hashrate du réseau × blocs par jour × récompense
net = pièces × prix − frais du mineur et du pool − électricité
```

Pour chaque crypto, Filon croise les sources disponibles et garde la médiane. L'indice de fiabilité, sur 100, baisse quand les sources se contredisent, quand le hashrate est estimé ou quand la crypto ne s'échange presque pas. Les cryptos les moins fiables sont masquées par défaut.

Données en direct : [WhatToMine](https://whattomine.com), [HeroMiners](https://herominers.com), [VeinPool](https://veinpool.fr), [rplant](https://pool.rplant.xyz), [2Miners](https://2miners.com), [Vipor](https://vipor.net), [SupportXMR](https://supportxmr.com), [MoneroOcean](https://moneroocean.stream), [SpaceFarmers](https://spacefarmers.io), [Signum](https://signum.network), [CoinGecko](https://www.coingecko.com), [NonKYC](https://nonkyc.io), [CoinPaprika](https://coinpaprika.com), [Frankfurter](https://frankfurter.dev). Hashrates publiés : WhatToMine, [hashrate.no](https://hashrate.no), [Kryptex](https://www.kryptex.com) et [XMRig](https://xmrig.com/benchmark).

Ces chiffres décrivent l'instant présent. Le cours et la difficulté changent tous les jours : ce n'est ni une promesse de gain ni un conseil financier.

## Sécurité

- **Les mineurs viennent de leur dépôt GitHub officiel** et se mettent à jour seuls. L'empreinte SHA-256 est contrôlée au téléchargement, puis avant chaque lancement. Une version qui ne démarre pas est écartée et l'ancienne reste en place.
- **L'exclusion Defender ne couvre qu'un dossier**, `%USERPROFILE%\Filon\mineurs`. Elle s'ajoute et se retire dans Réglages, avec l'accord de Windows. Ce dossier n'est plus analysé par l'antivirus : n'y mets rien d'autre.
- **Filon ne demande jamais de clé privée.** Tes adresses et réglages restent sur ton PC.
- Fermer Filon arrête aussitôt le minage.

| Mineur | Matériel | Frais | Essayé avec Filon |
|---|---|---|---|
| [BzMiner](https://github.com/bzminer/bzminer) | GPU | selon l'algorithme | oui, RX 9070 XT |
| [SRBMiner-MULTI](https://github.com/doktor83/SRBMiner-Multi) | GPU, CPU | selon l'algorithme | oui, Ryzen 9 5950X |
| [XMRig](https://github.com/xmrig/xmrig) | CPU | 1 % | oui, Ryzen 9 5950X |
| [lolMiner](https://github.com/Lolliedieb/lolMiner-releases) | GPU | selon l'algorithme | incompatible avec la RX 9070 XT d'essai |
| [WildRig Multi](https://github.com/andru-kun/wildrig-multi) | GPU | selon l'algorithme | incompatible avec la RX 9070 XT d'essai |
| [Rigel](https://github.com/rigelminer/rigel) | NVIDIA | selon l'algorithme | non |
| [OneZeroMiner](https://github.com/OneZeroMiner/onezerominer) | NVIDIA | selon l'algorithme | non |

Ces logiciels appartiennent à leurs auteurs, qui prélèvent leurs propres frais. Filon ne les redistribue pas.

## Disques durs

Filon estime ce que rapportent Chia et Signa selon ta capacité en To et décrit les autres projets de stockage. Il ne lance pas ce type de minage : chaque projet a son propre logiciel.

## Compiler

Il faut [Rust](https://rustup.rs), Node.js et les outils C++ de Visual Studio.

```powershell
cd src-tauri
cargo test --lib
npx @tauri-apps/cli@2 build
```

Le moteur est en Rust avec [Tauri 2](https://tauri.app), l'interface en HTML, CSS et JavaScript sans dépendance. Licence [MIT](LICENSE).
