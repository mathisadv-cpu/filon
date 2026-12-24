'use strict';
const invoke = (c, a) => window.__TAURI__.core.invoke(c, a);
const $ = s => document.querySelector(s);
let D, M = { fx: { USD: 1 }, storage: {}, sources: {}, at: 0 }, S, page = 'filon', tick = 0;
const C = {}; // pièces par identifiant

// ---------- outils
function h(tag, attrs, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null || v === false) continue;
    if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (k === 'class') e.className = v;
    else if (k === 'value') e.value = v;
    else if (k === 'checked' || k === 'disabled' || k === 'selected') e[k] = !!v;
    else if (k === 'style') e.style.cssText = v;
    else e.setAttribute(k, v === true ? '' : v);
  }
  for (const c of kids.flat(3)) if (c != null && c !== false) e.append(c instanceof Node ? c : String(c));
  if (tag === 'select' && attrs && attrs.value != null) e.value = attrs.value;
  return e;
}
const nf = (x, d = 2) => x.toLocaleString('fr-FR', { minimumFractionDigits: d, maximumFractionDigits: d });
function money(usd, signe) {
  const cur = S.currency, v = usd * (M.fx[cur] || 1), a = Math.abs(v);
  if (a >= 1e5) return new Intl.NumberFormat('fr-FR', { style: 'currency', currency: cur, notation: 'compact', maximumFractionDigits: 1 }).format(v);
  const d = a >= 1000 ? 0 : a >= 0.1 || a === 0 ? 2 : a >= 0.001 ? 3 : Math.min(12, 1 - Math.floor(Math.log10(a)));
  const t = v.toLocaleString('fr-FR', { style: 'currency', currency: cur, minimumFractionDigits: Math.min(a >= 1000 ? 0 : 2, d), maximumFractionDigits: d });
  return signe && v > 0 ? '+' + t : t;
}
const PFX = ['', 'k', 'M', 'G', 'T', 'P', 'E', 'Z'];
function hash(v, unit = 'H/s') {
  if (!v) return '–';
  let i = 0;
  while (v >= 1000 && i < 7) { v /= 1000; i++; }
  return nf(v, v >= 100 ? 0 : v >= 10 ? 1 : 2) + ' ' + PFX[i] + unit;
}
function qty(x) { return x >= 1000 ? nf(x, 0) : x >= 1 ? nf(x, 2) : x > 0 ? x.toLocaleString('fr-FR', { maximumSignificantDigits: 3, maximumFractionDigits: 12 }) : '0'; }
function duree(j) { return j < 1 / 24 ? 'moins d’une heure' : j < 1 ? Math.round(j * 24) + ' h' : j < 60 ? Math.round(j) + ' j' : j < 730 ? Math.round(j / 30) + ' mois' : Math.round(j / 365) + ' ans'; }
function marche(s) { const m = Math.floor(s / 60); return m < 60 ? `${m} min` : `${Math.floor(m / 60)} h ${String(m % 60).padStart(2, '0')}`; }
function ilya(t) { const s = Date.now() / 1000 - t; return s < 90 ? 'à l’instant' : s < 5400 ? `il y a ${Math.round(s / 60)} min` : s < 129600 ? `il y a ${Math.round(s / 3600)} h` : 'le ' + new Date(t * 1000).toLocaleDateString('fr-FR'); }
let tt;
function toast(m) { const t = $('#toast'); t.textContent = m; t.classList.add('vu'); clearTimeout(tt); tt = setTimeout(() => t.classList.remove('vu'), 6000); }
const DEF = 'Windows Defender a bloqué ce mineur. Ajoute l’exclusion dans Réglages, puis réessaie.';
const err = e => { const s = String(e); toast(s.includes('DEFENDER') ? DEF : s); };
async function act(btn, f) { btn.disabled = true; try { return await f(); } catch (e) { err(e); } finally { btn.disabled = false; } }
const B = (t, on, cls = '') => h('button', { class: 'b ' + cls, onclick: e => act(e.currentTarget, on) }, t);
const ext = (url, t) => h('button', { class: 'lien', onclick: () => invoke('open', { target: url }).catch(err) }, t);
const mem = { get: (k, d) => { try { return JSON.parse(localStorage[k]) ?? d; } catch { return d; } }, set: (k, v) => { localStorage[k] = JSON.stringify(v); } };
const algoName = a => (D.algos[a] || {}).label || a;
const norm = s => s.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '');

// ---------- tri commun à toutes les listes
/** cols : {clé: [libellé, valeur(ligne), 'desc'|'asc']} ; les valeurs absentes restent en bas. */
function sorter(id, cols, def, redraw) {
  const st = mem.get('tri-' + id, { k: def, d: cols[def][2] });
  if (!cols[st.k]) { st.k = def; st.d = cols[def][2]; }
  const set = (k, d) => { st.k = k; st.d = d; mem.set('tri-' + id, st); sync(); redraw(); };
  const sel = h('select', { 'aria-label': 'Trier par', onchange: e => set(e.target.value, cols[e.target.value][2]) },
    Object.entries(cols).map(([k, c]) => h('option', { value: k }, c[0])));
  const dir = h('button', { class: 'b', onclick: () => set(st.k, st.d === 'asc' ? 'desc' : 'asc') });
  const sync = () => { sel.value = st.k; dir.textContent = st.d === 'asc' ? '↑ Croissant' : '↓ Décroissant'; };
  sync();
  return {
    ui: h('div', { class: 'rang' }, h('span', { class: 'doux' }, 'Trier par'), sel, dir),
    apply(rows) {
      const f = cols[st.k][1], s = st.d === 'asc' ? 1 : -1;
      const nul = v => v == null || v === '' || Number.isNaN(v);
      return [...rows].sort((a, b) => {
        const x = f(a), y = f(b);
        if (nul(x) || nul(y)) return nul(x) - nul(y);
        return s * (typeof x === 'string' ? x.localeCompare(y, 'fr', { numeric: true }) : x - y);
      });
    },
    th(k, t, cls) {
      const on = st.k === k;
      return h('th', { class: cls, 'aria-sort': on ? (st.d === 'asc' ? 'ascending' : 'descending') : null },
        h('button', { onclick: () => set(k, on ? (st.d === 'asc' ? 'desc' : 'asc') : cols[k][2]) }, t, on ? (st.d === 'asc' ? ' ↑' : ' ↓') : ''));
    },
  };
}

function fiab(t) {
  const [l, k] = t >= 75 ? ['Bonne', 'var(--malachite)'] : t >= 50 ? ['Moyenne', 'var(--or)'] : ['Faible', 'var(--perte)'];
  return h('span', { class: 'fiab', style: '--k:' + k, title: `Indice de fiabilité : ${t} sur 100` }, `${l} ${t}`);
}
function forage(r, max) {
  const p = x => (100 * Math.max(0, x) / max).toFixed(2) + '%';
  const e = Math.min(r.cost, r.revenue);
  return h('div', { class: 'forage', role: 'img', 'aria-label': `Revenu ${money(r.revenue)}, électricité ${money(r.cost)}`, title: `Revenu ${money(r.revenue)} · électricité ${money(r.cost)} · net ${money(r.profit, true)} par jour` },
    h('i', { class: 'elec', style: `width:${p(e)}` }),
    r.revenue > r.cost ? h('i', { class: 'net', style: `left:calc(${p(e)} + 2px);width:${p(r.revenue - r.cost)}` })
      : h('i', { class: 'manque', style: `left:calc(${p(e)} + 2px);width:${p(r.cost - r.revenue)}` }));
}
const legende = () => h('div', { class: 'legende' },
  h('span', { style: '--k:var(--encre2)' }, 'part payée en électricité'), h('span', { style: '--k:var(--or)' }, 'gain net'),
  h('span', { style: '--k:none;--kb:1px dashed var(--perte)' }, 'ce qui manque pour couvrir l’électricité'));

