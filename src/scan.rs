//! Eine Ergebnisseite scannen: was dran ist, die Befehle an das eigene Profil, Auslesen und Ablegen.
//!
//! Je Keyword liegt unter `k.<id>` alles Gescannte: die Seiten 1–10 (Domains der Treffer, bei der eigenen und den
//! hervorgehobenen Domains auch URL und Titel), die Zählung der Anzeigen und der Verlauf der eigenen Position.
//! Je Projekt liegt unter `z.<id>` eine Zusammenfassung, damit Ansicht und Auswahl mit einem Lesen auskommen.

use jhmod_modul::profil::Sitzung;
use jhmod_modul::{json, speicher, werkzeug, Antwort, Map, Value};

use crate::bestand::{grenze, s, speicher_satz, Projekt};
use crate::takt::{self, Halt, Takt};

const REGELN: &str = include_str!("../daten/serp-regeln.json");
const LESER: &str = include_str!("leser.js");
const GSC_LESER: &str = include_str!("gsc.js");
pub const ZIEL: &str = "Google-Rankings deiner Keywords prüfen (Modul Rankings)";
const TAG_MS: i64 = 86_400_000;

fn regeln() -> Value {
    let mut r: Value = REGELN.parse().unwrap_or_default();
    r["trefferHoechst"] = grenze("trefferJeSeiteHoechst").into();
    r["anzeigenHoechst"] = grenze("anzeigenJeSeiteHoechst").into();
    r["vorschlaegeHoechst"] = grenze("vorschlaegeHoechst").into();
    r
}

pub fn ausdruck(vorlage: &str) -> String {
    vorlage.replace("__REGELN__", &regeln().to_string())
}

