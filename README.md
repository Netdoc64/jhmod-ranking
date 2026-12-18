# jhmod-ranking

Auf welchem Platz deine Seite und ihre Mitbewerber bei Google für deine Keywords stehen, und wer dort Anzeigen
schaltet. Ein Modul auf dem [JHMOD-SDK](https://github.com/Netdoc64/jhmod-sdk). Plan und Entscheidungen: ADR-069 im
Jihad-Repo.

**Stand 0.4.0 (Phasen P1 bis P4, P5 als Schnittstelle):** Das Modul scannt die Google-Ergebnisseiten 1 bis 10 im
eigenen, bei Google angemeldeten Browserprofil, langsam und über den Tag verteilt. Keine fremden Dienste, keine
SERP-API.

| Was | Für Menschen | Für KI und Abläufe |
|---|---|---|
| Projekte | Kachel je Domain mit Top 3 / 10 / 100 und letzter Prüfung; anlegen, ändern, löschen | `ranking_projekte` |
| Keywords | Liste mit Suche, Position, 7-Tage-Bewegung, gefundener Seite und Plätzen der Hervorgehobenen | `ranking_keywords`, `ranking_keywords_hinzufuegen`, `ranking_ergebnisse` |
| Scan | Kachel „Scan bei Google“: läuft, Tagesbudget, fällige Seiten, jetzt eine Seite, anhalten, weiter | `ranking_stand` (nur lesen) |
| Gewinner und Verlierer | im Projekt, seit 7 Tagen | `ranking_veraenderungen` (1–120 Tage) |
| Wer wirbt | „Wer wirbt“: Werbetreibende, Anteil, mittlerer Platz, zuletzt gesehen | `ranking_anzeigen` |
| Search Console | „Search Console lesen“ im Projekt, dann Vorschläge einzeln oder alle aufnehmen | `ranking_vorschlaege` |
| Ausfuhr | – | `ranking_ausfuhr` (Format `ranking-ausfuhr/1`) |

Die Schnittstelle für andere Module steht in [`schnittstellen/ranking-1.json`](schnittstellen/ranking-1.json).

## So scannt es

- **Profil:** Das Modul legt sich ein eigenes Browserprofil an (`profile.hoechstens: 1`). Ein Mensch gibt es am Host
  frei und meldet sich darin einmal bei Google an, am besten mit einem eigenen Konto nur dafür. Ohne Anmeldung hält
  der Scan an und sagt es.
- **Takt:** Der Zeitplan des Hosts weckt das Modul jede Minute, auch ohne offenes Fenster. Ob eine Seite dran ist,
  entscheiden Tagesbudget, Abstand mit Zufall, Pausen und Uhrzeit aus [`daten/takt.json`](daten/takt.json)
  (ab Werk 150 Seiten am Tag, 3–7 Minuten Abstand, 8–22 Uhr in der Ortszeit des Rechners, die Jihad nennt). Der Takt
  ist der SDK-Baustein `jhmod_modul::takt`; hier stehen nur die Zahlen in `daten/takt.json`. Seite 1–3 täglich, 4–10 wöchentlich; die älteste
  fällige Seite zuerst.
- **CAPTCHA:** Der Scan hält sofort an, die Kachel zeigt „Gelöst, weiter“, und das Modul holt dich mit
  `profil_mensch_holen` ans Profil: mit Fenster springt es nach vorn, **ohne Fenster** (spart Ressourcen, empfohlen)
  kommt das Hauptfenster nach vorn, und oben im Launcher steht „Wartet auf dich“ mit „Hinsehen“ und „Übernehmen“.
  „Gelöst, weiter“ nimmt den Eintrag wieder weg (`profil_mensch_fertig`). Auf älterem Jihad ohne dieses Werkzeug nennt
  die Kachel den Weg selbst (Kachel des Profils groß öffnen, „Übernehmen“, „Bedienen …“, lösen, Profil beenden), dazu
  kommt eine Nachricht im Launcher. Solange der Mensch das Profil hält, wartet der Scan und versucht
  es alle 5 Minuten selbst. Danach läuft der Rest des Tages halb so schnell. Ein CAPTCHA löst immer der Mensch.
- **Auslesen:** Woran der Leser Treffer, Anzeigen, CAPTCHA und Anmeldung erkennt, steht in
  [`daten/serp-regeln.json`](daten/serp-regeln.json). Ändert Google den Aufbau, kann der Herausgeber eine neuere
  Fassung signiert über den Jihad-Dienst verteilen (`/v1/moduldaten/ranking/serp-regeln`, SDK `moduldaten`); das
  Modul sieht alle 6 Stunden nach, nimmt nur richtig Signiertes mit bekannten Schlüsseln und Selektoren als Text an
  und behält sonst die bisherige Fassung. Die Kachel zeigt, welche gilt. Dafür muss ein Mensch die Origin des Dienstes
  freigeben; ohne sie gilt die eingebaute Datei. Erkennt der Leser den Aufbau dreimal hintereinander nicht, hält der
  Scan an, statt falsche Plätze zu speichern.
- **Anzeigen:** Auf Seite 1 werden Text- und Produktanzeigen mitgelesen (Domain, oben/unten, Platz). Nie angeklickt,
  keine Zielseite geladen.
- **Search Console:** nur auf Knopfdruck, im selben Profil (`search.google.com`), die letzten 28 Tage.

Noch nicht: Ort (`uule`) und Handy-Ansicht (ADR-069 R11, R12); gescannt wird landesweit wie am Computer, die
Oberfläche sagt das.

## Daten und Grenzen

- Alles bleibt in der Ablage des Moduls auf diesem PC (bis 32 MiB). Eine zentrale Ablage auf dem Server gibt es
  noch nicht; `ranking_ausfuhr` ist die Schnittstelle dafür (ADR-069 P5).
- Grenzen stehen in [`daten/grenzen.json`](daten/grenzen.json), Länder, Sprachen und Geräte in
  [`daten/orte.json`](daten/orte.json), das Tempo in [`daten/takt.json`](daten/takt.json).
- Der Host lässt das Modul nur `www.google.com`, `consent.google.com` und `search.google.com` öffnen.

## Prüfen

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release --target wasm32-unknown-unknown
```

Beispiele der Schnittstelle neu erzeugen: `cargo test beispiele_ausgeben -- --ignored`, dann `target/beispiele.json`
übernehmen.

Lizenz: MIT oder Apache-2.0.