const minUsd = r => r.pool && r.pool.min > 0 ? r.pool.min * r.price : null;
const RCOLS = {
  profit: ['Rentabilité nette', r => r.profit, 'desc'], revenue: ['Revenu brut', r => r.revenue, 'desc'],
  name: ['Nom', r => r.name, 'asc'], algo: ['Algorithme', r => r.algo_label, 'asc'],
  hr: ['Puissance (hashrate)', r => r.hr, 'desc'], watts: ['Consommation', r => r.watts, 'asc'],
  eff: ['Revenu par watt', r => r.revenue / r.watts, 'desc'], trust: ['Fiabilité', r => r.trust, 'desc'],
  volume: ['Volume échangé', r => r.volume, 'desc'], pmin: ['Paiement minimum', minUsd, 'asc'], payout: ['Délai du 1er paiement', r => r.payout_days, 'asc'],
};
const KIND = { mesure: 'mesuré', manuel: 'saisi', public: 'publié', estime: 'estimé' };

/** Classement complet d'un matériel. */
async function ranking(kind, id, { mine } = {}) {
  const rows = await invoke('rank', { kind, id });
  const box = h('div');
  let safe = mem.get('fiables', true), q = '', al = '';
  const top = rows.find(r => r.trust >= 50 && r.minable) || rows.find(r => r.trust >= 50) || rows[0];
  if (top) {
    const pos = top.profit > 0;
    box.append(h('section', { class: 'bloc filon' + (pos ? '' : ' sec') },
      h('div', {},
        h('p', { class: 'doux' }, pos ? 'Le meilleur filon que Filon sait miner en ce moment' : 'Aucun filon ne couvre ton électricité. Le moins déficitaire'),
        h('div', { class: 'gros' }, `${top.name} `, h('span', { class: pos ? 'gain num' : 'perte num' }, money(top.profit, true)), h('span', { class: 'doux', style: 'font-size:18px' }, ' net par jour')),
        h('p', { class: 'doux', style: 'margin-top:8px' }, `${money(top.revenue)} de revenu, ${money(top.cost)} d’électricité, ${hash(top.hr, top.unit)} à ${nf(top.watts, 0)} W. Soit ${money(top.profit * 30, true)} sur 30 jours aux cours actuels.`)),
      h('div', { class: 'actions' },
        mine && top.minable && B(`Miner ${top.sym}`, () => openCoin(top.coin, kind), 'fort'),
        B('Voir le détail', () => openCoin(top.coin, kind, top)))));
  } else {
    box.append(h('div', { class: 'bloc' }, 'Aucun hashrate connu pour ce matériel. Lance un benchmark, ou saisis le tien depuis la fiche d’une crypto.'));
    return box;
  }
  const out = h('div');
  const so = sorter('classement', RCOLS, 'profit', draw);
  const algos = [...new Map(rows.map(r => [r.algo, r.algo_label]))].sort((a, b) => a[1].localeCompare(b[1]));
  const max = Math.max(...rows.map(r => Math.max(r.revenue, r.cost)));
  function draw() {
    const l = so.apply(rows.filter(r => (!safe || r.trust >= 50) && (!al || r.algo === al) && (!q || norm(r.name + r.sym + r.algo_label).includes(q))));
    const hid = rows.filter(r => r.trust < 50).length;
    out.replaceChildren(
      h('div', { class: 'table' }, h('table', {},
        h('thead', {}, h('tr', {}, so.th('name', 'Crypto'), so.th('algo', 'Algorithme'), so.th('hr', 'Hashrate', 'd'), so.th('watts', 'Conso', 'd opt'),
          h('th', { class: 'opt2' }, 'Revenu et électricité'), so.th('revenue', 'Revenu / jour', 'd'), so.th('profit', 'Net / jour', 'd'), so.th('pmin', 'Paiement min.', 'd'), so.th('trust', 'Fiabilité'))),
        h('tbody', {}, l.map(r => h('tr', { class: 'clic', onclick: () => openCoin(r.coin, kind, r) },
          h('td', {}, h('button', { class: 'lien' }, r.name), h('span', { class: 'sous' }, r.sym)),
          h('td', {}, r.algo_label),
          h('td', { class: 'd num' }, hash(r.hr, r.unit), h('span', { class: 'sous' }, KIND[r.hr_kind])),
          h('td', { class: 'd num opt' }, nf(r.watts, 0) + ' W'),
          h('td', { class: 'opt2' }, forage(r, max)),
          h('td', { class: 'd num' }, money(r.revenue)),
          h('td', { class: 'd num ' + (r.profit > 0 ? 'gain' : 'perte') }, money(r.profit, true)),
          h('td', { class: 'd num', title: r.pool ? `Chez ${r.pool.name}` : '' }, minUsd(r) != null ? [money(minUsd(r)), h('span', { class: 'sous' + (r.payout_days > 30 ? ' perte' : '') }, duree(r.payout_days))] : '–'),
          h('td', {}, fiab(r.trust))))))),
      !l.length ? h('p', { class: 'doux', style: 'padding:12px' }, 'Aucune crypto ne correspond à ces filtres.') : '',
      h('p', { class: 'doux petit', style: 'margin-top:10px' }, `${l.length} cryptos affichées. `, safe && hid ? `${hid} masquée${hid > 1 ? 's' : ''} : presque pas échangées ou données contradictoires.` : ''));
  }
  draw();
  box.append(h('div', { class: 'rang', style: 'margin-bottom:12px' }, so.ui,
    h('select', { 'aria-label': 'Filtrer par algorithme', onchange: e => { al = e.target.value; draw(); } }, h('option', { value: '' }, 'Tous les algorithmes'), algos.map(a => h('option', { value: a[0] }, a[1]))),
    h('input', { type: 'search', placeholder: 'Chercher une crypto', 'aria-label': 'Chercher une crypto', oninput: e => { q = norm(e.target.value); draw(); } }),
    h('label', { class: 'coche' }, h('input', { type: 'checkbox', checked: safe, onchange: e => { safe = e.target.checked; mem.set('fiables', safe); draw(); } }), 'Masquer les peu fiables')),
    out, h('div', { style: 'margin-top:10px' }, legende()));
  return box;
}

// ---------- pages
const head = (t, p, ...right) => h('div', { class: 'entete' }, h('div', {}, h('h1', {}, t), p && h('p', { class: 'doux' }, p)), h('div', { class: 'rang' }, right));
const tabs = (o, cur, on) => h('div', { class: 'onglets' }, o.map(([k, t]) => h('button', { 'aria-pressed': String(k === cur), onclick: () => on(k) }, t)));
let dash = 'gpu';
const fam = k => ({ gpu: 'var(--malachite)', cpu: 'var(--azurite)', disk: 'var(--amethyste)' })[k] || 'var(--malachite)';

function devSelect(kind) {
  const l = D[kind + 's'], v = [...new Set(l.map(d => d.vendor))];
  return h('select', { 'aria-label': kind === 'gpu' ? 'Carte graphique' : 'Processeur', value: S[kind] || '', onchange: async e => { try { S = await invoke('set_device', { kind, id: e.target.value }); go(); } catch (x) { err(x); } } },
    !S[kind] && h('option', { value: '' }, 'Choisir…'),
    v.map(x => h('optgroup', { label: VEND[x] || x }, l.filter(d => d.vendor === x).map(d => h('option', { value: d.id }, d.name)))));
}
const VEND = { nvidia: 'NVIDIA', amd: 'AMD', intel: 'Intel', apple: 'Apple', arm: 'ARM', autre: 'Autres' };