/// Prozent-Kodierung für einen Wert in der Adresse.
pub fn kodiert(t: &str) -> String {
    let mut o = String::new();
    for b in t.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            b' ' => o.push('+'),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

pub fn suchadresse(p: &Projekt, wort: &str, seite: i64) -> String {
    let mut a = format!("https://www.google.com/search?q={}&hl={}&gl={}", kodiert(wort), p.sprache, p.land);
    if seite > 1 {
        a += &format!("&start={}", (seite - 1) * 10);
    }
    a
}

/// Domain einer Adresse, klein und ohne `www.`.
pub fn domain_von(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next().unwrap_or_default().to_lowercase();
    host.strip_prefix("www.").unwrap_or(&host).to_string()
}

pub fn passt(domain: &str, ziel: &str) -> bool {
    !ziel.is_empty() && (domain == ziel || domain.ends_with(&format!(".{ziel}")))
}

// ---------------- Ablage ----------------

pub fn k_laden(kid: &str) -> Value {
    match speicher::lesen(&format!("k.{kid}")) {
        Ok(Some(t)) => t.parse().unwrap_or_else(|_| json!({})),
        _ => json!({}),
    }
}

fn k_sichern(kid: &str, v: &Value) -> Result<(), String> {
    speicher::schreiben(&format!("k.{kid}"), &v.to_string()).map_err(speicher_satz)
}

pub fn z_laden(pid: &str) -> Map<String, Value> {
    match speicher::lesen(&format!("z.{pid}")) {
        Ok(Some(t)) => t.parse::<Value>().ok().and_then(|v| v.as_object().cloned()).unwrap_or_default(),
        _ => Map::new(),
    }
}

fn z_sichern(pid: &str, z: &Map<String, Value>) -> Result<(), String> {
    speicher::schreiben(&format!("z.{pid}"), &Value::Object(z.clone()).to_string()).map_err(speicher_satz)
}

/// Alles, was zu einem Keyword gescannt wurde, beim Herausnehmen weg; die Zusammenfassung schreibt der Aufrufer.
pub fn keyword_vergessen(pid: &str, kid: &str) {
    let _ = speicher::loeschen(&format!("k.{kid}"));
    let mut z = z_laden(pid);
    if z.remove(kid).is_some() {
        let _ = z_sichern(pid, &z);
    }
}

/// Ein Projekt ist weg: alles Gescannte dazu auch.
pub fn projekt_vergessen(p: &Projekt) {
    for k in &p.keywords {
        let _ = speicher::loeschen(&format!("k.{}", k.id));
    }
    let _ = speicher::loeschen(&format!("z.{}", p.id));
    let _ = speicher::loeschen(&format!("g.{}", p.id));
}

/// Land oder Sprache geändert: die alten Seiten gelten nicht mehr, der Scan beginnt neu. Sonst (Domain, hervorgehobene
/// Mitbewerber) wird die Zusammenfassung aus den abgelegten Seiten neu gerechnet; ein neuer Scan ist nicht nötig.
pub fn projekt_geaendert(alt: &Projekt, neu: &Projekt, jetzt: i64) {
    if alt.land != neu.land || alt.sprache != neu.sprache {
        for k in &alt.keywords {
            let _ = speicher::loeschen(&format!("k.{}", k.id));
        }
        let _ = speicher::loeschen(&format!("z.{}", alt.id));
        return;
    }
    let mut z = Map::new();
    for k in &neu.keywords {
        let kv = k_laden(&k.id);
        if kv["seiten"].is_array() {
            z.insert(k.id.clone(), zusammenfassen(neu, &kv, jetzt));
        }
    }
    let _ = z_sichern(&neu.id, &z);
}

/// Position einer Domain über die gescannten Seiten hinweg (1 = erster organischer Treffer).
pub fn position(k: &Value, ziel: &str) -> Option<i64> {
    let mut vorher = 0i64;
    for seite in k["seiten"].as_array().into_iter().flatten() {
        let d = seite["d"].as_array()?;
        if let Some(i) = d.iter().position(|x| passt(x.as_str().unwrap_or_default(), ziel)) {
            return Some(vorher + i as i64 + 1);
        }
        vorher += d.len() as i64;
        if seite["w"] == false {
            return None;
        }
    }
    None
}

/// Bis zu welchem Platz gescannt ist (für „nicht in den ersten n“).
pub fn tiefe(k: &Value) -> i64 {
    let mut n = 0;
    for seite in k["seiten"].as_array().into_iter().flatten() {
        let Some(d) = seite["d"].as_array() else { break };
        n += d.len() as i64;
        if seite["w"] == false {
            break;
        }
    }
    n
}

/// Was die Zusammenfassung zu einem Keyword trägt.
fn zusammenfassen(p: &Projekt, k: &Value, jetzt: i64) -> Value {
    let seiten = k["seiten"].as_array().cloned().unwrap_or_default();
    let ts: Vec<i64> = (0..10).map(|i| seiten.get(i).and_then(|s| s["t"].as_i64()).unwrap_or(0)).collect();
    let ws: Vec<bool> = (0..10).map(|i| seiten.get(i).is_some_and(|s| s["w"] != false)).collect();
    let mut h = Map::new();
    for m in &p.mitbewerber {
        h.insert(m.clone(), position(k, m).map_or(Value::Null, Value::from));
    }
    let eigen = position(k, &p.domain);
    let url = eigen.and_then(|pos| eigene_url(k, &p.domain, pos)).unwrap_or_default();
    let vor7 = verlauf_am(k, jetzt - 7 * TAG_MS);
    let anz = &k["anz"];
    let scans = anz["scans"].as_i64().unwrap_or(0);
    // Je Werbetreibendem: [Name, gesehen, Summe der Plätze, erstes Mal, letztes Mal], die häufigsten zuerst.
    let mut werber: Vec<Value> =
        anz["w"].as_object().into_iter().flatten().map(|(n, w)| json!([n, w[0], w[1], w[2], w[3]])).collect();
    werber.sort_by(|a, b| b[1].as_i64().cmp(&a[1].as_i64()).then(a[0].as_str().cmp(&b[0].as_str())));
    werber.truncate(10);
    let letzte_anz = seiten.first().map_or(0, |s| s["a"].as_array().map_or(0, Vec::len));
    let mut z = json!({ "p": eigen, "tief": tiefe(k), "ts": ts, "ws": ws, "h": h, "url": url, "a": letzte_anz,
            "scans": scans, "werber": werber });
    if let Some(v) = vor7 {
        z["p7"] = v;
    }
    z
}

fn eigene_url(k: &Value, domain: &str, pos: i64) -> Option<String> {
    let mut vorher = 0;
    for seite in k["seiten"].as_array()? {
        let d = seite["d"].as_array()?;
        if pos <= vorher + d.len() as i64 {
            let i = pos - vorher - 1;
            return seite["u"].as_array()?.iter().find(|e| e[0].as_i64() == Some(i)).and_then(|e| {
                let u = e[1].as_str()?;
                passt(&domain_von(u), domain).then(|| u.to_string())
            });
        }
        vorher += d.len() as i64;
    }
    None
}

/// Eigene Position am Tag von `ms` oder davor (höchstens drei Tage vorher), aus dem Verlauf; `None` ohne Eintrag.
fn verlauf_am(k: &Value, ms: i64) -> Option<Value> {
    let tag = takt::lokal(ms).0;
    let frueh = takt::lokal(ms - 3 * TAG_MS).0;
    k["v"]
        .as_array()
        .into_iter()
        .flatten()
        .rfind(|e| {
            let t = e[0].as_str().unwrap_or_default();
            t <= tag.as_str() && t >= frueh.as_str()
        })
        .map(|e| e[1].clone())
}

// ---------------- Auswahl ----------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Auftrag {
    Seite { pid: String, kid: String, wort: String, seite: i64 },
}

