//! Die Leseregeln der Google-Ergebnisseite (`daten/serp-regeln.json`) – eingebaut und, wenn der Herausgeber eine
//! neuere Fassung signiert hat, vom Dienst (`/v1/moduldaten/ranking/serp-regeln`, SDK `moduldaten`). Ändert Google
//! den Aufbau, muss so kein neues Modul ausgeliefert werden.
//!
//! Was vom Server kommt, ist nur Daten: dieselben Schlüssel wie die eingebaute Datei, Selektoren als Text, nie Code.
//! Der Leser gibt sie als JSON an `querySelectorAll`, nie an `eval`. Eine Fassung mit unbekanntem Schlüssel, falschem
//! Typ oder zu langem Text wird abgewiesen; dann gilt die letzte gültige weiter.

use std::cell::RefCell;

use jhmod_modul::moduldaten::{Fehler, Moduldaten};
use jhmod_modul::{speicher, Value};

const EINGEBAUT: &str = include_str!("../daten/serp-regeln.json");
const SCHLUESSEL: &str = include_str!("../daten/moduldaten-schluessel.json");
const DIENST: &str = include_str!("../daten/dienst.json");
const ABRUF_AB: &str = "regeln.abruf_ab";

thread_local! {
    static REGELN: RefCell<Option<Moduldaten>> = const { RefCell::new(None) };
}

fn dienst(name: &str) -> Value {
    DIENST.parse::<Value>().ok().map(|v| v[name].clone()).unwrap_or_default()
}

fn zeichen_hoechst() -> usize {
    dienst("selektorZeichenHoechst").as_u64().unwrap_or(2000) as usize
}

fn nein(text: String) -> Fehler {
    Fehler { code: "regeln_ungueltig", text }
}

/// Strenge Form: nur Schlüssel der eingebauten Datei, je Wert Text, Liste aus Text oder ganze Zahl wie eingebaut.
pub fn pruefen(v: &Value) -> Result<(), Fehler> {
    let eingebaut: Value = EINGEBAUT.parse().map_err(|_| nein("Die eingebaute Datei ist kaputt.".into()))?;
    let o = v.as_object().ok_or_else(|| nein("Die Regeln sind kein Objekt.".into()))?;
    let max = zeichen_hoechst();
    let text_ok = |t: &Value| t.as_str().is_some_and(|s| s.chars().count() <= max);
    for (k, wert) in o {
        let muster = eingebaut.get(k).ok_or_else(|| nein(format!("Unbekannter Schlüssel „{k}“.")))?;
        let passt = match muster {
            Value::String(_) => text_ok(wert),
            Value::Array(_) => wert.as_array().is_some_and(|l| !l.is_empty() && l.len() <= 20 && l.iter().all(text_ok)),
            Value::Number(_) => wert.as_i64().is_some(),
            _ => false,
        };
        if !passt {
            return Err(nein(format!("„{k}“ hat nicht die erwartete Form.")));
        }
    }
    Ok(())
}

fn mit<T>(f: impl FnOnce(&mut Moduldaten) -> T) -> Option<T> {
    REGELN.with(|r| {
        let mut r = r.borrow_mut();
        if r.is_none() {
            let neu = Moduldaten::neu("ranking", "serp-regeln", EINGEBAUT, SCHLUESSEL).and_then(|m| m.pruefer(pruefen));
            match neu {
                Ok(mut m) => {
                    // Was zuletzt angenommen wurde; ein Fehler steht in meldung(), die eingebaute Fassung gilt.
                    let _ = m.laden();
                    *r = Some(m);
                }
                Err(_) => return None,
            }
        }
        r.as_mut().map(f)
    })
}

/// Die geltenden Regeln: die neueste gültige Fassung vom Dienst, sonst die eingebaute.
pub fn aktuell() -> Value {
    mit(|m| m.aktuell().clone()).unwrap_or_else(|| EINGEBAUT.parse().unwrap_or_default())
}

