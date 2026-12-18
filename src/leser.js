(() => {
  const R = __REGELN__;
  const q = (s, w) => { try { return (w || document).querySelector(s); } catch (e) { return null; } };
  const qa = (s, w) => { try { return Array.from((w || document).querySelectorAll(s)); } catch (e) { return []; } };
  const txt = e => ((e && e.textContent) || '').replace(/\s+/g, ' ').trim().slice(0, 160);
  const google = h => /(^|\.)google\.[a-z.]+$/.test(h);
  if (location.pathname.startsWith(R.captchaPfad) || q(R.captcha)) return { art: 'captcha' };
  if (location.hostname.startsWith('consent.') || q(R.zustimmung)) return { art: 'zustimmung' };
  const angemeldet = !!q(R.angemeldet) && !q(R.abmeldeKnopf);
  const aus = qa(R.ausschliessen);
  const drin = e => aus.some(a => a.contains(e));
  const ziel = roh => {
    let u;
    try { u = new URL(roh, location.href); } catch (e) { return null; }
    if (google(u.hostname) && u.pathname === '/url') {
      const z = u.searchParams.get('q') || u.searchParams.get('url');
      if (!z) return null;
      try { u = new URL(z); } catch (e) { return null; }
    }
    if (!/^https?:$/.test(u.protocol) || google(u.hostname)) return null;
    return u;
  };
  const gesehen = new Set();
  const bloecke = new Set();
  const treffer = [];
  for (const a of qa(R.organisch)) {
    if (drin(a)) continue;
    const u = ziel(a.getAttribute('href') || '');
    if (!u) continue;
    const k = u.hostname + u.pathname;
    if (gesehen.has(k)) continue;
    // Unterlinks (Sitelinks) stehen im Block ihres Treffers und zählen nicht als eigener Platz.
    // Der äußerste bekannte Block zuerst: Unterlinks stehen manchmal neben dem inneren Block des Treffers.
    let block = null;
    for (const sel of R.ergebnisBlock) {
      try { block = a.closest(sel); } catch (e) { block = null; }
      if (block) break;
    }
    if (block && bloecke.has(block)) continue;
    if (block) bloecke.add(block);
    gesehen.add(k);
    treffer.push({ url: u.href.slice(0, 300), titel: txt(q(R.organischTitel, a)) });
    if (treffer.length >= R.trefferHoechst) break;
  }
  const anzeigen = [];
  const text = (wurzel, platz) => {
    let n = 0;
    for (const b of qa(R.anzeige, wurzel)) {
      const l = q(R.anzeigeLink, b);
      if (!l) continue;
      n += 1;
      const d = q('[data-dtld]', b);
      anzeigen.push({ platz, nr: n, art: 'text', domain: d ? (d.getAttribute('data-dtld') || '') : '',
        anzeigeUrl: txt(q(R.anzeigeAnzeigeUrl, b)), titel: txt(q(R.anzeigeTitel, b)), preis: '' });
    }
  };
  for (const w of qa(R.anzeigenOben)) text(w, 'oben');
  for (const w of qa(R.anzeigenUnten)) text(w, 'unten');
  let p = 0;
  for (const b of qa(R.produkt)) {
    p += 1;
    anzeigen.push({ platz: 'produkt', nr: p, art: 'produkt', domain: '', anzeigeUrl: txt(q(R.produktHaendler, b)),
      titel: txt(q('h3, [role=heading]', b)) || txt(b).slice(0, 80), preis: txt(q(R.produktPreis, b)) });
    if (p >= 8) break;
  }
  const seite = !!q('#rso, #search');
  return { art: (treffer.length || seite) ? 'treffer' : 'unbekannt', angemeldet, treffer,
    anzeigen: anzeigen.slice(0, R.anzeigenHoechst), weiter: !!q(R.weiter) };
})()