/// Die Seite, die am längsten nicht gescannt wurde und fällig ist. Seite n nur, wenn Seite n−1 eine nächste Seite hatte.
pub fn naechster(bestand: &crate::bestand::Bestand, jetzt: i64) -> Option<Auftrag> {
    let hoechst = takt::wert("seitenHoechst").clamp(1, 10);
    let mut best: Option<(i64, i64, Auftrag)> = None;
    for p in &bestand.projekte {
        let z = z_laden(&p.id);
        for k in &p.keywords {
            let e = z.get(&k.id).cloned().unwrap_or_default();
            let ts = |i: i64| e["ts"].get(i as usize).and_then(Value::as_i64).unwrap_or(0);
            let ws = |i: i64| e["ws"].get(i as usize).and_then(Value::as_bool).unwrap_or(false);
            for seite in 1..=hoechst {
                if seite > 1 && (ts(seite - 2) == 0 || !ws(seite - 2)) {
                    break;
                }
                let tage = if seite <= 3 { takt::wert("seite1bis3Tage") } else { takt::wert("seite4bis10Tage") };
                let zuletzt = ts(seite - 1);
                // Eine Stunde Spiel, damit ein Tagesrhythmus nicht jeden Tag später rutscht.
                if zuletzt != 0 && jetzt - zuletzt < tage * TAG_MS - 3_600_000 {
                    continue;
                }
                let schluessel = (zuletzt, seite);
                if best.as_ref().is_none_or(|(t, s, _)| schluessel < (*t, *s)) {
                    let a = Auftrag::Seite { pid: p.id.clone(), kid: k.id.clone(), wort: k.wort.clone(), seite };
                    best = Some((zuletzt, seite, a));
                }
            }
        }
    }
    best.map(|(_, _, a)| a)
}

/// Wie viele Seiten insgesamt noch fällig sind (für die Anzeige).
pub fn offen(bestand: &crate::bestand::Bestand, jetzt: i64) -> i64 {
    let hoechst = takt::wert("seitenHoechst").clamp(1, 10);
    let mut n = 0;
    for p in &bestand.projekte {
        let z = z_laden(&p.id);
        for k in &p.keywords {
            let e = z.get(&k.id).cloned().unwrap_or_default();
            let ts = |i: i64| e["ts"].get(i as usize).and_then(Value::as_i64).unwrap_or(0);
            let ws = |i: i64| e["ws"].get(i as usize).and_then(Value::as_bool).unwrap_or(false);
            for seite in 1..=hoechst {
                if seite > 1 && (ts(seite - 2) == 0 || !ws(seite - 2)) {
                    // Noch nie bis hier gescannt: zählt als fällig, solange Seite 1 fehlt.
                    if ts(0) == 0 {
                        n += hoechst - seite + 1;
                    }
                    break;
                }
                let tage = if seite <= 3 { takt::wert("seite1bis3Tage") } else { takt::wert("seite4bis10Tage") };
                let zuletzt = ts(seite - 1);
                if zuletzt == 0 || jetzt - zuletzt >= tage * TAG_MS - 3_600_000 {
                    n += 1;
                }
            }
        }
    }
    n
}