/// Für die Ansicht: Folge (0 = eingebaut) und, falls eine Fassung abgewiesen wurde, der Satz dazu. Ein Abruf, der
/// nicht durchkam (`abruf_*`, etwa weil die Origin noch nicht freigegeben ist), ist kein Befund: dann gelten die
/// bisherigen Regeln und der nächste Versuch kommt von selbst.
pub fn stand() -> (u64, Option<String>) {
    mit(|m| {
        let satz = m.meldung().filter(|f| !f.code.starts_with("abruf_")).map(|f| format!("{} ({})", f.text, f.code));
        (m.folge(), satz)
    })
    .unwrap_or((0, None))
}

/// Im Zeitplan: alle paar Stunden beim Dienst nachsehen. Nichts veröffentlicht ist kein Fehler.
pub fn abruf_wenn_faellig(jetzt: i64) {
    let ab = speicher::lesen(ABRUF_AB).ok().flatten().and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
    if jetzt < ab {
        return;
    }
    let origin = dienst("origin").as_str().unwrap_or_default().to_string();
    if origin.is_empty() {
        return;
    }
    let ok = mit(|m| m.abrufen(&origin)).unwrap_or(Ok(false));
    let minuten = if ok.is_ok() { dienst("abrufMinuten") } else { dienst("nachFehlschlagMinuten") };
    let naechster = jetzt + minuten.as_i64().unwrap_or(360).max(10) * 60_000;
    let _ = speicher::schreiben(ABRUF_AB, &naechster.to_string());
}

#[cfg(test)]
pub fn zuruecksetzen() {
    REGELN.with(|r| *r.borrow_mut() = None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use jhmod_modul::json;

    #[test]
    fn eingebaute_regeln_bestehen_die_eigene_pruefung() {
        assert!(pruefen(&EINGEBAUT.parse().unwrap()).is_ok());
    }

    #[test]
    fn fremde_schluessel_falsche_typen_und_langer_text_fallen_durch() {
        assert_eq!(pruefen(&json!({ "skript": "alert(1)" })).unwrap_err().code, "regeln_ungueltig");
        assert!(pruefen(&json!({ "captcha": 5 })).is_err());
        assert!(pruefen(&json!({ "ergebnisBlock": [] })).is_err());
        assert!(pruefen(&json!({ "ergebnisBlock": [1] })).is_err());
        assert!(pruefen(&json!({ "captcha": "a".repeat(zeichen_hoechst() + 1) })).is_err());
        assert!(pruefen(&json!([])).is_err());
        assert!(pruefen(&json!({ "captcha": "#neu", "fassung": 2 })).is_ok());
    }

    #[test]
    fn eingetragen_ist_nur_der_schluessel_des_inhabers() {
        let ids: Vec<String> =
            jhmod_modul::moduldaten::schluessel_laden(SCHLUESSEL).unwrap().into_iter().map(|k| k.id).collect();
        assert_eq!(ids, ["ad24655232b79974"]);
    }

    #[test]
    fn ohne_angenommene_fassung_gilt_die_eingebaute() {
        speicher::ersatz_leeren();
        zuruecksetzen();
        assert_eq!(stand(), (0, None));
        assert_eq!(aktuell()["captchaPfad"], "/sorry/");
    }

    #[test]
    fn ein_abruf_ohne_netz_ist_kein_befund_und_wartet() {
        speicher::ersatz_leeren();
        zuruecksetzen();
        jhmod_modul::ersatz::setzen(
            |_, _| json!({ "ok": false, "code": "origin_nicht_freigegeben", "message": "nein", "next": "x" }),
        );
        let jetzt = 1_797_591_600_000;
        abruf_wenn_faellig(jetzt);
        assert_eq!(stand(), (0, None));
        let ab: i64 = speicher::lesen(ABRUF_AB).unwrap().unwrap().parse().unwrap();
        assert!(ab >= jetzt + 10 * 60_000, "der nächste Versuch wartet");
        // Vor dem Termin wird nicht erneut gefragt.
        jhmod_modul::ersatz::setzen(|_, _| panic!("zu früh gefragt"));
        abruf_wenn_faellig(jetzt + 60_000);
    }
}
