use std::collections::HashSet;

use super::*;
use bestand::domain_bereinigen;
use jhmod_modul::{ki, speicher};

fn neu() -> Rankings {
    speicher::ersatz_leeren();
    let mut m = Rankings::default();
    m.ereignis(Ereignis::Start);
    m
}

fn druck(m: &mut Rankings, id: &str) {
    m.ereignis(Ereignis::Knopf { id: id.into() });
}

fn sende(m: &mut Rankings, id: &str, knopf: &str, werte: Value) {
    m.ereignis(Ereignis::aus_json(json!({ "art": "formular", "id": id, "knopf": knopf, "werte": werte })));
}

fn ansicht(m: &Rankings) -> String {
    let j = m.ansicht().json();
    ids_eindeutig(&m.ansicht().wert());
    j
}

/// Der Host weist eine Ansicht mit doppelter id ab (Felder zählen nur im eigenen Formular).
fn ids_eindeutig(v: &Value) {
    fn sammeln(v: &Value, ids: &mut Vec<String>) {
        match v {
            Value::Object(o) => {
                if let Some(Value::String(id)) = o.get("id") {
                    if o.get("art").is_some() || o.get("stil").is_some() {
                        ids.push(id.clone());
                    }
                }
                for (k, w) in o {
                    if k != "felder" {
                        sammeln(w, ids);
                    }
                }
            }
            Value::Array(a) => a.iter().for_each(|w| sammeln(w, ids)),
            _ => {}
        }
    }
    let mut ids = vec![];
    sammeln(v, &mut ids);
    let mut gesehen = HashSet::new();
    for id in ids {
        assert!(gesehen.insert(id.clone()), "id doppelt: {id}");
    }
}

/// Ein Projekt mit zwei Keywords, so wie ein Mensch es anlegt: p1, k2, k3.
fn beispiel() -> Rankings {
    let mut m = neu();
    druck(&mut m, "neu");
    sende(
        &mut m,
        "projekt",
        "speichern",
        json!({ "domain": "https://www.Beispiel.de/shop", "land": "de", "sprache": "de", "ort": " Frankfurt  am Main ",
                "geraet": "desktop", "mitbewerber": "blumen-mitbewerber.de\nbeispiel.de\n" }),
    );
    druck(&mut m, "aufnehmen:p1");
    sende(
        &mut m,
        "aufnehmen",
        "uebernehmen",
        json!({ "keywords": "blumen bestellen;Shop\nblumen frankfurt", "gruppe": "" }),
    );
    m
}

fn ruf(m: &mut Rankings, name: &str, args: Value) -> Value {
    let v = angebot::ereignis_wie_host(m, json!({ "art": "eingabe", "id": name, "wert": args.to_string() }));
    assert_eq!(v["antwort"]["werkzeug"], name, "{v}");
    v["antwort"]["wert"].clone()
}

#[test]
fn leer_erklaert_was_ein_projekt_ist() {
    let m = neu();
    let j = ansicht(&m);
    assert!(j.contains("Noch kein Projekt") && j.contains("Neues Projekt"), "{j}");
}

#[test]
fn projekt_anlegen_bereinigt_domain_und_mitbewerber() {
    let m = beispiel();
    let p = m.bestand.projekt("p1").unwrap();
    assert_eq!(p.domain, "beispiel.de");
    assert_eq!(p.ort, "Frankfurt am Main");
    // Die eigene Domain zählt nicht als Mitbewerber.
    assert_eq!(p.mitbewerber, vec!["blumen-mitbewerber.de"]);
    let j = ansicht(&m);
    assert!(j.contains("Rankings · beispiel.de") && j.contains("2 Keywords aufgenommen"), "{j}");
    assert!(j.contains("noch nicht geprüft") && j.contains("Deutschland · Deutsch · Frankfurt am Main · Computer"));
}

