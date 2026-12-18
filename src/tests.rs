use std::collections::HashSet;

use super::*;
use bestand::domain_bereinigen;
use jhmod_modul::{ki, speicher};

/// 18.12.2026, 12:00 Uhr in Frankfurt.
const JETZT: i64 = 1_797_591_600_000;
const STUNDE: i64 = 3_600_000;
const TAG: i64 = 24 * STUNDE;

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

/// Eine Ergebnisseite, wie der Leser im Browser sie liefert.
fn seite(domains: &[&str], weiter: bool) -> Value {
    let treffer: Vec<Value> = domains
        .iter()
        .enumerate()
        .map(|(i, d)| json!({ "url": format!("https://www.{d}/seite-{i}"), "titel": format!("Titel {i}") }))
        .collect();
    json!({ "art": "treffer", "angemeldet": true, "treffer": treffer, "weiter": weiter,
            "anzeigen": [
                { "platz": "oben", "nr": 1, "art": "text", "domain": "www.fleurop.de", "anzeigeUrl": "", "titel": "Blumen", "preis": "" },
                { "platz": "unten", "nr": 1, "art": "text", "domain": "", "anzeigeUrl": "https://www.rosen.de › angebote", "titel": "Rosen", "preis": "" }
            ] })
}

const SEITE1: [&str; 10] =
    ["blumen-mitbewerber.de", "fleurop.de", "beispiel.de", "a.de", "b.de", "c.de", "d.de", "e.de", "f.de", "g.de"];

/// Das Beispiel mit Scans: „blumen bestellen“ vor einer Woche auf 5, heute auf 3; „blumen frankfurt“ ohne die Domain.
fn gescannt() -> Rankings {
    let m = beispiel();
    let p = m.bestand.projekt("p1").unwrap().clone();
    let alt = ["x.de", "y.de", "blumen-mitbewerber.de", "z.de", "beispiel.de", "a.de", "b.de", "c.de", "d.de", "e.de"];
    scan::ablegen(&p, "k2", 1, &seite(&alt, true), JETZT - 7 * TAG).unwrap();
    scan::ablegen(&p, "k2", 1, &seite(&SEITE1, true), JETZT - STUNDE).unwrap();
    scan::ablegen(&p, "k3", 1, &seite(&["a.de", "b.de"], false), JETZT - 2 * STUNDE).unwrap();
    let gsc = json!({ "t": JETZT - 3 * STUNDE, "property": "sc-domain:beispiel.de",
                      "zeilen": [["blumen bestellen", 40, 900], ["rosen online", 12, 300]] });
    speicher::schreiben("g.p1", &gsc.to_string()).unwrap();
    m
}

fn ruf(m: &mut Rankings, name: &str, args: Value) -> Value {
    let v = angebot::ereignis_wie_host(
        m,
        json!({ "art": "eingabe", "id": name, "wert": args.to_string(), "zeitMs": JETZT, "versatzMin": 60 }),
    );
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
        let mut m = gescannt();
        let echt = ruf(&mut m, name, d["beispiel"]["eingabe"].clone());
        assert_eq!(echt, d["beispiel"]["ausgabe"], "{name}: so antwortet es wirklich:\n{echt}");
        for pflicht in d["ausgabe"]["required"].as_array().unwrap() {
            assert!(echt.get(pflicht.as_str().unwrap()).is_some(), "{name}: {pflicht} fehlt");
        }
    }
}

// ---------------- Scan ----------------

use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
struct Host {
    antworten: Vec<Value>,
    adressen: Vec<String>,
    nach_vorn: u32,
    offen: u32,
    /// Das Profil läuft ohne Fenster: `profil_nach_vorn` weist ab.
    ohne_fenster: bool,
    /// Ein Mensch hat das Profil übernommen: `profile_open` weist ab.
    beim_menschen: bool,
    nachrichten: Vec<String>,
    /// Jihad mit `profil_mensch_holen` (ab Launcher mit „Wartet auf dich“); sonst weist der Host es ab.
    mensch_tuer: bool,
    geholt: Vec<String>,
    fertig: u32,
}

