//! Auswertungen über die Ablage: Positionen je Keyword, Gewinner und Verlierer, Werbetreibende, Vorschläge aus der
//! Search Console und die Ausfuhr. Ansicht und `bietet` rechnen beide hier, damit sie dasselbe zeigen.

use std::collections::BTreeMap;

use jhmod_modul::{json, Map, Value};

use crate::bestand::{grenze, s, Projekt};
use crate::scan::{self, passt};
use crate::takt;

const TAG_MS: i64 = 86_400_000;

/// Position eines Keywords, wie die Zusammenfassung sie trägt.
#[derive(Debug, Clone, PartialEq)]
pub struct Stand {
    pub kid: String,
    pub wort: String,
    pub gruppe: String,
    /// Eigene Position; `None` = nicht unter den ersten `tiefe` oder noch nie gescannt.
    pub position: Option<i64>,
    pub vorher: Option<i64>,
    pub tiefe: i64,
    pub zuletzt_ms: i64,
    pub url: String,
    pub hervorgehoben: Vec<(String, Option<i64>)>,
    pub anzeigen: i64,
}

impl Stand {
    pub fn gescannt(&self) -> bool {
        self.zuletzt_ms > 0
    }

    /// Positive Zahl = verbessert (nach oben gerückt). Nicht gefunden zählt wie Platz 101.
    pub fn bewegung(&self) -> Option<i64> {
        if !self.gescannt() {
            return None;
        }
        let jetzt = self.position.unwrap_or(101);
        let vorher = self.vorher?;
        Some(vorher - jetzt)
    }

    pub fn wert(&self) -> Value {
        let h: Map<String, Value> = self.hervorgehoben.iter().map(|(d, p)| (d.clone(), json!(p))).collect();
        json!({ "id": self.kid, "wort": self.wort, "gruppe": self.gruppe, "position": self.position,
                "position_vor_7_tagen": self.vorher.filter(|n| *n <= 100), "gescannt_bis_platz": self.tiefe,
                "zuletzt_ms": if self.gescannt() { json!(self.zuletzt_ms) } else { Value::Null },
                "url": if self.url.is_empty() { Value::Null } else { json!(self.url) },
                "hervorgehoben": h, "anzeigen_oben_und_unten": self.anzeigen })
    }
}

/// Stand aller Keywords eines Projekts in der Reihenfolge der Liste.
pub fn staende(p: &Projekt) -> Vec<Stand> {
    let z = scan::z_laden(&p.id);
    p.keywords
        .iter()
        .map(|k| {
            let e = z.get(&k.id).cloned().unwrap_or_default();
            let hervorgehoben =
                p.mitbewerber.iter().map(|m| (m.clone(), e["h"].get(m).and_then(Value::as_i64))).collect();
            Stand {
                kid: k.id.clone(),
                wort: k.wort.clone(),
                gruppe: k.gruppe.clone(),
                position: e["p"].as_i64(),
                // 101 = vor sieben Tagen gescannt, aber nicht gefunden; fehlt der Eintrag, gab es keinen Scan.
                vorher: e.get("p7").map(|v| v.as_i64().unwrap_or(101)),
                tiefe: e["tief"].as_i64().unwrap_or(0),
                zuletzt_ms: e["ts"][0].as_i64().unwrap_or(0),
                url: s(&e, "url").into(),
                hervorgehoben,
                anzeigen: e["a"].as_i64().unwrap_or(0),
            }
        })
        .collect()
}

/// Kurzwerte für die Kachel eines Projekts.
#[derive(Debug, Default, PartialEq)]
pub struct Ueberblick {
    pub gescannt: usize,
    pub top3: usize,
    pub top10: usize,
    pub top100: usize,
    pub zuletzt_ms: i64,
}

pub fn ueberblick(staende: &[Stand]) -> Ueberblick {
    let mut u = Ueberblick::default();
    for st in staende.iter().filter(|s| s.gescannt()) {
        u.gescannt += 1;
        u.zuletzt_ms = u.zuletzt_ms.max(st.zuletzt_ms);
        match st.position {
            Some(n) if n <= 3 => {
                u.top3 += 1;
                u.top10 += 1;
                u.top100 += 1;
            }
            Some(n) if n <= 10 => {
                u.top10 += 1;
                u.top100 += 1;
            }
            Some(_) => u.top100 += 1,
            None => {}
        }
    }
    u
}

