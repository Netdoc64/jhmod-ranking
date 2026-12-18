//! Wann die nächste Seite dran ist. Die Mechanik (Tagesbudget, Abstand mit Zufall, aktive Stunden in Ortszeit,
//! Pausen, Halt mit Wiederanlauf) kommt aus dem SDK (`jhmod_modul::takt`); hier stehen nur die Halte des Rankings und
//! die Zahlen aus `daten/takt.json`. Die Ortszeit nennt Jihad (`uhr::versatz_min`), das Modul rechnet keine Zone.

use jhmod_modul::takt::{self as sdk, Regeln};
use jhmod_modul::{json, speicher, uhr, Value};

use crate::bestand::{s, speicher_satz};

const TAKT: &str = include_str!("../daten/takt.json");
const SCHLUESSEL: &str = "takt";

pub fn wert(name: &str) -> i64 {
    let ersatz = match name {
        "seitenJeTag" => 150,
        "abstandSekunden" => 180,
        "stundeBis" => 22,
        "stundeVon" => 8,
        "seitenHoechst" => 10,
        "seite4bis10Tage" => 7,
        _ => 1,
    };
    TAKT.parse::<Value>().ok().and_then(|v| v.get(name).and_then(Value::as_i64)).unwrap_or(ersatz)
}

pub fn regeln() -> Regeln {
    Regeln::aus_text(TAKT)
}

/// Warum gerade nicht gescannt wird. `None` im Zustand heißt: es läuft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Halt {
    /// Der Mensch hat den Scan angehalten.
    Angehalten,
    /// Google zeigt ein CAPTCHA; der Mensch löst es im Profil.
    Captcha,
    /// Google fragt nach der Zustimmung zu Cookies; der Mensch entscheidet.
    Zustimmung,
    /// Das Profil ist nicht bei Google angemeldet.
    Anmelden,
    /// Mehrmals hintereinander ein unbekannter Seitenaufbau.
    Unbekannt,
    /// Der Host gibt das Profil oder die Befehle noch nicht frei.
    Freigabe,
    /// Ein Mensch hält das Profil (Übernahme im Launcher, etwa um ein CAPTCHA ohne Fenster zu lösen).
    Mensch,
}

const ALLE: [Halt; 7] =
    [Halt::Angehalten, Halt::Captcha, Halt::Zustimmung, Halt::Anmelden, Halt::Unbekannt, Halt::Freigabe, Halt::Mensch];

