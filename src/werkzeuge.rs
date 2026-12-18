//! Was das Modul einer KI, Abläufen und anderen Modulen anbietet (`bietet`).
//!
//! Jeder Ruf liest den Bestand neu aus dem Speicher: Ansicht und Rufe teilen nur ihn, der letzte Schreiber gewinnt.

use jhmod_modul::{json, Value};

use crate::auswertung;
use crate::bestand::{grenze, s, Bestand};
use crate::takt::{self, Takt};

fn nein(code: &str, message: impl Into<String>, next: &str) -> Value {
    json!({ "ok": false, "code": code, "message": message.into(), "next": next })
}

fn laden() -> Result<Bestand, Value> {
    Bestand::laden().map_err(|m| nein("ablage", m, "Öffne die Kachel „Rankings“; dort steht, was zu tun ist."))
}

fn projekt_unbekannt() -> Value {
    nein("projekt_unbekannt", "Dieses Projekt gibt es nicht.", "Ruf ranking_projekte und nimm eine Kennung von dort.")
}

pub fn rufen(name: &str, args: &Value) -> Value {
    match name {
        "ranking_projekte" => projekte(),
        "ranking_keywords" => keywords(args),
        "ranking_keywords_hinzufuegen" => hinzufuegen(args),
        "ranking_stand" => stand(),
        "ranking_ergebnisse" => ergebnisse(args),
        "ranking_veraenderungen" => veraenderungen(args),
        "ranking_anzeigen" => anzeigen(args),
        "ranking_vorschlaege" => vorschlaege(args),
        "ranking_ausfuhr" => ausfuhr(args),
        _ => nein("werkzeug_unbekannt", "Dieses Werkzeug bietet das Modul nicht an.", "Ruf ranking_projekte."),
    }
}

fn projekte() -> Value {
    let b = match laden() {
        Ok(b) => b,
        Err(e) => return e,
    };
    let liste: Vec<Value> = b
        .projekte
        .iter()
        .map(|p| {
            json!({ "id": p.id, "domain": p.domain, "land": p.land, "sprache": p.sprache, "ort": p.ort,
                    "geraet": p.geraet, "mitbewerber": p.mitbewerber, "keywords": p.keywords.len(),
                    "search_console": p.gsc() })
        })
        .collect();
    json!({ "ok": true, "projekte": liste })
}

fn keywords(args: &Value) -> Value {
    let b = match laden() {
        Ok(b) => b,
        Err(e) => return e,
    };
    let Some(p) = b.projekt(s(args, "projekt")) else {
        return projekt_unbekannt();
    };
    let hoechst = grenze("keywordsJeAntwort");
    let anzahl = args.get("anzahl").and_then(Value::as_u64).map_or(hoechst, |n| (n as usize).clamp(1, hoechst));
    let nach = s(args, "nach");
    // Nach der Kennung, nicht nach der Stelle: ein gelöschtes Keyword verschiebt nichts.
    let start = if nach.is_empty() {
        0
    } else {
        match p.keywords.iter().position(|k| k.id == nach) {
            Some(i) => i + 1,
            None => {
                return nein(
                    "nach_unbekannt",
                    "Das Keyword, nach dem weitergelesen werden soll, gibt es nicht mehr.",
                    "Ohne nach von vorn lesen.",
                )
            }
        }
    };
    let teil: Vec<Value> = p
        .keywords
        .iter()
        .skip(start)
        .take(anzahl)
        .map(|k| json!({ "id": k.id, "wort": k.wort, "gruppe": k.gruppe }))
        .collect();
    let weiter = start + teil.len() < p.keywords.len();
    let nach = if weiter { teil.last().map(|k| k["id"].clone()).unwrap_or(Value::Null) } else { Value::Null };
    json!({ "ok": true, "projekt": p.id, "gesamt": p.keywords.len(), "keywords": teil, "nach": nach })
}

fn hinzufuegen(args: &Value) -> Value {
    let mut b = match laden() {
        Ok(b) => b,
        Err(e) => return e,
    };
    let projekt = s(args, "projekt").to_string();
    if b.projekt(&projekt).is_none() {
        return projekt_unbekannt();
    }
    let gruppe = s(args, "gruppe");
    let roh = args.get("keywords").and_then(Value::as_array).cloned().unwrap_or_default();
    if roh.is_empty() {
        return nein("keywords_fehlen", "Es kam kein Keyword mit.", "Gib keywords als Liste von Texten mit.");
    }
    if roh.len() > grenze("keywordsJeRuf") {
        return nein(
            "zu_viele",
            format!("Mehr als {} Keywords je Ruf gehen nicht.", grenze("keywordsJeRuf")),
            "Teil die Liste auf mehrere Rufe auf.",
        );
    }
    let neue: Vec<(String, String)> = roh
        .iter()
        .filter_map(|k| match k {
            Value::String(w) => Some((w.clone(), gruppe.to_string())),
            Value::Object(_) => {
                let g = if s(k, "gruppe").is_empty() { gruppe } else { s(k, "gruppe") };
                Some((s(k, "wort").to_string(), g.to_string()))
            }
            _ => None,
        })
        .collect();
    let a = match b.keywords_aufnehmen(&projekt, &neue) {
        Ok(a) => a,
        Err(m) => return nein("projekt_unbekannt", m, "Ruf ranking_projekte."),
    };
    if a.neu > 0 {
        if let Err(m) = b.sichern() {
            return nein("ablage", m, "Nichts wurde aufgenommen. Öffne die Kachel „Rankings“.");
        }
    }
    let abgewiesen: Vec<Value> = a.abgewiesen.iter().map(|(w, g)| json!({ "wort": w, "grund": g })).collect();
    json!({ "ok": true, "neu": a.neu, "schon_da": a.schon_da, "abgewiesen": abgewiesen })
}