const P = {
  async filon() {
    const hw = D.hardware, el = [];
    el.push(head('Mon filon', `Cours et réseaux relevés ${ilya(M.at)}, ${S.kwh ? `électricité à ${nf(S.kwh)} ${S.currency} le kWh` : 'électricité non comptée (prix du kWh à 0 dans Réglages)'}.`,
      B('Actualiser les cours', async () => { await refresh(); toast('Cours à jour.'); go(); })));
    const know = dash === 'gpu' ? hw.gpus.find(g => g.id) || hw.gpus[0] : hw.cpu;
    el.push(h('div', { class: 'rang', style: 'margin-bottom:18px' }, tabs([['gpu', 'Carte graphique'], ['cpu', 'Processeur'], ['disk', 'Disques']], dash, k => { dash = k; go(); }),
      dash !== 'disk' && devSelect(dash),
      dash !== 'disk' && h('span', { class: 'doux petit' }, know ? (S[dash] && S[dash] === know.id ? 'Détecté sur ce PC' : `Détecté sur ce PC : ${know.name}`) : 'Aucune carte détectée')));
    if (dash === 'disk') el.push(disks());
    else if (S[dash]) el.push(await ranking(dash, S[dash], { mine: true }));
    else el.push(h('div', { class: 'bloc' }, 'Choisis ton matériel dans la liste ci-dessus.'));
    return el;
  },
  gpu: () => devices('gpu'), cpu: () => devices('cpu'),
  disk: () => [head('Disques', 'Ce que rapporte l’espace libre de tes SSD et disques durs.'), disks()],
  coins: coinsPage, bench: benchPage, mine: minePage, wallets: walletsPage, prefs: prefsPage, news: newsPage,
};

let vendor = { gpu: null, cpu: null }, dev = null;
async function devices(kind) {
  if (dev && dev.kind === kind) {
    const d = D[kind + 's'].find(x => x.id === dev.id);
    return [head(d.name, [VEND[d.vendor] || d.vendor, d.arch, d.vram && d.vram + ' Go', d.threads && d.threads + ' fils d’exécution', d.released].filter(Boolean).join(', '),
      B('Retour à la liste', () => { dev = null; go(); }),
      S[kind] === d.id ? h('span', { class: 'doux' }, 'C’est ton matériel actuel') : B('Utiliser ce matériel', async () => { S = await invoke('set_device', { kind, id: d.id }); dev = null; dash = kind; go('filon'); }, 'fort')),
    await ranking(kind, d.id, { mine: S[kind] === d.id })];
  }
  const best = Object.fromEntries((await invoke('best_all', { kind })).map(x => [x.id, x]));
  const all = D[kind + 's'], vs = [...new Set(all.map(d => d.vendor))].sort((a, b) => ['nvidia', 'amd', 'intel', 'autre'].indexOf(a) - ['nvidia', 'amd', 'intel', 'autre'].indexOf(b));
  vendor[kind] = vendor[kind] || (all.find(d => d.id === S[kind]) || {}).vendor || vs[0];
  const g = f => d => best[d.id] && best[d.id][f];
  let q = '', n = 100;
  const out = h('div');
  const so = sorter('mat-' + kind, {
    profit: ['Rentabilité nette', g('profit'), 'desc'], revenue: ['Revenu brut', g('revenue'), 'desc'], name: ['Nom', d => d.name, 'asc'],
    algo: ['Algorithme conseillé', g('algo_label'), 'asc'], hr: ['Puissance (hashrate)', g('hr'), 'desc'], watts: ['Consommation', g('watts'), 'asc'],
    ...(kind === 'gpu' ? { vram: ['Mémoire', d => d.vram, 'desc'] } : { vram: ['Fils d’exécution', d => d.threads, 'desc'] }), trust: ['Fiabilité', g('trust'), 'desc'],
  }, 'profit', draw);
  function draw() {
    const l = so.apply(all.filter(d => d.vendor === vendor[kind] && (!q || norm(d.name).includes(q))));
    out.replaceChildren(h('div', { class: 'table' }, h('table', {},
      h('thead', {}, h('tr', {}, so.th('name', 'Modèle'), so.th('vram', kind === 'gpu' ? 'Mémoire' : 'Fils', 'd'), so.th('algo', 'À miner'), so.th('hr', 'Hashrate', 'd'), so.th('watts', 'Conso', 'd opt'), so.th('revenue', 'Revenu / jour', 'd'), so.th('profit', 'Net / jour', 'd'), so.th('trust', 'Fiabilité'))),
      h('tbody', {}, l.slice(0, n).map(d => { const b = best[d.id]; return h('tr', { class: 'clic', onclick: () => { dev = { kind, id: d.id }; go(); } },
        h('td', {}, h('button', { class: 'lien' }, d.name), d.id === S[kind] && h('span', { class: 'sous' }, 'Ton matériel')),
        h('td', { class: 'd num' }, kind === 'gpu' ? (d.vram ? d.vram + ' Go' : '–') : d.threads || '–'),
        b ? [h('td', {}, C[b.coin].name, h('span', { class: 'sous' }, b.algo_label)), h('td', { class: 'd num' }, hash(b.hr, b.unit)), h('td', { class: 'd num opt' }, nf(b.watts, 0) + ' W'),
          h('td', { class: 'd num' }, money(b.revenue)), h('td', { class: 'd num ' + (b.profit > 0 ? 'gain' : 'perte') }, money(b.profit, true)), h('td', {}, fiab(b.trust))]
          : h('td', { colspan: 6, class: 'doux' }, 'Pas de mesure publique : un benchmark est nécessaire')); })))),
      h('div', { class: 'rang', style: 'margin-top:10px' }, h('span', { class: 'doux petit' }, `${Math.min(n, l.length)} modèles affichés sur ${l.length}`), l.length > n && B('En afficher plus', () => { n += 200; draw(); })));
  }
  draw();
  return [head(kind === 'gpu' ? 'Cartes graphiques' : 'Processeurs', kind === 'gpu' ? 'Choisis une marque, puis un modèle pour voir tout ce qu’il peut miner.' : 'Le meilleur choix pour chaque processeur dont le hashrate est connu.'),
    h('div', { class: 'rang', style: 'margin-bottom:12px' }, tabs(vs.map(v => [v, `${VEND[v] || v} (${all.filter(d => d.vendor === v).length})`]), vendor[kind], v => { vendor[kind] = v; go(); }),
      h('input', { type: 'search', placeholder: 'Chercher un modèle', 'aria-label': 'Chercher un modèle', oninput: e => { q = norm(e.target.value); n = 100; draw(); } }), so.ui), out];
}

