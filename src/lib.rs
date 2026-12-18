//! Rankings: auf welchem Platz eine Seite und ihre Mitbewerber bei Google für ihre Keywords stehen.
//!
//! Plan: ADR-069 im Repo Netdoc64/jihad. Das Modul scannt die Google-Ergebnisseiten 1–10 im eigenen, bei Google
//! angemeldeten Profil, langsam und über den Tag verteilt (Takt aus `daten/takt.json`). Ein CAPTCHA löst immer der
//! Mensch: das Fenster des Profils springt nach vorn und der Scan wartet. Anzeigen werden mitgelesen, nie angeklickt.

mod auswertung;
mod bestand;
mod regeln;
mod scan;
mod takt;
mod werkzeuge;

use bestand::{domain_bereinigen, grenze, keywords_lesen, orte, sprache_zu, Bestand, Projekt};
use jhmod_modul::ansicht::{feld, formular, hinweis, knopf, marke, suche, text, Ansicht, Feld, Feldtyp, Kachel, Ton};
use jhmod_modul::profil::Sitzung;
use jhmod_modul::{angebot, jhmod_ki, jhmod_modul, json, uhr, Ereignis, Map, Modul, Value};
use scan::Ausgang;
use takt::{Halt, Takt};

jhmod_ki!("../ki.md");

// Ansichtszustand, eine Instanz je Modul: die Größe spielt keine Rolle.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Default)]
enum Seite {
    #[default]
    Liste,
    Projekt {
        id: String,
        filter: String,
        blatt: usize,
    },
    /// Anlegen (`id` leer) oder ändern; hält das Getippte und die Fehler je Feld.
    Formular {
        id: String,
        entwurf: Projekt,
        mitbewerber: String,
        fehler: Vec<(&'static str, String)>,
    },
    Aufnehmen {
        id: String,
        text: String,
        gruppe: String,
    },
    /// Suchanfragen aus der Search Console, die noch nicht verfolgt werden.
    Vorschlaege {
        id: String,
    },
    /// Wer bei den Keywords des Projekts Anzeigen schaltet.
    Werbung {
        id: String,
    },
}

#[derive(Debug, Default)]
pub struct Rankings {
    bestand: Bestand,
    /// Ablage nicht lesbar: dann wird nichts gesichert, damit nichts überschrieben wird.
    defekt: Option<String>,
    meldung: Option<(Ton, String)>,
    seite: Seite,
    sitzung: Sitzung,
    takt: Takt,
    /// Was der letzte Scan ergab.
    letzter: Option<(Ton, String)>,
}

fn wert_text(werte: &Map<String, Value>, k: &str) -> String {
    match werte.get(k) {
        Some(Value::String(t)) => t.clone(),
        Some(Value::Null) | None => String::new(),
        Some(v) => v.to_string(),
    }
}

fn ganz(n: usize, eins: &str, viele: &str) -> String {
    format!("{n} {}", if n == 1 { eins } else { viele })
}

fn jetzt() -> i64 {
    uhr::jetzt_ms().unwrap_or(0)
}

fn platz(p: Option<i64>, tiefe: i64) -> String {
    match p {
        Some(n) => n.to_string(),
        None if tiefe > 0 => format!("nicht unter {tiefe}"),
        None => "–".into(),
    }
}

fn bewegung(d: Option<i64>) -> String {
    match d {
        Some(d) if d > 0 => format!("▲ {d}"),
        Some(d) if d < 0 => format!("▼ {}", -d),
        Some(_) => "gleich".into(),
        None => "–".into(),
    }
}

impl Rankings {
    fn laden(&mut self) {
        match Bestand::laden() {
            Ok(b) => {
                self.bestand = b;
                self.defekt = None;
            }
            Err(m) => self.defekt = Some(m),
        }
    }

    /// Sichert und meldet. Bei defekter Ablage wird nichts geschrieben.
    fn sichern(&mut self, erfolg: String) -> bool {
        if let Some(m) = &self.defekt {
            self.meldung = Some((Ton::Fehler, format!("Nicht gespeichert: {m}")));
            return false;
        }
        match self.bestand.sichern() {
            Ok(()) => {
                self.meldung = Some((Ton::Ok, erfolg));
                true
            }
            Err(m) => {
                self.meldung = Some((Ton::Fehler, format!("Nicht gespeichert: {m}")));
                // Den Stand der Ablage zurückholen, damit Ansicht und Ablage nicht auseinanderlaufen.
                self.laden();
                false
            }
        }
    }