/// Ein Host mit freigegebenem Profil; `cdp_senden` liefert der Reihe nach, was in `antworten` steht.
fn host() -> Rc<RefCell<Host>> {
    let h = Rc::new(RefCell::new(Host::default()));
    let k = h.clone();
    jhmod_modul::ersatz::setzen(move |name, args| {
        let mut h = k.borrow_mut();
        match name {
            "profile_list" => json!({ "ok": true, "ergebnis": { "profile": [{ "profil": "rp" }] } }),
            "profile_open" if h.beim_menschen => json!({ "ok": false, "code": "profil_beim_menschen",
                "message": "A person controls this profile.", "next": "Wait." }),
            "profile_open" => {
                h.offen += 1;
                json!({ "ok": true, "ergebnis": { "runId": "lauf1", "startPath": "/" } })
            }
            "profil_nach_vorn" if h.ohne_fenster => json!({ "ok": false, "code": "kein_fenster",
                "message": "This profile runs without a window.", "next": "Show it in the launcher." }),
            "profil_mensch_holen" if h.mensch_tuer => {
                h.geholt.push(args["anlass"].as_str().unwrap_or_default().to_string());
                json!({ "ok": true, "ergebnis": { "profil": "rp", "erledigt": true, "art": "ansicht",
                    "satz": "Im Launcher unter „Profile“ bei diesem Profil auf „Groß ansehen“ klicken." } })
            }
            "profil_mensch_fertig" if h.mensch_tuer => {
                h.fertig += 1;
                json!({ "ok": true, "ergebnis": { "profil": "rp", "erledigt": true } })
            }
            "nachricht_anzeigen" => {
                h.nachrichten.push(args["text"].as_str().unwrap_or_default().to_string());
                json!({ "ok": true, "ergebnis": {} })
            }
            "profil_nach_vorn" => {
                h.nach_vorn += 1;
                json!({ "ok": true, "ergebnis": {} })
            }
            // Eine Übernahme im Launcher beendet die Sitzung des Moduls.
            "cdp_senden" if h.beim_menschen => json!({ "ok": false, "code": "sitzung_unbekannt",
                "message": "You have no session with this runId.", "next": "Open the profile again." }),
            "cdp_senden" => {
                h.adressen.push(args["schritte"][0]["params"]["url"].as_str().unwrap_or_default().to_string());
                assert!(args["schritte"][2]["params"]["expression"].as_str().unwrap().len() < 20_000);
                let wert = if h.antworten.is_empty() { json!({ "art": "unbekannt" }) } else { h.antworten.remove(0) };
                json!({ "ok": true, "ergebnis": { "ok": true, "ergebnisse": [
                    { "schritt": 1, "methode": "Page.navigate", "ergebnis": {} },
                    { "schritt": 2, "warten_bis": true },
                    { "schritt": 3, "methode": "Runtime.evaluate", "ergebnis": { "result": { "type": "object", "value": wert } } }
                ] } })
            }
            _ => json!({ "ok": false, "code": "werkzeug_nicht_im_modul", "message": "nein", "next": "x" }),
        }
    });
    h
}

fn zeitplan(m: &mut Rankings, zeit: i64) -> Value {
    angebot::ereignis_wie_host(m, json!({ "art": "zeitplan", "zeitMs": zeit, "versatzMin": 60 }))
}

fn knopf_um(m: &mut Rankings, id: &str, zeit: i64) -> String {
    let v = angebot::ereignis_wie_host(m, json!({ "art": "knopf", "id": id, "zeitMs": zeit, "versatzMin": 60 }));
    v.to_string()
}

#[test]
fn der_scan_liest_seite_eins_und_haelt_den_abstand() {
    let mut m = beispiel();
    let h = host();
    h.borrow_mut().antworten.push(seite(&SEITE1, true));
    zeitplan(&mut m, JETZT);
    assert_eq!(h.borrow().adressen, ["https://www.google.com/search?q=blumen+bestellen&hl=de&gl=de"]);
    let e = ruf(&mut m, "ranking_ergebnisse", json!({ "projekt": "p1" }));
    assert_eq!(e["keywords"][0]["position"], 3, "{e}");
    assert_eq!(e["keywords"][0]["hervorgehoben"]["blumen-mitbewerber.de"], 1);
    assert_eq!(e["keywords"][0]["url"], "https://www.beispiel.de/seite-2");
    // Gleich danach: der Abstand gilt, kein zweiter Ruf.
    zeitplan(&mut m, JETZT + 60_000);
    assert_eq!(h.borrow().adressen.len(), 1);
    // Nach dem Abstand kommt das zweite Keyword dran, dann Seite 2 des ersten.
    h.borrow_mut().antworten.push(seite(&["a.de"], false));
    h.borrow_mut().antworten.push(seite(&["q.de"], false));
    zeitplan(&mut m, JETZT + 20 * 60_000);
    zeitplan(&mut m, JETZT + 40 * 60_000);
    let a = h.borrow().adressen.clone();
    assert!(a[1].contains("q=blumen+frankfurt") && a[2].ends_with("&start=10"), "{a:?}");
    let w = ruf(&mut m, "ranking_anzeigen", json!({ "projekt": "p1" }));
    let namen: Vec<&str> =
        w["werbetreibende"].as_array().unwrap().iter().filter_map(|x| x["werbetreibender"].as_str()).collect();
    assert_eq!(namen, ["fleurop.de", "rosen.de"], "{w}");
    // Nachts nicht.
    zeitplan(&mut m, JETZT + 11 * STUNDE);
    assert_eq!(h.borrow().adressen.len(), 3);
}