function disks() {
  const free = D.hardware.drives.reduce((a, d) => a + d.free_tb, 0);
  let tb = mem.get('to', null) ?? Math.max(0.1, Math.round(free * 10) / 10);
  const out = h('div');
  const cols = { gain: ['Rentabilité', x => x.s && x.s.usd_tb_day, 'desc'], name: ['Nom', x => x.c.name, 'asc'], min: ['Espace minimum', x => (x.c.storage || {}).minTb, 'asc'], net: ['Taille du réseau', x => x.s && x.s.network_tb, 'desc'] };
  const so = sorter('disques', cols, 'gain', draw);
  const list = D.coins.filter(c => c.hw.includes('hdd')).map(c => ({ c, s: M.storage[c.id], st: c.storage || {} }));
  function draw() {
    out.replaceChildren(h('div', { class: 'table' }, h('table', {},
      h('thead', {}, h('tr', {}, so.th('name', 'Crypto'), so.th('min', 'Minimum'), so.th('net', 'Réseau', 'd'), so.th('gain', 'Revenu / jour', 'd'), h('th', { class: 'd' }, 'Sur un an'), h('th', {}, 'À savoir'))),
      h('tbody', {}, so.apply(list).map(({ c, s, st }) => h('tr', { class: 'clic', onclick: () => openCoin(c.id, 'disk') },
        h('td', {}, h('button', { class: 'lien' }, c.name), h('span', { class: 'sous' }, c.sym)), h('td', { class: 'num' + (st.minTb > tb ? ' perte' : '') }, st.minTb ? nf(st.minTb, 1) + ' To' : '–', h('span', { class: 'sous' }, st.media)),
        h('td', { class: 'd num' }, s ? nf(s.network_tb >= 1e6 ? s.network_tb / 1e6 : s.network_tb / 1e3, 2) + (s.network_tb >= 1e6 ? ' Eo' : ' Po') : '–'),
        h('td', { class: 'd num' }, s ? money(s.usd_tb_day * tb) : '–'), h('td', { class: 'd num gain' }, s ? money(s.usd_tb_day * tb * 365) : '–'),
        h('td', { class: 'petit doux', style: 'max-width:42ch' }, st.how, s && s.note ? ' ' + s.note : ' Revenu non calculable avec des données publiques fiables.')))))));
  }
  draw();
  return h('div', {}, h('section', { class: 'bloc' },
    h('div', { class: 'rang' }, h('label', { class: 'champ' }, 'Espace à consacrer, en To', h('input', { type: 'number', min: 0.1, step: 0.1, value: tb, oninput: e => { const v = +e.target.value; if (v > 0) { tb = v; mem.set('to', v); draw(); } } })),
      h('p', { class: 'doux' }, `Libre sur ce PC : ${D.hardware.drives.map(d => `${d.mount.replace('\\', '')} ${nf(d.free_tb, 1)} To (${d.kind})`).join(', ')}.`)),
    h('p', { style: 'margin-top:12px' }, 'Préparer les fichiers écrit des dizaines de To et use un SSD : un disque dur convient mieux. Filon calcule ces gains mais ne lance pas ce type de minage, qui demande le logiciel officiel de chaque crypto.')),
  h('div', { style: 'margin-bottom:12px' }, so.ui), out);
}

let cf = { hw: '', q: '', al: '', live: true };
async function coinsPage() {
  const mk = await invoke('coins_market');
  let n = 100;
  const out = h('div'), HW = { gpu: 'GPU', cpu: 'CPU', hdd: 'Disque', asic: 'ASIC', fpga: 'FPGA', autre: 'Matériel dédié' };
  const so = sorter('pieces', { volume: ['Volume échangé', c => (mk[c.id] || {}).vol, 'desc'], name: ['Nom', c => c.name, 'asc'], algo: ['Algorithme', c => c.algoLabel, 'asc'],
    price: ['Prix', c => (mk[c.id] || {}).usd, 'desc'], net: ['Puissance du réseau', c => (mk[c.id] || {}).nethash, 'desc'], em: ['Pièces minées par jour, en valeur', c => (mk[c.id] || {}).emission, 'desc'] }, 'volume', draw);
  function draw() {
    const l = so.apply(D.coins.filter(c => (!cf.hw || c.hw.includes(cf.hw)) && (!cf.al || c.algoLabel === cf.al) && (!cf.live || (mk[c.id] && mk[c.id].usd)) && (!cf.q || norm(c.name + ' ' + c.sym + ' ' + c.algoLabel).includes(cf.q))));
    out.replaceChildren(h('div', { class: 'table' }, h('table', {},
      h('thead', {}, h('tr', {}, so.th('name', 'Crypto'), so.th('algo', 'Algorithme'), h('th', {}, 'Se mine avec'), so.th('price', 'Prix', 'd'), so.th('volume', 'Volume 24 h', 'd'), so.th('em', 'Miné / jour', 'd'), so.th('net', 'Réseau', 'd opt'), h('th', { class: 'd' }, 'Pools'))),
      h('tbody', {}, l.slice(0, n).map(c => { const m = mk[c.id] || {}; return h('tr', { class: 'clic', onclick: () => openCoin(c.id) },
        h('td', {}, h('button', { class: 'lien' }, c.name), h('span', { class: 'sous' }, c.sym)), h('td', {}, c.algoLabel), h('td', {}, c.hw.map(x => HW[x] || x).join(', ')),
        h('td', { class: 'd num' }, m.usd ? money(m.usd) : '–'), h('td', { class: 'd num' }, m.vol ? money(m.vol) : '–'), h('td', { class: 'd num' }, m.emission ? money(m.emission) : '–'),
        h('td', { class: 'd num opt' }, m.nethash ? hash(m.nethash) : '–'), h('td', { class: 'd num' }, (c.pools || []).length || '–')); })))),
      h('div', { class: 'rang', style: 'margin-top:10px' }, h('span', { class: 'doux petit' }, `${Math.min(n, l.length)} cryptos affichées sur ${l.length}`), l.length > n && B('En afficher plus', () => { n += 200; draw(); })));
  }
  draw();
  const als = [...new Set(D.coins.map(c => c.algoLabel))].sort((a, b) => a.localeCompare(b));
  return [head('Cryptos', `${D.coins.length} cryptos minables et ${als.length} algorithmes, y compris les petites et celles sans marché actif.`),
    h('div', { class: 'rang', style: 'margin-bottom:12px' }, tabs([['', 'Toutes'], ['gpu', 'GPU'], ['cpu', 'CPU'], ['hdd', 'Disque'], ['asic', 'ASIC'], ['autre', 'Autres']], cf.hw, k => { cf.hw = k; go(); }),
      h('input', { type: 'search', placeholder: 'Nom, sigle ou algorithme', 'aria-label': 'Chercher une crypto', value: cf.q, oninput: e => { cf.q = norm(e.target.value); n = 100; draw(); } }),
      h('select', { 'aria-label': 'Filtrer par algorithme', value: cf.al, onchange: e => { cf.al = e.target.value; draw(); } }, h('option', { value: '' }, 'Tous les algorithmes'), als.map(a => h('option', { value: a }, a))),
      h('label', { class: 'coche' }, h('input', { type: 'checkbox', checked: cf.live, onchange: e => { cf.live = e.target.checked; draw(); } }), 'Seulement avec un prix connu'), so.ui), out];
}