    fn knopf(&mut self, id: &str) {
        self.meldung = None;
        let (was, rest) = id.split_once(':').unwrap_or((id, ""));
        match was {
            "neu" => {
                let entwurf = Projekt {
                    land: "de".into(),
                    sprache: sprache_zu("de"),
                    geraet: "desktop".into(),
                    ..Default::default()
                };
                self.seite = Seite::Formular { id: String::new(), entwurf, mitbewerber: String::new(), fehler: vec![] };
            }
            "zurueck" => {
                self.laden();
                self.seite = Seite::Liste;
            }
            "oeffnen" if self.bestand.projekt(rest).is_some() => {
                self.seite = Seite::Projekt { id: rest.into(), filter: String::new(), blatt: 0 };
            }
            "bearbeiten" => {
                if let Some(p) = self.bestand.projekt(rest) {
                    self.seite = Seite::Formular {
                        id: rest.into(),
                        entwurf: p.clone(),
                        mitbewerber: p.mitbewerber.join("\n"),
                        fehler: vec![],
                    };
                }
            }
            "loeschen" => {
                if let Some(p) = self.bestand.projekt_loeschen(rest) {
                    if self.sichern(format!("Projekt „{}“ ist gelöscht.", p.domain)) {
                        scan::projekt_vergessen(&p);
                    }
                    self.seite = Seite::Liste;
                }
            }
            "aufnehmen" if self.bestand.projekt(rest).is_some() => {
                self.seite = Seite::Aufnehmen { id: rest.into(), text: String::new(), gruppe: String::new() };
            }
            "weg" => {
                let (p, k) = rest.split_once(':').unwrap_or_default();
                if let Some(kw) = self.bestand.keyword_loeschen(p, k) {
                    if self.sichern(format!("„{}“ ist aus der Liste genommen.", kw.wort)) {
                        scan::keyword_vergessen(p, &kw.id);
                    }
                }
            }
            "scan" => self.scannen(true),
            "anhalten" => {
                self.takt = Takt::laden();
                self.takt.halten(Halt::Angehalten, "Du hast den Scan angehalten.", jetzt());
                self.takt_sichern("Der Scan ist angehalten. Er macht weiter, wenn du auf „Weiter“ klickst.");
            }
            "weiter" => {
                self.takt = Takt::laden();
                let war_captcha = self.takt.halt == Some(Halt::Captcha);
                if self.takt.halt.is_some_and(Halt::holt_mensch) {
                    scan::mensch_fertig(&self.sitzung);
                }
                self.takt.weiter(jetzt());
                self.takt_sichern(if war_captcha {
                    "Danke. Der Scan macht weiter, heute langsamer als sonst, damit kein neues CAPTCHA kommt."
                } else {
                    "Der Scan macht weiter."
                });
            }
            "vorn" => {
                self.meldung = Some(match scan::nach_vorn(&self.sitzung) {
                    Ok(()) => (Ton::Ok, "Das Fenster des Ranking-Profils ist vorn.".into()),
                    // Ohne Fenster gibt es nichts nach vorn zu holen: dann der Weg über die Kachel im Launcher.
                    Err(m) => (Ton::Info, format!("{} (Der Host sagt: {m})", scan::OHNE_FENSTER)),
                });
            }
            "gsc" => self.gsc_lesen(rest),
            "vorschlaege" if self.bestand.projekt(rest).is_some() => {
                self.seite = Seite::Vorschlaege { id: rest.into() };
            }
            "werbung" if self.bestand.projekt(rest).is_some() => self.seite = Seite::Werbung { id: rest.into() },
            "vor_alle" => self.vorschlaege_aufnehmen(rest, None),
            "vor1" => {
                let (p, n) = rest.split_once(':').unwrap_or_default();
                self.vorschlaege_aufnehmen(p, n.parse().ok());
            }
            "blatt" => {
                if let Seite::Projekt { blatt, .. } = &mut self.seite {
                    *blatt = rest.parse().unwrap_or(0);
                }
            }
            "oeffnen" | "aufnehmen" | "vorschlaege" | "werbung" => {
                self.meldung = Some((Ton::Warnung, "Dieses Projekt gibt es nicht mehr.".into()));
                self.seite = Seite::Liste;
            }
            _ => {}
        }
    }

    fn formular(&mut self, id: &str, knopf: &str, werte: &Map<String, Value>) {
        self.meldung = None;
        if knopf == "abbrechen" {
            self.seite = match &self.seite {
                Seite::Aufnehmen { id, .. } => Seite::Projekt { id: id.clone(), filter: String::new(), blatt: 0 },
                Seite::Formular { id, .. } if !id.is_empty() => {
                    Seite::Projekt { id: id.clone(), filter: String::new(), blatt: 0 }
                }
                _ => Seite::Liste,
            };
            return;
        }
        match id {
            "projekt" => self.projekt_speichern(werte),
            "aufnehmen" => self.aufnehmen(werte),
            _ => {}
        }
    }

