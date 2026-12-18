//! Wann die nächste Seite dran ist: Tagesbudget, Abstand mit Zufall, aktive Stunden, Pausen, Halt.
//!
//! Alle Zahlen stehen in `daten/takt.json`. Die Uhr kommt vom Host (`uhr::jetzt_ms`); ohne Uhr wird nie gescannt.

use jhmod_modul::{json, speicher, Value};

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

/// Warum gerade nicht gescannt wird. `None` im Zustand heißt: es läuft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Halt {
    /// Der Mensch hat den Scan angehalten.
    Angehalten,
    /// Google zeigt ein CAPTCHA; der Mensch löst es im Fenster des Profils.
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
        [
            Halt::Angehalten,
            Halt::Captcha,
            Halt::Zustimmung,
            Halt::Anmelden,
            Halt::Unbekannt,
            Halt::Freigabe,
            Halt::Mensch,
        ]
        .into_iter()
        .find(|h| h.name() == t)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Takt {
    /// Lokaler Tag des Zählers, `JJJJ-MM-TT`.
    pub tag: String,
    pub seiten: i64,
    pub seit_pause: i64,
    pub naechste_ms: i64,
    /// 1 normal, größer nach einem CAPTCHA (bis zum Ende des Tages).
    pub faktor: i64,
    pub halt: Option<Halt>,
    /// Satz zum Halt, etwa die Abweisung des Hosts.
    pub grund: String,
    pub unbekannt_folge: i64,
    /// Zuletzt gescannt: Projekt, Keyword, Seite, Zeit.
    pub zuletzt: String,
    pub zuletzt_ms: i64,
}