#[test]
fn falsche_domain_steht_am_feld_und_das_getippte_bleibt() {
    let mut m = neu();
    druck(&mut m, "neu");
    sende(&mut m, "projekt", "speichern", json!({ "domain": "kein domain", "land": "at", "ort": "Wien" }));
    let j = ansicht(&m);
    assert!(j.contains("ist keine Domain") && j.contains("Wien"), "{j}");
    assert!(m.bestand.projekte.is_empty());
    // Österreich bringt Deutsch als Sprache mit, auch ohne Angabe.
    assert!(j.contains(r#""wert":"at""#));
}

#[test]
fn abbrechen_speichert_nichts() {
    let mut m = neu();
    druck(&mut m, "neu");
    sende(&mut m, "projekt", "abbrechen", json!({ "domain": "beispiel.de" }));
    assert!(m.bestand.projekte.is_empty());
    assert!(ansicht(&m).contains("Noch kein Projekt"));
}

#[test]
fn doppelte_keywords_werden_gezaehlt_nicht_angelegt() {
    let mut m = beispiel();
    druck(&mut m, "aufnehmen:p1");
    sende(
        &mut m,
        "aufnehmen",
        "uebernehmen",
        json!({ "keywords": "Blumen  Bestellen\n# Kommentar\n\ntrauerkranz\tTrauer\nrosen", "gruppe": "Allgemein" }),
    );
    let p = m.bestand.projekt("p1").unwrap();
    let w: Vec<(&str, &str)> = p.keywords.iter().map(|k| (k.wort.as_str(), k.gruppe.as_str())).collect();
    assert_eq!(
        w,
        vec![("blumen bestellen", "Shop"), ("blumen frankfurt", ""), ("trauerkranz", "Trauer"), ("rosen", "Allgemein")]
    );
    assert!(ansicht(&m).contains("2 Keywords aufgenommen, 1 waren schon da."));
}

#[test]
fn zu_langes_keyword_wird_mit_grund_abgewiesen() {
    let mut m = beispiel();
    druck(&mut m, "aufnehmen:p1");
    sende(&mut m, "aufnehmen", "uebernehmen", json!({ "keywords": "x".repeat(101) }));
    let j = ansicht(&m);
    assert!(j.contains("0 Keywords aufgenommen, 1 abgewiesen") && j.contains("länger als 100 Zeichen"), "{j}");
}

#[test]
fn leere_eingabe_sagt_was_fehlt() {
    let mut m = beispiel();
    druck(&mut m, "aufnehmen:p1");
    sende(&mut m, "aufnehmen", "uebernehmen", json!({ "keywords": "  \n" }));
    assert!(ansicht(&m).contains("mindestens ein Keyword"));
}

#[test]
fn keyword_herausnehmen_und_projekt_loeschen() {
    let mut m = beispiel();
    druck(&mut m, "weg:p1:k2");
    assert!(ansicht(&m).contains("„blumen bestellen“ ist aus der Liste genommen."));
    assert_eq!(m.bestand.projekt("p1").unwrap().keywords.len(), 1);
    druck(&mut m, "zurueck");
    let j = ansicht(&m);
    assert!(j.contains(r#""stil":"gefahr""#) && j.contains("lässt sich nicht zurücknehmen"), "{j}");
    druck(&mut m, "loeschen:p1");
    assert!(ansicht(&m).contains("ist gelöscht"));
    assert!(m.bestand.projekte.is_empty());
}

#[test]
fn bestand_ueberlebt_einen_neustart_und_kennungen_wandern_nicht() {
    let mut m = beispiel();
    druck(&mut m, "weg:p1:k2");
    let mut zweite = Rankings::default();
    zweite.ereignis(Ereignis::Start);
    assert_eq!(zweite.bestand, m.bestand);
    druck(&mut zweite, "aufnehmen:p1");
    sende(&mut zweite, "aufnehmen", "uebernehmen", json!({ "keywords": "neu" }));
    // k2 ist gelöscht, wird aber nie wieder vergeben.
    let ids: Vec<&str> = zweite.bestand.projekt("p1").unwrap().keywords.iter().map(|k| k.id.as_str()).collect();
    assert_eq!(ids, vec!["k3", "k4"]);
}

#[test]
fn viele_keywords_kommen_in_seiten_und_lassen_sich_filtern() {
    let mut m = beispiel();
    druck(&mut m, "aufnehmen:p1");
    let liste: Vec<String> = (0..120).map(|i| format!("strauss {i}")).collect();
    sende(&mut m, "aufnehmen", "uebernehmen", json!({ "keywords": liste.join("\n") }));
    let j = ansicht(&m);
    assert!(j.contains("Seite 1 von 3") && j.contains("blatt:1") && !j.contains("blatt:0"), "{j}");
    druck(&mut m, "blatt:2");
    let j = ansicht(&m);
    assert!(j.contains("Seite 3 von 3") && j.contains("strauss 119") && !j.contains("strauss 0\""));
    m.ereignis(Ereignis::Eingabe { id: "filter".into(), wert: json!("strauss 11") });
    let j = ansicht(&m);
    assert!(j.contains("11 Keywords von 122") && !j.contains("Seite 1 von"), "{j}");
}

#[test]
fn defekte_ablage_wird_nicht_ueberschrieben() {
    speicher::ersatz_leeren();
    speicher::schreiben("bestand", "{kaputt").unwrap();
    let mut m = Rankings::default();
    m.ereignis(Ereignis::Start);
    assert!(ansicht(&m).contains("beschädigt"));
    druck(&mut m, "neu");
    sende(&mut m, "projekt", "speichern", json!({ "domain": "beispiel.de" }));
    assert!(ansicht(&m).contains("Nicht gespeichert"));
    assert_eq!(speicher::lesen("bestand").unwrap().as_deref(), Some("{kaputt"));
}

#[test]
fn domains_werden_bereinigt() {
    assert_eq!(domain_bereinigen("HTTP://WWW.Blumen.de:443/a?b").unwrap(), "blumen.de");
    assert_eq!(domain_bereinigen("shop.blumen-laden.de.").unwrap(), "shop.blumen-laden.de");
    assert_eq!(domain_bereinigen("blümchen.de").unwrap(), "blümchen.de");
    for falsch in ["", "blumen", "blu men.de", "-blumen.de", "blumen..de"] {
        assert!(domain_bereinigen(falsch).is_err(), "{falsch}");
    }
}

#[test]
fn werkzeuge_lesen_in_teilen_und_nehmen_auf() {
    let mut m = beispiel();
    let p = ruf(&mut m, "ranking_projekte", json!({}));
    assert_eq!(p["projekte"][0]["keywords"], 2);
    let a = ruf(&mut m, "ranking_keywords", json!({ "projekt": "p1", "anzahl": 1 }));
    assert_eq!((a["keywords"][0]["id"].as_str(), a["nach"].as_str()), (Some("k2"), Some("k2")));
    let b = ruf(&mut m, "ranking_keywords", json!({ "projekt": "p1", "nach": "k2" }));
    assert_eq!((b["keywords"][0]["id"].as_str(), b["nach"].clone()), (Some("k3"), Value::Null));
    let c = ruf(
        &mut m,
        "ranking_keywords_hinzufuegen",
        json!({ "projekt": "p1", "keywords": [{ "wort": "rosen", "gruppe": "Shop" }, "lilien"] }),
    );
    assert_eq!((c["neu"].as_u64(), c["schon_da"].as_u64()), (Some(2), Some(0)));
    // Die Ansicht sieht, was ein Ruf geändert hat.
    druck(&mut m, "oeffnen:p1");
    assert!(ansicht(&m).contains("lilien"));
}

#[test]
fn werkzeuge_weisen_mit_ausweg_ab() {
    let mut m = beispiel();
    let a = ruf(&mut m, "ranking_keywords", json!({ "projekt": "p9" }));
    assert_eq!((a["ok"].as_bool(), a["code"].as_str()), (Some(false), Some("projekt_unbekannt")));
    assert!(a["next"].as_str().unwrap().contains("ranking_projekte"));
    let b = ruf(&mut m, "ranking_keywords", json!({ "projekt": "p1", "nach": "k99" }));
    assert_eq!(b["code"], "nach_unbekannt");
    let c = ruf(&mut m, "ranking_keywords_hinzufuegen", json!({ "projekt": "p1", "keywords": [] }));
    assert_eq!(c["code"], "keywords_fehlen");
    let viele: Vec<String> = (0..201).map(|i| i.to_string()).collect();
    let d = ruf(&mut m, "ranking_keywords_hinzufuegen", json!({ "projekt": "p1", "keywords": viele }));
    assert_eq!(d["code"], "zu_viele");
}

#[test]
fn ki_karte_gueltig() {
    // Das SDK 5.3.0 vergleicht die Karte nur mit `werkzeuge`. Der Host erlaubt auch, was in `bietet` steht.
    let mut m: Value = include_str!("../jhmod.json").parse().unwrap();
    let bietet = m["bietet"].as_array().cloned().unwrap_or_default();
    m["werkzeuge"].as_array_mut().unwrap().extend(bietet);
    let b = ki::pruefen(&m, Some(include_bytes!("../ki.md")));
    assert!(b.is_empty(), "{b:?}");
}

#[test]
fn manifest_und_cargo_nennen_dieselbe_fassung() {
    let m: Value = include_str!("../jhmod.json").parse().unwrap();
    assert_eq!(m["fassung"], env!("CARGO_PKG_VERSION"));
}

#[test]
fn die_schnittstelle_beschreibt_die_echten_antworten() {
    let s: Value = include_str!("../schnittstellen/ranking-1.json").parse().unwrap();
    let manifest: Value = include_str!("../jhmod.json").parse().unwrap();
    let w = s["werkzeuge"].as_object().unwrap();
    let mut a: Vec<&str> = w.keys().map(String::as_str).collect();
    let mut b: Vec<&str> = manifest["bietet"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    a.sort_unstable();
    b.sort_unstable();
    assert_eq!(a, b);
    // Das Beispiel ist eine echte Antwort, kein ausgedachter Text.
    for (name, d) in w {
        let mut m = beispiel();
        let echt = ruf(&mut m, name, d["beispiel"]["eingabe"].clone());
        assert_eq!(echt, d["beispiel"]["ausgabe"], "{name}: so antwortet es wirklich:\n{echt}");
        for pflicht in d["ausgabe"]["required"].as_array().unwrap() {
            assert!(echt.get(pflicht.as_str().unwrap()).is_some(), "{name}: {pflicht} fehlt");
        }
    }
}