    fn projekt_speichern(&mut self, werte: &Map<String, Value>) {
        let Seite::Formular { id, .. } = &self.seite else { return };
        let id = id.clone();
        let mut fehler = vec![];
        let domain_roh = wert_text(werte, "domain");
        let domain = domain_bereinigen(&domain_roh).unwrap_or_else(|m| {
            fehler.push(("domain", m));
            domain_roh.trim().to_string()
        });
        let mitbewerber_roh = wert_text(werte, "mitbewerber");
        let mut mitbewerber: Vec<String> = vec![];
        for zeile in mitbewerber_roh.lines().map(str::trim).filter(|z| !z.is_empty()) {
            match domain_bereinigen(zeile) {
                Ok(d) if d == domain => {}
                Ok(d) if !mitbewerber.contains(&d) => mitbewerber.push(d),
                Ok(_) => {}
                Err(m) => {
                    fehler.push(("mitbewerber", m));
                    break;
                }
            }
        }
        if mitbewerber.len() > grenze("mitbewerberHoechst") {
            fehler.push((
                "mitbewerber",
                format!("Höchstens {} hervorgehobene Mitbewerber.", grenze("mitbewerberHoechst")),
            ));
        }
        let auswahl = |k: &str, liste: &str, vorgabe: &str| {
            let w = wert_text(werte, k);
            if orte(liste).iter().any(|(x, _)| *x == w) {
                w
            } else {
                vorgabe.to_string()
            }
        };
        let land = auswahl("land", "laender", "de");
        let gsc_roh = wert_text(werte, "gsc");
        let gsc = gsc_roh.trim().chars().take(200).collect::<String>();
        if !gsc.is_empty()
            && !gsc.starts_with("sc-domain:")
            && !gsc.starts_with("https://")
            && !gsc.starts_with("http://")
        {
            fehler
                .push(("gsc", "So beginnt eine Property: sc-domain:beispiel.de oder https://www.beispiel.de/".into()));
        }
        let entwurf = Projekt {
            id: id.clone(),
            sprache: auswahl("sprache", "sprachen", &sprache_zu(&land)),
            land,
            ort: bestand::keyword_bereinigen(&wert_text(werte, "ort")).chars().take(grenze("ortMaxZeichen")).collect(),
            geraet: auswahl("geraet", "geraete", "desktop"),
            domain,
            mitbewerber,
            gsc_property: gsc,
            keywords: vec![],
        };
        if !fehler.is_empty() {
            self.seite = Seite::Formular { id, entwurf, mitbewerber: mitbewerber_roh, fehler };
            return;
        }
        let domain = entwurf.domain.clone();
        let alt = self.bestand.projekt(&id).cloned();
        match self.bestand.projekt_setzen(&id, entwurf.clone()) {
            Ok(neu_id) => {
                let satz = if id.is_empty() {
                    format!("Projekt „{domain}“ ist angelegt. Jetzt Keywords aufnehmen.")
                } else {
                    format!("„{domain}“ ist gespeichert.")
                };
                if self.sichern(satz) {
                    if let (Some(alt), Some(neu)) = (alt, self.bestand.projekt(&neu_id)) {
                        scan::projekt_geaendert(&alt, neu, jetzt());
                    }
                    self.seite = Seite::Projekt { id: neu_id, filter: String::new(), blatt: 0 };
                } else {
                    self.seite = Seite::Formular { id, entwurf, mitbewerber: mitbewerber_roh, fehler: vec![] };
                }
            }
            Err(m) => {
                self.meldung = Some((Ton::Warnung, m));
                self.seite = Seite::Formular { id, entwurf, mitbewerber: mitbewerber_roh, fehler: vec![] };
            }
        }
    }

    fn aufnehmen(&mut self, werte: &Map<String, Value>) {
        let Seite::Aufnehmen { id, .. } = &self.seite else { return };
        let id = id.clone();
        let text = wert_text(werte, "keywords");
        let gruppe = wert_text(werte, "gruppe");
        let neue = keywords_lesen(&text, &gruppe);
        if neue.is_empty() {
            self.meldung = Some((Ton::Warnung, "Trag mindestens ein Keyword ein, eines je Zeile.".into()));
            self.seite = Seite::Aufnehmen { id, text, gruppe };
            return;
        }
        let a = match self.bestand.keywords_aufnehmen(&id, &neue) {
            Ok(a) => a,
            Err(m) => {
                self.meldung = Some((Ton::Warnung, m));
                self.seite = Seite::Liste;
                return;
            }
        };
        let mut satz = format!("{} aufgenommen", ganz(a.neu, "Keyword", "Keywords"));
        if a.schon_da > 0 {
            satz += &format!(", {} waren schon da", a.schon_da);
        }
        if !a.abgewiesen.is_empty() {
            let gruende: Vec<String> = a.abgewiesen.iter().take(3).map(|(w, g)| format!("„{w}“: {g}")).collect();
            satz += &format!(", {} abgewiesen ({})", a.abgewiesen.len(), gruende.join("; "));
        }
        satz.push('.');
        if a.neu == 0 {
            self.meldung = Some((Ton::Warnung, satz));
        } else if !self.sichern(satz) {
            self.seite = Seite::Aufnehmen { id, text, gruppe };
            return;
        }
        self.seite = Seite::Projekt { id, filter: String::new(), blatt: 0 };
    }

    fn takt_sichern(&mut self, erfolg: &str) {
        self.meldung = Some(match self.takt.sichern() {
            Ok(()) => (Ton::Ok, erfolg.into()),
            Err(m) => (Ton::Fehler, format!("Nicht gespeichert: {m}")),
        });
    }

