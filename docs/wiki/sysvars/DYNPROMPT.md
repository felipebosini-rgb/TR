---
summary: Sets whether command prompts and typed input show at the crosshairs.
type: Integer (0–1)
saved: Program settings
default: 1 (At the crosshairs)
related: DYNMODE, DYNPIVIS, DYNPIFORMAT, DYNPICOORDS
---

## Values
| Value | Meaning |
|---|---|
| 0 | Prompts and typed input stay on the command line. |
| 1 | The current prompt and what you type show at the crosshairs. |

## Notes
- Only the current prompt line shows at the crosshairs. Earlier lines of a prompt stay in the command line history.
- With 1, a step that has no value boxes (a keyword, a selection, a name) also shows its prompt at the crosshairs, and typing there lists the first matches. This needs Dynamic Input on, see [`DYNMODE`](DYNMODE-System-Variable).
- When the command line is hidden, prompts show at the crosshairs even if the value is 0.
- The Drafting Settings dialog changes the same setting.