// ---------------- Ausführen ----------------

/// Was ein Scan ergab, als Satz für den Menschen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ausgang {
    Gelesen(String),
    /// Kein Lauf jetzt (Budget, Uhrzeit, Halt); der Satz sagt warum.
    Nichts(String),
    Halt(Halt, String),
    Fehler(String),
}

fn abweisung(code: &str, message: &str, next: Option<&str>) -> String {
    let satz = match next {
        Some(n) if !n.is_empty() => format!("{message} {n}"),
        _ => message.to_string(),
    };
    if code.is_empty() {
        satz
    } else {
        format!("{satz} ({code})")
    }
}

/// Hält gerade ein Mensch das Profil (Übernahme im Launcher)? Dann wartet der Scan, bis er es freigibt.
fn beim_menschen(code: &str) -> bool {
    matches!(code, "profil_beim_menschen" | "profil_belegt" | "cdp_mensch_am_zug")
}

/// Ist eine Abweisung des Hosts eine, die nur ein Mensch löst (Freigabe), oder ein vorübergehender Fehler?
fn freigabe(code: &str) -> bool {
    code == jhmod_modul::profil::WARTET
        || code.starts_with("cdp_")
        || matches!(
            code,
            "werkzeug_nicht_im_modul"
                | "jhmod.faehigkeit_fehlt"
                | "zugang_unbekannt"
                | "zugang_gesperrt"
                | "faehigkeit_gesperrt"
                | "neustart_noetig"
                | "connector_aus"
                | "jhmod.connector_fehlt"
                | "profil_nicht_angelegt"
        )
}

/// Holt das Fenster des eigenen Profils nach vorn. `Err` mit Satz, wenn es kein Profil gibt oder der Host abweist.
pub fn nach_vorn(sitzung: &Sitzung) -> Result<(), String> {
    let profil =
        eigenes_profil(sitzung).ok_or("Das Modul hat noch kein eigenes Profil. Es entsteht beim ersten Scan.")?;
    match werkzeug("profil_nach_vorn", &json!({ "profile": profil })) {
        Antwort::Ok(_) => Ok(()),
        Antwort::Abgewiesen { code, message, next } => Err(abweisung(&code, &message, next.as_deref())),
        Antwort::Fehler(f) => Err(f),
    }
}

fn eigenes_profil(sitzung: &Sitzung) -> Option<String> {
    sitzung
        .profil()
        .map(str::to_string)
        .or_else(|| speicher::lesen(jhmod_modul::profil::ABLAGE).ok().flatten())
        .filter(|p| !p.is_empty())
}

/// Der Mensch ist fertig: der Eintrag „Wartet auf dich“ im Launcher verschwindet. Ohne Eintrag oder auf älteren Hosts
/// ist das kein Fehler.
pub fn mensch_fertig(sitzung: &Sitzung) {
    if let Some(profil) = eigenes_profil(sitzung) {
        let _ = werkzeug("profil_mensch_fertig", &json!({ "profile": profil }));
    }
}

/// Der Weg zum Profil, wenn es kein Fenster gibt, das nach vorn kann (ohne Fenster gestartet, ressourcensparend).
pub const OHNE_FENSTER: &str =
    "Das Ranking-Profil läuft ohne sichtbares Fenster. So kommst du dran: im Launcher die Kachel \
des Profils groß öffnen, „Übernehmen“, dann „Bedienen …“ (Windows fragt einmal). Bist du fertig, beende das Profil im \
Launcher; der Scan öffnet es danach selbst wieder.";