let bk = 'gpu', picked = { gpu: null, cpu: null };
async function benchPage() {
  const list = await invoke('bench_list', { kind: bk }), id = S[bk];
  const done = (S.measures[`${bk}:${id}`]) || {};
  if (!picked[bk]) picked[bk] = new Set(list);
  const p = picked[bk], live = h('div'), cnt = h('span', { class: 'doux' });
  let secs = mem.get('bench-s', 15), last = -1;
  const upd = () => { cnt.textContent = `${p.size} algorithme${p.size > 1 ? 's' : ''}, environ ${Math.max(1, Math.round(p.size * (secs + 45) * (bk === 'gpu' ? 1.5 : 1) / 60))} min`; };
  upd();
  const D0 = D[bk + 's'].find(d => d.id === id);
  async function poll() {
    if (page !== 'bench') return;
    const b = await invoke('bench_state'), dl = Object.values(await invoke('downloads'))[0];
    if (b.running || b.results.length) {
      live.replaceChildren(h('section', { class: 'bloc' },
        h('div', { class: 'rang' }, h('h2', {}, b.running ? `${algoName(b.current)} (${b.step} sur ${b.total})` : b.phase === 'arrêté' ? 'Benchmark arrêté' : 'Benchmark terminé'),
          h('span', { class: 'doux num' }, b.running ? (dl ? `téléchargement du mineur, ${Math.round(100 * dl[0] / dl[1])} %` : b.live_hr ? `${b.phase}, ${hash(b.live_hr)}` : b.phase) : ''),
          b.running && h('span', { class: 'pousse' }, B('Arrêter', () => invoke('bench_stop'), 'stop'))),
        b.running && h('div', { class: 'barre', style: 'margin:12px 0' }, h('i', { style: `width:${100 * (b.step - 1) / b.total}%` })),
        b.results.length ? h('table', {}, h('tbody', {}, [...b.results].reverse().map(r => h('tr', {}, h('td', {}, algoName(r.algo)), h('td', { class: 'doux' }, r.miner),
          r.error ? h('td', { colspan: 2, class: 'petit perte' }, r.error.includes('DEFENDER') ? DEF : r.error) : [h('td', { class: 'd num gain' }, hash(r.hr)), h('td', { class: 'd num' }, r.watts ? nf(r.watts, 0) + ' W' : 'conso inconnue')])))) : ''));
    } else live.replaceChildren();
    start.disabled = b.running;
    if (last > 0 && !b.running) { S = (await invoke('init')).settings; last = 0; go(); return; }
    last = b.running ? 1 : 0;
    if (b.running) later(poll, 1000);
  }
  const start = h('button', { class: 'b fort', onclick: async e => { try { await invoke('bench_start', { jobs: [...p].map(a => [bk, a]), secs }); poll(); } catch (x) { err(x); } } }, 'Lancer le benchmark');
  setTimeout(poll);
  return [head('Benchmark', 'Mesure ton hashrate réel, sans pool ni portefeuille. Les résultats remplacent aussitôt les valeurs publiées dans le classement.'),
    h('div', { class: 'rang', style: 'margin-bottom:16px' }, tabs([['gpu', 'Carte graphique'], ['cpu', 'Processeur']], bk, k => { bk = k; go(); }), h('span', {}, D0 ? D0.name : 'Aucun matériel choisi')),
    live,
    h('section', { class: 'bloc' }, h('div', { class: 'rang', style: 'margin-bottom:14px' }, start, cnt,
      h('label', { class: 'rang pousse' }, 'Durée par algorithme', h('select', { value: secs, onchange: e => { secs = +e.target.value; mem.set('bench-s', secs); upd(); } }, [[10, '10 s'], [15, '15 s'], [30, '30 s'], [60, '1 min']].map(x => h('option', { value: x[0] }, x[1])))),
      B('Tout cocher', () => { picked[bk] = new Set(list); go(); }), B('Tout décocher', () => { picked[bk] = new Set(); go(); })),
    h('div', { class: 'grille' }, list.map(a => h('label', { class: 'coche', style: 'padding:5px 0' }, h('input', { type: 'checkbox', checked: p.has(a), onchange: e => { e.target.checked ? p.add(a) : p.delete(a); upd(); } }),
      h('span', {}, algoName(a), h('span', { class: 'doux petit num', style: 'display:block' }, done[a] ? `${hash(done[a].hr)}, ${KIND[done[a].kind]} ${ilya(done[a].at)}` : 'pas encore mesuré')))))),
    h('p', { class: 'doux petit' }, 'Le PC peut ralentir pendant la mesure. Ferme les jeux et les vidéos pour un résultat juste. Les autres algorithmes ne peuvent pas être mesurés sans pool : saisis ton hashrate depuis la fiche de la crypto.')];
}

async function minePage() {
  const out = h('div'), nodes = {};
  async function poll() {
    if (page !== 'mine') return;
    let l = [], dl = {};
    try { [l, dl] = await Promise.all([invoke('mine_status'), invoke('downloads')]); } catch (e) { err(e); }
    if (page !== 'mine') return;
    mark(l);
    const at = out.querySelector('pre'), bottom = !at || at.scrollTop + at.clientHeight > at.scrollHeight - 20;
    out.replaceChildren(...Object.entries(dl).map(([k, v]) => h('section', { class: 'bloc' }, h('p', {}, `Téléchargement de ${k}, ${Math.round(100 * v[0] / v[1])} %`), h('div', { class: 'barre', style: 'margin-top:8px' }, h('i', { style: `width:${100 * v[0] / v[1]}%` })))),
      ...l.map(s => { const c = C[s.coin], st = s.stats; return h('section', { class: 'bloc' },
        h('div', { class: 'rang' }, h('h2', {}, c.name), h('span', { class: 'doux' }, `${s.slot.toUpperCase()}, ${algoName(s.algo)}, vers ${s.pool}`), h('span', { class: 'pousse' }, B(s.alive ? 'Arrêter' : 'Fermer', async () => { await invoke('mine_stop', { kind: s.slot }); poll(); }, s.alive ? 'stop' : ''))),
        !s.alive ? h('p', { class: 'perte', style: 'margin:10px 0' }, 'Le mineur s’est arrêté. La raison est dans le journal ci-dessous.') :
          h('div', { class: 'chiffres', style: 'margin-top:14px' }, h('span', {}, h('b', { class: 'num' }, st && st.hr ? hash(st.hr) : 'démarrage…'), 'hashrate'), h('span', {}, h('b', { class: 'num' }, st ? st.accepted : '–'), 'parts acceptées'), h('span', {}, h('b', { class: 'num' }, st ? st.rejected : '–'), 'rejetées'),
            st && st.watts > 0 && h('span', {}, h('b', { class: 'num' }, nf(st.watts, 0) + ' W'), 'consommation'), st && st.temp > 0 && h('span', {}, h('b', { class: 'num' }, nf(st.temp, 0) + ' °C'), 'température'), h('span', {}, h('b', { class: 'num' }, marche(Date.now() / 1000 - s.since)), 'en marche')),
        h('pre', { class: 'journal', tabindex: 0 }, s.log.join('\n'))); }),
      ...(!l.length && !Object.keys(dl).length ? [h('section', { class: 'bloc' }, h('h2', {}, 'Rien ne tourne pour l’instant'), h('p', {}, 'Choisis une crypto dans ton classement, colle ton adresse et lance le minage.'), h('div', { style: 'margin-top:14px' }, B('Ouvrir mon classement', () => go('filon'), 'fort')))] : []));
    if (bottom) out.querySelectorAll('pre').forEach(p => { p.scrollTop = p.scrollHeight; });
    later(poll, 2500);
  }
  setTimeout(poll);
  return [head('Minage', 'Les gains vont directement du pool à ton portefeuille. Filon ne prend aucune commission et ne voit jamais tes clés.'), out];
}

