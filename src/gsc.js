(() => {
  const R = __REGELN__;
  const qa = (s, w) => { try { return Array.from((w || document).querySelectorAll(s)); } catch (e) { return []; } };
  const zahl = t => { const n = parseInt(String(t).replace(/[^0-9]/g, ''), 10); return Number.isFinite(n) ? n : 0; };
  if (!/^\/search-console/.test(location.pathname)) return { art: 'unbekannt' };
  const zeilen = [];
  for (const tr of qa(R.gscZeile)) {
    const z = qa(R.gscZelle, tr).map(td => (td.textContent || '').replace(/\s+/g, ' ').trim());
    if (z.length < 3 || !z[0]) continue;
    zeilen.push([z[0].slice(0, 100), zahl(z[1]), zahl(z[2])]);
    if (zeilen.length >= R.vorschlaegeHoechst) break;
  }
  return { art: zeilen.length ? 'zeilen' : 'leer', zeilen };
})()
