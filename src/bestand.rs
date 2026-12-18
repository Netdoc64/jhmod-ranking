//! Projekte und Keywords: Modell, Prüfung der Eingaben und Ablage im Speicher des Moduls.
//!
//! Alles liegt unter einem Schlüssel als JSON. Kennungen (`p1`, `k7`) vergibt ein Zähler; sie bleiben über
//! Neustarts gleich und werden nie neu vergeben, auch nicht nach dem Löschen.

use jhmod_modul::{json, speicher, Value};

const SCHLUESSEL: &str = "bestand";
const FORMAT: u64 = 1;
const GRENZEN: &str = include_str!("../daten/grenzen.json");
const ORTE: &str = include_str!("../daten/orte.json");

/// Grenzen aus `daten/grenzen.json`. Fehlt ein Wert, gilt der kleine Ersatz dahinter.
pub fn grenze(name: &str) -> usize {
    let ersatz = match name {
        "keywordsJeSeite" => 50,
        "projekteHoechst" | "mitbewerberHoechst" => 10,
        _ => 100,
    };
    GRENZEN.parse::<Value>().ok().and_then(|v| v.get(name).and_then(Value::as_u64)).map_or(ersatz, |n| n as usize)
}

/// Eine Liste aus `daten/orte.json` als `(wert, text)`.
pub fn orte(liste: &str) -> Vec<(String, String)> {
    let v: Value = ORTE.parse().unwrap_or_default();
    v.get(liste)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|e| (s(e, "wert").to_string(), s(e, "text").to_string()))
        .collect()
}

/// Sprache, die zu einem Land gehört (Vorgabe im Formular).
pub fn sprache_zu(land: &str) -> String {
    let v: Value = ORTE.parse().unwrap_or_default();
    v.get("laender")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|e| s(e, "wert") == land)
        .map_or("de".into(), |e| s(e, "sprache").to_string())
}

/// Anzeigetext zu einem Wert aus `orte.json`; unbekannt bleibt der Wert selbst.
pub fn text_zu(liste: &str, wert: &str) -> String {
    orte(liste).into_iter().find(|(w, _)| w == wert).map_or(wert.to_string(), |(_, t)| t)
}

