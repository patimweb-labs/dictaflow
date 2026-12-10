# Gespräch-Format (Tonfeder)

> Tonfeder stellt Gespräche auch selbst über MCP bereit
> (`http://127.0.0.1:29813/mcp`, Werkzeuge `gespraeche_liste`,
> `gespraech_lesen`, `gespraeche_suchen`; Logik in `crates/domain/src/mcp.rs`).
> Wer die Dateien direkt liest, findet das Format hier.

Ein mitgeschriebenes Gespräch liegt als **eine JSON-Datei** unter
`Gespraeche/<id>.json` im Datenordner. Dieses Dokument beschreibt das Format —
es wird auch von externen Werkzeugen (z. B. einem MCP-Werkzeug) gelesen.
Bitte bei Änderungen hier immer mitführen, welche Felder neu sind und welche
Einheiten gelten.

## Grundsätze

- **Versioniert:** das Feld `format` nennt die Formatversion (aktuell `1`).
- **Rückwärts-tolerant:** ein Leser muss unbekannte Felder ignorieren und
  fehlende Felder durch sinnvolle Voreinstellungen ersetzen.
- **Zeiten:** `beginn` in Unix-Sekunden, alle Abschnittszeiten (`start_ms`,
  `ende_ms`) und `dauer` in Millisekunden, relativ zu `beginn`.
- **Nur Text:** Audio wird nicht gespeichert; nur die erkannten Abschnitte.

## Felder

| Feld | Typ | Einheit | Bedeutung |
| --- | --- | --- | --- |
| `format` | Zahl | — | Formatversion, aktuell `1`. |
| `id` | Zeichenkette | — | Eindeutige Kennung (UUID), zugleich Dateiname. |
| `titel` | Zeichenkette | — | Titel des Gesprächs (frei, in Etappe 1 automatisch). |
| `beginn` | Zahl | Unix-Sekunden | Beginn des Gesprächs (1970-01-01 = 0). |
| `dauer` | Zahl | Millisekunden | Gesamtdauer. |
| `quelle` | Zeichenkette | — | Beschreibt die Quelle, z. B. `"Alles"` (gesamter Systemton). |
| `abschnitte` | Feld | — | Liste der erkannten Abschnitte, nach `start_ms` geordnet. |
| `sprecher` | Feld | — | Liste der Sprecher (Etappe 1: `ich` und `andere`). |

## `abschnitte[]`

| Feld | Typ | Einheit | Bedeutung |
| --- | --- | --- | --- |
| `start_ms` | Zahl | ms seit `beginn` | Beginn des Abschnitts. |
| `ende_ms` | Zahl | ms seit `beginn` | Ende des Abschnitts. |
| `sprecher_id` | Zeichenkette | — | Verweis auf `sprecher[].id`. |
| `text` | Zeichenkette | — | Erkannter Text. |

## `sprecher[]`

| Feld | Typ | Bedeutung |
| --- | --- | --- |
| `id` | Zeichenkette | Eindeutige Kennung; Etappe 1: `"ich"`, `"andere"`. |
| `name` | Zeichenkette oder `null` | Anzeigename; `null` = noch nicht benannt (Etappe 2). |
| `ist_ich` | Wahrheitswert | `true` für das eigene Mikrofon. |
| `farbe_index` | Zahl (0…6) | Personenfarben-Index; `0` = Akzentfarbe „Ich“. |

## Beispiel

```json
{
  "format": 1,
  "id": "6F9619FF-8B86-D011-B42D-00C04FC964FF",
  "titel": "Jour fixe Vertrieb",
  "beginn": 1733222400,
  "dauer": 612000,
  "quelle": "Alles",
  "abschnitte": [
    {
      "start_ms": 1200,
      "ende_ms": 5400,
      "sprecher_id": "andere",
      "text": "Gut, dann fangen wir mit dem Release an."
    },
    {
      "start_ms": 6000,
      "ende_ms": 9800,
      "sprecher_id": "ich",
      "text": "Ja, Donnerstag passt."
    }
  ],
  "sprecher": [
    { "id": "ich", "name": "Ich", "ist_ich": true, "farbe_index": 0 },
    { "id": "andere", "name": null, "ist_ich": false, "farbe_index": 1 }
  ]
}
```

## Etappe 2 (geplant, noch nicht Teil von `format: 1`)

- `sprecher[]` bekommt weitere Einträge (`person-1`, `person-2`, …) mit Namen
  aus dem Stimmen-Register; `name` wird dann gefüllt.
- `quelle` kann auch `"Nur App"` (eine bestimmte Anwendung) sein.
- Diese Ergänzungen bleiben rückwärtskompatibel zu `format: 1`; ein älteres
  Werkzeug darf sie ignorieren.