/// Holt den Menschen an das Profil: Fenster nach vorn, sonst der Weg über die Kachel im Launcher; dazu eine Nachricht im
/// Launcher (und am Handy), weil bei einem Lauf ohne Fenster nichts von selbst aufspringt. Liefert den Satz, wo er es
/// findet.
pub fn mensch_holen(sitzung: &Sitzung, anlass: &str) -> String {
    // Ab Jihad mit profil_mensch_holen: Fenster nach vorn oder Hauptfenster mit Satz, dazu „Wartet auf dich“ im
    // Launcher, bis das Modul profil_mensch_fertig sagt. Ältere Hosts kennen es nicht: dann der Weg wie bisher.
    if let Some(profil) = eigenes_profil(sitzung) {
        match werkzeug("profil_mensch_holen", &json!({ "profile": profil, "anlass": anlass })) {
            Antwort::Ok(v) if !s(&v, "satz").is_empty() => return s(&v, "satz").to_string(),
            Antwort::Ok(_) => return "Jihad zeigt dir im Launcher, wo das Ranking-Profil ist.".into(),
            _ => {}
        }
    }
    let wo = match nach_vorn(sitzung) {
        Ok(()) => "Das Fenster des Ranking-Profils ist vorn.".to_string(),
        Err(_) => OHNE_FENSTER.to_string(),
    };
    let text =
        format!("Rankings: {anlass} Der Scan wartet auf dich. Öffne das Modul „Rankings“, dort steht, was zu tun ist.");
    // Ohne die Fähigkeit „seiten“ weist der Host die Nachricht ab; die Kachel zeigt den Halt trotzdem.
    let _ = werkzeug("nachricht_anzeigen", &json!({ "text": text, "von": "Rankings" }));
    wo
}

fn lesen_in(sitzung: &mut Sitzung, adresse: &str, warten: &str, frist: i64, leser: &str) -> Result<Value, Ausgang> {
    let schritte = [
        json!({ "methode": "Page.navigate", "params": { "url": adresse } }),
        json!({ "warten_bis": { "ausdruck": warten, "frist": frist } }),
        json!({ "methode": "Runtime.evaluate", "params": { "expression": ausdruck(leser), "returnByValue": true } }),
    ];
    match sitzung.senden(ZIEL, &schritte) {
        Antwort::Ok(v) => {
            if v["ok"] == false {
                // Die Seite kam nicht in der Frist: zählt wie ein unbekannter Aufbau.
                return Ok(json!({ "art": "unbekannt", "grund": v["grund"] }));
            }
            let wert = &v["ergebnisse"][2]["ergebnis"]["result"]["value"];
            if wert.is_object() {
                Ok(wert.clone())
            } else {
                Ok(json!({ "art": "unbekannt" }))
            }
        }
        Antwort::Abgewiesen { code, message, next } => {
            let satz = abweisung(&code, &message, next.as_deref());
            if beim_menschen(&code) {
                return Err(Ausgang::Halt(
                    Halt::Mensch,
                    "Du hältst das Ranking-Profil gerade (im Launcher übernommen oder selbst geöffnet). Bist du \
                     fertig, beende es im Launcher; der Scan versucht es alle paar Minuten von selbst."
                        .into(),
                ));
            }
            if freigabe(&code) {
                Err(Ausgang::Halt(Halt::Freigabe, satz))
            } else {
                Err(Ausgang::Fehler(satz))
            }
        }
        Antwort::Fehler(f) => Err(Ausgang::Fehler(f)),
    }
}

fn warten_serp() -> String {
    let r = regeln();
    format!(
        "document.readyState === 'complete' && (location.pathname.startsWith({pfad}) || location.hostname.startsWith('consent.') || !!document.querySelector({bereit}))",
        pfad = Value::from(s(&r, "captchaPfad")),
        bereit = Value::from(s(&r, "bereit"))
    )
}