/// Gewinner (größte Verbesserung zuerst) und Verlierer seit `tage` Tagen, aus dem Verlauf je Keyword.
pub fn veraenderungen(p: &Projekt, tage: i64, jetzt: i64, hoechst: usize) -> (Vec<Value>, Vec<Value>) {
    let vorher_tag = takt::lokal(jetzt - tage * TAG_MS).0;
    let mut alle = vec![];
    for k in &p.keywords {
        let kv = scan::k_laden(&k.id);
        let v = kv["v"].as_array().cloned().unwrap_or_default();
        let Some(jetzt_e) = v.last() else { continue };
        let Some(alt) = v.iter().rev().find(|e| e[0].as_str().unwrap_or_default() <= vorher_tag.as_str()) else {
            continue;
        };
        let n = jetzt_e[1].as_i64();
        let a = alt[1].as_i64();
        let d = a.unwrap_or(101) - n.unwrap_or(101);
        if d != 0 {
            alle.push((
                d,
                json!({ "id": k.id, "wort": k.wort, "position": n, "vorher": a, "veraenderung": d,
                                   "seit": alt[0] }),
            ));
        }
    }
    alle.sort_by(|x, y| y.0.cmp(&x.0).then(x.1["wort"].as_str().cmp(&y.1["wort"].as_str())));
    let gewinner = alle.iter().filter(|x| x.0 > 0).take(hoechst).map(|x| x.1.clone()).collect();
    let verlierer = alle.iter().rev().filter(|x| x.0 < 0).take(hoechst).map(|x| x.1.clone()).collect();
    (gewinner, verlierer)
}

/// Ein Werbetreibender über alle Keywords eines Projekts.
#[derive(Debug, Clone, PartialEq)]
pub struct Werber {
    pub name: String,
    /// Bei wie vielen Keywords er schon Anzeigen hatte.
    pub keywords: usize,
    pub gesehen: i64,
    /// Scans von Seite 1 bei den Keywords, bei denen er auftauchte.
    pub scans: i64,
    pub platz_summe: i64,
    pub erst_ms: i64,
    pub letzt_ms: i64,
    pub beispiele: Vec<String>,
}

impl Werber {
    pub fn anteil(&self) -> f64 {
        if self.scans == 0 {
            0.0
        } else {
            self.gesehen as f64 / self.scans as f64
        }
    }

    pub fn mittel(&self) -> f64 {
        if self.gesehen == 0 {
            0.0
        } else {
            self.platz_summe as f64 / self.gesehen as f64
        }
    }

    pub fn wert(&self) -> Value {
        json!({ "werbetreibender": self.name, "keywords": self.keywords, "gesehen": self.gesehen,
                "anteil": (self.anteil() * 1000.0).round() / 1000.0, "platz": scan::platz_text(self.mittel()),
                "erstes_mal_ms": self.erst_ms, "letztes_mal_ms": self.letzt_ms, "beispiele": self.beispiele })
    }
}

/// Werbetreibende eines Projekts, die häufigsten zuerst. Die eigene Domain zählt mit, falls sie wirbt.
pub fn werber(p: &Projekt) -> Vec<Werber> {
    let z = scan::z_laden(&p.id);
    let mut je: BTreeMap<String, Werber> = BTreeMap::new();
    for k in &p.keywords {
        let Some(e) = z.get(&k.id) else { continue };
        let scans = e["scans"].as_i64().unwrap_or(0);
        for w in e["werber"].as_array().into_iter().flatten() {
            let name = w[0].as_str().unwrap_or_default().to_string();
            let x = je.entry(name.clone()).or_insert_with(|| Werber {
                name,
                keywords: 0,
                gesehen: 0,
                scans: 0,
                platz_summe: 0,
                erst_ms: i64::MAX,
                letzt_ms: 0,
                beispiele: vec![],
            });
            x.keywords += 1;
            x.gesehen += w[1].as_i64().unwrap_or(0);
            x.platz_summe += w[2].as_i64().unwrap_or(0);
            x.scans += scans;
            x.erst_ms = x.erst_ms.min(w[3].as_i64().unwrap_or(i64::MAX));
            x.letzt_ms = x.letzt_ms.max(w[4].as_i64().unwrap_or(0));
            if x.beispiele.len() < 3 {
                x.beispiele.push(k.wort.clone());
            }
        }
    }
    let mut l: Vec<Werber> = je.into_values().collect();
    l.sort_by(|a, b| b.keywords.cmp(&a.keywords).then(b.gesehen.cmp(&a.gesehen)).then(a.name.cmp(&b.name)));
    l
}