    /// Eine Seite scannen, wenn der Takt es erlaubt. `sofort`: der Mensch hat geklickt.
    fn scannen(&mut self, sofort: bool) {
        let Some(jetzt) = uhr::jetzt_ms() else {
            if sofort {
                self.meldung = Some((
                    Ton::Warnung,
                    "Der Host liefert keine Uhrzeit; ohne sie scannt das Modul nicht. Aktualisiere Jihad.".into(),
                ));
            }
            return;
        };
        self.laden();
        if let Some(m) = &self.defekt {
            if sofort {
                self.meldung = Some((Ton::Fehler, format!("Kein Scan: {m}")));
            }
            return;
        }
        self.takt = Takt::laden();
        if sofort && jetzt - self.takt.zuletzt_ms < 20_000 {
            self.meldung = Some((Ton::Info, "Eben wurde schon eine Seite gescannt. Warte ein paar Sekunden.".into()));
            return;
        }
        let a = scan::schritt(&mut self.sitzung, &self.bestand, &mut self.takt, jetzt, sofort);
        if let Err(m) = self.takt.sichern() {
            self.meldung = Some((Ton::Fehler, format!("Stand des Scans nicht gespeichert: {m}")));
        }
        let (ton, satz) = match a {
            Ausgang::Gelesen(t) => (Ton::Ok, t),
            Ausgang::Nichts(t) => (Ton::Info, format!("Kein Scan: {t}.")),
            Ausgang::Halt(_, t) => (Ton::Warnung, t),
            Ausgang::Fehler(t) => (Ton::Warnung, t),
        };
        if sofort {
            self.meldung = Some((ton, satz.clone()));
        }
        // Ein Nichts im Hintergrund überschreibt nicht, was der letzte echte Scan ergab.
        if sofort || ton != Ton::Info {
            self.letzter = Some((ton, satz));
        }
    }

    fn gsc_lesen(&mut self, pid: &str) {
        let Some(p) = self.bestand.projekt(pid).cloned() else {
            self.meldung = Some((Ton::Warnung, "Dieses Projekt gibt es nicht mehr.".into()));
            return;
        };
        match scan::gsc_lesen(&mut self.sitzung, &p, jetzt()) {
            Ok(n) => {
                self.meldung =
                    Some((Ton::Ok, format!("Search Console gelesen: {}.", ganz(n, "Suchanfrage", "Suchanfragen"))));
                self.seite = Seite::Vorschlaege { id: p.id };
            }
            Err(m) => self.meldung = Some((Ton::Warnung, m)),
        }
    }

    fn vorschlaege_aufnehmen(&mut self, pid: &str, nur: Option<usize>) {
        let Some(p) = self.bestand.projekt(pid) else { return };
        let (_, l) = auswertung::vorschlaege(p);
        let neue: Vec<(String, String)> = match nur {
            Some(i) => l.get(i).map(|(w, _, _)| vec![(w.clone(), "Search Console".into())]).unwrap_or_default(),
            None => l.iter().map(|(w, _, _)| (w.clone(), "Search Console".into())).collect(),
        };
        if neue.is_empty() {
            self.meldung = Some((Ton::Info, "Nichts mehr aufzunehmen.".into()));
            return;
        }
        match self.bestand.keywords_aufnehmen(pid, &neue) {
            Ok(a) => {
                let mut satz = format!("{} aus der Search Console aufgenommen", ganz(a.neu, "Keyword", "Keywords"));
                if !a.abgewiesen.is_empty() {
                    satz += &format!(", {} abgewiesen ({})", a.abgewiesen.len(), a.abgewiesen[0].1);
                }
                satz.push('.');
                if a.neu == 0 {
                    self.meldung = Some((Ton::Warnung, satz));
                } else {
                    self.sichern(satz);
                }
            }
            Err(m) => self.meldung = Some((Ton::Warnung, m)),
        }
    }

    // ---------- Ansicht ----------

