# jhmod-ranking

Auf welchem Platz deine Seite und ihre Mitbewerber bei Google für deine Keywords stehen. Ein Modul auf dem
[JHMOD-SDK](https://github.com/Netdoc64/jhmod-sdk). Plan und Entscheidungen: ADR-069 im Jihad-Repo.

**Stand 0.1.0 (Phase P1):** Projekte, Keyword-Listen und Mitbewerber anlegen und pflegen. Positionen gibt es noch
nicht; der Scan im Browser kommt mit P2.

| Was | Für Menschen | Für KI und Abläufe |
|---|---|---|
| Projekte ansehen | Kachel je Domain mit Land, Sprache, Ort, Gerät und hervorgehobenen Mitbewerbern | `ranking_projekte` |
| Projekt anlegen, ändern, löschen | „Neues Projekt“, „Bearbeiten“, „Löschen“ (mit Nachfrage) | – |
| Keywords lesen | Liste mit Suche, 50 je Seite | `ranking_keywords` (in Teilen, mit `nach`) |
| Keywords aufnehmen | eine Zeile je Keyword, `Keyword;Gruppe`, Tabellen mit zwei Spalten einfügen | `ranking_keywords_hinzufuegen` |
| Keyword herausnehmen | „Herausnehmen“ (mit Nachfrage) | – |

Die Schnittstelle für andere Module steht in [`schnittstellen/ranking-1.json`](schnittstellen/ranking-1.json).

## Wie es weitergeht

| Phase | Inhalt |
|---|---|
| P2 | Scan Seite 1–10 im bei Google angemeldeten Profil des Nutzers; Ausleseregeln vom Server; ein CAPTCHA holt das Profil nach vorn, der Nutzer löst es |
| P3 | Warteschlange und Tagesbudget aus einer Datendatei, Takt über das Modul „Abläufe“ |
| P4 | Keywords aus der Google Search Console über dasselbe Profil; Verlauf, Gewinner und Verlierer, Ausfuhr |
| P5 | zentrale Ablage auf dem Server, nur mit Zustimmung |

## Daten und Grenzen

- Alles bleibt in der Ablage des Moduls auf diesem PC.
- Grenzen (Projekte, Keywords je Projekt, hervorgehobene Mitbewerber, Längen) stehen in [`daten/grenzen.json`](daten/grenzen.json),
  Länder, Sprachen und Geräte in [`daten/orte.json`](daten/orte.json).
- Das Modul ruft in dieser Fassung keine Werkzeuge des Hosts und geht nicht ins Netz.

## Prüfen

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release --target wasm32-unknown-unknown
```

Lizenz: MIT oder Apache-2.0.
