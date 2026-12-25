## Dose DAP: leggere prima di usare i dati

- Il tag DICOM `(0018,115E)` viene letto in **dGy·cm²**, come previsto dallo
  standard, e non più indovinato dalla grandezza del numero.
- Se l'apparecchio scrive già in **Gy·m²**, sceglierlo (scheda «Anni e filtri»,
  oppure `--dap-unit gym2`), altrimenti i valori risultano 100 000 volte troppo
  bassi. I valori implausibili sono evidenziati in giallo.
- La dose di ingresso (Entrance Dose) non è più riportata nella colonna DAP.
- Per ogni studio è riportata la dose di una sola immagine, non la somma.
- **Rifare le esportazioni fatte con v0.1.0-rc.1**: i valori possono differire.
  Se l'apparecchio segue lo standard, le dosi grezze sotto 0,1 dGy·cm²
  risultavano 100 000 volte troppo alte.
- Controllare sempre i valori sulla console dell'apparecchio.

## DAP dose: read this before using the data

- DICOM tag `(0018,115E)` is read as **dGy·cm²**, as the standard defines it,
  instead of being guessed from the size of the number.
- If your device already writes **Gy·m²**, select it (Years & Filters card, or
  `--dap-unit gym2`), or every value will be 100,000 times too low. Implausible
  values are highlighted in yellow.
- An entrance dose is no longer put in the DAP column.
- Each study shows the dose of one image only, not the sum.
- **Redo exports made with v0.1.0-rc.1**: values can differ. If your device
  follows the standard, raw doses under 0.1 dGy·cm² came out 100,000 times too
  high.
- Check the values against the device console.

## Download

| File | Platform |
|---|---|
| `dicom_to_excel-@TAG@-x86_64-pc-windows-msvc.exe` | Windows 10/11, 64-bit |
| `dicom_to_excel-@TAG@-x86_64.AppImage` | Linux x86_64, glibc 2.28 or newer |
| `dicom_to_excel-@TAG@-aarch64-apple-darwin.zip` | macOS 11 or newer, Apple silicon |
| `dicom_to_excel-@TAG@-x86_64-apple-darwin.zip` | macOS 11 or newer, Intel (a Rust Tier 2 target) |

**None of the downloads is code-signed or notarized.** Check the SHA-256 sum
below before the first run.

- **Windows:** SmartScreen may block it: *More info → Run anyway*.
- **macOS:** unzip, open once (macOS refuses), then *System Settings → Privacy
  & Security → Open Anyway*.
- **Linux:** `chmod +x`, then run. Without FUSE add `--appimage-extract-and-run`.

## AVVERTENZA

**Non approvato medicalmente.** Non è un programma medico certificato e non
deve essere utilizzato per diagnosi, trattamenti o decisioni mediche. Fornito
"così com'è", senza garanzie; Bigm non si assume alcuna responsabilità. Chi
ripubblica o sviluppa a partire da questo programma deve attribuire il giusto
credito a Bigm. Testo completo nel README.

*Disclaimer: not medically approved; do not use it for diagnosis, treatment or
any medical decision. Provided "as is", without warranty. Credit to Bigm is
required when republishing. Full text in the README.*