/// Scannt die nächste fällige Seite, wenn Takt und Budget es erlauben. `sofort`: der Mensch hat geklickt, der Abstand
/// gilt dann nicht (Budget, Uhrzeit und Halt schon).
pub fn schritt(
    sitzung: &mut Sitzung,
    bestand: &crate::bestand::Bestand,
    takt: &mut Takt,
    jetzt: i64,
    sofort: bool,
) -> Ausgang {
    if sofort {
        takt.naechste_ms = takt.naechste_ms.min(jetzt);
    }
    if let Err(warum) = takt.bereit(jetzt) {
        return Ausgang::Nichts(warum);
    }
    let Some(Auftrag::Seite { pid, kid, wort, seite }) = naechster(bestand, jetzt) else {
        return Ausgang::Nichts("Alle Keywords sind aktuell.".into());
    };
    let Some(p) = bestand.projekt(&pid) else { return Ausgang::Nichts("Projekt fehlt.".into()) };
    let r = match lesen_in(sitzung, &suchadresse(p, &wort, seite), &warten_serp(), 15, LESER) {
        Ok(r) => r,
        Err(Ausgang::Halt(h, satz)) => {
            takt.halten(h, satz.clone(), jetzt);
            return Ausgang::Halt(h, satz);
        }
        Err(a) => {
            // Vorübergehend: später noch einmal, nicht sofort.
            takt.naechste_ms = jetzt + takt::wert("abstandSekunden") * 1000;
            return a;
        }
    };
    takt.gezaehlt(jetzt);
    takt.zuletzt = format!("„{wort}“, Seite {seite}");
    takt.zuletzt_ms = jetzt;
    match s(&r, "art") {
        "captcha" => {
            let wo = mensch_holen(sitzung, "Google zeigt ein CAPTCHA.");
            let satz = format!("Google zeigt ein CAPTCHA. {wo} Löse es dort und klick dann hier auf „Gelöst, weiter“.");
            takt.halten(Halt::Captcha, satz.clone(), jetzt);
            Ausgang::Halt(Halt::Captcha, satz)
        }
        "zustimmung" => {
            let wo = mensch_holen(sitzung, "Google fragt nach der Zustimmung zu Cookies.");
            let satz = format!(
                "Google fragt im Ranking-Profil nach der Zustimmung zu Cookies. {wo} Entscheide dort selbst und klick dann hier auf „Weiter“."
            );
            takt.halten(Halt::Zustimmung, satz.clone(), jetzt);
            Ausgang::Halt(Halt::Zustimmung, satz)
        }
        "treffer" if r["angemeldet"] != true => {
            let wo = mensch_holen(sitzung, "Das Ranking-Profil ist nicht bei Google angemeldet.");
            let satz = format!(
                "Das Ranking-Profil ist nicht bei Google angemeldet. {wo} Melde dich dort an (am besten mit einem eigenen Konto nur dafür) und klick dann hier auf „Weiter“."
            );
            takt.halten(Halt::Anmelden, satz.clone(), jetzt);
            Ausgang::Halt(Halt::Anmelden, satz)
        }
        "treffer" => {
            takt.unbekannt_folge = 0;
            match ablegen(p, &kid, seite, &r, jetzt) {
                Ok(n) => Ausgang::Gelesen(format!("„{wort}“, Seite {seite}: {n}.")),
                Err(m) => Ausgang::Fehler(m),
            }
        }
        _ => {
            takt.unbekannt_folge += 1;
            if takt.unbekannt_folge >= takt::wert("unbekanntHoechst") {
                let satz = format!(
                    "Google zeigt {} Mal hintereinander einen Seitenaufbau, den das Modul nicht kennt. Der Scan hält an, damit kein falsches Ranking entsteht. Die Ausleseregeln müssen erneuert werden.",
                    takt.unbekannt_folge
                );
                takt.halten(Halt::Unbekannt, satz.clone(), jetzt);
                Ausgang::Halt(Halt::Unbekannt, satz)
            } else {
                Ausgang::Fehler(format!("„{wort}“, Seite {seite}: Seitenaufbau unbekannt, wird später wiederholt."))
            }
        }
    }
}