fn jetzt() -> i64 {
    jhmod_modul::uhr::jetzt_ms().unwrap_or(0)
}

fn stand() -> Value {
    let b = match laden() {
        Ok(b) => b,
        Err(e) => return e,
    };
    let mut t = Takt::laden();
    let jetzt = jetzt();
    let bereit = t.bereit(jetzt);
    json!({ "ok": true,
            "laeuft": t.halt.is_none(),
            "halt": t.halt.map(takt::Halt::name),
            "grund": if t.grund.is_empty() { Value::Null } else { json!(t.grund) },
            "jetzt_bereit": bereit.is_ok(),
            "warum_nicht": bereit.err(),
            "heute": { "seiten": t.seiten, "budget": t.budget() },
            "seiten_faellig": crate::scan::offen(&b, jetzt),
            "keywords_taeglich_moeglich": auswertung::keywords_moeglich(),
            "zuletzt": if t.zuletzt.is_empty() { Value::Null } else { json!(t.zuletzt) },
            "zuletzt_ms": t.zuletzt_ms,
            "naechste_ms": t.naechste_ms })
}

fn mit_projekt(args: &Value, f: impl FnOnce(&crate::bestand::Projekt) -> Value) -> Value {
    let b = match laden() {
        Ok(b) => b,
        Err(e) => return e,
    };
    match b.projekt(s(args, "projekt")) {
        Some(p) => f(p),
        None => projekt_unbekannt(),
    }
}

fn ergebnisse(args: &Value) -> Value {
    mit_projekt(args, |p| {
        let hoechst = grenze("keywordsJeAntwort");
        let anzahl = args.get("anzahl").and_then(Value::as_u64).map_or(hoechst, |n| (n as usize).clamp(1, hoechst));
        let nach = s(args, "nach");
        let alle = auswertung::staende(p);
        let start = if nach.is_empty() {
            0
        } else {
            match alle.iter().position(|k| k.kid == nach) {
                Some(i) => i + 1,
                None => {
                    return nein(
                        "nach_unbekannt",
                        "Das Keyword, nach dem weitergelesen werden soll, gibt es nicht mehr.",
                        "Ohne nach von vorn lesen.",
                    )
                }
            }
        };
        let teil: Vec<Value> = alle.iter().skip(start).take(anzahl).map(auswertung::Stand::wert).collect();
        let weiter = start + teil.len() < alle.len();
        let nach = if weiter { teil.last().map(|k| k["id"].clone()).unwrap_or(Value::Null) } else { Value::Null };
        let u = auswertung::ueberblick(&alle);
        json!({ "ok": true, "projekt": p.id, "domain": p.domain, "gesamt": alle.len(), "gescannt": u.gescannt,
                "top3": u.top3, "top10": u.top10, "top100": u.top100, "keywords": teil, "nach": nach })
    })
}

fn veraenderungen(args: &Value) -> Value {
    mit_projekt(args, |p| {
        let tage = args.get("tage").and_then(Value::as_i64).unwrap_or(7).clamp(1, takt::wert("verlaufTage").max(1));
        let anzahl = args.get("anzahl").and_then(Value::as_u64).unwrap_or(10).clamp(1, 50) as usize;
        let (g, v) = auswertung::veraenderungen(p, tage, jetzt(), anzahl);
        json!({ "ok": true, "projekt": p.id, "tage": tage, "gewinner": g, "verlierer": v })
    })
}

fn anzeigen(args: &Value) -> Value {
    mit_projekt(args, |p| {
        let anzahl = args.get("anzahl").and_then(Value::as_u64).unwrap_or(20).clamp(1, 100) as usize;
        let l: Vec<Value> = auswertung::werber(p).iter().take(anzahl).map(auswertung::Werber::wert).collect();
        json!({ "ok": true, "projekt": p.id, "werbetreibende": l })
    })
}

fn vorschlaege(args: &Value) -> Value {
    mit_projekt(args, |p| {
        let (t, l) = auswertung::vorschlaege(p);
        if t.is_null() {
            return nein(
                "search_console_ungelesen",
                "Die Search Console wurde für dieses Projekt noch nicht gelesen.",
                "Der Mensch klickt im Projekt auf „Search Console lesen“; das Profil muss dort Zugriff haben.",
            );
        }
        let l: Vec<Value> = l.iter().map(|(w, k, i)| json!({ "wort": w, "klicks": k, "impressionen": i })).collect();
        json!({ "ok": true, "projekt": p.id, "property": p.gsc(), "gelesen_ms": t, "vorschlaege": l })
    })
}

fn ausfuhr(args: &Value) -> Value {
    mit_projekt(args, |p| match auswertung::ausfuhr(p, s(args, "nach")) {
        Ok((zeilen, nach)) => json!({ "ok": true, "format": "ranking-ausfuhr/1", "zeilen": zeilen, "nach": nach }),
        Err(_) => nein(
            "nach_unbekannt",
            "Das Keyword, nach dem weitergelesen werden soll, gibt es nicht mehr.",
            "Ohne nach von vorn lesen.",
        ),
    })
}