/// Suchanfragen aus der Search Console, die noch nicht verfolgt werden: [Wort, Klicks, Impressionen].
pub fn vorschlaege(p: &Projekt) -> (Value, Vec<(String, i64, i64)>) {
    let g = scan::gsc_laden(&p.id);
    let schon: std::collections::HashSet<String> = p.keywords.iter().map(|k| k.wort.to_lowercase()).collect();
    let l = g["zeilen"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|z| {
            let w = crate::bestand::keyword_bereinigen(z[0].as_str()?);
            (!w.is_empty() && !schon.contains(&w.to_lowercase()))
                .then(|| (w, z[1].as_i64().unwrap_or(0), z[2].as_i64().unwrap_or(0)))
        })
        .take(grenze("vorschlaegeHoechst"))
        .collect();
    (g["t"].clone(), l)
}

/// Zeilen der Ausfuhr (`ranking-ausfuhr/1`): je Keyword und Tag die eigene Position und die der hervorgehobenen
/// Mitbewerber am letzten Tag. Blättert nach der Kennung des Keywords.
pub fn ausfuhr(p: &Projekt, nach: &str) -> Result<(Vec<Value>, Option<String>), String> {
    let start = if nach.is_empty() {
        0
    } else {
        p.keywords.iter().position(|k| k.id == nach).map(|i| i + 1).ok_or("nach_unbekannt")?
    };
    let hoechst = grenze("ausfuhrZeilenHoechst");
    let mut zeilen = vec![];
    let mut letzte: Option<String> = None;
    for k in p.keywords.iter().skip(start) {
        let kv = scan::k_laden(&k.id);
        let v = kv["v"].as_array().cloned().unwrap_or_default();
        if !zeilen.is_empty() && zeilen.len() + v.len() > hoechst {
            return Ok((zeilen, letzte));
        }
        let url = eigene_url(&kv, &p.domain);
        for (i, e) in v.iter().enumerate() {
            let mut z = json!({ "tag": e[0], "projekt": p.id, "domain": p.domain, "land": p.land,
                                 "sprache": p.sprache, "keyword": k.wort, "gruppe": k.gruppe, "position": e[1] });
            if i + 1 == v.len() {
                z["url"] = url.clone().map_or(Value::Null, Value::from);
                for m in &p.mitbewerber {
                    z["hervorgehoben"][m] = json!(scan::position(&kv, m));
                }
            }
            zeilen.push(z);
        }
        letzte = Some(k.id.clone());
    }
    Ok((zeilen, None))
}

fn eigene_url(k: &Value, domain: &str) -> Option<String> {
    for seite in k["seiten"].as_array()? {
        for e in seite["u"].as_array().into_iter().flatten() {
            let u = e[1].as_str().unwrap_or_default();
            if passt(&scan::domain_von(u), domain) {
                return Some(u.to_string());
            }
        }
    }
    None
}

/// Wie viele Keywords der Takt bei diesem Budget täglich auf Seite 1–3 und wöchentlich bis Seite 10 schafft.
pub fn keywords_moeglich() -> i64 {
    let tage13 = takt::wert("seite1bis3Tage").max(1) as f64;
    let tage410 = takt::wert("seite4bis10Tage").max(1) as f64;
    let hoechst = takt::wert("seitenHoechst").clamp(1, 10);
    let seiten13 = hoechst.min(3) as f64 / tage13;
    let seiten410 = (hoechst - 3).max(0) as f64 / tage410;
    (takt::wert("seitenJeTag") as f64 / (seiten13 + seiten410)).floor() as i64
}