function walletsPage() {
  let q = '';
  const out = h('div'), can = D.coins.filter(c => c.algo && (c.hw.includes('gpu') || c.hw.includes('cpu')));
  const row = c => { const i = h('input', { value: S.wallets[c.id] || '', placeholder: `Adresse ${c.sym}`, 'aria-label': `Adresse ${c.name}`, style: 'width:min(560px,100%)', spellcheck: 'false' });
    return h('tr', {}, h('td', {}, h('button', { class: 'lien', onclick: () => openCoin(c.id) }, c.name), h('span', { class: 'sous' }, `${c.sym}, ${c.algoLabel}`)), h('td', { style: 'width:62%' }, i), h('td', {}, B('Enregistrer', async () => { S = await invoke('set_wallet', { coin: c.id, address: i.value }); toast(i.value.trim() ? `Adresse ${c.sym} enregistrée.` : `Adresse ${c.sym} effacée.`); draw(); }))); };
  const so = sorter('portefeuilles', { name: ['Nom', c => c.name, 'asc'], sym: ['Sigle', c => c.sym, 'asc'], algo: ['Algorithme', c => c.algoLabel, 'asc'] }, 'name', draw);
  function draw() {
    const have = so.apply(can.filter(c => S.wallets[c.id])), rest = q ? so.apply(can.filter(c => !S.wallets[c.id] && norm(c.name + ' ' + c.sym).includes(q))).slice(0, 30) : [];
    out.replaceChildren(have.length ? h('div', { class: 'table' }, h('table', {}, h('tbody', {}, have.map(row)))) : h('p', { class: 'bloc' }, 'Aucune adresse enregistrée. Cherche une crypto ci-dessus pour ajouter la tienne.'),
      rest.length ? [h('h2', { style: 'margin:20px 0 10px' }, 'Ajouter une adresse'), h('div', { class: 'table' }, h('table', {}, h('tbody', {}, rest.map(row))))].reduce((f, x) => (f.append(x), f), h('div')) : '');
  }
  draw();
  return [head('Portefeuilles', 'Une adresse par crypto, utilisée automatiquement au lancement. Colle seulement une adresse publique, jamais une clé privée ni une phrase de récupération.'),
    h('div', { class: 'rang', style: 'margin-bottom:14px' }, h('input', { type: 'search', placeholder: 'Chercher une crypto à ajouter', 'aria-label': 'Chercher une crypto à ajouter', style: 'width:280px', oninput: e => { q = norm(e.target.value); draw(); } }), so.ui), out];
}