impl Takt {
    pub fn laden() -> Takt {
        let Ok(Some(t)) = speicher::lesen(SCHLUESSEL) else { return Takt { faktor: 1, ..Takt::default() } };
        let v: Value = t.parse().unwrap_or_default();
        let n = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
        Takt {
            tag: s(&v, "tag").into(),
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

    /// Neuer Tag: Zähler und Faktor zurück. Ein CAPTCHA-Halt bleibt, bis der Mensch weiter sagt.
    pub fn tag_pruefen(&mut self, jetzt: i64) {
        let heute = lokal(jetzt).0;
        if self.tag != heute {
            self.tag = heute;
            self.seiten = 0;
            self.seit_pause = 0;
            self.faktor = 1;
        }
    }

    pub fn budget(&self) -> i64 {
        (wert("seitenJeTag") / self.faktor.max(1)).max(1)
    }

    /// Ob jetzt eine Seite dran ist; sonst der Satz, warum nicht.
    pub fn bereit(&mut self, jetzt: i64) -> Result<(), String> {
        self.tag_pruefen(jetzt);
        if let Some(h) = self.halt {
            if wieder_anlauf(h).is_none() || jetzt < self.naechste_ms {
                return Err(format!("angehalten: {}", h.name()));
            }
            // Noch einmal versuchen; hält es wieder, setzt der Scan den Halt neu.
            self.halt = None;
            self.grund.clear();
            self.unbekannt_folge = 0;
        }
        let stunde = lokal(jetzt).1;
        if stunde < wert("stundeVon") || stunde >= wert("stundeBis") {
            return Err(format!("außerhalb der Zeit {}–{} Uhr", wert("stundeVon"), wert("stundeBis")));
        }
        if self.seiten >= self.budget() {
            return Err(format!("Tagesbudget von {} Seiten erreicht", self.budget()));
        }
        if jetzt < self.naechste_ms {
            return Err("wartet auf den nächsten Abstand".into());
        }
        Ok(())
    }

    /// Nach einer gescannten Seite: zählen und den nächsten Zeitpunkt mit Zufall setzen.
    pub fn gezaehlt(&mut self, jetzt: i64) {
        self.seiten += 1;
        self.seit_pause += 1;
        let f = self.faktor.max(1);
        let mut warte = (wert("abstandSekunden") + zufall(jetzt, self.seiten, wert("zufallSekunden"))) * f;
        if self.seit_pause >= wert("pauseNachSeiten") {
            self.seit_pause = 0;
            warte += wert("pauseMinuten") * 60 * f;
        }
        self.naechste_ms = jetzt + warte * 1000;
    }

    /// Hält an. Freigabe, Anmeldung und unbekannter Aufbau versuchen es nach `wiederAnlaufMinuten` von selbst noch
    /// einmal; CAPTCHA, Cookie-Frage und Anhalten warten immer auf den Menschen.
    pub fn halten(&mut self, h: Halt, grund: impl Into<String>, jetzt: i64) {
        self.halt = Some(h);
        self.grund = grund.into();
        if let Some(min) = wieder_anlauf(h) {
            self.naechste_ms = jetzt + min * 60_000;
        }
    }

    /// Der Mensch sagt weiter. Nach einem CAPTCHA wird es für den Rest des Tages langsamer.
    pub fn weiter(&mut self, jetzt: i64) {
        if self.halt == Some(Halt::Captcha) {
            self.faktor = (self.faktor.max(1) * wert("nachCaptchaFaktor")).max(1);
        }
        self.halt = None;
        self.grund.clear();
        self.unbekannt_folge = 0;
        self.naechste_ms = self.naechste_ms.min(jetzt);
    }
}

fn wieder_anlauf(h: Halt) -> Option<i64> {
    let name = match h {
        Halt::Freigabe => "freigabe",
        Halt::Anmelden => "anmelden",
        Halt::Unbekannt => "unbekannt",
        Halt::Mensch => "mensch",
        _ => return None,
    };
    TAKT.parse::<Value>().ok().and_then(|v| v["wiederAnlaufMinuten"][name].as_i64()).filter(|m| *m > 0)
}

/// Ein kleiner, nicht kryptografischer Zufall aus Zeit und Zähler, 0 bis `bis` (Sekunden).
fn zufall(jetzt: i64, n: i64, bis: i64) -> i64 {
    if bis <= 0 {
        return 0;
    }
    let mut x = (jetzt as u64) ^ ((n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)) ^ 0x2545_F491_4F6C_DD1D;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    (x % (bis as u64 + 1)) as i64
}

fn tage_zu_datum(tage: i64) -> (i64, i64, i64) {
    // Howard Hinnant, civil_from_days
    let z = tage + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let d = doe - (365 * yoe + yoe / 4 - yoe / 100) + 1;
    let mp = (5 * (doe - (365 * yoe + yoe / 4 - yoe / 100)) + 2) / 153;
    let tag = d - (153 * mp + 2) / 5;
    let monat = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(monat <= 2), monat, tag)
}

fn datum_zu_tage(j: i64, m: i64, t: i64) -> i64 {
    let j = if m <= 2 { j - 1 } else { j };
    let era = j.div_euclid(400);
    let yoe = j - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + t - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Letzter Sonntag eines Monats als Tageszahl seit 1970.
fn letzter_sonntag(j: i64, m: i64) -> i64 {
    let erster_naechster = if m == 12 { datum_zu_tage(j + 1, 1, 1) } else { datum_zu_tage(j, m + 1, 1) };
    let letzter = erster_naechster - 1;
    // 1970-01-01 war ein Donnerstag (4); Sonntag = 0.
    let wochentag = (letzter + 4).rem_euclid(7);
    letzter - wochentag
}

/// Versatz der mitteleuropäischen Zeit in Stunden (1 oder 2 mit Sommerzeit).
fn versatz(ms: i64) -> i64 {
    let sek = ms.div_euclid(1000);
    let (j, _, _) = tage_zu_datum(sek.div_euclid(86_400));
    let beginn = letzter_sonntag(j, 3) * 86_400 + 3600;
    let ende = letzter_sonntag(j, 10) * 86_400 + 3600;
    if sek >= beginn && sek < ende {
        2
    } else {
        1
    }
}

/// Lokaler Tag (`JJJJ-MM-TT`), Stunde und Minute.
pub fn lokal(ms: i64) -> (String, i64, i64) {
    let sek = ms.div_euclid(1000) + versatz(ms) * 3600;
    let (j, m, t) = tage_zu_datum(sek.div_euclid(86_400));
    let im_tag = sek.rem_euclid(86_400);
    (format!("{j:04}-{m:02}-{t:02}"), im_tag / 3600, (im_tag % 3600) / 60)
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

    #[test]
    fn mitteleuropaeische_zeit_mit_sommerzeit() {
        // 2026-12-18 11:00 UTC = 12:00 MEZ
        assert_eq!(lokal(1_797_591_600_000), ("2026-12-18".into(), 12, 0));
        // 2026-07-01 10:00 UTC = 12:00 MESZ
        assert_eq!(lokal(1_782_900_000_000).1, 12);
        // Umstellung 2026-03-29 01:00 UTC
        assert_eq!(lokal(1_774_746_000_000 - 1).1, 1);
        assert_eq!(lokal(1_774_746_000_000).1, 3);
    }

    #[test]
    fn budget_abstand_und_captcha() {
        let jetzt = 1_797_591_600_000; // 12 Uhr
        let mut t = Takt { faktor: 1, ..Takt::default() };
        assert!(t.bereit(jetzt).is_ok());
        t.gezaehlt(jetzt);
        assert!(t.naechste_ms >= jetzt + wert("abstandSekunden") * 1000);
        assert!(t.bereit(jetzt + 1000).is_err());
        t.halten(Halt::Captcha, "", jetzt);
        t.weiter(jetzt);
        assert_eq!(t.faktor, wert("nachCaptchaFaktor"));
        assert_eq!(t.budget(), wert("seitenJeTag") / wert("nachCaptchaFaktor"));
        // Freigabe fehlt: nach der Wartezeit von selbst wieder.
        t.halten(Halt::Freigabe, "", jetzt);
        assert!(t.bereit(jetzt + 60_000).is_err());
        t.naechste_ms = jetzt;
        assert!(t.bereit(jetzt + 11 * 60_000).is_ok() && t.halt.is_none());
        // Nachts nicht.
        assert!(t.bereit(1_797_559_200_000).unwrap_err().contains("außerhalb"));
    }
}