    /// Die Kachel des Scans: läuft er, warum nicht, was zuletzt, und die Knöpfe dazu.
    fn scan_kachel(&self, a: &mut Ansicht) {
        let t = &self.takt;
        let jetzt = jetzt();
        let mut knoepfe = vec![];
        let (marke_, ton) = match t.halt {
            None => ("läuft", Ton::Ok),
            Some(Halt::Captcha) => ("CAPTCHA lösen", Ton::Fehler),
            Some(Halt::Angehalten) => ("angehalten", Ton::Aus),
            Some(_) => ("wartet auf dich", Ton::Warnung),
        };
        match t.halt {
            None => {
                knoepfe.push(knopf("scan", "Jetzt eine Seite scannen").hilfe(
                    "Scannt sofort die nächste fällige Seite. Das Tagesbudget gilt trotzdem; zu viele Klicks hintereinander locken ein CAPTCHA hervor.",
                ));
                knoepfe.push(knopf("anhalten", "Anhalten").hilfe("Der Scan wartet, bis du auf „Weiter“ klickst."));
            }
            Some(Halt::Captcha) => {
                knoepfe.push(knopf("weiter", "Gelöst, weiter").haupt().hilfe(
                    "Klick, wenn du das CAPTCHA im Fenster des Ranking-Profils gelöst hast. Der Scan wird heute langsamer.",
                ));
                knoepfe.push(knopf("vorn", "Profil zeigen").hilfe(
                    "Holt das Fenster des Ranking-Profils nach vorn. Läuft es ohne Fenster, steht hier der Weg über den Launcher.",
                ));
            }
            Some(Halt::Angehalten | Halt::Unbekannt) => knoepfe.push(knopf("weiter", "Weiter").haupt()),
            Some(Halt::Zustimmung | Halt::Anmelden | Halt::Freigabe | Halt::Mensch) => {
                knoepfe.push(knopf("weiter", "Weiter").haupt().hilfe("Klick, wenn du es im Fenster erledigt hast."));
                knoepfe.push(knopf("vorn", "Profil zeigen").hilfe(
                    "Holt das Fenster des Ranking-Profils nach vorn. Läuft es ohne Fenster, steht hier der Weg über den Launcher.",
                ));
            }
        }
        let mut fakten = vec![
            ("Heute".into(), format!("{} von {} Seiten", t.seiten.min(t.budget()), t.budget())),
            ("Fällig".into(), ganz(scan::offen(&self.bestand, jetzt).max(0) as usize, "Seite", "Seiten")),
            (
                "Zuletzt".into(),
                if t.zuletzt.is_empty() {
                    "noch nichts".into()
                } else {
                    format!("{} ({})", t.zuletzt, takt::wann(t.zuletzt_ms, jetzt))
                },
            ),
        ];
        if t.halt.is_none() && t.naechste_ms > jetzt {
            fakten.push(("Nächste Seite".into(), takt::wann(t.naechste_ms, jetzt)));
        }
        fakten.push((
            "Schafft".into(),
            format!(
                "etwa {} Keywords täglich (Seite 1–3) und wöchentlich bis Seite 10",
                auswertung::keywords_moeglich()
            ),
        ));
        let (folge, abgewiesen) = regeln::stand();
        fakten.push((
            "Leseregeln".into(),
            if folge == 0 { "eingebaut".into() } else { format!("Fassung {folge} vom Dienst") },
        ));
        a.inhalt.push(
            Kachel {
                id: "scanstand".into(),
                titel: "Scan bei Google".into(),
                untertitel: Some(
                    "Im eigenen Profil des Moduls, angemeldet bei Google, von 8 bis 22 Uhr mit Pausen. Anzeigen werden mitgelesen, nie angeklickt."
                        .into(),
                ),
                marken: vec![marke(marke_, ton)],
                fakten,
                knoepfe,
            }
            .wert(),
        );
        if let Some(satz) = abgewiesen {
            a.inhalt.push(hinweis(
                format!("Neue Leseregeln vom Dienst abgewiesen: {satz}. Es gelten die bisherigen."),
                Ton::Warnung,
                None,
            ));
        }
        if t.halt.is_some() && !t.grund.is_empty() {
            let ton = if t.halt == Some(Halt::Captcha) { Ton::Fehler } else { Ton::Warnung };
            a.inhalt.push(hinweis(t.grund.clone(), ton, None));
        } else if let Some((ton, satz)) = &self.letzter {
            if self.meldung.as_ref().is_none_or(|(_, m)| m != satz) {
                a.inhalt.push(text(satz.clone(), if *ton == Ton::Ok { Ton::Gedaempft } else { *ton }));
            }
        }
    }

    fn liste(&self, a: &mut Ansicht) {
        a.leiste.push(knopf("neu", "Neues Projekt").haupt().hilfe("Domain, Land und Keywords anlegen").wert());
        if self.bestand.projekte.iter().any(|p| !p.keywords.is_empty()) {
            self.scan_kachel(a);
        }
        if self.bestand.projekte.is_empty() {
            // Der Knopf oben trägt schon die id "neu"; ein zweiter mit derselben id würde die Ansicht brechen.
            a.inhalt.push(hinweis(
                "Noch kein Projekt. Ein Projekt ist eine Domain mit Land, Sprache und einer Liste von Keywords. \
                 Klick oben auf „Neues Projekt“.",
                Ton::Info,
                None,
            ));
            return;
        }
        let jetzt = jetzt();
        for p in &self.bestand.projekte {
            let u = auswertung::ueberblick(&auswertung::staende(p));
            a.inhalt.push(
                Kachel {
                    id: format!("projekt:{}", p.id),
                    titel: p.domain.clone(),
                    untertitel: Some(p.ort_zeile()),
                    marken: vec![],
                    fakten: vec![
                        ("Keywords".into(), format!("{} ({} gescannt)", p.keywords.len(), u.gescannt)),
                        ("Top 3 / 10 / 100".into(), format!("{} / {} / {}", u.top3, u.top10, u.top100)),
                        ("Hervorgehoben".into(), p.mitbewerber.len().to_string()),
                        ("Letzte Prüfung".into(), takt::wann(u.zuletzt_ms, jetzt)),
                    ],
                    knoepfe: vec![
                        knopf(format!("oeffnen:{}", p.id), "Öffnen").haupt(),
                        knopf(format!("bearbeiten:{}", p.id), "Bearbeiten"),
                        knopf(format!("loeschen:{}", p.id), "Löschen").gefahr(format!(
                            "Projekt „{}“ mit {} löschen? Das lässt sich nicht zurücknehmen.",
                            p.domain,
                            ganz(p.keywords.len(), "Keyword", "Keywords")
                        )),
                    ],
                }
                .wert(),
            );
        }
    }