impl Halt {
    pub fn name(self) -> &'static str {
        match self {
            Halt::Angehalten => "angehalten",
            Halt::Captcha => "captcha",
            Halt::Zustimmung => "zustimmung",
            Halt::Anmelden => "anmelden",
            Halt::Unbekannt => "unbekannt",
            Halt::Freigabe => "freigabe",
            Halt::Mensch => "mensch",
        }
    }

    fn aus(t: &str) -> Option<Halt> {
        ALLE.into_iter().find(|h| h.name() == t)
    }

    /// Halte, für die das Modul den Menschen ans Profil geholt hat (`profil_mensch_holen`).
    pub fn holt_mensch(self) -> bool {
        matches!(self, Halt::Captcha | Halt::Zustimmung | Halt::Anmelden)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Takt {
    /// Tagnummer in Ortszeit, zu der die Zähler gehören.
    pub tag: i64,
    pub seiten: i64,
    pub seit_pause: i64,
    pub naechste_ms: i64,
    /// 1 normal, größer nach einem CAPTCHA (bis zum Ende des Tages).
    pub faktor: i64,
    pub halt: Option<Halt>,
    /// Satz zum Halt, etwa die Abweisung des Hosts.
    pub grund: String,
    pub unbekannt_folge: i64,
    /// Zuletzt gescannt: Projekt, Keyword, Seite.
    pub zuletzt: String,
    pub zuletzt_ms: i64,
}

impl Takt {
    pub fn laden() -> Takt {
        let Ok(Some(t)) = speicher::lesen(SCHLUESSEL) else { return Takt { faktor: 1, ..Takt::default() } };
        let v: Value = t.parse().unwrap_or_default();
        let n = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
        Takt {
            // Bis 0.2.x stand hier „JJJJ-MM-TT“; das zählt als anderer Tag und setzt die Zähler einmal zurück.
            tag: n("tag"),
            seiten: n("seiten"),
            seit_pause: n("seit_pause"),
            naechste_ms: n("naechste_ms"),
            faktor: n("faktor").max(1),
            halt: Halt::aus(s(&v, "halt")),
            grund: s(&v, "grund").into(),
            unbekannt_folge: n("unbekannt_folge"),
            zuletzt: s(&v, "zuletzt").into(),
            zuletzt_ms: n("zuletzt_ms"),
        }
    }

    pub fn sichern(&self) -> Result<(), String> {
        let v = json!({ "tag": self.tag, "seiten": self.seiten, "seit_pause": self.seit_pause,
            "naechste_ms": self.naechste_ms, "faktor": self.faktor, "halt": self.halt.map(Halt::name),
            "grund": self.grund, "unbekannt_folge": self.unbekannt_folge, "zuletzt": self.zuletzt,
            "zuletzt_ms": self.zuletzt_ms });
        speicher::schreiben(SCHLUESSEL, &v.to_string()).map_err(speicher_satz)
    }

    fn sdk(&self) -> sdk::Takt {
        sdk::Takt {
            tag: self.tag,
            schritte: self.seiten,
            seit_pause: self.seit_pause,
            naechste_ms: self.naechste_ms,
            faktor: self.faktor.max(1),
            halt: self.halt.map(|h| h.name().to_string()),
            grund: self.grund.clone(),
            zuletzt_ms: self.zuletzt_ms,
        }
    }

    fn uebernehmen(&mut self, t: sdk::Takt) {
        let war = self.halt;
        self.tag = t.tag;
        self.seiten = t.schritte;
        self.seit_pause = t.seit_pause;
        self.naechste_ms = t.naechste_ms;
        self.faktor = t.faktor.max(1);
        self.halt = t.halt.as_deref().and_then(Halt::aus);
        self.grund = t.grund;
        self.zuletzt_ms = t.zuletzt_ms;
        if war.is_some() && self.halt.is_none() {
            self.unbekannt_folge = 0;
        }
    }

    pub fn budget(&self) -> i64 {
        self.sdk().budget(&regeln())
    }

    /// Ob jetzt eine Seite dran ist; sonst der Satz, warum nicht.
    pub fn bereit(&mut self, jetzt: i64) -> Result<(), String> {
        let mut t = self.sdk();
        let r = t.bereit(&regeln(), jetzt);
        self.uebernehmen(t);
        r.map_err(|w| match w {
            sdk::Warten::Budget(b) => format!("Tagesbudget von {b} Seiten erreicht"),
            sdk::Warten::Abstand(_) => "wartet auf den nächsten Abstand".into(),
            w => w.satz(),
        })
    }

    /// Nach einer gescannten Seite: zählen und den nächsten Zeitpunkt mit Zufall setzen.
    pub fn gezaehlt(&mut self, jetzt: i64) {
        let mut t = self.sdk();
        t.gezaehlt(&regeln(), jetzt);
        self.uebernehmen(t);
    }

    /// Hält an. Freigabe, Anmeldung, unbekannter Aufbau und ein Mensch am Profil versuchen es nach
    /// `wiederAnlaufMinuten` von selbst noch einmal; CAPTCHA, Cookie-Frage und Anhalten warten auf den Menschen.
    pub fn halten(&mut self, h: Halt, grund: impl Into<String>, jetzt: i64) {
        let mut t = self.sdk();
        t.halten(&regeln(), h.name(), grund, jetzt);
        self.uebernehmen(t);
    }

    /// Der Mensch sagt weiter. Nach einem CAPTCHA wird es für den Rest des Tages langsamer.
    pub fn weiter(&mut self, jetzt: i64) {
        let langsamer = self.halt == Some(Halt::Captcha);
        let mut t = self.sdk();
        t.weiter(&regeln(), jetzt, langsamer);
        self.uebernehmen(t);
        self.unbekannt_folge = 0;
    }
}

/// Lokaler Tag (`JJJJ-MM-TT`), Stunde und Minute, in der Ortszeit, die Jihad nennt.
pub fn lokal(ms: i64) -> (String, i64, i64) {
    let o = uhr::zerlegen(ms + uhr::versatz_min().unwrap_or(0) * 60_000);
    (format!("{:04}-{:02}-{:02}", o.jahr, o.monat, o.tag), i64::from(o.stunde), i64::from(o.minute))
}

/// „heute 14:32“, „gestern 09:05“ oder „03.12.“
pub fn wann(ms: i64, jetzt: i64) -> String {
    if ms <= 0 {
        return "nie".into();
    }
    let (tag, h, m) = lokal(ms);
    let heute = lokal(jetzt).0;
    let gestern = lokal(jetzt - 86_400_000).0;
    if tag == heute {
        format!("heute {h:02}:{m:02}")
    } else if tag == gestern {
        format!("gestern {h:02}:{m:02}")
    } else {
        format!("{}.{}.", &tag[8..10], &tag[5..7])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uhr_mit(versatz: i64) {
        uhr::__setzen(&json!({ "zeitMs": 1_797_591_600_000_i64, "versatzMin": versatz }));
    }

    #[test]
    fn ortszeit_kommt_von_jihad() {
        // 2026-12-18 11:00 UTC; Berlin nennt +60, New York -300.
        uhr_mit(60);
        assert_eq!(lokal(1_797_591_600_000), ("2026-12-18".into(), 12, 0));
        uhr_mit(-300);
        assert_eq!(lokal(1_797_591_600_000), ("2026-12-18".into(), 6, 0));
    }

    #[test]
    fn budget_abstand_und_captcha() {
        uhr_mit(60);
        let jetzt = 1_797_591_600_000; // 12 Uhr
        let mut t = Takt { faktor: 1, ..Takt::default() };
        assert!(t.bereit(jetzt).is_ok());
        t.gezaehlt(jetzt);
        assert!(t.naechste_ms >= jetzt + wert("abstandSekunden") * 1000);
        assert!(t.bereit(jetzt + 1000).is_err());
        t.halten(Halt::Captcha, "", jetzt);
        assert!(t.bereit(jetzt + 86_000).unwrap_err().contains("captcha"));
        t.weiter(jetzt);
        assert_eq!(t.faktor, wert("nachCaptchaFaktor"));
        assert_eq!(t.budget(), wert("seitenJeTag") / wert("nachCaptchaFaktor"));
        // Freigabe fehlt: nach der Wartezeit von selbst wieder.
        t.halten(Halt::Freigabe, "", jetzt);
        assert!(t.bereit(jetzt + 60_000).is_err());
        t.naechste_ms = jetzt;
        assert!(t.bereit(jetzt + 11 * 60_000).is_ok() && t.halt.is_none());
        // Nachts nicht (02:00 UTC = 03:00 in Berlin).
        assert!(t.bereit(1_797_559_200_000).unwrap_err().contains("außerhalb"));
    }
}