/// Legt eine gelesene Seite ab und erneuert Verlauf, Anzeigen und Zusammenfassung.
pub fn ablegen(p: &Projekt, kid: &str, seite: i64, r: &Value, jetzt: i64) -> Result<String, String> {
    let mut k = k_laden(kid);
    if !k["seiten"].is_array() {
        k["seiten"] = json!([]);
    }
    let treffer = r["treffer"].as_array().cloned().unwrap_or_default();
    let mut d = vec![];
    let mut u = vec![];
    let wichtig = |dom: &str| passt(dom, &p.domain) || p.mitbewerber.iter().any(|m| passt(dom, m));
    for (i, t) in treffer.iter().enumerate() {
        let dom = domain_von(s(t, "url"));
        if wichtig(&dom) {
            u.push(json!([i, s(t, "url"), s(t, "titel")]));
        }
        d.push(Value::from(dom));
    }
    let anzeigen: Vec<Value> = r["anzeigen"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            let name = werber_name(a);
            json!([s(a, "platz"), a["nr"].as_i64().unwrap_or(0), s(a, "art"), name, s(a, "titel"), s(a, "preis")])
        })
        .collect();
    let eintrag = json!({ "t": jetzt, "d": d, "u": u, "w": r["weiter"] == true, "a": anzeigen });
    let seiten = k["seiten"].as_array_mut().expect("eben gesetzt");
    let i = (seite - 1) as usize;
    while seiten.len() <= i {
        seiten.push(Value::Null);
    }
    seiten[i] = eintrag;
    // Hat diese Seite keine nächste, sind ältere Seiten dahinter ungültig.
    if r["weiter"] != true {
        seiten.truncate(i + 1);
    }
    if seite == 1 {
        anzeigen_zaehlen(&mut k, &anzeigen, jetzt);
    }
    // Verlauf: eigene Position heute (null = nicht in den gescannten Seiten).
    let tag = takt::lokal(jetzt).0;
    let pos = position(&k, &p.domain);
    let mut v = k["v"].as_array().cloned().unwrap_or_default();
    if v.last().and_then(|e| e[0].as_str()) == Some(tag.as_str()) {
        v.pop();
    }
    v.push(json!([tag, pos]));
    let behalten = takt::wert("verlaufTage").max(1) as usize;
    if v.len() > behalten {
        v.drain(..v.len() - behalten);
    }
    k["v"] = Value::Array(v);
    k_sichern(kid, &k)?;
    let mut z = z_laden(&p.id);
    z.insert(kid.to_string(), zusammenfassen(p, &k, jetzt));
    z_sichern(&p.id, &z)?;
    let eigen = match pos {
        Some(n) => format!("{} auf Platz {n}", p.domain),
        None => format!("{} nicht unter den ersten {}", p.domain, tiefe(&k)),
    };
    Ok(format!("{} Treffer, {} Anzeigen, {eigen}", d.len(), anzeigen.len()))
}

/// Name des Werbetreibenden: Domain der Anzeige, sonst die angezeigte Adresse, bei Produktanzeigen der Händler.
pub fn werber_name(a: &Value) -> String {
    let dom = s(a, "domain");
    if !dom.is_empty() {
        return domain_von(dom);
    }
    let angezeigt = s(a, "anzeigeUrl");
    if s(a, "art") == "produkt" {
        return if angezeigt.is_empty() { "Produktanzeige".into() } else { format!("{angezeigt} (Produkte)") };
    }
    let erstes = angezeigt.split([' ', '›']).find(|t| t.contains('.')).unwrap_or(angezeigt);
    let d = domain_von(erstes);
    if d.is_empty() {
        "unbekannt".into()
    } else {
        d
    }
}

/// Je Werbetreibendem: [gesehen, Summe der Plätze, erstes Mal, letztes Mal]; dazu die Zahl der Scans von Seite 1.
fn anzeigen_zaehlen(k: &mut Value, anzeigen: &[Value], jetzt: i64) {
    if !k["anz"].is_object() {
        k["anz"] = json!({ "scans": 0, "w": {} });
    }
    let scans = k["anz"]["scans"].as_i64().unwrap_or(0) + 1;
    k["anz"]["scans"] = scans.into();
    let mut schon = std::collections::HashSet::new();
    for a in anzeigen {
        let name = a[3].as_str().unwrap_or_default().to_string();
        if !schon.insert(name.clone()) {
            continue;
        }
        let platz = match a[0].as_str() {
            Some("oben") => a[1].as_i64().unwrap_or(1),
            Some("unten") => 10 + a[1].as_i64().unwrap_or(1),
            _ => 20 + a[1].as_i64().unwrap_or(1),
        };
        let w = &mut k["anz"]["w"][&name];
        if w.is_array() {
            w[0] = (w[0].as_i64().unwrap_or(0) + 1).into();
            w[1] = (w[1].as_i64().unwrap_or(0) + platz).into();
            w[3] = jetzt.into();
        } else {
            *w = json!([1, platz, jetzt, jetzt]);
        }
    }
}

