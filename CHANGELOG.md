# Journal des modifications

Chaque version de Filon est décrite ici : ce qui est nouveau, ce qui change, ce qui est réparé. La même page est lisible dans l'application, menu Nouveautés.

## 0.1.1, 24 décembre 2026

### Réparé

- Un prix du kWh laissé vide était enregistré comme 0, ce qui faisait disparaître le coût de l'électricité. Filon demande maintenant une valeur, et le classement signale quand l'électricité n'est pas comptée.
- FiroPow n'est plus mesuré avec SRBMiner, qui ne donnait pas de résultat fiable pendant les essais.

## 0.1.0, 24 décembre 2026

Première version publique.

### Nouveau

- Mon filon : l'application reconnaît ta carte graphique, ton processeur et tes disques, puis classe tout ce qu'ils peuvent miner, électricité déduite.
- Catalogue de 528 cryptos minables et 143 algorithmes, avec les petites cryptos.
- 178 cartes graphiques NVIDIA, AMD et Intel et 1 535 processeurs, avec les hashrates publiés quand ils existent.
- Tris croissants et décroissants dans toutes les listes : rentabilité, revenu, nom, algorithme, puissance, consommation, revenu par watt, fiabilité, volume, délai de paiement.
- Benchmark sans pool ni portefeuille : Filon essaie chaque mineur compatible et garde le plus rapide sur ta machine.
- Hashrate et consommation personnels, à saisir pour n'importe quel algorithme.
- Minage depuis l'application vers ta propre adresse, avec le pool le plus utilisé, un autre pool ou un pool personnalisé.
- Paiement minimum en euros (ou dans ta devise) et délai pour l'atteindre, visibles directement dans le classement et pour chaque pool connu.
- Disques : revenu estimé de Chia et de Signa selon la capacité en To.
- Mineurs installés et mis à jour automatiquement depuis leur GitHub officiel, empreinte SHA-256 contrôlée. L'ancienne version reste en place si la nouvelle ne démarre pas.
- Exclusion Windows Defender en un clic, limitée au dossier des mineurs.
- Nouvelles versions de Filon signalées dans l'application, avec leurs notes.

### Limites connues

- Les cartes NVIDIA et Intel n'ont pas pu être testées en minage : seule une RX 9070 XT l'a été.
- Une partie des hashrates est estimée d'après des cartes voisines. Ils portent la mention « estimé ».