#[test]
fn captcha_holt_das_fenster_und_wartet_auf_den_menschen() {
    let mut m = beispiel();
    let h = host();
    h.borrow_mut().antworten.push(json!({ "art": "captcha" }));
    zeitplan(&mut m, JETZT);
    assert_eq!(h.borrow().nach_vorn, 1);
    let j = ansicht(&m);
    assert!(j.contains("Gelöst, weiter") && j.contains("CAPTCHA"), "{j}");
    // Kein Scan, auch Stunden später nicht, bis der Mensch weiter sagt.
    zeitplan(&mut m, JETZT + 3 * STUNDE);
    assert_eq!(h.borrow().adressen.len(), 1);
    let s = ruf(&mut m, "ranking_stand", json!({}));
    assert_eq!(s["halt"], "captcha");
    let v = knopf_um(&mut m, "weiter", JETZT + 3 * STUNDE);
    assert!(v.contains("langsamer"), "{v}");
    let s = ruf(&mut m, "ranking_stand", json!({}));
    assert_eq!(s["heute"]["budget"], takt::wert("seitenJeTag") / takt::wert("nachCaptchaFaktor"));
    h.borrow_mut().antworten.push(seite(&SEITE1, true));
    zeitplan(&mut m, JETZT + 3 * STUNDE + 60_000);
    assert_eq!(h.borrow().adressen.len(), 2);
}

#[test]
fn ohne_anmeldung_und_bei_fremdem_aufbau_haelt_der_scan() {
    let mut m = beispiel();
    let h = host();
    let mut ab = seite(&SEITE1, true);
    ab["angemeldet"] = json!(false);
    h.borrow_mut().antworten.push(ab);
    zeitplan(&mut m, JETZT);
    let s = ruf(&mut m, "ranking_stand", json!({}));
    assert_eq!(s["halt"], "anmelden", "{s}");
    assert!(ansicht(&m).contains("nicht bei Google angemeldet"));
    // Nichts abgelegt: ohne Anmeldung zählt das Ergebnis nicht.
    let e = ruf(&mut m, "ranking_ergebnisse", json!({ "projekt": "p1" }));
    assert_eq!(e["gescannt"], 0);
    knopf_um(&mut m, "weiter", JETZT + 60_000);
    // Dreimal unbekannter Aufbau hält an.
    for i in 1..=3 {
        zeitplan(&mut m, JETZT + i * STUNDE);
    }
    let s = ruf(&mut m, "ranking_stand", json!({}));
    assert_eq!(s["halt"], "unbekannt", "{s}");
}

#[test]
fn fehlende_freigabe_wartet_und_versucht_es_wieder() {
    let mut m = beispiel();
    jhmod_modul::ersatz::setzen(
        |_, _| json!({ "ok": false, "code": "cdp_gesperrt", "message": "Nicht freigegeben.", "next": "Gib frei." }),
    );
    zeitplan(&mut m, JETZT);
    let s = ruf(&mut m, "ranking_stand", json!({}));
    assert_eq!(s["halt"], "freigabe");
    assert!(s["grund"].as_str().unwrap().contains("Gib frei."));
    let h = host();
    h.borrow_mut().antworten.push(seite(&SEITE1, true));
    zeitplan(&mut m, JETZT + 5 * 60_000);
    assert!(h.borrow().adressen.is_empty());
    zeitplan(&mut m, JETZT + 11 * 60_000);
    assert_eq!(h.borrow().adressen.len(), 1);
}