/// Platz als Text: 1–4 oben, 11–13 unten, ab 21 Produktanzeigen.
pub fn platz_text(mittel: f64) -> String {
    if mittel <= 10.0 {
        format!("oben {:.1}", mittel)
    } else if mittel <= 20.0 {
        format!("unten {:.1}", mittel - 10.0)
    } else {
        "Produkte".into()
    }
}

// ---------------- Search Console ----------------

pub fn gsc_adresse(property: &str) -> String {
    format!(
        "https://search.google.com/search-console/performance/search-analytics?resource_id={}&num_of_days=28",
        kodiert(property)
    )
}

/// Liest die Suchanfragen aus der Search Console im selben Profil und legt sie als Vorschläge ab.
pub fn gsc_lesen(sitzung: &mut Sitzung, p: &Projekt, jetzt: i64) -> Result<usize, String> {
    let warten = format!(
        "document.readyState === 'complete' && !!document.querySelector({})",
        Value::from(s(&regeln(), "gscZeile"))
    );
    let r = match lesen_in(sitzung, &gsc_adresse(&p.gsc()), &warten, 20, GSC_LESER) {
        Ok(r) => r,
        Err(Ausgang::Halt(_, satz) | Ausgang::Fehler(satz) | Ausgang::Nichts(satz) | Ausgang::Gelesen(satz)) => {
            return Err(satz)
        }
    };
    if s(&r, "art") != "zeilen" {
        let wo = match nach_vorn(sitzung) {
            Ok(()) => "Das Fenster des Ranking-Profils ist vorn.",
            Err(_) => OHNE_FENSTER,
        };
        return Err(format!(
            "In der Search Console kam keine Tabelle für „{}“. {wo} Prüf dort, ob dieses Konto Zugriff auf die Property hat, und trag sie unter „Bearbeiten“ richtig ein.",
            p.gsc()
        ));
    }
    let zeilen = r["zeilen"].as_array().cloned().unwrap_or_default();
    let v = json!({ "t": jetzt, "property": p.gsc(), "zeilen": zeilen });
    speicher::schreiben(&format!("g.{}", p.id), &v.to_string()).map_err(speicher_satz)?;
    Ok(zeilen.len())
}

pub fn gsc_laden(pid: &str) -> Value {
    match speicher::lesen(&format!("g.{pid}")) {
        Ok(Some(t)) => t.parse().unwrap_or_default(),
        _ => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adressen_und_domains() {
        assert_eq!(kodiert("blumen & söhne"), "blumen+%26+s%C3%B6hne");
        assert_eq!(domain_von("https://WWW.Shop.Beispiel.de:8443/a?b"), "shop.beispiel.de");
        assert!(passt("shop.beispiel.de", "beispiel.de") && !passt("nichtbeispiel.de", "beispiel.de"));
        let p = Projekt { land: "de".into(), sprache: "de".into(), ..Default::default() };
        assert_eq!(suchadresse(&p, "rosen", 3), "https://www.google.com/search?q=rosen&hl=de&gl=de&start=20");
    }

    #[test]
    fn leser_passt_in_einen_befehl() {
        assert!(ausdruck(LESER).len() < 20_000 && ausdruck(GSC_LESER).len() < 20_000);
        assert!(!ausdruck(LESER).contains("__REGELN__"));
    }

    #[test]
    fn werbetreibende_werden_benannt() {
        assert_eq!(werber_name(&json!({ "domain": "www.blumen.de", "art": "text" })), "blumen.de");
        assert_eq!(
            werber_name(&json!({ "anzeigeUrl": "https://www.rosen-shop.de › angebote", "art": "text" })),
            "rosen-shop.de"
        );
        assert_eq!(werber_name(&json!({ "anzeigeUrl": "Fleurop", "art": "produkt" })), "Fleurop (Produkte)");
    }
}