pub fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keyword {
    pub id: String,
    pub wort: String,
    pub gruppe: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Projekt {
    pub id: String,
    pub domain: String,
    pub land: String,
    pub sprache: String,
    pub ort: String,
    pub geraet: String,
    pub mitbewerber: Vec<String>,
    /// Property der Search Console; leer heißt `sc-domain:<domain>`.
    pub gsc_property: String,
    pub keywords: Vec<Keyword>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Bestand {
    pub naechste: u64,
    pub projekte: Vec<Projekt>,
}

/// Was beim Aufnehmen von Keywords herauskam.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Aufnahme {
    pub neu: usize,
    pub schon_da: usize,
    /// `(Keyword, Grund)`
    pub abgewiesen: Vec<(String, String)>,
}

/// Warum Lesen oder Sichern nicht ging, als Satz für den Menschen.
pub fn speicher_satz(f: speicher::Fehler) -> String {
    match f {
        speicher::Fehler::Voll | speicher::Fehler::ZuGross => {
            "Der Speicher des Moduls ist voll. Nimm Keywords oder Projekte heraus oder gib dem Modul am Host mehr Platz."
                .into()
        }
        speicher::Fehler::ZuViele => "Zu viele Zugriffe auf einmal. Versuch es gleich noch einmal.".into(),
        speicher::Fehler::Unbekannt(_) => "Dieser Host kennt keinen Speicher für Module. Aktualisiere Jihad.".into(),
        f => format!("Der Speicher des Moduls antwortet nicht ({f:?}). Versuch es gleich noch einmal."),
    }
}

impl Keyword {
    fn wert(&self) -> Value {
        json!({ "id": self.id, "wort": self.wort, "gruppe": self.gruppe })
    }
}

impl Projekt {
    pub fn wert(&self) -> Value {
        json!({ "id": self.id, "domain": self.domain, "land": self.land, "sprache": self.sprache, "ort": self.ort,
                "geraet": self.geraet, "mitbewerber": self.mitbewerber, "gsc": self.gsc_property,
                "keywords": self.keywords.iter().map(Keyword::wert).collect::<Vec<_>>() })
    }

    fn aus(v: &Value) -> Projekt {
        let liste = |k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
        Projekt {
            id: s(v, "id").into(),
            domain: s(v, "domain").into(),
            land: s(v, "land").into(),
            sprache: s(v, "sprache").into(),
            ort: s(v, "ort").into(),
            geraet: s(v, "geraet").into(),
            mitbewerber: liste("mitbewerber").iter().filter_map(Value::as_str).map(String::from).collect(),
            gsc_property: s(v, "gsc").into(),
            keywords: liste("keywords")
                .iter()
                .map(|k| Keyword { id: s(k, "id").into(), wort: s(k, "wort").into(), gruppe: s(k, "gruppe").into() })
                .filter(|k| !k.id.is_empty() && !k.wort.is_empty())
                .collect(),
        }
    }

    /// Die Property der Search Console, die gelesen wird.
    pub fn gsc(&self) -> String {
        if self.gsc_property.is_empty() {
            format!("sc-domain:{}", self.domain)
        } else {
            self.gsc_property.clone()
        }
    }

    /// Land, Sprache, Gerät und Ort in einer Zeile.
    pub fn ort_zeile(&self) -> String {
        let mut teile = vec![text_zu("laender", &self.land), text_zu("sprachen", &self.sprache)];
        if !self.ort.is_empty() {
            teile.push(self.ort.clone());
        }
        teile.push(text_zu("geraete", &self.geraet));
        teile.join(" · ")
    }
}

impl Bestand {
    /// Liest den Bestand. Kein Eintrag heißt: noch nichts angelegt.
    pub fn laden() -> Result<Bestand, String> {
        let Some(text) = speicher::lesen(SCHLUESSEL).map_err(speicher_satz)? else {
            return Ok(Bestand::default());
        };
        let v: Value =
            text.parse().map_err(|_| "Die Ablage des Moduls ist beschädigt und lässt sich nicht lesen.".to_string())?;
        if v.get("format").and_then(Value::as_u64) != Some(FORMAT) {
            return Err("Die Ablage stammt von einer neueren Fassung des Moduls. Aktualisiere das Modul.".into());
        }
        Ok(Bestand {
            naechste: v.get("naechste").and_then(Value::as_u64).unwrap_or(1),
            projekte: v
                .get("projekte")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(Projekt::aus)
                .filter(|p| !p.id.is_empty())
                .collect(),
        })
    }

    pub fn sichern(&self) -> Result<(), String> {
        let v = json!({ "format": FORMAT, "naechste": self.naechste,
                        "projekte": self.projekte.iter().map(Projekt::wert).collect::<Vec<_>>() });
        speicher::schreiben(SCHLUESSEL, &v.to_string()).map_err(speicher_satz)
    }

    fn kennung(&mut self, vorne: &str) -> String {
        self.naechste = self.naechste.max(1);
        let id = format!("{vorne}{}", self.naechste);
        self.naechste += 1;
        id
    }

    pub fn projekt(&self, id: &str) -> Option<&Projekt> {
        self.projekte.iter().find(|p| p.id == id)
    }

    /// Legt ein Projekt an (`id` leer) oder ändert eines. Gibt die Kennung zurück.
    pub fn projekt_setzen(&mut self, id: &str, mut p: Projekt) -> Result<String, String> {
        if id.is_empty() {
            if self.projekte.len() >= grenze("projekteHoechst") {
                return Err(format!(
                    "Mehr als {} Projekte gehen nicht. Lösch ein altes Projekt.",
                    grenze("projekteHoechst")
                ));
            }
            p.id = self.kennung("p");
            p.keywords.clear();
            let id = p.id.clone();
            self.projekte.push(p);
            return Ok(id);
        }
        let alt = self.projekte.iter_mut().find(|x| x.id == id).ok_or("Dieses Projekt gibt es nicht mehr.")?;
        p.id = alt.id.clone();
        p.keywords = std::mem::take(&mut alt.keywords);
        *alt = p;
        Ok(id.into())
    }

    pub fn projekt_loeschen(&mut self, id: &str) -> Option<Projekt> {
        let i = self.projekte.iter().position(|p| p.id == id)?;
        Some(self.projekte.remove(i))
    }

    pub fn keyword_loeschen(&mut self, projekt: &str, keyword: &str) -> Option<Keyword> {
        let p = self.projekte.iter_mut().find(|p| p.id == projekt)?;
        let i = p.keywords.iter().position(|k| k.id == keyword)?;
        Some(p.keywords.remove(i))
    }

    /// Nimmt Keywords auf. Doppelte (ohne Unterschied von Groß und Klein) zählen als „schon da“.
    pub fn keywords_aufnehmen(&mut self, projekt: &str, neue: &[(String, String)]) -> Result<Aufnahme, String> {
        let i = self.projekte.iter().position(|p| p.id == projekt).ok_or("Dieses Projekt gibt es nicht mehr.")?;
        let hoechst = grenze("keywordsJeProjekt");
        let mut a = Aufnahme::default();
        for (roh, gruppe_roh) in neue {
            let wort = keyword_bereinigen(roh);
            if wort.is_empty() {
                continue;
            }
            if wort.chars().count() > grenze("wortMaxZeichen") {
                a.abgewiesen.push((wort, format!("länger als {} Zeichen", grenze("wortMaxZeichen"))));
                continue;
            }
            let schluessel = wort.to_lowercase();
            if self.projekte[i].keywords.iter().any(|k| k.wort.to_lowercase() == schluessel) {
                a.schon_da += 1;
                continue;
            }
            if self.projekte[i].keywords.len() >= hoechst {
                a.abgewiesen.push((wort, format!("das Projekt hat schon {hoechst} Keywords")));
                continue;
            }
            let gruppe: String = keyword_bereinigen(gruppe_roh).chars().take(grenze("gruppeMaxZeichen")).collect();
            let id = self.kennung("k");
            self.projekte[i].keywords.push(Keyword { id, wort, gruppe });
            a.neu += 1;
        }
        Ok(a)
    }
}

/// Leerraum zusammenziehen, Steuerzeichen weg.
pub fn keyword_bereinigen(t: &str) -> String {
    t.chars()
        .filter(|c| !c.is_control() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Eine Zeile je Keyword, optional `Keyword;Gruppe` (auch mit Tab). Leere Zeilen und Zeilen mit `#` vorn fallen weg.
pub fn keywords_lesen(text: &str, gruppe: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|z| !z.is_empty() && !z.starts_with('#'))
        .map(|z| match z.split_once(['\t', ';']) {
            Some((w, g)) if !g.trim().is_empty() => (w.to_string(), g.trim().to_string()),
            Some((w, _)) => (w.to_string(), gruppe.to_string()),
            None => (z.to_string(), gruppe.to_string()),
        })
        .collect()
}

/// Macht aus einer Eingabe wie `https://www.Beispiel.de/seite` die Domain `beispiel.de`.
pub fn domain_bereinigen(t: &str) -> Result<String, String> {
    let mut d = t.trim().to_lowercase();
    for vorn in ["https://", "http://"] {
        if let Some(rest) = d.strip_prefix(vorn) {
            d = rest.to_string();
        }
    }
    let d = d.split(['/', '?', '#']).next().unwrap_or_default();
    let d = d.split(':').next().unwrap_or_default();
    let d = d.strip_prefix("www.").unwrap_or(d).trim_end_matches('.');
    if d.is_empty() {
        return Err("Gib eine Domain an, zum Beispiel beispiel.de.".into());
    }
    let gueltig = d.len() <= 253
        && d.contains('.')
        && d.split('.').all(|t| !t.is_empty() && !t.starts_with('-') && !t.ends_with('-'))
        && d.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '.');
    if gueltig {
        Ok(d.to_string())
    } else {
        Err(format!("„{d}“ ist keine Domain. Gemeint ist etwa beispiel.de, ohne Leerzeichen."))
    }
}
