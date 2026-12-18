//! Rankings: auf welchem Platz eine Seite und ihre Mitbewerber bei Google für ihre Keywords stehen.
//!
//! Fassung 0.1 (Phase P1 aus ADR-069 im Repo Netdoc64/jihad): Projekte, Keyword-Listen und Mitbewerber anlegen und
//! pflegen. Der Scan im angemeldeten Browserprofil kommt mit P2; bis dahin ruft das Modul keine Werkzeuge des Hosts.

mod bestand;
mod werkzeuge;

use bestand::{domain_bereinigen, grenze, keywords_lesen, orte, sprache_zu, Bestand, Projekt};
use jhmod_modul::ansicht::{feld, formular, hinweis, knopf, suche, text, Ansicht, Feld, Feldtyp, Kachel, Ton};
use jhmod_modul::{angebot, jhmod_ki, jhmod_modul, json, Ereignis, Map, Modul, Value};

jhmod_ki!("../ki.md");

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
}

#[derive(Debug, Default)]
pub struct Rankings {
    bestand: Bestand,
    /// Ablage nicht lesbar: dann wird nichts gesichert, damit nichts überschrieben wird.
    defekt: Option<String>,
    meldung: Option<(Ton, String)>,
    seite: Seite,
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
                    self.sichern(format!("Projekt „{}“ ist gelöscht.", p.domain));
                    self.seite = Seite::Liste;
                }
            }
            "aufnehmen" if self.bestand.projekt(rest).is_some() => {
                self.seite = Seite::Aufnehmen { id: rest.into(), text: String::new(), gruppe: String::new() };
            }
            "weg" => {
                let (p, k) = rest.split_once(':').unwrap_or_default();
                if let Some(kw) = self.bestand.keyword_loeschen(p, k) {
                    self.sichern(format!("„{}“ ist aus der Liste genommen.", kw.wort));
                }
            }
            "blatt" => {
                if let Seite::Projekt { blatt, .. } = &mut self.seite {
                    *blatt = rest.parse().unwrap_or(0);
                }
            }
            "oeffnen" | "aufnehmen" => {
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
        let entwurf = Projekt {
            id: id.clone(),
            sprache: auswahl("sprache", "sprachen", &sprache_zu(&land)),
            land,
            ort: bestand::keyword_bereinigen(&wert_text(werte, "ort")).chars().take(grenze("ortMaxZeichen")).collect(),
            geraet: auswahl("geraet", "geraete", "desktop"),
            domain,
            mitbewerber,
            keywords: vec![],
        };
        if !fehler.is_empty() {
            self.seite = Seite::Formular { id, entwurf, mitbewerber: mitbewerber_roh, fehler };
            return;
        }
        let domain = entwurf.domain.clone();
        match self.bestand.projekt_setzen(&id, entwurf.clone()) {
            Ok(neu_id) => {
                let satz = if id.is_empty() {
                    format!("Projekt „{domain}“ ist angelegt. Jetzt Keywords aufnehmen.")
                } else {
                    format!("„{domain}“ ist gespeichert.")
                };
                if self.sichern(satz) {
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

    // ---------- Ansicht ----------

    fn liste(&self, a: &mut Ansicht) {
        a.leiste.push(knopf("neu", "Neues Projekt").haupt().hilfe("Domain, Land und Keywords anlegen").wert());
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
        for p in &self.bestand.projekte {
            a.inhalt.push(
                Kachel {
                    id: format!("projekt:{}", p.id),
                    titel: p.domain.clone(),
                    untertitel: Some(p.ort_zeile()),
                    marken: vec![],
                    fakten: vec![
                        ("Keywords".into(), p.keywords.len().to_string()),
                        ("Hervorgehoben".into(), p.mitbewerber.len().to_string()),
                        ("Letzte Prüfung".into(), "noch keine".into()),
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
        a.inhalt.push(text(p.ort_zeile(), Ton::Gedaempft));
        if !p.mitbewerber.is_empty() {
            a.inhalt.push(text(format!("Hervorgehoben: {}", p.mitbewerber.join(", ")), Ton::Gedaempft));
        }
        a.inhalt.push(hinweis(
            "Positionen gibt es noch nicht: Der Scan im Browser kommt mit der nächsten Fassung. \
             Bis dahin pflegst du hier Keywords und hervorgehobene Mitbewerber.",
            Ton::Info,
            None,
        ));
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
        for k in treffer.iter().skip(blatt * je).take(je) {
            a.inhalt.push(
                Kachel {
                    id: format!("kw:{}", k.id),
                    titel: k.wort.clone(),
                    untertitel: (!k.gruppe.is_empty()).then(|| k.gruppe.clone()),
                    marken: vec![],
                    fakten: vec![("Position".into(), "noch nicht geprüft".into())],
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
        let felder: [Feld; 6] = [domain, land, sprache, ort, geraet, mb];
        let speichern = if id.is_empty() { "Anlegen" } else { "Speichern" };
        a.inhalt.push(formular(
            "projekt",
            &felder,
            &[knopf("speichern", speichern).haupt(), knopf("abbrechen", "Abbrechen")],
        ));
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
            Ereignis::Start => self.laden(),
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
        }
        a
    }
}

jhmod_modul!(Rankings, Rankings::default(), abi = 4);

#[cfg(test)]
mod tests;