#[test]
fn ansicht_zeigt_positionen_gewinner_und_werbung() {
    let mut m = gescannt();
    knopf_um(&mut m, "oeffnen:p1", JETZT);
    let j = ansicht(&m);
    assert!(j.contains("Gewinner seit 7 Tagen: blumen bestellen (▲ 2)"), "{j}");
    assert!(j.contains("nicht unter 2"), "{j}");
    knopf_um(&mut m, "werbung:p1", JETZT);
    let j = ansicht(&m);
    assert!(j.contains("fleurop.de") && j.contains("rosen.de") && j.contains("100 %"), "{j}");
    // Hervorgehobene ändern rechnet ohne neuen Scan neu.
    knopf_um(&mut m, "bearbeiten:p1", JETZT);
    sende(
        &mut m,
        "projekt",
        "speichern",
        json!({ "domain": "beispiel.de", "land": "de", "sprache": "de", "ort": "", "geraet": "desktop", "mitbewerber": "a.de", "gsc": "" }),
    );
    let e = ruf(&mut m, "ranking_ergebnisse", json!({ "projekt": "p1" }));
    assert_eq!(e["keywords"][1]["hervorgehoben"]["a.de"], 1, "{e}");
    // Land geändert: alte Scans gelten nicht mehr.
    knopf_um(&mut m, "bearbeiten:p1", JETZT);
    sende(
        &mut m,
        "projekt",
        "speichern",
        json!({ "domain": "beispiel.de", "land": "at", "sprache": "de", "ort": "", "geraet": "desktop", "mitbewerber": "", "gsc": "" }),
    );
    let e = ruf(&mut m, "ranking_ergebnisse", json!({ "projekt": "p1" }));
    assert_eq!(e["gescannt"], 0, "{e}");
}

#[test]
fn search_console_vorschlaege_aufnehmen() {
    let mut m = beispiel();
    let h = host();
    h.borrow_mut().antworten.push(json!({ "art": "zeilen", "zeilen": [
        ["blumen bestellen", 40, 900], ["rosen online", 12, 300], ["  Tulpen  kaufen ", 3, 80]
    ] }));
    knopf_um(&mut m, "gsc:p1", JETZT);
    assert!(h.borrow().adressen[0].starts_with("https://search.google.com/search-console/performance/"));
    assert!(h.borrow().adressen[0].contains("resource_id=sc-domain%3Abeispiel.de"));
    let v = ruf(&mut m, "ranking_vorschlaege", json!({ "projekt": "p1" }));
    let w: Vec<&str> = v["vorschlaege"].as_array().unwrap().iter().filter_map(|x| x["wort"].as_str()).collect();
    assert_eq!(w, ["rosen online", "Tulpen kaufen"], "{v}");
    knopf_um(&mut m, "vor1:p1:1", JETZT);
    knopf_um(&mut m, "vor_alle:p1", JETZT);
    let k = ruf(&mut m, "ranking_keywords", json!({ "projekt": "p1" }));
    assert_eq!(k["gesamt"], 4, "{k}");
    assert_eq!(k["keywords"][2]["gruppe"], "Search Console");
}

#[test]
fn loeschen_raeumt_die_scans_weg() {
    let mut m = gescannt();
    assert!(speicher::lesen("k.k2").unwrap().is_some());
    druck(&mut m, "weg:p1:k2");
    assert!(speicher::lesen("k.k2").unwrap().is_none());
    druck(&mut m, "loeschen:p1");
    assert!(speicher::lesen("k.k3").unwrap().is_none() && speicher::lesen("z.p1").unwrap().is_none());
}