async function prefsPage() {
  const kwh = h('input', { type: 'number', step: 0.01, min: 0, max: 5, value: S.kwh }), cur = h('select', { value: S.currency }, ['EUR', 'USD', 'GBP', 'CHF', 'CAD'].map(x => h('option', { value: x }, x))),
    wk = h('input', { value: S.worker, maxlength: 24 }), au = h('input', { type: 'checkbox', checked: S.auto_update });
  const save = async () => { if (kwh.value === '') throw 'Indique le prix du kWh, ou 0 si tu ne paies pas l’électricité.'; S = await invoke('set_prefs', { kwh: +kwh.value, currency: cur.value, worker: wk.value, autoUpdate: au.checked }); toast('Réglages enregistrés.'); };
  au.onchange = () => save().catch(err);
  const dz = h('div', {}, h('p', { class: 'doux' }, 'Vérification…'));
  const dset = add => async () => { const r = await invoke('defender_set', { add }); toast(r ? 'Exclusion en place.' : 'Exclusion retirée.'); go(); };
  invoke('defender_state').then(v => dz.replaceChildren(h('p', {}, v === true ? 'Le dossier des mineurs est exclu de l’analyse.' : v === false ? 'Le dossier des mineurs n’est pas exclu : Windows risque de supprimer les mineurs.' : 'Windows ne dit pas si l’exclusion existe. Tu peux l’ajouter ici sans risque de doublon.'),
    h('div', { class: 'rang', style: 'margin-top:12px' }, v !== true && B('Ajouter l’exclusion', dset(true), 'fort'), v !== false && B('Retirer l’exclusion', dset(false))),
    h('p', { class: 'doux petit', style: 'margin-top:10px' }, 'Seul le sous-dossier « mineurs » est concerné. Windows demandera ton accord. En échange, Filon contrôle l’empreinte de chaque mineur avant de le lancer.')));
  const ml = h('div');
  const drawM = async () => { const m = await invoke('miners'); if (page !== 'prefs') return;
    ml.replaceChildren(h('div', { class: 'table' }, h('table', {}, h('thead', {}, h('tr', {}, ['Mineur', 'Version', 'État', ''].map(x => h('th', {}, x)))), h('tbody', {}, m.list.map(x => { const p = m.progress[x.id], r = m.reports.find(r => r.miner === x.name);
      return h('tr', {}, h('td', {}, ext('https://github.com/' + x.repo, x.name), h('span', { class: 'sous' }, `${x.algos} algorithmes` + (x.tested ? '' : ', cartes NVIDIA'))), h('td', { class: 'num' }, x.version || '–'),
        h('td', { class: 'petit' }, p ? `Téléchargement ${Math.round(100 * p[0] / (p[1] || 1))} %` : x.state === 'ok' ? (r && r.error ? `Mise à jour non faite : ${r.error}` : r && r.from !== r.to ? `Mis à jour depuis la ${r.from}` : 'Installé') : x.state === 'absent' ? `S’installe tout seul au besoin (${nf(x.size / 1e6, 0)} Mo)` : x.state === 'DEFENDER' ? 'Bloqué par Windows Defender' : x.state),
        h('td', { class: 'd' }, B(x.state === 'absent' ? 'Installer' : 'Réinstaller', async () => { const t = setInterval(drawM, 700); try { await invoke('miner_install', { id: x.id }); toast(`${x.name} est prêt.`); } finally { clearInterval(t); drawM(); } }))); })))),
      h('p', { class: 'doux petit', style: 'margin-top:8px' }, m.checked ? `Dernière vérification ${ilya(m.checked)}.` : 'Pas encore vérifié depuis le lancement.')); };
  drawM().catch(err);
  const appz = h('div', {}, h('p', {}, `Version ${D.version}`));
  return [head('Réglages'),
    h('section', { class: 'bloc' }, h('h2', {}, 'Calculs'), h('div', { class: 'rang', style: 'align-items:flex-end' }, h('label', { class: 'champ' }, 'Prix du kWh', kwh), h('label', { class: 'champ' }, 'Devise', cur), h('label', { class: 'champ' }, 'Nom de cette machine sur les pools', wk), B('Enregistrer', save, 'fort'))),
    h('section', { class: 'bloc' }, h('h2', {}, 'Mineurs'), h('div', { class: 'rang', style: 'margin-bottom:12px' }, h('label', { class: 'coche' }, au, 'Mettre à jour automatiquement depuis leur GitHub officiel'), h('span', { class: 'pousse' }, B('Vérifier maintenant', async () => { await invoke('miners_update'); await drawM(); toast('Vérification terminée.'); }))), ml),
    h('section', { class: 'bloc' }, h('h2', {}, 'Windows Defender'), dz),
    h('section', { class: 'bloc' }, h('h2', {}, 'Filon'), appz, h('div', { class: 'rang', style: 'margin-top:12px' }, B('Chercher une nouvelle version', async () => { const u = await invoke('app_check'); if (!u.new) return toast('Tu as déjà la dernière version.'); showUpdate(appz, u); }), B('Ouvrir le dossier de Filon', () => invoke('open', { target: 'dossier' })))),
    h('section', { class: 'bloc' }, h('h2', {}, 'Sources des données'), h('dl', {}, Object.entries(M.sources).flatMap(([k, v]) => [h('dt', {}, k), h('dd', { class: v === 'ok' ? '' : 'perte' }, v === 'ok' ? 'répond' : v)])))];
}
function showUpdate(z, u) { z.replaceChildren(h('p', {}, `La version ${u.version} est disponible.`), h('div', { class: 'notes' }, md(u.notes || '')), B('Installer la mise à jour', async () => { toast('Téléchargement en cours. Filon se fermera pour lancer l’installation.'); await invoke('app_update'); }, 'fort')); }
function md(t) {
  const o = []; let ul;
  for (const l of t.split(/\r?\n/)) {
    const m = l.match(/^(#{1,3}) (.*)/), b = l.match(/^[-*] (.*)/), c = s => s.replace(/\*\*|`/g, '').replace(/\[([^\]]+)\]\([^)]+\)/g, '$1');
    if (b) { if (!ul) o.push(ul = h('ul')); ul.append(h('li', {}, c(b[1]))); continue; }
    ul = null;
    if (m) { if (m[1].length > 1) o.push(h(m[1].length === 2 ? 'h2' : 'h3', {}, c(m[2]))); } else if (l.trim()) o.push(h('p', {}, c(l)));
  }
  return o;
}
let upd = null;
function newsPage() {
  const z = h('div'); if (upd) { const s = h('section', { class: 'bloc' }); showUpdate(s, upd); z.append(s); }
  mem.set('vu', D.version);
  return [head('Nouveautés', 'Ce qui a changé à chaque version.'), z, h('div', { class: 'notes bloc' }, md(D.changelog))];
}

// ---------- fiche d'une crypto
async function openCoin(id, kind, row) {
  let x; try { x = await invoke('coin_detail', { id }); } catch (e) { return err(e); }
  const c = x.coin, el = $('#drawer'), can = ['gpu', 'cpu'].filter(k => x.miners[k].length);
  if (!can.includes(kind)) kind = can[0] || (c.hw.includes('cpu') ? 'cpu' : 'gpu');
  const did = S[kind], mine = c.algo && did && c.hw.includes(kind);
  if (!row && mine) row = (await invoke('rank', { kind, id: did })).find(r => r.coin === id);
  el.style.setProperty('--famille', fam(c.hw.includes('hdd') ? 'disk' : kind));
  const again = () => openCoin(id, kind);
  const wal = h('input', { value: S.wallets[id] || '', placeholder: `Ton adresse ${c.sym}`, spellcheck: 'false', style: 'width:100%' });
  const chosen = x.chosen && x.chosen.id, sel = S.pools[id] || 'auto';
  const setPool = (pool, o = {}) => invoke('set_pool', { coin: id, pool, host: null, fee: null, min: null, ...o }).then(s => { S = s; again(); }).catch(err);
  const cp = S.custom_pools[id] || {}, ch = h('input', { value: cp.host || '', placeholder: 'pool.exemple.com:3333', spellcheck: 'false' }), cfee = h('input', { type: 'number', step: 0.1, min: 0, value: cp.fee ?? 1, style: 'width:80px' }), cmin = h('input', { type: 'number', step: 'any', min: 0, value: cp.min ?? '', style: 'width:110px' });
  const ms = h('select', { 'aria-label': 'Mineur' }, x.miners[kind].map(m => h('option', { value: m.id }, `${m.name} (${nf(m.fee, 1)} % de frais)`)));
  // hashrate personnel
  const unit = (D.algos[c.algo] || {}).unit || 'H/s', own = mine && (S.measures[`${kind}:${did}`] || {})[c.algo], ref = (own && own.hr) || (row && row.hr) || 1e6;
  let ex = Math.min(6, Math.floor(Math.log10(ref) / 3)); if (ex < 0) ex = 0;
  const hv = h('input', { type: 'number', step: 'any', min: 0, value: own ? +(own.hr / 1000 ** ex).toPrecision(5) : '', placeholder: row ? nf(row.hr / 1000 ** ex, 2) : '', style: 'width:120px' }), hu = h('select', { value: ex }, PFX.slice(0, 7).map((p, i) => h('option', { value: i }, p + unit))), hw = h('input', { type: 'number', min: 0, value: own && own.w ? Math.round(own.w) : '', placeholder: row ? nf(row.watts, 0) : '', style: 'width:90px' });
  el.replaceChildren(
    h('div', { class: 'entete' }, h('div', {}, h('h1', {}, c.name), h('p', { class: 'doux' }, `${c.sym}, ${c.algoLabel}`)), B('Fermer', close)),
    row ? h('section', { class: 'bloc' }, h('div', { class: 'chiffres' }, h('span', {}, h('b', { class: 'num ' + (row.profit > 0 ? 'gain' : 'perte') }, money(row.profit, true)), 'net par jour'), h('span', {}, h('b', { class: 'num' }, money(row.revenue)), 'revenu'), h('span', {}, h('b', { class: 'num' }, money(row.cost)), 'électricité')),
      h('dl', { style: 'margin-top:14px' }, h('dt', {}, 'Pièces par jour'), h('dd', { class: 'num' }, `${qty(row.coins_day)} ${c.sym}`), h('dt', {}, 'Hashrate'), h('dd', { class: 'num' }, `${hash(row.hr, row.unit)}, ${KIND[row.hr_kind]}` + (row.hi > row.lo * 1.02 ? ` (de ${hash(row.lo, row.unit)} à ${hash(row.hi, row.unit)})` : '')),
        h('dt', {}, 'Origine du hashrate'), h('dd', {}, row.hr_src.join(', ') || '–'), h('dt', {}, 'Frais comptés'), h('dd', { class: 'num' }, nf(row.fees, 1) + ' %'), h('dt', {}, 'Premier paiement'), h('dd', {}, row.payout_days ? `${money(minUsd(row))} minimum, après ${duree(row.payout_days)}` : '–'), h('dt', {}, 'Fiabilité'), h('dd', {}, fiab(row.trust))),
      row.warnings.length ? h('ul', { class: 'alerte' }, row.warnings.map(w => h('li', {}, w))) : '') : '',
    mine && can.includes(kind) ? h('section', { class: 'bloc' }, h('h2', {}, 'Miner'),
      can.length > 1 && h('div', { style: 'margin-bottom:12px' }, tabs([['gpu', 'Carte graphique'], ['cpu', 'Processeur']], kind, k => openCoin(id, k))),
      h('label', { class: 'champ' }, `Adresse ${c.sym} qui reçoit les gains`, wal),
      h('div', { class: 'rang', style: 'margin-top:12px' }, ms, h('span', { class: 'pousse' }, B('Lancer le minage', async () => { S = await invoke('set_wallet', { coin: id, address: wal.value }); if (!wal.value.trim()) return toast(`Colle d’abord ton adresse ${c.sym}.`); close(); go('mine'); await invoke('mine_start', { kind, coin: id, miner: ms.value }); go('mine'); }, 'fort'))),
      h('p', { class: 'doux petit', style: 'margin-top:10px' }, x.chosen && x.chosen.host ? `Vers ${x.chosen.name} (${x.chosen.host}). Vérifie bien l’adresse : un paiement envoyé au mauvais endroit est perdu.` : 'Aucun pool joignable connu : ajoute un pool personnalisé ci-dessous.')) : c.how || c.storage ? h('section', { class: 'bloc' }, h('h2', {}, 'Comment miner'), h('p', {}, c.how || c.storage.how), c.storage && h('p', { style: 'margin-top:10px' }, ext(c.storage.link, 'Guide officiel'), c.storage.poolUrl && [' · ', ext(c.storage.poolUrl, c.storage.pool)])) : h('section', { class: 'bloc' }, h('p', {}, 'Aucun mineur intégré à Filon ne gère cet algorithme sur ton matériel.')),
    h('section', { class: 'bloc' }, h('h2', {}, 'Pools'), x.pools.length ? h('table', {}, h('thead', {}, h('tr', {}, h('th', {}, 'Pool'), h('th', { class: 'd' }, 'Frais'), h('th', { class: 'd' }, 'Paiement min.'), h('th', { class: 'd' }, 'Hashrate'))), h('tbody', {}, x.pools.map(p => h('tr', {},
      h('td', {}, h('label', { class: 'coche' }, h('input', { type: 'radio', name: 'pool', checked: chosen === p.id, disabled: !p.host, onchange: () => setPool(p.id) }), h('span', {}, p.name, h('span', { class: 'sous' }, p.most_used ? 'le plus utilisé des pools suivis' : p.host ? '' : 'adresse à saisir à la main'))), p.url && h('span', { class: 'petit', style: 'margin-left:10px' }, ext(p.url, 'site'))),
      h('td', { class: 'd num' }, p.fee != null ? nf(p.fee, 1) + ' %' : '–'), h('td', { class: 'd num' }, p.min ? [x.usd ? money(p.min * x.usd) : `${qty(p.min)} ${c.sym}`, h('span', { class: 'sous' }, x.usd ? `${qty(p.min)} ${c.sym}` : '', row && row.coins_day ? `, ${duree(p.min / row.coins_day)}` : '')] : '–'), h('td', { class: 'd num', title: p.snap ? 'Relevé le 24/12/2026' : '' }, p.live_hr ? hash(p.live_hr, unit) : '–'))))) : h('p', { class: 'doux' }, 'Aucun pool connu pour cette crypto.'),
      sel !== 'auto' && h('p', { style: 'margin-top:10px' }, h('button', { class: 'lien', onclick: () => setPool('auto') }, 'Revenir au choix automatique')),
      h('h3', { style: 'margin:16px 0 8px' }, 'Pool personnalisé' + (sel === 'custom' ? ' (utilisé)' : '')), h('div', { class: 'rang', style: 'align-items:flex-end' }, h('label', { class: 'champ' }, 'Hôte et port', ch), h('label', { class: 'champ' }, 'Frais %', cfee), h('label', { class: 'champ' }, 'Paiement min.', cmin), B('Utiliser', () => setPool('custom', { host: ch.value, fee: +cfee.value, min: cmin.value ? +cmin.value : null })))),
    mine ? h('section', { class: 'bloc' }, h('h2', {}, 'Mon hashrate'), h('p', { class: 'doux petit', style: 'margin-bottom:10px' }, `Pour ${c.algoLabel} sur ${D[kind + 's'].find(d => d.id === did).name}. S’applique à toutes les cryptos de cet algorithme.`),
      h('div', { class: 'rang', style: 'align-items:flex-end' }, h('label', { class: 'champ' }, 'Hashrate', hv), hu, h('label', { class: 'champ' }, 'Watts', hw), B('Enregistrer', async () => { if (!(+hv.value > 0)) return toast('Saisis un hashrate supérieur à zéro.'); S = await invoke('set_measure', { kind, id: did, algo: c.algo, hr: +hv.value * 1000 ** +hu.value, watts: +hw.value || 0 }); await go(); again(); }),
        own && B('Effacer', async () => { S = await invoke('set_measure', { kind, id: did, algo: c.algo, hr: 0, watts: 0 }); await go(); again(); }))) : '',
    h('section', { class: 'bloc' }, h('h2', {}, 'Marché et réseau'), h('dl', {}, h('dt', {}, 'Prix'), h('dd', { class: 'num' }, x.usd ? money(x.usd) : 'inconnu'), h('dt', {}, 'Échangé en 24 h'), h('dd', { class: 'num' }, x.volume ? money(x.volume) : 'inconnu'), h('dt', {}, 'Miné par jour, tous mineurs'), h('dd', { class: 'num' }, x.emission ? money(x.emission) : 'inconnu'),
      x.price.flatMap(p => [h('dt', {}, `Prix selon ${p.src}`), h('dd', { class: 'num' }, money(p.usd))]), x.net.flatMap(n => [h('dt', {}, `Réseau selon ${n.src}`), h('dd', { class: 'num' }, `${hash(n.nethash, unit)}, ${qty(n.reward)} ${c.sym} toutes les ${nf(n.block_time, 0)} s`)]))));
  el.hidden = false; el.scrollTop = 0;
  function close() { el.hidden = true; $('#main').focus(); }
}
addEventListener('keydown', e => { if (e.key === 'Escape') $('#drawer').hidden = true; });

// ---------- navigation
const NAV = [['filon', 'Mon filon'], ['mine', 'Minage'], ['bench', 'Benchmark'], ['wallets', 'Portefeuilles'], 0, ['gpu', 'Cartes graphiques', 'gpu'], ['cpu', 'Processeurs', 'cpu'], ['disk', 'Disques', 'disk'], ['coins', 'Cryptos'], 0, ['prefs', 'Réglages'], ['news', 'Nouveautés']];
let active = false;
function mark(l) { const a = l.some(s => s.alive); if (a !== active) { active = a; nav(); } }
function nav() {
  const p = new DOMParser().parseFromString('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><rect width="1024" height="1024" fill="#22302c"/><path d="M0 0H1024V250C800 330 620 170 400 250S120 330 0 270Z" fill="#e7e9e2"/><path d="M0 270C120 330 180 330 400 250S800 330 1024 250V430C820 520 640 370 420 450S130 520 0 470Z" fill="#1f7a5c"/><path d="M0 760C160 700 300 830 520 750S860 690 1024 760V1024H0Z" fill="#2c5282"/><path d="M610 0 500 300 590 470 400 690 450 800 330 1024H520L610 810 560 700 760 480 660 300 790 0Z" fill="#d99a1c"/></svg>', 'image/svg+xml').documentElement;
  $('#nav').replaceChildren(h('div', { class: 'marque' }, p, 'Filon'), ...NAV.map(n => n ? h('button', { style: '--c:' + fam(n[2]), 'aria-current': page === n[0] ? 'page' : null, onclick: () => { dev = null; go(n[0]); } }, n[1],
    ((n[0] === 'mine' && active) || (n[0] === 'news' && (upd || mem.get('vu') !== D.version))) && h('span', { class: 'pastille', title: n[0] === 'mine' ? 'En marche' : 'À lire' })) : h('hr')),
    h('div', { class: 'pied doux petit' }, `Version ${D.version}`));
}
function later(f, ms) { const t = tick; setTimeout(() => { if (t === tick) f(); }, ms); }
async function go(p) {
  const same = !p || p === page, sc = $('#main').scrollTop;
  if (p) page = p;
  const t = ++tick;
  if (!same) $('#drawer').hidden = true;
  nav();
  const m = $('#main');
  m.style.setProperty('--famille', fam(page === 'filon' ? dash : page === 'bench' ? bk : page));
  try {
    const el = await P[page]();
    if (t !== tick) return;
    m.replaceChildren(...el.filter(Boolean)); m.scrollTop = same ? sc : 0;
  } catch (e) { if (t === tick) m.replaceChildren(h('div', { class: 'bloc' }, h('h2', {}, 'Cette page n’a pas pu s’afficher'), h('p', {}, String(e)))); console.error(e); }
}
async function refresh() { M = await invoke('market_refresh'); }
(async () => {
  try {
    D = await invoke('init'); S = D.settings; D.coins.forEach(c => { C[c.id] = c; });
    M = await invoke('market_get');
    await go();
    const auto = () => refresh().then(() => { if (['filon', 'gpu', 'cpu', 'disk'].includes(page) && $('#drawer').hidden && !document.activeElement.matches('#main input,#main select')) return go(); }).catch(err);
    auto(); setInterval(auto, 5 * 60 * 1000);
    setInterval(() => { if (page !== 'mine') invoke('mine_status').then(mark).catch(() => {}); }, 10000);
    invoke('app_check').then(u => { if (u.new) { upd = u; nav(); } }).catch(() => {});
  } catch (e) { document.body.append(String(e)); }
})();