    fn projekt(&self, a: &mut Ansicht, id: &str, filter: &str, blatt: usize) {
        let Some(p) = self.bestand.projekt(id) else {
            a.inhalt.push(hinweis("Dieses Projekt gibt es nicht mehr.", Ton::Warnung, None));
            a.leiste.push(knopf("zurueck", "Zurück").wert());
            return;
        };
        a.titel = format!("Rankings · {}", p.domain);
        a.leiste.push(knopf("zurueck", "Zurück").wert());
        a.leiste.push(knopf(format!("aufnehmen:{}", p.id), "Keywords aufnehmen").haupt().wert());
        a.leiste.push(knopf(format!("bearbeiten:{}", p.id), "Bearbeiten").wert());
        a.leiste.push(
            knopf(format!("gsc:{}", p.id), "Search Console lesen")
                .hilfe(format!("Liest die Suchanfragen von {} der letzten 28 Tage im Ranking-Profil.", p.gsc()))
                .wert(),
        );
        a.leiste
            .push(knopf(format!("werbung:{}", p.id), "Wer wirbt").hilfe("Werbetreibende bei deinen Keywords").wert());
        // Wartet der Scan auf den Menschen, steht das überall oben, nicht nur in der Liste.
        if self.takt.halt.is_some() {
            self.scan_kachel(a);
        }
        a.inhalt.push(text(p.ort_zeile(), Ton::Gedaempft));
        if !p.mitbewerber.is_empty() {
            a.inhalt.push(text(format!("Hervorgehoben: {}", p.mitbewerber.join(", ")), Ton::Gedaempft));
        }
        if !p.ort.is_empty() || p.geraet == "handy" {
            a.inhalt.push(hinweis(
                "Ort und Handy wertet der Scan noch nicht aus: Er sucht landesweit wie am Computer. Das kommt später (ADR-069, R11 und R12).",
                Ton::Info,
                None,
            ));
        }
        let staende = auswertung::staende(p);
        let u = auswertung::ueberblick(&staende);
        if u.gescannt > 0 {
            a.inhalt.push(text(
                format!(
                    "{} von {} gescannt · Top 3: {} · Top 10: {} · Top 100: {}",
                    u.gescannt,
                    ganz(p.keywords.len(), "Keyword", "Keywords"),
                    u.top3,
                    u.top10,
                    u.top100
                ),
                Ton::Normal,
            ));
            let (g, v) = auswertung::veraenderungen(p, 7, jetzt(), 3);
            let zeile = |l: &[Value]| {
                l.iter()
                    .map(|x| {
                        format!("{} ({})", x["wort"].as_str().unwrap_or_default(), bewegung(x["veraenderung"].as_i64()))
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            if !g.is_empty() {
                a.inhalt.push(text(format!("Gewinner seit 7 Tagen: {}", zeile(&g)), Ton::Ok));
            }
            if !v.is_empty() {
                a.inhalt.push(text(format!("Verlierer seit 7 Tagen: {}", zeile(&v)), Ton::Warnung));
            }
        } else if !p.keywords.is_empty() {
            a.inhalt.push(hinweis(
                "Noch nichts gescannt. Der Scan arbeitet die Keywords von selbst ab, eine Seite alle paar Minuten.",
                Ton::Info,
                None,
            ));
        }
        if p.keywords.is_empty() {
            a.inhalt.push(text("Noch keine Keywords. Klick oben auf „Keywords aufnehmen“.", Ton::Normal));
            return;
        }
        a.inhalt.push(suche("filter", filter, "Keyword oder Gruppe suchen"));
        let f = filter.to_lowercase();
        let treffer: Vec<_> = p
            .keywords
            .iter()
            .filter(|k| f.is_empty() || k.wort.to_lowercase().contains(&f) || k.gruppe.to_lowercase().contains(&f))
            .collect();
        let je = grenze("keywordsJeSeite").max(1);
        let blaetter = treffer.len().div_ceil(je).max(1);
        let blatt = blatt.min(blaetter - 1);
        a.inhalt.push(text(
            format!("{} von {}", ganz(treffer.len(), "Keyword", "Keywords"), p.keywords.len()),
            Ton::Gedaempft,
        ));
        if treffer.is_empty() {
            a.inhalt.push(text("Nichts gefunden. Ändere die Suche.", Ton::Normal));
        }
        let jetzt = jetzt();
        for k in treffer.iter().skip(blatt * je).take(je) {
            let st = staende.iter().find(|s| s.kid == k.id);
            let mut fakten = vec![];
            let mut marken = vec![];
            match st.filter(|s| s.gescannt()) {
                None => fakten.push(("Position".into(), "noch nicht geprüft".into())),
                Some(st) => {
                    fakten.push(("Position".into(), platz(st.position, st.tiefe)));
                    fakten.push(("7 Tage".into(), bewegung(st.bewegung())));
                    for (d, pos) in &st.hervorgehoben {
                        fakten.push((d.clone(), platz(*pos, st.tiefe)));
                    }
                    if !st.url.is_empty() {
                        fakten.push(("Seite".into(), st.url.clone()));
                    }
                    fakten.push(("Geprüft".into(), takt::wann(st.zuletzt_ms, jetzt)));
                    if let Some(n) = st.position {
                        let ton = if n <= 3 {
                            Ton::Ok
                        } else if n <= 10 {
                            Ton::Info
                        } else {
                            Ton::Gedaempft
                        };
                        marken.push(marke(format!("#{n}"), ton));
                    }
                    if st.anzeigen > 0 {
                        marken.push(marke(ganz(st.anzeigen as usize, "Anzeige", "Anzeigen"), Ton::Gedaempft));
                    }
                }
            }
            a.inhalt.push(
                Kachel {
                    id: format!("kw:{}", k.id),
                    titel: k.wort.clone(),
                    untertitel: (!k.gruppe.is_empty()).then(|| k.gruppe.clone()),
                    marken,
                    fakten,
                    knoepfe: vec![knopf(format!("weg:{}:{}", p.id, k.id), "Herausnehmen")
                        .gefahr(format!("„{}“ aus der Liste nehmen?", k.wort))],
                }
                .wert(),
            );
        }
        if blaetter > 1 {
            let mut k = vec![];
            if blatt > 0 {
                k.push(knopf(format!("blatt:{}", blatt - 1), "Vorherige").wert());
            }
            k.push(text(format!("Seite {} von {blaetter}", blatt + 1), Ton::Gedaempft));
            if blatt + 1 < blaetter {
                k.push(knopf(format!("blatt:{}", blatt + 1), "Nächste").wert());
            }
            a.inhalt.extend(k);
        }
    }

    fn formular_ansicht(&self, a: &mut Ansicht, id: &str, e: &Projekt, mitbewerber: &str, fehler: &[(&str, String)]) {
        a.titel = if id.is_empty() { "Neues Projekt".into() } else { format!("{} bearbeiten", e.domain) };
        let fehler_zu = |f: &str| fehler.iter().find(|(k, _)| *k == f).map(|(_, m)| m.clone());
        let mit = |l: &str| orte(l);
        let mut domain = feld("domain", "Domain", Feldtyp::Text, json!(e.domain));
        domain.pflicht = true;
        domain.hilfe = Some("Ohne https:// und ohne www., zum Beispiel beispiel.de.".into());
        domain.fehler = fehler_zu("domain");
        let mut land = feld("land", "Land", Feldtyp::Auswahl, json!(e.land));
        land.optionen = mit("laender");
        land.hilfe = Some("In welchem Land gesucht wird.".into());
        let mut sprache = feld("sprache", "Sprache", Feldtyp::Auswahl, json!(e.sprache));
        sprache.optionen = mit("sprachen");
        let mut ort = feld("ort", "Ort (optional)", Feldtyp::Text, json!(e.ort));
        ort.hilfe = Some("Für lokale Suchen, zum Beispiel Frankfurt am Main. Leer heißt: das ganze Land.".into());
        let mut geraet = feld("geraet", "Gerät", Feldtyp::Auswahl, json!(e.geraet));
        geraet.optionen = mit("geraete");
        geraet.hilfe = Some("Google zeigt am Handy oft eine andere Reihenfolge.".into());
        let mut mb = feld("mitbewerber", "Hervorgehobene Mitbewerber (optional)", Feldtyp::Bereich, json!(mitbewerber));
        mb.hilfe = Some(format!(
            "Eine Domain je Zeile, höchstens {}. Der Scan sammelt immer alle Domains auf Seite 1 bis 10; diese hier stellt die Ansicht neben deine eigene.",
            grenze("mitbewerberHoechst")
        ));
        mb.fehler = fehler_zu("mitbewerber");
        let mut gsc = feld("gsc", "Search Console (optional)", Feldtyp::Text, json!(e.gsc_property));
        gsc.hilfe = Some(
            "Die Property, aus der Keyword-Vorschläge kommen. Leer heißt sc-domain:<deine Domain>. Das Ranking-Profil braucht dort Zugriff."
                .into(),
        );
        gsc.fehler = fehler_zu("gsc");
        let felder: [Feld; 7] = [domain, land, sprache, ort, geraet, mb, gsc];
        let speichern = if id.is_empty() { "Anlegen" } else { "Speichern" };
        a.inhalt.push(formular(
            "projekt",
            &felder,
            &[knopf("speichern", speichern).haupt(), knopf("abbrechen", "Abbrechen")],
        ));
    }

    fn vorschlaege_ansicht(&self, a: &mut Ansicht, id: &str) {
        a.leiste.push(knopf(format!("oeffnen:{id}"), "Zurück").wert());
        let Some(p) = self.bestand.projekt(id) else { return };
        a.titel = format!("Vorschläge für {}", p.domain);
        let (t, l) = auswertung::vorschlaege(p);
        if t.is_null() {
            a.inhalt.push(hinweis(
                "Noch nicht gelesen. Klick im Projekt auf „Search Console lesen“.",
                Ton::Info,
                Some(&knopf(format!("gsc:{id}"), "Search Console lesen")),
            ));
            return;
        }
        a.inhalt.push(text(
            format!("Aus {} ({}), noch nicht in deiner Liste:", p.gsc(), takt::wann(t.as_i64().unwrap_or(0), jetzt())),
            Ton::Gedaempft,
        ));
        if l.is_empty() {
            a.inhalt.push(text("Alle Suchanfragen werden schon verfolgt.", Ton::Normal));
            return;
        }
        a.leiste.push(knopf(format!("vor_alle:{id}"), format!("Alle {} aufnehmen", l.len())).haupt().wert());
        for (i, (w, klicks, impr)) in l.iter().enumerate().take(grenze("keywordsJeSeite")) {
            a.inhalt.push(
                Kachel {
                    id: format!("vor:{i}"),
                    titel: w.clone(),
                    untertitel: None,
                    marken: vec![],
                    fakten: vec![("Klicks".into(), klicks.to_string()), ("Impressionen".into(), impr.to_string())],
                    knoepfe: vec![knopf(format!("vor1:{id}:{i}"), "Aufnehmen")],
                }
                .wert(),
            );
        }
        if l.len() > grenze("keywordsJeSeite") {
            a.inhalt.push(text(
                format!("… und {} weitere; „Alle aufnehmen“ nimmt alle.", l.len() - grenze("keywordsJeSeite")),
                Ton::Gedaempft,
            ));
        }
    }

    fn werbung_ansicht(&self, a: &mut Ansicht, id: &str) {
        a.leiste.push(knopf(format!("oeffnen:{id}"), "Zurück").wert());
        let Some(p) = self.bestand.projekt(id) else { return };
        a.titel = format!("Wer wirbt · {}", p.domain);
        let l = auswertung::werber(p);
        if l.is_empty() {
            a.inhalt.push(hinweis(
                "Noch keine Anzeigen gesehen. Der Scan liest sie auf Seite 1 mit, sobald er dort war.",
                Ton::Info,
                None,
            ));
            return;
        }
        a.inhalt.push(text(
            "Anteil = bei wie vielen Scans von Seite 1 der Werbetreibende dabei war. Nur gesehen, nie angeklickt.",
            Ton::Gedaempft,
        ));
        let jetzt = jetzt();
        for (i, w) in l.iter().enumerate().take(50) {
            let eigen = scan::passt(&w.name, &p.domain);
            a.inhalt.push(
                Kachel {
                    id: format!("werber:{i}"),
                    titel: w.name.clone(),
                    untertitel: Some(w.beispiele.join(", ")),
                    marken: if eigen { vec![marke("du", Ton::Info)] } else { vec![] },
                    fakten: vec![
                        ("Keywords".into(), w.keywords.to_string()),
                        ("Anteil".into(), format!("{:.0} %", w.anteil() * 100.0)),
                        ("Platz".into(), scan::platz_text(w.mittel())),
                        ("Zuletzt".into(), takt::wann(w.letzt_ms, jetzt)),
                    ],
                    knoepfe: vec![],
                }
                .wert(),
            );
        }
    }

    fn aufnehmen_ansicht(&self, a: &mut Ansicht, id: &str, t: &str, gruppe: &str) {
        let domain = self.bestand.projekt(id).map_or("", |p| p.domain.as_str());
        a.titel = format!("Keywords für {domain}");
        let mut kw = feld("keywords", "Keywords", Feldtyp::Bereich, json!(t));
        kw.pflicht = true;
        kw.hilfe = Some(
            "Ein Keyword je Zeile. Mit Gruppe: Keyword;Gruppe. Eine Tabelle mit zwei Spalten kannst du direkt einfügen. \
             Doppelte werden übersprungen."
                .into(),
        );
        let mut g = feld("gruppe", "Gruppe für alle (optional)", Feldtyp::Text, json!(gruppe));
        g.hilfe = Some("Gilt für jede Zeile ohne eigene Gruppe, zum Beispiel Hochzeit oder Trauer.".into());
        a.inhalt.push(formular(
            "aufnehmen",
            &[kw, g],
            &[knopf("uebernehmen", "Aufnehmen").haupt(), knopf("abbrechen", "Abbrechen")],
        ));
    }
}

impl Modul for Rankings {
    fn ereignis(&mut self, e: Ereignis) {
        match e {
            Ereignis::Start => {
                self.laden();
                self.takt = Takt::laden();
            }
            Ereignis::Zeitplan => {
                regeln::abruf_wenn_faellig(jetzt());
                self.scannen(false);
            }
            // Nur auffrischen: gescannt wird im Zeitplan, auch ohne offenes Fenster.
            Ereignis::Takt => self.takt = Takt::laden(),
            Ereignis::Eingabe { id, wert } if id.starts_with("ranking_") => {
                let antwort = werkzeuge::rufen(&id, &angebot::argumente(&wert));
                angebot::antworten(id, antwort);
                // Ein Ruf kann den Bestand geändert haben.
                self.laden();
            }
            Ereignis::Eingabe { id, wert } if id == "filter" => {
                if let Seite::Projekt { filter, blatt, .. } = &mut self.seite {
                    *filter = wert.as_str().unwrap_or_default().chars().take(100).collect();
                    *blatt = 0;
                }
            }
            Ereignis::Knopf { id } => self.knopf(&id),
            Ereignis::Formular { id, knopf, werte } => self.formular(&id, &knopf, &werte),
            _ => {}
        }
    }

    fn ansicht(&self) -> Ansicht {
        let mut a = Ansicht::neu("Rankings");
        if let Some(m) = &self.defekt {
            a.inhalt.push(hinweis(format!("{m} Bis das behoben ist, speichert das Modul nichts."), Ton::Fehler, None));
        }
        if let Some((ton, t)) = &self.meldung {
            a.inhalt.push(hinweis(t.clone(), *ton, None));
        }
        match &self.seite {
            Seite::Liste => self.liste(&mut a),
            Seite::Projekt { id, filter, blatt } => self.projekt(&mut a, id, filter, *blatt),
            Seite::Formular { id, entwurf, mitbewerber, fehler } => {
                self.formular_ansicht(&mut a, id, entwurf, mitbewerber, fehler)
            }
            Seite::Aufnehmen { id, text, gruppe } => self.aufnehmen_ansicht(&mut a, id, text, gruppe),
            Seite::Vorschlaege { id } => self.vorschlaege_ansicht(&mut a, id),
            Seite::Werbung { id } => self.werbung_ansicht(&mut a, id),
        }
        a
    }
}

jhmod_modul!(Rankings, Rankings::default(), abi = 5);

#[cfg(test)]
mod tests;