/// Schreibt die echten Antworten für die Beispiele der Schnittstelle: `cargo test beispiele_ausgeben -- --ignored`.
#[test]
#[ignore]
fn beispiele_ausgeben() {
    let eingaben = json!({
        "ranking_projekte": {}, "ranking_keywords": { "projekt": "p1", "anzahl": 1 },
        "ranking_keywords_hinzufuegen": { "projekt": "p1", "keywords": ["blumen bestellen", "rosen online", { "wort": "trauerkranz", "gruppe": "Trauer" }, ""], "gruppe": "Shop" },
        "ranking_stand": {}, "ranking_ergebnisse": { "projekt": "p1" }, "ranking_veraenderungen": { "projekt": "p1", "tage": 7 },
        "ranking_anzeigen": { "projekt": "p1" }, "ranking_vorschlaege": { "projekt": "p1" }, "ranking_ausfuhr": { "projekt": "p1" }
    });
    let mut aus = Map::new();
    for (name, e) in eingaben.as_object().unwrap() {
        let mut m = gescannt();
        aus.insert(name.clone(), json!({ "eingabe": e, "ausgabe": ruf(&mut m, name, e.clone()) }));
    }
    std::fs::write("target/beispiele.json", serde_json_text(&Value::Object(aus))).unwrap();
}

fn serde_json_text(v: &Value) -> String {
    format!("{v:#}")
}

#[test]
fn captcha_ohne_fenster_zeigt_den_weg_ueber_den_launcher() {
    let mut m = beispiel();
    let h = host();
    h.borrow_mut().ohne_fenster = true;
    h.borrow_mut().antworten.push(json!({ "art": "captcha" }));
    zeitplan(&mut m, JETZT);
    // Nichts sprang nach vorn, und das behauptet die Kachel auch nicht.
    assert_eq!(h.borrow().nach_vorn, 0);
    let j = ansicht(&m);
    assert!(j.contains("ohne sichtbares Fenster") && j.contains("Übernehmen") && j.contains("Gelöst, weiter"), "{j}");
    assert!(!j.contains("Fenster des Ranking-Profils ist vorn"), "{j}");
    // Weil nichts aufspringt, kommt eine Nachricht im Launcher.
    assert_eq!(h.borrow().nachrichten.len(), 1);
    assert!(h.borrow().nachrichten[0].contains("CAPTCHA"));
    // Der Knopf „Profil zeigen“ erklärt den Weg statt still zu scheitern.
    let v = knopf_um(&mut m, "vorn", JETZT + 60_000);
    assert!(v.contains("ohne sichtbares Fenster") && v.contains("kein_fenster"), "{v}");
    // Der Mensch übernimmt im Launcher; „Gelöst, weiter“, solange er das Profil noch hält: der Scan wartet mit Satz.
    h.borrow_mut().beim_menschen = true;
    knopf_um(&mut m, "weiter", JETZT + 5 * 60_000);
    zeitplan(&mut m, JETZT + 6 * 60_000);
    let s = ruf(&mut m, "ranking_stand", json!({}));
    assert_eq!(s["halt"], "mensch", "{s}");
    assert!(ansicht(&m).contains("beende es im Launcher"));
    // Er beendet das Profil: nach der Wartezeit scannt das Modul von selbst weiter.
    h.borrow_mut().beim_menschen = false;
    h.borrow_mut().antworten.push(seite(&SEITE1, true));
    let vorher = h.borrow().adressen.len();
    zeitplan(&mut m, JETZT + 12 * 60_000);
    assert_eq!(h.borrow().adressen.len(), vorher + 1);
    let s = ruf(&mut m, "ranking_stand", json!({}));
    assert_eq!(s["halt"], Value::Null, "{s}");
}

#[test]
fn captcha_holt_den_menschen_ueber_jihad_und_meldet_fertig() {
    let mut m = beispiel();
    let h = host();
    h.borrow_mut().mensch_tuer = true;
    h.borrow_mut().antworten.push(json!({ "art": "captcha" }));
    zeitplan(&mut m, JETZT);
    // Jihad holt den Menschen: kein eigenes nach vorn, keine eigene Nachricht, der Satz von Jihad steht in der Kachel.
    assert_eq!(h.borrow().geholt, vec!["Google zeigt ein CAPTCHA.".to_string()]);
    assert_eq!((h.borrow().nach_vorn, h.borrow().nachrichten.len()), (0, 0));
    assert!(ansicht(&m).contains("Groß ansehen"));
    // „Gelöst, weiter“ nimmt den Eintrag „Wartet auf dich“ weg.
    knopf_um(&mut m, "weiter", JETZT + 60_000);
    assert_eq!(h.borrow().fertig, 1);
    // Anhalten und weiter holt niemanden und meldet nichts.
    knopf_um(&mut m, "anhalten", JETZT + 120_000);
    knopf_um(&mut m, "weiter", JETZT + 180_000);
    assert_eq!(h.borrow().fertig, 1);
}
